use super::*;
use naru_core::domain::sharing::resolve_conflict_copy_name;

fn fingerprint(access: DocumentAccess, change: &ParagraphChange) -> Result<Vec<u8>, DomainError> {
    let range = change.range.ok_or_else(resync)?;
    Ok(Sha256::digest(
        serde_json::to_vec(&(
            access.page_id,
            change.block_id,
            change.base_seq,
            range.start,
            range.end,
            &change.text,
        ))
        .map_err(|_| resync())?,
    )
    .to_vec())
}

// 행과 그 자손은 문서 공유와 별도인 제한이 있다. 거절 시점과 복구 시점 모두 확인한다.
async fn under_row(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
) -> Result<bool, DomainError> {
    let Some(page) = access.page_id else {
        return Ok(false);
    };
    sqlx::query_scalar(
        "WITH RECURSIVE ancestors AS (
            SELECT id,parent_id FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION SELECT p.id,p.parent_id FROM docs_pages p JOIN ancestors a ON a.parent_id=p.id WHERE p.document_id=$1
         ) SELECT EXISTS(SELECT FROM docs_rows r JOIN ancestors a ON a.id=r.page_id WHERE r.document_id=$1)"
    )
    .bind(access.document_id)
    .bind(page)
    .fetch_one(&mut **tx)
    .await.map_err(db_error)
}

pub(super) async fn reject(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    file: Uuid,
    change: &ParagraphChange,
) -> Result<(), DomainError> {
    // 이전 마이그레이션 시점으로 실행하는 시험에서도 기존 보류 응답을 유지한다.
    let installed: bool =
        sqlx::query_scalar("SELECT to_regclass('docs_conflict_copies') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    if !installed || under_row(tx, access).await? {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO docs_conflict_copies(document_id,actor_id,session_id,change_id,
            share_created_at,share_updated_at,rejection_hash)
         SELECT $1,$2,$3,$4,s.created_at,s.updated_at,$5
         FROM drive_items i LEFT JOIN member_file_shares s ON s.file_id=i.id AND s.grantee_member_id=$2
         WHERE i.id=$6 ON CONFLICT DO NOTHING"
    )
    .bind(access.document_id).bind(access.member_id).bind(access.session_id)
    .bind(change.change_id).bind(fingerprint(access,change)?).bind(file)
    .execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

