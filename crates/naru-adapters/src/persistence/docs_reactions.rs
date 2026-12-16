use super::*;
use naru_core::application::docs::RowReaction;

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    member: Uuid,
    rows: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
) -> Result<(), DomainError> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_row_reactions') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
    {
        return Ok(());
    }
    // 현재 회원에게 허용된 행으로 먼저 한정하고, 다른 회원의 ID는 집계 밖으로 내보내지 않는다.
    let counts = sqlx::query(
        "SELECT r.page_id,a.kind,count(*) AS total,bool_or(a.member_id=$3) AS mine
         FROM docs_row_reactions a JOIN docs_rows r ON r.document_id=a.document_id AND r.id=a.row_id
         WHERE a.document_id=$1 AND a.row_id=ANY($2)
         GROUP BY r.page_id,a.kind ORDER BY r.page_id,a.kind",
    )
    .bind(doc)
    .bind(rows)
    .bind(member)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for count in counts {
        index
            .get_mut(&count.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .reactions
            .push(RowReaction {
                kind: count.get("kind"),
                count: count.get("total"),
                mine: count.get("mine"),
            });
    }
    Ok(())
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
    let DatabaseChange::SetReaction {
        row_id,
        kind,
        active,
    } = change
    else {
        return Err(invalid());
    };
    if !matches!(kind.as_str(), "like" | "heart" | "celebrate") {
        return Err(invalid());
    }
    let doc = access.document_id;
    let target: Uuid = sqlx::query_scalar(
        "SELECT page_id FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND id=$3 AND source_page_id=$4",
    )
    .bind(doc)
    .bind(source)
    .bind(row_id)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(rows::forbidden)?;
    if head.rows.hidden.contains(&target) || head.rows.read_only.contains(&target) {
        return Err(rows::forbidden());
    }
    pages::ensure_active(tx, doc, Some(target)).await?;
    // 재전송은 권한과 경로만 재검사한다. 이후의 해제나 다시 누른 반응을 덮어쓰지 않는다.
    if replay {
        return Ok(());
    }
    let command = if *active {
        "INSERT INTO docs_row_reactions(document_id,source_id,row_id,kind,member_id)
         VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM docs_row_reactions WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND kind=$4 AND member_id=$5"
    };
    sqlx::query(command)
        .bind(doc)
        .bind(source)
        .bind(row_id)
        .bind(kind)
        .bind(access.member_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}
