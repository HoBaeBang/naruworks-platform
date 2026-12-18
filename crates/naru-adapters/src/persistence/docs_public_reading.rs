//! 공개 링크와 회원 공유의 권한은 분리하고, 첫 화면 문장 선별만 함께 쓴다.
use super::*;
use form::LinkAction;
use naru_core::domain::retention::is_retention_expired;

struct Projection {
    text: reading::Text,
    hash: Vec<u8>,
}

async fn project(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    title: String,
) -> Result<Option<Projection>, DomainError> {
    if !reading::plain(&title) {
        return Ok(None);
    }
    // 첫 화면의 독립 문단과 제목만 허용한다. 참조가 있는 원본도 제외한다.
    // 길이와 개수 한도를 DB에서 먼저 검사해 큰 본문을 서버로 가져오지 않는다.
    let rows: Vec<String> = sqlx::query_scalar(
        "WITH referenced AS MATERIALIZED (
            SELECT parent_id AS id FROM docs_blocks WHERE document_id=$1 AND parent_id IS NOT NULL
            UNION ALL SELECT body::uuid FROM docs_blocks WHERE document_id=$1 AND kind='synced'
         ), candidates AS MATERIALIZED (
            SELECT b.id,b.position,octet_length(b.body) AS bytes FROM docs_blocks b
            WHERE b.document_id=$1 AND b.page_id IS NULL AND b.parent_id IS NULL
              AND b.kind IN ('paragraph','heading1','heading2','heading3','heading4')
              AND NOT b.checked AND b.attachment_id IS NULL AND b.marks='[]'::jsonb
              AND b.cells IS NULL AND b.language IS NULL AND b.media IS NULL AND b.image IS NULL
              AND NOT EXISTS (SELECT FROM referenced r WHERE r.id=b.id)
            ORDER BY b.position LIMIT 501
         )
         SELECT b.body FROM candidates c JOIN docs_blocks b ON b.document_id=$1 AND b.id=c.id
         WHERE (SELECT count(*)<=500 AND sum(bytes)<=131072 FROM candidates)
         ORDER BY c.position",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let lines: Vec<_> = rows
        .into_iter()
        .filter(|text| reading::plain(text))
        .collect();
    if lines.is_empty() {
        return Ok(None);
    }
    let text = reading::Text { title, lines };
    let bytes = serde_json::to_vec(&text).map_err(|_| unavailable())?;
    Ok(Some(Projection {
        text,
        hash: Sha256::digest(bytes).to_vec(),
    }))
}

// 회원 보기 경로마다 현재 허용되는 역할과 소유자 상태를 확인한다.
pub(super) async fn member_view(
    repo: &PgDocsRepository,
    session: &SessionRecord,
    id: Uuid,
    mode: reading::ViewMode,
    check: bool,
) -> Result<reading::MemberView, DomainError> {
    use naru_core::domain::retention::retention_expires_at;
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    repo.authorize_member(&mut tx, session).await?;
    let retained = matches!(mode, reading::ViewMode::Retained);
    let row = sqlx::query(
        "SELECT d.file_id,d.head_seq,i.name,m.withdrawn_at,g.created_at,g.updated_at
         FROM docs_documents d
         JOIN drive_items i ON i.id=d.file_id AND i.kind='file' AND i.trashed_at IS NULL
         JOIN members m ON m.id=i.owner_id AND NOT m.suspended
         JOIN member_file_shares g ON g.file_id=i.id AND g.grantee_member_id=$2
         WHERE d.id=$1 AND d.schema_version=1 AND m.id<>$2
           AND (($3 AND m.withdrawn_at IS NOT NULL AND g.role IN ('view','edit'))
             OR (NOT $3 AND m.withdrawn_at IS NULL AND g.role='view' AND NOT g.download_allowed))
         FOR SHARE OF d,i,m,g",
    )
    .bind(id)
    .bind(session.member_id)
    .bind(retained)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)?;
    let withdrawn = row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("withdrawn_at");
    let expiry = withdrawn.map(retention_expires_at);
    if expiry.is_some_and(|end| end <= repo.clock.now())
        || !PgSharingRepository::is_item_active_chain_tx(&mut tx, row.get("file_id")).await?
    {
        return Err(unavailable());
    }

    // 재가입 후 다시 탈퇴하거나 공유가 재생성된 경우 이전 응답을 사용하지 않는다.
    let name: String = row.get("name");
    let mut hash = Sha256::new();
    hash.update(session.id.as_bytes());
    hash.update(id.as_bytes());
    if let Some(at) = withdrawn {
        hash.update(at.timestamp_micros().to_be_bytes());
    }
    for field in ["created_at", "updated_at"] {
        hash.update(
            row.get::<chrono::DateTime<chrono::Utc>, _>(field)
                .timestamp_micros()
                .to_be_bytes(),
        );
    }
    hash.update(row.get::<i64, _>("head_seq").to_be_bytes());
    hash.update(name.as_bytes());
    let text = if check {
        None
    } else {
        project(&mut tx, id, name).await?.map(|p| p.text)
    };
    let now = repo.clock.now();
    let remaining_ms = expiry.map(|end| (end - now).num_milliseconds());
    if remaining_ms.is_some_and(|ms| ms <= 0)
        || is_session_expired(session.login_started_at, session.last_activity_at, now)
    {
        return Err(unavailable());
    }
    tx.commit().await.map_err(db_error)?;
    Ok(reading::MemberView {
        text,
        revision: hex::encode(hash.finalize()),
        remaining_ms,
    })
}