// 기존 승인과 같은 문서 잠금 아래에서 검사한다. 클라이언트의 409 분류를 신뢰하지 않는다.
pub(super) async fn save(
    repo: &PgDocsRepository,
    access: DocumentAccess,
    change: ParagraphChange,
    base_text: String,
    draft: Option<String>,
) -> Result<(Uuid, String), DomainError> {
    change.validate()?;
    let range = change.range.ok_or_else(resync)?;
    if base_text.len() > 65536 || base_text.contains('\0') {
        return Err(resync());
    }
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    let (file, head) = repo.authorize(&mut tx, access, true).await?;
    let doc = access.document_id;
    pages::ensure_body_editable(&mut tx, doc, access.page_id).await?;
    if under_row(&mut tx, access).await? {
        return Err(resync());
    }
    let actor = access.member_id;
    // 역할 변경·회수 후 재공유나 다른 기기에서는 과거 거절을 사용하지 않는다.
    let row = sqlx::query(
        "SELECT c.request_hash,c.copy_id FROM docs_conflict_copies c
         LEFT JOIN member_file_shares s ON s.file_id=$6 AND s.grantee_member_id=c.actor_id
         WHERE c.document_id=$1 AND c.actor_id=$2 AND c.change_id=$3 AND c.session_id=$4
           AND c.rejection_hash=$5 AND c.share_created_at IS NOT DISTINCT FROM s.created_at
           AND c.share_updated_at IS NOT DISTINCT FROM s.updated_at",
    )
    .bind(doc)
    .bind(actor)
    .bind(change.change_id)
    .bind(access.session_id)
    .bind(fingerprint(access, &change)?)
    .bind(file)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(resync)?;
    if draft
        .as_ref()
        .is_some_and(|t| t.len() > 65536 || t.contains('\0') || t == &base_text)
    {
        return Err(resync());
    }
    let hash =
        Sha256::digest(serde_json::to_vec(&(&base_text, &draft)).map_err(|_| resync())?).to_vec();
    if let Some(stored) = row.get::<Option<Vec<u8>>, _>("request_hash") {
        if stored != hash {
            return Err(resync());
        }
        let copy = row
            .get::<Option<Uuid>, _>("copy_id")
            .ok_or_else(unavailable)?;
        // 회수·삭제된 사본은 식별자나 제목도 반환하지 않고 다시 생성하지 않는다.
        let (item, _) = repo
            .authorize(
                &mut tx,
                DocumentAccess {
                    document_id: copy,
                    page_id: None,
                    ..access
                },
                false,
            )
            .await?;
        let name = sqlx::query_scalar("SELECT name FROM drive_items WHERE id=$1")
            .bind(item)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        return Ok((copy, name));
    }
    let block = sqlx::query(
        "SELECT body,last_seq FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3
         AND kind='paragraph' AND NOT EXISTS (
            SELECT FROM docs_changes WHERE document_id=$1 AND actor_id=$4 AND change_id=$5)"
    ).bind(doc).bind(change.block_id).bind(access.page_id).bind(actor).bind(change.change_id)
      .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or_else(resync)?;
    if change.base_seq >= head.head_seq
        || PgDocsRepository::rebase(&mut tx, doc, &change, block.get("last_seq"))
            .await?
            .is_some()
    {
        return Err(resync());
    }
    // 첫 후속 편집의 직전 문단과 비교한다. 최초 블록처럼 변경 기록이 없으면 실행 취소 전 상태를 사용한다.
    let known: bool = sqlx::query_scalar(
        "WITH first_edit AS (
            SELECT seq,previous_block_seq FROM docs_changes WHERE document_id=$1 AND block_id=$2
             AND page_id IS NOT DISTINCT FROM $3 AND seq>$4 AND block_operation IS NULL ORDER BY seq LIMIT 1
         ) SELECT EXISTS(
           SELECT FROM first_edit f JOIN docs_changes c ON c.document_id=$1 AND c.seq=f.previous_block_seq
           WHERE c.block_id=$2 AND c.page_id IS NOT DISTINCT FROM $3 AND c.block_operation IS NULL AND c.body=$5
           UNION ALL
           SELECT FROM first_edit f JOIN docs_edit_history h ON h.document_id=$1 AND h.seq=f.seq,
               jsonb_array_elements(h.before_blocks) b WHERE b->>'id'=$2::text AND b->>'body'=$5
         )"
    ).bind(doc).bind(change.block_id).bind(access.page_id).bind(change.base_seq).bind(&base_text)
        .fetch_one(&mut *tx).await.map_err(db_error)?;
    if !known || range.selected(&base_text)? == change.text {
        return Err(resync());
    }
    let original = range.splice(base_text, &change.text)?;
    let draft = draft.unwrap_or(original);
    if draft == block.get::<&str, _>("body") {
        return Err(resync());
    }

    let (owner, folder, mut title): (Uuid, Option<Uuid>, String) =
        sqlx::query_as("SELECT owner_id,parent_id,name FROM drive_items WHERE id=$1")
            .bind(file)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
    let siblings =
        PgDriveRepository::fetch_active_sibling_names(&mut tx, owner, folder, None).await?;
    let name = loop {
        let candidate = resolve_conflict_copy_name(&siblings, &title);
        if candidate.len() <= 255 {
            break validate_entry_name(&candidate)?;
        }
        // 이름 제한은 UTF-8 바이트 기준이다. 가능한 경우 확장자를 남긴 채 한 글자씩 줄인다.
        let stem_end = title
            .rfind('.')
            .filter(|&i| i > 0 && i + 1 < title.len())
            .unwrap_or(title.len());
        let (index, _) = title[..stem_end]
            .char_indices()
            .next_back()
            .ok_or_else(resync)?;
        title.remove(index);
    };
    let (copy, item) = home::insert_file(&mut tx, owner, folder, &name).await?;
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body) VALUES($1,$2,0,$3)")
        .bind(copy)
        .bind(Uuid::new_v4())
        .bind(draft)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if owner != actor {
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')",
        )
        .bind(item)
        .bind(actor)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query("UPDATE docs_conflict_copies SET request_hash=$4,copy_id=$5 WHERE document_id=$1 AND actor_id=$2 AND change_id=$3")
        .bind(doc).bind(actor).bind(change.change_id).bind(hash).bind(copy).execute(&mut *tx).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((copy, name))
}
