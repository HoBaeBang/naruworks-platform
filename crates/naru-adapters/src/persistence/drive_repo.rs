use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use naru_core::application::ports::{
    DriveRepository, NewFileRecord, UpdateFolderCommand, UploadPartRecord,
};
use naru_core::domain::drive::{
    Breadcrumb, DriveItemKind, DriveItemPage, DriveItemSummary, FileDownloadDescriptor,
    TrashItemSummary, TrashPage, UploadSessionRecord, remaining_calendar_days,
    resolve_conflict_name,
};
use naru_core::domain::error::DomainError;
use naru_core::domain::retention::is_retention_expired;

async fn upload_parts<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    upload_id: Uuid,
) -> Result<Vec<UploadPartRecord>, DomainError> {
    sqlx::query("SELECT part_number, size_bytes, sha256 FROM upload_parts WHERE upload_id = $1 ORDER BY part_number")
        .bind(upload_id)
        .map(|r: sqlx::postgres::PgRow| UploadPartRecord {
            number: r.get("part_number"),
            size_bytes: r.get("size_bytes"),
            sha256: r.get("sha256"),
        })
        .fetch_all(executor)
        .await
        .map_err(|e| DomainError::Internal(format!("업로드 파트 목록 조회 실패: {e}")))
}

fn closed_session() -> DomainError {
    DomainError::Conflict {
        code: "UPLOAD_SESSION_CLOSED",
        message: "이미 종료된 업로드 세션입니다.".into(),
    }
}

pub struct PgDriveRepository {
    pool: PgPool,
}

impl PgDriveRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(super) async fn fetch_active_sibling_names(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        exclude_item_id: Option<Uuid>,
    ) -> Result<HashSet<String>, DomainError> {
        let rows: Vec<String> = match (parent_id, exclude_item_id) {
            (None, None) => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id IS NULL AND trashed_at IS NULL",
                )
                .bind(owner_id)
                .fetch_all(&mut **tx)
                .await
            }
            (None, Some(ex)) => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id IS NULL AND trashed_at IS NULL AND id <> $2",
                )
                .bind(owner_id)
                .bind(ex)
                .fetch_all(&mut **tx)
                .await
            }
            (Some(pid), None) => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id = $2 AND trashed_at IS NULL",
                )
                .bind(owner_id)
                .bind(pid)
                .fetch_all(&mut **tx)
                .await
            }
            (Some(pid), Some(ex)) => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id = $2 AND trashed_at IS NULL AND id <> $3",
                )
                .bind(owner_id)
                .bind(pid)
                .bind(ex)
                .fetch_all(&mut **tx)
                .await
            }
        }
        .map_err(|e| DomainError::Internal(format!("동일 위치 항목 이름 조회 실패: {e}")))?;

        Ok(rows.into_iter().collect())
    }

    async fn is_folder_active_chain(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        owner_id: Uuid,
        folder_id: Uuid,
    ) -> Result<bool, DomainError> {
        let row = sqlx::query(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, kind, trashed_at
                FROM drive_items
                WHERE id = $1 AND owner_id = $2
                UNION ALL
                SELECT d.id, d.parent_id, d.kind, d.trashed_at
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
                WHERE d.owner_id = $2
            )
            SELECT
                COUNT(*)::BIGINT AS total,
                BOOL_AND(trashed_at IS NULL) AS all_active,
                BOOL_OR(id = $1 AND kind = 'folder') AS target_is_folder
            FROM chain
            "#,
        )
        .bind(folder_id)
        .bind(owner_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| DomainError::Internal(format!("폴더 활성 체인 조회 실패: {e}")))?;

        let total: i64 = row.get("total");
        let all_active: Option<bool> = row.get("all_active");
        let target_is_folder: Option<bool> = row.get("target_is_folder");
        Ok(total > 0 && all_active == Some(true) && target_is_folder == Some(true))
    }

    async fn build_breadcrumbs(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
    ) -> Result<Vec<Breadcrumb>, DomainError> {
        let rows = sqlx::query(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, name, 0 AS depth
                FROM drive_items
                WHERE id = $1 AND owner_id = $2 AND trashed_at IS NULL
                UNION ALL
                SELECT d.id, d.parent_id, d.name, c.depth + 1
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
                WHERE d.owner_id = $2 AND d.trashed_at IS NULL
            )
            SELECT id, name FROM chain ORDER BY depth DESC
            "#,
        )
        .bind(folder_id)
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("브레드크럼 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| Breadcrumb {
                id: r.get("id"),
                name: r.get("name"),
            })
            .collect())
    }

    async fn build_original_path(
        &self,
        owner_id: Uuid,
        original_parent_id: Option<Uuid>,
    ) -> Result<String, DomainError> {
        let Some(pid) = original_parent_id else {
            return Ok("/".to_string());
        };
        let rows = sqlx::query(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, name, 0 AS depth
                FROM drive_items
                WHERE id = $1 AND owner_id = $2
                UNION ALL
                SELECT d.id, d.parent_id, d.name, c.depth + 1
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
                WHERE d.owner_id = $2
            )
            SELECT name FROM chain ORDER BY depth DESC
            "#,
        )
        .bind(pid)
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("원래 위치 경로 조회 실패: {e}")))?;

        if rows.is_empty() {
            return Ok("/".to_string());
        }
        let names: Vec<String> = rows.into_iter().map(|r| r.get("name")).collect();
        Ok(format!("/{}", names.join("/")))
    }
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<i64, DomainError> {
    match cursor {
        None | Some("") => Ok(0),
        Some(raw) => raw
            .parse::<i64>()
            .map_err(|_| DomainError::InvalidRequest {
                code: "INVALID_CURSOR",
                message: "유효하지 않은 커서 값입니다.".to_string(),
            })
            .and_then(|v| {
                if v < 0 {
                    Err(DomainError::InvalidRequest {
                        code: "INVALID_CURSOR",
                        message: "유효하지 않은 커서 값입니다.".to_string(),
                    })
                } else {
                    Ok(v)
                }
            }),
    }
}

