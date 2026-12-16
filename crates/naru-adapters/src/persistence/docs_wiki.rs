use super::*;
use chrono::NaiveDate;
use naru_core::application::docs::{AssigneeChoice, Page, PageState, Wiki, WikiPage};

pub(super) fn handles(op: &BlockOperation) -> bool {
    matches!(
        op,
        BlockOperation::SetWiki { .. }
            | BlockOperation::AssignWiki { .. }
            | BlockOperation::VerifyWiki { .. }
            | BlockOperation::CancelWikiVerification
    )
}

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_WIKI",
        message: "위키 설정, 담당자와 한국 시간 기준 만료일을 확인해 주세요.".into(),
    }
}

pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    op: &BlockOperation,
) -> Result<(), DomainError> {
    use BlockOperation::*;
    let doc = access.document_id;
    let page = access.page_id;
    if !head.is_owner && matches!(op, SetWiki { .. } | AssignWiki { .. }) {
        return Err(DomainError::Forbidden {
            code: "WIKI_OWNER_REQUIRED",
            message: "문서 소유자만 변경할 수 있습니다.".into(),
        });
    }
    if let Some(id) = page {
        let ordinary: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS(SELECT FROM docs_rows WHERE document_id=$1 AND page_id=$2)
             AND NOT EXISTS(SELECT FROM docs_databases WHERE document_id=$1 AND page_id=$2)",
        )
        .bind(doc)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if !ordinary || matches!(op, SetWiki { .. }) {
            return Err(invalid());
        }
    }
    let changed = match op {
        SetWiki { enabled } => sqlx::query(if *enabled {
            "INSERT INTO docs_wikis(document_id) VALUES($1) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM docs_wikis WHERE document_id=$1"
        })
        .bind(doc)
        .execute(&mut **tx)
        .await,
        AssignWiki { choice: None } => sqlx::query(
            "DELETE FROM docs_wiki_pages WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2",
        )
        .bind(doc)
        .bind(page)
        .execute(&mut **tx)
        .await,
        AssignWiki { choice: Some(choice) } if choice.len() == 64 => {
            // 공유 회수·계정 정지와 배정이 경합하면 해당 행을 잠근 뒤 다시 확인한다.
            let member: Uuid = sqlx::query_scalar(
                "SELECT m.id FROM docs_wiki_editors($1,$2) e JOIN members m ON m.id=e.member_id
                WHERE e.choice=$3 FOR SHARE OF m")
                .bind(doc).bind(page).bind(choice).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
            if member != access.member_id {
                sqlx::query("SELECT 1 FROM member_file_shares s JOIN docs_documents d ON s.file_id=d.file_id
                    WHERE d.id=$1 AND s.grantee_member_id=$2 AND s.role='edit' FOR SHARE OF s")
                    .bind(doc).bind(member).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
            }
            sqlx::query("INSERT INTO docs_wiki_pages(document_id,page_id,member_id)
                SELECT $1,$2,member_id FROM docs_wiki_editors($1,$2) WHERE choice=$3
                ON CONFLICT(document_id,page_id) DO UPDATE SET member_id=excluded.member_id,expires_on=NULL
                WHERE docs_wiki_pages.member_id<>excluded.member_id")
                .bind(doc).bind(page).bind(choice).execute(&mut **tx).await
        }
        VerifyWiki { expires_on } => {
            let day = NaiveDate::parse_from_str(expires_on, "%Y-%m-%d").map_err(|_| invalid())?;
            if expires_on.len() != 10 || day.to_string() != *expires_on {
                return Err(invalid());
            }
            sqlx::query("UPDATE docs_wiki_pages SET expires_on=$4 WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND member_id=$3
               AND $4 >= (statement_timestamp() AT TIME ZONE 'Asia/Seoul')::date")
               .bind(doc).bind(page).bind(access.member_id).bind(day).execute(&mut **tx).await
        }
        CancelWikiVerification => sqlx::query(
            "UPDATE docs_wiki_pages SET expires_on=NULL
            WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND member_id=$3 AND expires_on IS NOT NULL")
            .bind(doc).bind(page).bind(access.member_id).execute(&mut **tx).await,
        _ => return Err(invalid()),
    }
    .map_err(db_error)?;
    if changed.rows_affected() != 1 {
        return Err(invalid());
    }
    Ok(())
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    pages: &[Page],
    state: PageState,
) -> Result<Option<Wiki>, DomainError> {
    let doc = access.document_id;
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_wikis') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
        || !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM docs_wikis WHERE document_id=$1)",
        )
        .bind(doc)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
    {
        return Ok(None);
    }
    let visible = pages
        .iter()
        .filter(|p| p.source_id.is_none())
        .map(|p| p.id)
        .collect::<Vec<_>>();
    let choices = if head.is_owner
        && state == PageState::Active
        && access.page_id.is_none_or(|id| visible.contains(&id))
    {
        sqlx::query(
            "SELECT label,choice FROM docs_wiki_editors($1,$2) ORDER BY member_id=$3 DESC,label",
        )
        .bind(doc)
        .bind(access.page_id)
        .bind(access.member_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| AssigneeChoice {
            label: r.get("label"),
            choice: r.get("choice"),
        })
        .collect()
    } else {
        Vec::new()
    };
    let assignments = sqlx::query(
        "SELECT coalesce(p.page_id,p.document_id) AS id,e.label,p.member_id=$3 AS mine,p.expires_on,
        greatest(0,ceil(extract(epoch FROM (((p.expires_on+1)::timestamp AT TIME ZONE 'Asia/Seoul')-statement_timestamp()))*1000)::bigint) AS remaining
        FROM docs_wiki_pages p JOIN LATERAL docs_wiki_editors(p.document_id,p.page_id) e ON e.member_id=p.member_id
        WHERE p.document_id=$1 AND (p.page_id IS NULL OR p.page_id=ANY($2))",
    )
    .bind(doc)
    .bind(visible)
    .bind(access.member_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?
        .into_iter()
    .map(|r| WikiPage {
            id: r.get("id"),
        assignee: r.get("label"),
        mine: r.get("mine"),
            expires_on: r.get::<Option<NaiveDate>, _>("expires_on").map(|d| d.to_string()),
            remaining_ms: Some(r.get("remaining")).filter(|n| *n > 0),
    })
    .collect();
    Ok(Some(Wiki {
        assignments,
        choices,
    }))
}
