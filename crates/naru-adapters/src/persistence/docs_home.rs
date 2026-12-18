use super::*;

pub(super) async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    owner: Uuid,
    folder: Option<Uuid>,
    title: &str,
    blocks: &[Paragraph],
) -> Result<Uuid, DomainError> {
    let parent = PgDocsRepository::select_folder(tx, owner, folder).await?.id;
    let siblings =
        PgDriveRepository::fetch_active_sibling_names(tx, owner, Some(parent), None).await?;
    let name = resolve_conflict_name(&siblings, title, false);
    let (doc, _) = insert_file(tx, owner, Some(parent), &name).await?;
    insert_blocks(tx, doc, None, blocks).await?;
    Ok(doc)
}

pub(super) async fn insert_file(
    tx: &mut Transaction<'_, Postgres>,
    owner: Uuid,
    parent: Option<Uuid>,
    name: &str,
) -> Result<(Uuid, Uuid), DomainError> {
    let file = Uuid::new_v4();
    let doc = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO drive_items(id,owner_id,parent_id,kind,name) VALUES($1,$2,$3,'file',$4)",
    )
    .bind(file)
    .bind(owner)
    .bind(parent)
    .bind(name)
    .execute(&mut **tx)
    .await
    .map_err(entry_error)?;
    sqlx::query("INSERT INTO drive_files(item_id,mime_type,thumbnail_status) VALUES($1,'application/vnd.naruworks.document','unsupported')")
            .bind(file).execute(&mut **tx).await.map_err(db_error)?;
    sqlx::query("INSERT INTO docs_documents(id,file_id) VALUES($1,$2)")
        .bind(doc)
        .bind(file)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok((doc, file))
}
pub(super) async fn insert_blocks(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Option<Uuid>,
    blocks: &[Paragraph],
) -> Result<(), DomainError> {
    let mut insert = sqlx::QueryBuilder::new(
        "INSERT INTO docs_blocks(document_id,page_id,id,position,parent_id,kind,body,marks,checked) ",
    );
    insert.push_values(blocks.iter().enumerate(), |mut row, (position, block)| {
        row.push_bind(doc)
            .push_bind(page)
            .push_bind(block.id)
            .push_bind(position as i32)
            .push_bind(block.parent_id)
            .push_bind(&block.kind)
            .push_bind(&block.text)
            .push_bind(Json(&block.marks))
            .push_bind(block.checked);
    });
    insert.build().execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

// 구버전에서의 읽기와 순차 마이그레이션 검사도 지원한다.
pub(super) async fn installed(tx: &mut Transaction<'_, Postgres>) -> Result<bool, DomainError> {
    sqlx::query_scalar("SELECT to_regclass('docs_starts') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
}

pub(super) async fn claim(
    tx: &mut Transaction<'_, Postgres>,
    member: Uuid,
    copy: Option<Uuid>,
) -> Result<bool, DomainError> {
    let result = sqlx::query(
        "INSERT INTO docs_starts(member_id,copy_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
    )
    .bind(member)
    .bind(copy)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(result.rows_affected() == 1)
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    member: Uuid,
) -> Result<DocsHome, DomainError> {
    let first_visit = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM docs_starts WHERE member_id=$1 AND copy_id IS NULL)",
    )
    .bind(member)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    // 열람 기록 자체는 권한이 아니다. 문서 승인과 같은 드라이브 공유 조건, 상위 폴더 상태를 현재 시점에 적용한다.
    let documents=sqlx::query(
    "WITH visible AS (
       SELECT d.id,i.name,v.favorite,row_number() OVER(ORDER BY v.opened_at DESC,d.id) AS rank
       FROM docs_visits v JOIN docs_documents d ON d.id=v.document_id
       JOIN drive_items i ON i.id=d.file_id JOIN members m ON m.id=i.owner_id
       WHERE v.member_id=$1 AND d.schema_version=1 AND i.kind='file' AND i.trashed_at IS NULL
       AND m.withdrawn_at IS NULL AND NOT m.suspended AND (i.owner_id=$1 OR EXISTS (
            SELECT FROM member_file_shares s WHERE s.file_id=i.id AND s.grantee_member_id=$1
              AND (s.role='edit' OR s.download_allowed)))
       AND NOT EXISTS (
         WITH RECURSIVE chain AS (
           SELECT id,parent_id,trashed_at FROM drive_items WHERE id=i.parent_id
           UNION ALL SELECT p.id,p.parent_id,p.trashed_at FROM drive_items p JOIN chain c ON c.parent_id=p.id
         ) SELECT FROM chain WHERE trashed_at IS NOT NULL)
    ) SELECT id,name,favorite FROM visible WHERE favorite OR rank<=8 ORDER BY rank"
 ).bind(member).fetch_all(&mut **tx).await.map_err(db_error)?
 .into_iter().map(|row|HomeDocument{id:row.get("id"),title:row.get("name"),favorite:row.get("favorite")}).collect();
    Ok(DocsHome {
        first_visit,
        documents,
    })
}
