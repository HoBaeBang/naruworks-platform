use super::*;
use chrono::NaiveDate;
use naru_core::application::docs::Sprint;

// 현재 화면 밖의 표도 담당 여부만 조회한다. 이름이나 회원 ID로 브라우저에서 비교하지 않는다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    pages: &mut [Page],
    scope: &Scope<'_>,
    sources: &[Uuid],
) -> Result<(), DomainError> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_sprints') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
    {
        return Ok(());
    }
    let mut index: HashMap<_, _> = pages.iter_mut().map(|p| (p.id, p)).collect();
    if let Scope::Page(_, member, _) = scope {
        let mine = sqlx::query_scalar::<_, Uuid>(
            "SELECT DISTINCT r.page_id FROM docs_assignees a JOIN docs_rows r
               ON r.document_id=a.document_id AND r.id=a.row_id
             WHERE a.document_id=$1 AND a.member_id=$2 AND EXISTS (
               SELECT 1 FROM docs_assignee_choices(a.document_id,a.source_id,a.row_id,a.property_id) c
               WHERE c.member_id=$2)")
             .bind(doc).bind(member).fetch_all(&mut **tx).await.map_err(db_error)?;
        for id in mine {
            if let Some(page) = index.get_mut(&id) {
                page.my_task = true;
            }
        }
    }
    if sources.is_empty() {
        return Ok(());
    }
    let data = sqlx::query(
        "SELECT d.page_id,s.id,s.name,s.starts_on,s.ends_on,s.state
         FROM docs_sprints s JOIN docs_databases d ON d.document_id=s.document_id AND d.id=s.source_id
         WHERE s.document_id=$1 AND s.source_id=ANY($2) ORDER BY s.starts_on,s.name,s.id")
        .bind(doc).bind(sources).fetch_all(&mut **tx).await.map_err(db_error)?;
    if data.is_empty() {
        return Ok(());
    }
    for item in data {
        let origin = index
            .get_mut(&item.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?;
        origin.sprints.push(Sprint {
            id: item.get("id"),
            name: item.get("name"),
            starts_on: item.get::<NaiveDate, _>("starts_on").to_string(),
            ends_on: item.get::<NaiveDate, _>("ends_on").to_string(),
            state: item.get("state"),
        });
    }
    // 집계는 화면에서 조회가 허용된 행만으로 계산한다.
    let assignments = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT r.page_id,a.sprint_id FROM docs_sprint_rows a JOIN docs_rows r
         ON r.document_id=a.document_id AND r.id=a.row_id
         WHERE a.document_id=$1 AND a.source_id=ANY($2)",
    )
    .bind(doc)
    .bind(sources)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for (id, sprint) in assignments {
        if let Some(page) = index.get_mut(&id) {
            page.sprint_id = Some(sprint);
        }
    }
    Ok(())
}

fn invalid_sprint() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_SPRINT",
        message: "스프린트 이름, 기간과 현재 상태를 확인해 주세요.".into(),
    }
}