#[async_trait]
impl DriveRepository for PgDriveRepository {
    async fn verify_active_folder(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
    ) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;
        let ok = Self::is_folder_active_chain(&mut tx, owner_id, folder_id).await?;
        tx.rollback().await.ok();
        if !ok {
            return Err(DomainError::NotFound {
                code: "FOLDER_NOT_FOUND",
                message: "대상 폴더를 찾을 수 없습니다.".to_string(),
            });
        }
        Ok(())
    }

    async fn list_items(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<DriveItemPage, DomainError> {
        let offset = parse_offset_cursor(cursor)?;
        let breadcrumbs = match parent_id {
            Some(pid) => self.build_breadcrumbs(owner_id, pid).await?,
            None => Vec::new(),
        };

        let fetch_limit = limit + 1;
        let rows = sqlx::query(
            r#"
            SELECT
                di.id,
                di.parent_id,
                di.kind,
                di.name,
                di.updated_at,
                df.mime_type,
                df.is_litpage_doc,
                df.thumbnail_status,
                doc.document_id, COALESCE(doc.size_bytes,fr.size_bytes) AS size_bytes,
                (
                    EXISTS (SELECT 1 FROM member_file_shares mfs WHERE mfs.file_id = di.id)
                    OR EXISTS (SELECT 1 FROM public_file_links pfl WHERE pfl.file_id = di.id AND pfl.enabled = TRUE)
                ) AS shared
            FROM drive_items di
            LEFT JOIN drive_files df ON df.item_id = di.id
            LEFT JOIN file_revisions fr ON fr.id = df.current_revision_id
            LEFT JOIN docs_drive_entries doc ON doc.file_id=di.id
            WHERE di.owner_id = $1
              AND di.trashed_at IS NULL
              AND (
                ($2::uuid IS NULL AND di.parent_id IS NULL)
                OR ($2::uuid IS NOT NULL AND di.parent_id = $2)
              )
            ORDER BY (CASE WHEN di.kind = 'folder' THEN 0 ELSE 1 END) ASC, di.name ASC, di.id ASC
            LIMIT $3 OFFSET $4
            "#,
        )
        .bind(owner_id)
        .bind(parent_id)
        .bind(fetch_limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("드라이브 목록 조회 실패: {e}")))?;

        let has_more = rows.len() as i64 > limit;
        let mut items = Vec::with_capacity(limit as usize);
        for row in rows.into_iter().take(limit as usize) {
            let kind_str: String = row.get("kind");
            items.push(DriveItemSummary {
                document_id: row.get("document_id"),
                id: row.get("id"),
                parent_id: row.get("parent_id"),
                kind: DriveItemKind::parse(&kind_str)?,
                name: row.get("name"),
                mime_type: row.get("mime_type"),
                size_bytes: row.get("size_bytes"),
                is_litpage_doc: row
                    .get::<Option<bool>, _>("is_litpage_doc")
                    .unwrap_or(false),
                thumbnail_status: row.get("thumbnail_status"),
                shared: row.get("shared"),
                updated_at: row.get("updated_at"),
            });
        }

        let next_cursor = if has_more {
            Some((offset + limit).to_string())
        } else {
            None
        };

        Ok(DriveItemPage {
            breadcrumbs,
            items,
            next_cursor,
        })
    }

    async fn create_folder(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        name: &str,
        auto_rename_on_conflict: bool,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let final_name = if auto_rename_on_conflict {
            let existing =
                Self::fetch_active_sibling_names(&mut tx, owner_id, parent_id, None).await?;
            resolve_conflict_name(&existing, name, true)
        } else {
            name.to_string()
        };

        let id = Uuid::new_v4();
        let res = sqlx::query(
            r#"
            INSERT INTO drive_items (id, owner_id, parent_id, kind, name, trashed_at, original_parent_id, created_at, updated_at)
            VALUES ($1, $2, $3, 'folder', $4, NULL, NULL, $5, $5)
            "#,
        )
        .bind(id)
        .bind(owner_id)
        .bind(parent_id)
        .bind(&final_name)
        .bind(now)
        .execute(&mut *tx)
        .await;

        if let Err(err) = res {
            if let sqlx::Error::Database(db_err) = &err
                && db_err.code().as_deref() == Some("23505")
            {
                return Err(DomainError::Conflict {
                    code: "ITEM_NAME_CONFLICT",
                    message: "같은 위치에 이미 동일한 이름의 항목이 존재합니다.".to_string(),
                });
            }
            return Err(DomainError::Internal(format!("폴더 생성 실패: {err}")));
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(DriveItemSummary {
            document_id: None,
            id,
            parent_id,
            kind: DriveItemKind::Folder,
            name: final_name,
            mime_type: None,
            size_bytes: None,
            is_litpage_doc: false,
            thumbnail_status: None,
            shared: false,
            updated_at: now,
        })
    }

    async fn ensure_child_folder(
        &self,
        owner_id: Uuid,
        parent_id: Uuid,
        name: &str,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError> {
        let existing = sqlx::query(
            r#"
            SELECT id, parent_id, name, updated_at
            FROM drive_items
            WHERE owner_id = $1 AND parent_id = $2 AND kind = 'folder' AND name = $3 AND trashed_at IS NULL
            "#,
        )
        .bind(owner_id)
        .bind(parent_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("하위 폴더 확인 실패: {e}")))?;

        if let Some(row) = existing {
            return Ok(DriveItemSummary {
                document_id: None,
                id: row.get("id"),
                parent_id: row.get("parent_id"),
                kind: DriveItemKind::Folder,
                name: row.get("name"),
                mime_type: None,
                size_bytes: None,
                is_litpage_doc: false,
                thumbnail_status: None,
                shared: false,
                updated_at: row.get("updated_at"),
            });
        }

        self.create_folder(owner_id, Some(parent_id), name, true, now)
            .await
    }

    async fn update_folder(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
        cmd: UpdateFolderCommand,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let current = sqlx::query(
            r#"
            SELECT id, parent_id, name
            FROM drive_items
            WHERE id = $1 AND owner_id = $2 AND kind = 'folder' AND trashed_at IS NULL
            FOR UPDATE
            "#,
        )
        .bind(folder_id)
        .bind(owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("폴더 조회 실패: {e}")))?;

        let Some(row) = current else {
            return Err(DomainError::NotFound {
                code: "FOLDER_NOT_FOUND",
                message: "폴더를 찾을 수 없습니다.".to_string(),
            });
        };

        if !Self::is_folder_active_chain(&mut tx, owner_id, folder_id).await? {
            return Err(DomainError::NotFound {
                code: "FOLDER_NOT_FOUND",
                message: "폴더를 찾을 수 없습니다.".to_string(),
            });
        }

        let cur_parent_id: Option<Uuid> = row.get("parent_id");
        let cur_name: String = row.get("name");
        let next_name = cmd.name.unwrap_or(cur_name);
        let next_parent_id = cmd.parent_id.unwrap_or(cur_parent_id);

        // 순환 이동 방지: 대상 부모가 자기 자신이거나 자기 하위 폴더인지 검사
        if let Some(target_pid) = next_parent_id {
            if target_pid == folder_id {
                return Err(DomainError::Unprocessable {
                    code: "INVALID_FOLDER_MOVE",
                    message: "폴더를 자기 자신 아래로 이동할 수 없습니다.".to_string(),
                });
            }

            let is_descendant: bool = sqlx::query_scalar(
                r#"
                WITH RECURSIVE descendants AS (
                    SELECT id, parent_id
                    FROM drive_items
                    WHERE id = $1 AND owner_id = $2
                    UNION ALL
                    SELECT d.id, d.parent_id
                    FROM drive_items d
                    JOIN descendants ds ON d.parent_id = ds.id
                    WHERE d.owner_id = $2
                )
                SELECT EXISTS (SELECT 1 FROM descendants WHERE id = $3)
                "#,
            )
            .bind(folder_id)
            .bind(owner_id)
            .bind(target_pid)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("폴더 계층 검증 실패: {e}")))?;

            if is_descendant {
                return Err(DomainError::Unprocessable {
                    code: "INVALID_FOLDER_MOVE",
                    message: "폴더를 자신의 하위 폴더로 이동할 수 없습니다.".to_string(),
                });
            }
        }

        let res = sqlx::query(
            r#"
            UPDATE drive_items
            SET name = $3, parent_id = $4, updated_at = $5
            WHERE id = $1 AND owner_id = $2
            "#,
        )
        .bind(folder_id)
        .bind(owner_id)
        .bind(&next_name)
        .bind(next_parent_id)
        .bind(now)
        .execute(&mut *tx)
        .await;

        if let Err(err) = res {
            if let sqlx::Error::Database(db_err) = &err
                && db_err.code().as_deref() == Some("23505")
            {
                return Err(DomainError::Conflict {
                    code: "ITEM_NAME_CONFLICT",
                    message: "대상 위치에 이미 동일한 이름의 항목이 존재합니다.".to_string(),
                });
            }
            return Err(DomainError::Internal(format!("폴더 수정 실패: {err}")));
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(DriveItemSummary {
            document_id: None,
            id: folder_id,
            parent_id: next_parent_id,
            kind: DriveItemKind::Folder,
            name: next_name,
            mime_type: None,
            size_bytes: None,
            is_litpage_doc: false,
            thumbnail_status: None,
            shared: false,
            updated_at: now,
        })
    }

    async fn create_file_with_auto_rename(
        &self,
        record: NewFileRecord,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        // 동일 세션의 완료·취소 중 한 건만 전환한다. 파일 생성 실패 시 함께 롤백된다.
        if let Some(upload) = record.upload {
            let updated = sqlx::query(
                "UPDATE upload_sessions SET status = 'completed', updated_at = $3
                 WHERE id = $1 AND owner_id = $2 AND status = 'in_progress'",
            )
            .bind(upload.id)
            .bind(record.owner_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("업로드 세션 완료 실패: {e}")))?;
            if updated.rows_affected() == 0 {
                return Err(closed_session());
            }
            // 파트 등록과 같은 세션 행을 잠근 뒤 조립 중 교체·추가된 파트가 없는지 확인한다.
            if upload_parts(&mut *tx, upload.id).await? != upload.parts {
                return Err(DomainError::Unprocessable {
                    code: "UPLOAD_PART_MISMATCH",
                    message: "조립하는 동안 업로드 파트가 변경되었습니다.".into(),
                });
            }
        }

        let existing =
            Self::fetch_active_sibling_names(&mut tx, record.owner_id, record.parent_id, None)
                .await?;
        let final_name = resolve_conflict_name(&existing, &record.desired_name, false);

        let item_id = Uuid::new_v4();
        let revision_id = Uuid::new_v4();

        sqlx::query(
            r#"
            INSERT INTO drive_items (id, owner_id, parent_id, kind, name, trashed_at, original_parent_id, created_at, updated_at)
            VALUES ($1, $2, $3, 'file', $4, NULL, NULL, $5, $5)
            "#,
        )
        .bind(item_id)
        .bind(record.owner_id)
        .bind(record.parent_id)
        .bind(&final_name)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 항목 저장 실패: {e}")))?;

        sqlx::query(
            r#"
            INSERT INTO drive_files (item_id, current_revision_id, mime_type, is_litpage_doc, thumbnail_status, thumbnail_key)
            VALUES ($1, NULL, $2, $3, 'pending', NULL)
            "#,
        )
        .bind(item_id)
        .bind(&record.mime_type)
        .bind(record.is_litpage_doc)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 메타데이터 저장 실패: {e}")))?;

        sqlx::query(
            r#"
            INSERT INTO file_revisions (id, file_id, revision_no, object_key, size_bytes, sha256, created_by, created_at)
            VALUES ($1, $2, 1, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(revision_id)
        .bind(item_id)
        .bind(&record.object_key)
        .bind(record.size_bytes)
        .bind(&record.sha256)
        .bind(record.owner_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 리비전 저장 실패: {e}")))?;

        sqlx::query("UPDATE drive_files SET current_revision_id = $2 WHERE item_id = $1")
            .bind(item_id)
            .bind(revision_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("현재 리비전 연결 실패: {e}")))?;

        // 썸네일 비동기 생성 잡 등록 (PV-005)
        let job_payload = serde_json::json!({
            "fileId": item_id,
            "revisionId": revision_id,
            "mimeType": record.mime_type,
        });
        sqlx::query(
            r#"
            INSERT INTO background_jobs (id, job_type, payload, status, attempts, run_after, created_at, updated_at)
            VALUES ($1, 'generate_thumbnail', $2, 'pending', 0, $3, $3, $3)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(job_payload)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("썸네일 잡 등록 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(DriveItemSummary {
            document_id: None,
            id: item_id,
            parent_id: record.parent_id,
            kind: DriveItemKind::File,
            name: final_name,
            mime_type: Some(record.mime_type),
            size_bytes: Some(record.size_bytes),
            is_litpage_doc: record.is_litpage_doc,
            thumbnail_status: Some("pending".to_string()),
            shared: false,
            updated_at: now,
        })
    }

    async fn get_download_descriptor(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<FileDownloadDescriptor, DomainError> {
        let row = sqlx::query(
            r#"
            WITH RECURSIVE ancestors AS (
                SELECT id, owner_id, parent_id, name, kind, trashed_at
                FROM drive_items
                WHERE id = $1
                UNION ALL
                SELECT d.id, d.owner_id, d.parent_id, d.name, d.kind, d.trashed_at
                FROM drive_items d
                JOIN ancestors a ON d.id = a.parent_id
            )
            SELECT
                di.id AS file_id,
                di.owner_id,
                CASE WHEN d.id IS NULL THEN di.name ELSE di.name || '.naru-meta.zip' END AS name,
                CASE WHEN d.id IS NULL THEN df.mime_type ELSE 'application/zip' END AS mime_type,
                fr.size_bytes,
                fr.object_key,
                m.withdrawn_at AS owner_withdrawn_at,
                (SELECT BOOL_AND(trashed_at IS NULL) FROM ancestors) AS chain_active,
                mfs.role AS share_role,
                mfs.download_allowed AS share_download_allowed
            FROM drive_items di
            JOIN drive_files df ON df.item_id = di.id
            JOIN file_revisions fr ON fr.id = df.current_revision_id
            LEFT JOIN docs_documents d ON d.file_id=di.id
            LEFT JOIN docs_packages p ON p.revision_id=fr.id AND p.document_id=d.id
            JOIN members m ON m.id = di.owner_id
            LEFT JOIN member_file_shares mfs
                ON mfs.file_id = di.id AND mfs.grantee_member_id = $2
            WHERE di.id = $1 AND di.kind = 'file'
              AND (d.id IS NULL OR (di.owner_id=$2 AND p.snapshot_seq=d.head_seq AND p.title=di.name
                  AND EXISTS(SELECT 1 FROM services WHERE slug='naru-docs' AND kind='native' AND visible)))
            "#,
        )
        .bind(file_id)
        .bind(requester_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 다운로드 정보 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        };

        let chain_active: Option<bool> = row.get("chain_active");
        if chain_active != Some(true) {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }

        let owner_id: Uuid = row.get("owner_id");
        let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");

        if owner_id == requester_id {
            if owner_withdrawn_at.is_some() {
                return Err(DomainError::Forbidden {
                    code: "DOWNLOAD_FORBIDDEN",
                    message: "다운로드 권한이 없습니다.".to_string(),
                });
            }
        } else {
            let share_role: Option<String> = row.get("share_role");
            let share_download_allowed: Option<bool> = row.get("share_download_allowed");

            let Some(role) = share_role else {
                return Err(DomainError::NotFound {
                    code: "FILE_NOT_FOUND",
                    message: "요청한 파일을 찾을 수 없습니다.".to_string(),
                });
            };
            // 소유자 탈퇴 보관 중에는 공유받은 사람의 다운로드를 차단한다 (DEC-111)
            if owner_withdrawn_at.is_some() {
                return Err(DomainError::Forbidden {
                    code: "DOWNLOAD_FORBIDDEN",
                    message: "소유자 탈퇴 보관 중인 파일은 내려받을 수 없습니다.".to_string(),
                });
            }
            if role == "view" && share_download_allowed != Some(true) {
                return Err(DomainError::Forbidden {
                    code: "DOWNLOAD_FORBIDDEN",
                    message: "이 파일은 화면에서만 볼 수 있으며 내려받을 수 없습니다.".to_string(),
                });
            }
        }

        Ok(FileDownloadDescriptor {
            file_id: row.get("file_id"),
            name: row.get("name"),
            mime_type: row.get("mime_type"),
            size_bytes: row.get("size_bytes"),
            object_key: row.get("object_key"),
        })
    }

    async fn trash_item(
        &self,
        owner_id: Uuid,
        item_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let chain_active: Option<bool> = sqlx::query_scalar(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, trashed_at
                FROM drive_items
                WHERE id = $1 AND owner_id = $2
                UNION ALL
                SELECT d.id, d.parent_id, d.trashed_at
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
                WHERE d.owner_id = $2
            )
            SELECT BOOL_AND(trashed_at IS NULL) FROM chain
            "#,
        )
        .bind(item_id)
        .bind(owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("항목 활성 상태 확인 실패: {e}")))?;

        if chain_active != Some(true) {
            return Err(DomainError::NotFound {
                code: "ITEM_NOT_FOUND",
                message: "휴지통으로 이동할 항목을 찾을 수 없습니다.".to_string(),
            });
        }

        let updated = sqlx::query(
            r#"
            UPDATE drive_items
            SET trashed_at = $3, original_parent_id = parent_id, updated_at = $3
            WHERE id = $1 AND owner_id = $2 AND trashed_at IS NULL
            "#,
        )
        .bind(item_id)
        .bind(owner_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("휴지통 이동 실패: {e}")))?;

        if updated.rows_affected() == 0 {
            return Err(DomainError::NotFound {
                code: "ITEM_NOT_FOUND",
                message: "휴지통으로 이동할 항목을 찾을 수 없습니다.".to_string(),
            });
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
        Ok(())
    }

    async fn list_trash(
        &self,
        owner_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<TrashPage, DomainError> {
        let offset = parse_offset_cursor(cursor)?;
        let rows = sqlx::query(
            r#"
            SELECT
                di.id,
                di.kind,
                di.name,
                di.trashed_at,
                di.original_parent_id,
                df.mime_type,
                df.is_litpage_doc,
                doc.document_id, COALESCE(doc.size_bytes,fr.size_bytes) AS size_bytes
            FROM drive_items di
            LEFT JOIN drive_files df ON df.item_id = di.id
            LEFT JOIN file_revisions fr ON fr.id = df.current_revision_id
            LEFT JOIN docs_drive_entries doc ON doc.file_id=di.id
            WHERE di.owner_id = $1 AND di.trashed_at IS NOT NULL
            ORDER BY di.trashed_at DESC, di.id ASC
            "#,
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("휴지통 목록 조회 실패: {e}")))?;

        let mut active_trash = Vec::new();
        for row in rows {
            let trashed_at: DateTime<Utc> = row.get("trashed_at");
            if is_retention_expired(trashed_at, now) {
                continue;
            }
            let original_parent_id: Option<Uuid> = row.get("original_parent_id");
            let original_path = self
                .build_original_path(owner_id, original_parent_id)
                .await?;
            let kind_str: String = row.get("kind");

            active_trash.push(TrashItemSummary {
                id: row.get("id"),
                kind: DriveItemKind::parse(&kind_str)?,
                name: row.get("name"),
                mime_type: row.get("mime_type"),
                size_bytes: row.get("size_bytes"),
                is_litpage_doc: row
                    .get::<Option<bool>, _>("is_litpage_doc")
                    .unwrap_or(false),
                trashed_at,
                remaining_calendar_days: remaining_calendar_days(trashed_at, now),
                original_path,
            });
        }

        let start = offset as usize;
        let end = (start + limit as usize).min(active_trash.len());
        let has_more = end < active_trash.len();
        let page_items = if start < active_trash.len() {
            active_trash[start..end].to_vec()
        } else {
            Vec::new()
        };

        let next_cursor = if has_more {
            Some(end.to_string())
        } else {
            None
        };

        Ok(TrashPage {
            items: page_items,
            next_cursor,
        })
    }

    async fn restore_item(
        &self,
        owner_id: Uuid,
        item_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row = sqlx::query(
            r#"
            SELECT
                di.id, di.kind, di.name, di.trashed_at, di.original_parent_id,
                df.mime_type, df.is_litpage_doc, df.thumbnail_status, doc.document_id, COALESCE(doc.size_bytes,fr.size_bytes) AS size_bytes,
                (
                    EXISTS (SELECT 1 FROM member_file_shares mfs WHERE mfs.file_id = di.id)
                    OR EXISTS (SELECT 1 FROM public_file_links pfl WHERE pfl.file_id = di.id AND pfl.enabled = TRUE)
                ) AS shared
            FROM drive_items di
            LEFT JOIN drive_files df ON df.item_id = di.id
            LEFT JOIN file_revisions fr ON fr.id = df.current_revision_id
            LEFT JOIN docs_drive_entries doc ON doc.file_id=di.id
            WHERE di.id = $1 AND di.owner_id = $2 AND di.trashed_at IS NOT NULL
            FOR UPDATE OF di
            "#,
        )
        .bind(item_id)
        .bind(owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("휴지통 항목 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "TRASH_ITEM_NOT_FOUND",
                message: "복원할 휴지통 항목을 찾을 수 없습니다.".to_string(),
            });
        };

        let trashed_at: DateTime<Utc> = row.get("trashed_at");
        if is_retention_expired(trashed_at, now) {
            return Err(DomainError::NotFound {
                code: "TRASH_ITEM_EXPIRED",
                message: "보관 기간이 만료되어 복원할 수 없습니다.".to_string(),
            });
        }

        let original_parent_id: Option<Uuid> = row.get("original_parent_id");
        // 원래 폴더가 삭제되었거나 휴지통에 있으면 내 드라이브 최상위(루트)로 복원 (DEC-129)
        let target_parent_id = match original_parent_id {
            Some(pid) if Self::is_folder_active_chain(&mut tx, owner_id, pid).await? => Some(pid),
            _ => None,
        };

        let kind_str: String = row.get("kind");
        let kind = DriveItemKind::parse(&kind_str)?;
        let raw_name: String = row.get("name");

        let siblings =
            Self::fetch_active_sibling_names(&mut tx, owner_id, target_parent_id, Some(item_id))
                .await?;
        let final_name = resolve_conflict_name(&siblings, &raw_name, kind == DriveItemKind::Folder);

        sqlx::query(
            r#"
            UPDATE drive_items
            SET trashed_at = NULL, parent_id = $3, original_parent_id = NULL, name = $4, updated_at = $5
            WHERE id = $1 AND owner_id = $2
            "#,
        )
        .bind(item_id)
        .bind(owner_id)
        .bind(target_parent_id)
        .bind(&final_name)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("휴지통 복원 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(DriveItemSummary {
            document_id: row.get("document_id"),
            id: item_id,
            parent_id: target_parent_id,
            kind,
            name: final_name,
            mime_type: row.get("mime_type"),
            size_bytes: row.get("size_bytes"),
            is_litpage_doc: row
                .get::<Option<bool>, _>("is_litpage_doc")
                .unwrap_or(false),
            thumbnail_status: row.get("thumbnail_status"),
            shared: row.get("shared"),
            updated_at: now,
        })
    }

    async fn create_upload_session(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        desired_name: &str,
        mime_type: &str,
        expected_size_bytes: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<UploadSessionRecord, DomainError> {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO upload_sessions (id, owner_id, parent_id, desired_name, mime_type, expected_size_bytes, status, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, 'in_progress', $7, $7)
            "#,
        )
        .bind(id)
        .bind(owner_id)
        .bind(parent_id)
        .bind(desired_name)
        .bind(mime_type)
        .bind(expected_size_bytes)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("업로드 세션 생성 실패: {e}")))?;

        Ok(UploadSessionRecord {
            id,
            owner_id,
            parent_id,
            desired_name: desired_name.to_string(),
            mime_type: mime_type.to_string(),
            expected_size_bytes,
            status: "in_progress".to_string(),
            created_at: now,
        })
    }

    async fn get_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
    ) -> Result<UploadSessionRecord, DomainError> {
        let row = sqlx::query(
            r#"
            SELECT id, owner_id, parent_id, desired_name, mime_type, expected_size_bytes, status, created_at
            FROM upload_sessions
            WHERE id = $1 AND owner_id = $2
            "#,
        )
        .bind(upload_id)
        .bind(owner_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("업로드 세션 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "UPLOAD_SESSION_NOT_FOUND",
                message: "업로드 세션을 찾을 수 없습니다.".to_string(),
            });
        };

        Ok(UploadSessionRecord {
            id: row.get("id"),
            owner_id: row.get("owner_id"),
            parent_id: row.get("parent_id"),
            desired_name: row.get("desired_name"),
            mime_type: row.get("mime_type"),
            expected_size_bytes: row.get("expected_size_bytes"),
            status: row.get("status"),
            created_at: row.get("created_at"),
        })
    }

    async fn upsert_upload_part(
        &self,
        upload_id: Uuid,
        part_number: i32,
        size_bytes: i64,
        sha256: &str,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let written = sqlx::query(
            r#"
            INSERT INTO upload_parts (upload_id, part_number, size_bytes, sha256, created_at)
            SELECT id, $2, $3, $4, $5 FROM upload_sessions
            WHERE id = $1 AND status = 'in_progress' FOR UPDATE
            ON CONFLICT (upload_id, part_number)
            DO UPDATE SET size_bytes = EXCLUDED.size_bytes, sha256 = EXCLUDED.sha256, created_at = EXCLUDED.created_at
            "#,
        )
        .bind(upload_id)
        .bind(part_number)
        .bind(size_bytes)
        .bind(sha256)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("업로드 파트 저장 실패: {e}")))?;
        if written.rows_affected() == 0 {
            return Err(closed_session());
        }
        Ok(())
    }

    async fn list_upload_parts(
        &self,
        upload_id: Uuid,
    ) -> Result<Vec<UploadPartRecord>, DomainError> {
        upload_parts(&self.pool, upload_id).await
    }

    async fn abort_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let updated = sqlx::query(
            "UPDATE upload_sessions SET status = 'aborted', updated_at = $3
             WHERE id = $1 AND owner_id = $2 AND status <> 'completed'",
        )
        .bind(upload_id)
        .bind(owner_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("업로드 세션 취소 실패: {e}")))?;

        if updated.rows_affected() == 0 {
            self.get_upload_session(owner_id, upload_id).await?;
            return Err(closed_session());
        }
        Ok(())
    }
}