struct Settings {
    preview: reading::Preview,
    content_hash: Option<Vec<u8>>,
}

async fn settings(
    repo: &PgDocsRepository,
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    write: bool,
) -> Result<Settings, DomainError> {
    let (file, head) = repo.authorize_document(tx, access, write).await?;
    if !head.is_owner {
        return Err(unavailable());
    }
    let id = access.document_id;
    let row = sqlx::query(
        "SELECT i.name,l.version,l.approved_seq,l.content_hash FROM drive_items i
        LEFT JOIN docs_public_reading l ON l.document_id=$1 WHERE i.id=$2",
    )
    .bind(id)
    .bind(file)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    let version = row.get::<Option<Uuid>, _>("version").unwrap_or_default();
    let approved_seq = row.get::<Option<i64>, _>("approved_seq");
    let hash = row.get::<Option<Vec<u8>>, _>("content_hash");
    let projection = project(tx, id, row.get("name")).await?;
    let content_hash = projection.as_ref().map(|p| p.hash.clone());
    let approved = approved_seq == Some(head.head_seq) && hash.is_some() && hash == content_hash;
    let mut signature = Sha256::new();
    signature.update(access.session_id.as_bytes());
    signature.update(id.as_bytes());
    signature.update(version.as_bytes());
    signature.update(head.head_seq.to_be_bytes());
    if let Some(bytes) = &content_hash {
        signature.update(bytes);
    }
    let preview = reading::Preview {
        review: hex::encode(signature.finalize()),
        text: projection.map(|p| p.text),
        approved,
        issued: approved_seq.is_some(),
        version,
        head_seq: head.head_seq,
    };
    Ok(Settings {
        preview,
        content_hash,
    })
}

pub(super) async fn preview(
    repo: &PgDocsRepository,
    access: DocumentAccess,
) -> Result<reading::Preview, DomainError> {
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    let result = settings(repo, &mut tx, access, false).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(result.preview)
}

pub(super) async fn manage(
    repo: &PgDocsRepository,
    access: DocumentAccess,
    change: reading::Change,
) -> Result<form::LinkState, DomainError> {
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    let Settings {
        preview,
        content_hash,
    } = settings(repo, &mut tx, access, true).await?;
    if change.version != preview.version || change.review != preview.review {
        return Err(resync());
    }
    let id = access.document_id;
    let result = match change.action {
        LinkAction::Copy if preview.approved => {
            let sealed = sqlx::query_scalar(
                "SELECT key_sealed FROM docs_public_reading WHERE document_id=$1 AND version=$2",
            )
            .bind(id)
            .bind(preview.version)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
            form::LinkState {
                link_version: preview.version,
                sealed,
            }
        }
        LinkAction::Copy => return Err(resync()),
        action => {
            let (digest, sealed, seq, hash) = match action {
                LinkAction::Issue { digest, sealed } if content_hash.is_some() => (
                    Some(digest.to_vec()),
                    Some(sealed),
                    Some(preview.head_seq),
                    content_hash,
                ),
                LinkAction::Revoke if preview.issued => (None, None, None, None),
                _ => return Err(resync()),
            };
            // 회수 후에도 세대를 남겨 과거의 발급 요청이 다시 성공하지 못하게 한다.
            let version = Uuid::new_v4();
            sqlx::query("INSERT INTO docs_public_reading(document_id,version,key_digest,key_sealed,approved_seq,content_hash)
              VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(document_id) DO UPDATE SET version=$2,
              key_digest=$3,key_sealed=$4,approved_seq=$5,content_hash=$6")
                .bind(id).bind(version).bind(digest).bind(sealed).bind(seq).bind(hash)
                .execute(&mut *tx).await.map_err(db_error)?;
            form::LinkState {
                link_version: version,
                sealed: None,
            }
        }
    };
    tx.commit().await.map_err(db_error)?;
    Ok(result)
}

pub(super) async fn read(
    repo: &PgDocsRepository,
    digest: [u8; 32],
) -> Result<reading::Text, DomainError> {
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    let row=sqlx::query(
        "SELECT d.id,d.file_id,i.name,m.withdrawn_at,l.content_hash FROM docs_public_reading l
         JOIN docs_documents d ON d.id=l.document_id AND d.schema_version=1 AND d.head_seq=l.approved_seq
         JOIN drive_items i ON i.id=d.file_id AND i.kind='file' AND i.trashed_at IS NULL
         JOIN members m ON m.id=i.owner_id AND NOT m.suspended
         JOIN services s ON s.slug='naru-docs' AND s.kind='native' AND s.visible
         WHERE l.key_digest=$1 FOR SHARE OF d,i,m,s")
         .bind(digest.as_slice()).fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
    let id = row.get("id");
    let file = row.get("file_id");
    let projected = project(&mut tx, id, row.get("name"))
        .await?
        .ok_or_else(unavailable)?;
    // 문서 잠금을 기다리는 사이에 회수·교체한 경우에도 이전 주소를 승인하지 않는다.
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM docs_public_reading WHERE document_id=$1 AND key_digest=$2)",
    )
    .bind(id)
    .bind(digest.as_slice())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    if !active
        || projected.hash != row.get::<Vec<u8>, _>("content_hash")
        || row
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("withdrawn_at")
            .is_some_and(|at| is_retention_expired(at, repo.clock.now()))
        || !PgSharingRepository::is_item_active_chain_tx(&mut tx, file).await?
    {
        return Err(unavailable());
    }
    tx.commit().await.map_err(db_error)?;
    Ok(projected.text)
}