pub(super) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    replay: bool,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    let doc = access.document_id;
    pages::ensure_active(tx, doc, Some(page)).await?;
    let (locked, shared): (bool, bool) = sqlx::query_as(
        "SELECT structure_locked,shared_structure_editable
        FROM docs_databases WHERE document_id=$1 AND id=$2 AND page_id=$3",
    )
    .bind(doc)
    .bind(source)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(rows::forbidden)?;
    if head.rows.hidden.contains(&page) || head.rows.read_only.contains(&page) {
        return Err(rows::forbidden());
    }
    if locked {
        return Err(DomainError::Conflict {
            code: "DATABASE_STRUCTURE_LOCKED",
            message: "구조 잠금을 해제한 뒤 다시 시도해 주세요.".into(),
        });
    }
    if let AssignSprint { row_id, sprint_id } = change {
        let target = sqlx::query_scalar::<_, Uuid>(
            "SELECT page_id FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(row_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(rows::forbidden)?;
        if head.rows.hidden.contains(&target) || head.rows.read_only.contains(&target) {
            return Err(rows::forbidden());
        }
        pages::ensure_active(tx, doc, Some(target)).await?;
        if replay {
            return Ok(());
        }
        // 종료 후 기존 배정은 유지한다. 이동하거나 해제할 수 있지만 새로 넣을 수는 없다.
        let result = if let Some(id) = sprint_id {
            sqlx::query(
                "INSERT INTO docs_sprint_rows(document_id,source_id,row_id,sprint_id)
                SELECT document_id,source_id,$3,id FROM docs_sprints
                WHERE document_id=$1 AND source_id=$2 AND id=$4 AND state<>'closed'
                ON CONFLICT(document_id,row_id) DO UPDATE SET sprint_id=excluded.sprint_id
                WHERE docs_sprint_rows.sprint_id<>excluded.sprint_id",
            )
            .bind(doc)
            .bind(source)
            .bind(row_id)
            .bind(id)
            .execute(&mut **tx)
            .await
        } else {
            sqlx::query(
                "DELETE FROM docs_sprint_rows WHERE document_id=$1 AND source_id=$2 AND row_id=$3",
            )
            .bind(doc)
            .bind(source)
            .bind(row_id)
            .execute(&mut **tx)
            .await
        }
        .map_err(db_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid_sprint());
        }
        sqlx::query("UPDATE docs_rows SET edited_seq=$3,edited_property_id=NULL WHERE document_id=$1 AND id=$2")
            .bind(doc).bind(row_id).bind(head.head_seq+1).execute(&mut **tx).await.map_err(db_error)?;
        return Ok(());
    }

    // 제한이 있으면 배정 여부와 무관하게 같은 오류를 반환한다.
    if !head.is_owner
        && (!shared
            || head.limited_sources.contains(&source)
            || head.rows.sources.contains(&source))
    {
        return Err(pages::structure_forbidden());
    }
    if replay {
        return Ok(());
    }
    let result = match change {
        SaveSprint {
            sprint_id,
            name,
            starts_on,
            ends_on,
        } => {
            let title = name.trim();
            if !(1..=80).contains(&title.chars().count())
                || name.contains(char::is_control)
                || !fields::valid("date", starts_on)
                || !fields::valid("date", ends_on)
                || starts_on > ends_on
            {
                return Err(invalid_sprint());
            }
            let command = if sprint_id.is_some() {
                "UPDATE docs_sprints SET name=$3,starts_on=$4::date,ends_on=$5::date
                 WHERE document_id=$1 AND source_id=$2 AND id=$6 AND state<>'closed'"
            } else {
                "INSERT INTO docs_sprints(document_id,source_id,name,starts_on,ends_on) VALUES ($1,$2,$3,$4::date,$5::date)"
            };
            let query = sqlx::query(command)
                .bind(doc)
                .bind(source)
                .bind(title)
                .bind(starts_on)
                .bind(ends_on);
            if let Some(id) = sprint_id {
                query.bind(id)
            } else {
                query
            }
            .execute(&mut **tx)
            .await
            .map_err(entry_error)?
        }
        ChangeSprint {
            sprint_id,
            transition,
        } => {
            let command = match transition.as_str() {
                "start" => "UPDATE docs_sprints SET state='active' WHERE document_id=$1 AND source_id=$2 AND id=$3
                    AND state='planned' AND NOT EXISTS(SELECT 1 FROM docs_sprints WHERE document_id=$1 AND source_id=$2 AND state='active')",
                "finish" => "UPDATE docs_sprints SET state='closed' WHERE document_id=$1 AND source_id=$2 AND id=$3 AND state='active'",
                // 숨겨진 행과 보관·휴지통의 배정까지 확인한다.
                "delete" => "DELETE FROM docs_sprints WHERE document_id=$1 AND source_id=$2 AND id=$3 AND state<>'active'
                    AND NOT EXISTS(SELECT 1 FROM docs_sprint_rows WHERE document_id=$1 AND source_id=$2 AND sprint_id=$3)",
                _ => return Err(invalid_sprint()),
            };
            sqlx::query(command)
                .bind(doc)
                .bind(source)
                .bind(sprint_id)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?
        }
        _ => return Err(invalid_sprint()),
    };
    if result.rows_affected() != 1 {
        return Err(invalid_sprint());
    }
    Ok(())
}
