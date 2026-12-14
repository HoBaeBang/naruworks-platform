use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::application::ports::{
    Clock, DriveRepository, InputByteStream, NewFileRecord, ObjectStore, OutputByteStream,
    UpdateFolderCommand, UploadCompletion,
};
use crate::domain::drive::{
    DriveItemPage, DriveItemSummary, FileDownloadDescriptor, FolderUploadResult, SkippedUploadFile,
    TrashPage, UploadSessionRecord, parse_relative_upload_path, validate_entry_name,
};
use crate::domain::error::DomainError;
use crate::domain::session::MAX_UPLOAD_BYTES;

/// Multipart 스트림을 파일 단위로 순차 처리하며 O(1) 메모리를 유지하는 폴더 업로드 진행기.
pub struct StreamingFolderUpload<'s> {
    service: &'s DriveService,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    started_at: DateTime<Utc>,
    root_name: Option<String>,
    root_folder: Option<DriveItemSummary>,
    folder_cache: HashMap<(Uuid, String), Uuid>,
    uploaded_count: usize,
    skipped: Vec<SkippedUploadFile>,
}

impl<'s> StreamingFolderUpload<'s> {
    pub async fn push_file<'a>(
        &mut self,
        relative_path: &str,
        mime_type: &str,
        stream: InputByteStream<'a>,
    ) -> Result<(), DomainError> {
        let segments = parse_relative_upload_path(relative_path)?;
        if segments.len() < 2 {
            return Err(DomainError::Unprocessable {
                code: "INVALID_RELATIVE_PATH",
                message: "폴더 업로드 경로는 최상위 폴더 이름과 파일 이름을 포함해야 합니다."
                    .to_string(),
            });
        }

        let root_folder_id = match &self.root_name {
            None => {
                let root = self
                    .service
                    .drive_repo
                    .create_folder(
                        self.owner_id,
                        self.parent_id,
                        &segments[0],
                        true,
                        self.started_at,
                    )
                    .await?;
                let id = root.id;
                self.root_name = Some(segments[0].clone());
                self.root_folder = Some(root);
                id
            }
            Some(existing_root) if existing_root != &segments[0] => {
                return Err(DomainError::Unprocessable {
                    code: "MULTIPLE_ROOT_FOLDERS",
                    message: "한 번에 하나의 최상위 폴더만 올릴 수 있습니다.".to_string(),
                });
            }
            Some(_) => {
                self.root_folder
                    .as_ref()
                    .expect("root_folder initialized with root_name")
                    .id
            }
        };

        let object_key = format!("objects/{}/{}", self.owner_id, Uuid::new_v4());
        let stored = match self
            .service
            .object_store
            .put_stream(&object_key, stream, self.service.max_upload_bytes)
            .await
        {
            Ok(meta) => meta,
            Err(DomainError::Unprocessable {
                code: "EMPTY_FILE", ..
            }) => {
                self.skipped.push(SkippedUploadFile {
                    relative_path: relative_path.to_string(),
                    reason: "EMPTY_FILE",
                });
                return Ok(());
            }
            Err(DomainError::PayloadTooLarge { .. }) => {
                self.skipped.push(SkippedUploadFile {
                    relative_path: relative_path.to_string(),
                    reason: "FILE_TOO_LARGE",
                });
                return Ok(());
            }
            Err(other) => return Err(other),
        };

        let mut current_parent = root_folder_id;
        let folder_segments = &segments[1..segments.len() - 1];
        let file_name = &segments[segments.len() - 1];

        for seg in folder_segments {
            let cache_key = (current_parent, seg.clone());
            if let Some(&cached_id) = self.folder_cache.get(&cache_key) {
                current_parent = cached_id;
            } else {
                let child = self
                    .service
                    .drive_repo
                    .ensure_child_folder(self.owner_id, current_parent, seg, self.started_at)
                    .await?;
                self.folder_cache.insert(cache_key, child.id);
                current_parent = child.id;
            }
        }

        let created = self
            .service
            .drive_repo
            .create_file_with_auto_rename(
                NewFileRecord {
                    upload: None,
                    owner_id: self.owner_id,
                    parent_id: Some(current_parent),
                    desired_name: file_name.clone(),
                    mime_type: normalize_mime(mime_type),
                    object_key: stored.object_key.clone(),
                    size_bytes: stored.size_bytes as i64,
                    sha256: stored.sha256,
                    is_litpage_doc: false,
                },
                self.started_at,
            )
            .await;

        match created {
            Ok(_) => {
                self.uploaded_count += 1;
                Ok(())
            }
            Err(err) => {
                let _ = self
                    .service
                    .object_store
                    .delete_if_exists(&stored.object_key)
                    .await;
                Err(err)
            }
        }
    }

    pub fn finish(self) -> Result<FolderUploadResult, DomainError> {
        let Some(root_folder) = self.root_folder else {
            return Err(DomainError::Unprocessable {
                code: "EMPTY_FOLDER_UPLOAD",
                message: "업로드할 파일이 하나 이상 필요합니다.".to_string(),
            });
        };
        Ok(FolderUploadResult {
            root_folder,
            uploaded_count: self.uploaded_count,
            skipped: self.skipped,
        })
    }
}

pub struct DriveService {
    drive_repo: Arc<dyn DriveRepository>,
    object_store: Arc<dyn ObjectStore>,
    clock: Arc<dyn Clock>,
    max_upload_bytes: u64,
}

impl DriveService {
    pub fn new(
        drive_repo: Arc<dyn DriveRepository>,
        object_store: Arc<dyn ObjectStore>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::with_max_upload_bytes(drive_repo, object_store, clock, MAX_UPLOAD_BYTES)
    }

    pub fn with_max_upload_bytes(
        drive_repo: Arc<dyn DriveRepository>,
        object_store: Arc<dyn ObjectStore>,
        clock: Arc<dyn Clock>,
        max_upload_bytes: u64,
    ) -> Self {
        Self {
            drive_repo,
            object_store,
            clock,
            max_upload_bytes,
        }
    }

    pub fn max_upload_bytes(&self) -> u64 {
        self.max_upload_bytes
    }

    pub async fn list_items(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<DriveItemPage, DomainError> {
        let limit = validate_page_limit(limit)?;
        if let Some(pid) = parent_id {
            self.drive_repo.verify_active_folder(owner_id, pid).await?;
        }
        self.drive_repo
            .list_items(owner_id, parent_id, cursor, limit)
            .await
    }

    pub async fn create_folder(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        raw_name: &str,
    ) -> Result<DriveItemSummary, DomainError> {
        let name = validate_entry_name(raw_name)?;
        if let Some(pid) = parent_id {
            self.drive_repo.verify_active_folder(owner_id, pid).await?;
        }
        let now = self.clock.now();
        self.drive_repo
            .create_folder(owner_id, parent_id, &name, false, now)
            .await
    }

    pub async fn update_folder(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
        raw_name: Option<&str>,
        parent_id: Option<Option<Uuid>>,
    ) -> Result<DriveItemSummary, DomainError> {
        let validated_name = match raw_name {
            Some(r) => Some(validate_entry_name(r)?),
            None => None,
        };
        if validated_name.is_none() && parent_id.is_none() {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: "변경할 이름 또는 대상 폴더를 지정해야 합니다.".to_string(),
            });
        }
        if let Some(Some(target_pid)) = parent_id {
            self.drive_repo
                .verify_active_folder(owner_id, target_pid)
                .await?;
        }
        let now = self.clock.now();
        self.drive_repo
            .update_folder(
                owner_id,
                folder_id,
                UpdateFolderCommand {
                    name: validated_name,
                    parent_id,
                },
                now,
            )
            .await
    }

    pub async fn upload_file<'a>(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        raw_name: &str,
        mime_type: &str,
        stream: InputByteStream<'a>,
    ) -> Result<DriveItemSummary, DomainError> {
        let name = validate_entry_name(raw_name)?;
        if let Some(pid) = parent_id {
            self.drive_repo.verify_active_folder(owner_id, pid).await?;
        }

        let object_key = format!("objects/{owner_id}/{}", Uuid::new_v4());
        let stored = self
            .object_store
            .put_stream(&object_key, stream, self.max_upload_bytes)
            .await?;

        let now = self.clock.now();
        let created = self
            .drive_repo
            .create_file_with_auto_rename(
                NewFileRecord {
                    upload: None,
                    owner_id,
                    parent_id,
                    desired_name: name,
                    mime_type: normalize_mime(mime_type),
                    object_key: stored.object_key.clone(),
                    size_bytes: stored.size_bytes as i64,
                    sha256: stored.sha256,
                    is_litpage_doc: false,
                },
                now,
            )
            .await;

        if created.is_err() {
            let _ = self.object_store.delete_if_exists(&stored.object_key).await;
        }
        created
    }

    /// 폴더 통째 업로드 스트리밍 세션을 시작한다 (DEC-086, DEC-106, DEC-107, DEC-108).
    pub async fn begin_folder_upload(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
    ) -> Result<StreamingFolderUpload<'_>, DomainError> {
        if let Some(pid) = parent_id {
            self.drive_repo.verify_active_folder(owner_id, pid).await?;
        }
        Ok(StreamingFolderUpload {
            service: self,
            owner_id,
            parent_id,
            started_at: self.clock.now(),
            root_name: None,
            root_folder: None,
            folder_cache: HashMap::new(),
            uploaded_count: 0,
            skipped: Vec::new(),
        })
    }

    /// Cloudflare 본문 한도 예외(DEC-122)용 분할 업로드 세션 시작.
    pub async fn create_upload_session(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        raw_name: &str,
        mime_type: &str,
        expected_size_bytes: Option<i64>,
    ) -> Result<UploadSessionRecord, DomainError> {
        let name = validate_entry_name(raw_name)?;
        if let Some(size) = expected_size_bytes {
            if size <= 0 {
                return Err(DomainError::Unprocessable {
                    code: "EMPTY_FILE",
                    message: "0바이트 파일은 올릴 수 없습니다.".to_string(),
                });
            }
            if (size as u64) > self.max_upload_bytes {
                return Err(DomainError::PayloadTooLarge {
                    code: "FILE_TOO_LARGE",
                    message: "파일 크기가 최대 한도(1 GiB)를 초과했습니다.".to_string(),
                });
            }
        }
        if let Some(pid) = parent_id {
            self.drive_repo.verify_active_folder(owner_id, pid).await?;
        }
        let now = self.clock.now();
        self.drive_repo
            .create_upload_session(
                owner_id,
                parent_id,
                &name,
                &normalize_mime(mime_type),
                expected_size_bytes,
                now,
            )
            .await
    }

    pub async fn upload_part<'a>(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
        part_number: i32,
        stream: InputByteStream<'a>,
    ) -> Result<(i32, u64, String), DomainError> {
        if !(1..=10_000).contains(&part_number) {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_PART_NUMBER",
                message: "파트 번호는 1~10000 범위여야 합니다.".to_string(),
            });
        }
        let session = self
            .drive_repo
            .get_upload_session(owner_id, upload_id)
            .await?;
        if session.status != "in_progress" {
            return Err(DomainError::Conflict {
                code: "UPLOAD_SESSION_CLOSED",
                message: "진행 중인 업로드 세션이 아닙니다.".to_string(),
            });
        }

        let stored = self
            .object_store
            .put_part(upload_id, part_number, stream, self.max_upload_bytes)
            .await?;

        let now = self.clock.now();
        let result = self
            .drive_repo
            .upsert_upload_part(
                upload_id,
                part_number,
                stored.size_bytes as i64,
                &stored.sha256,
                now,
            )
            .await;
        if let Err(error) = result {
            if matches!(error, DomainError::Conflict { .. }) {
                self.object_store.cleanup_upload_parts(upload_id).await?;
            }
            return Err(error);
        }

        Ok((part_number, stored.size_bytes, stored.sha256))
    }

    pub async fn complete_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
    ) -> Result<DriveItemSummary, DomainError> {
        let session = self
            .drive_repo
            .get_upload_session(owner_id, upload_id)
            .await?;
        if session.status != "in_progress" {
            return Err(DomainError::Conflict {
                code: "UPLOAD_SESSION_CLOSED",
                message: "진행 중인 업로드 세션이 아닙니다.".to_string(),
            });
        }

        let parts = self.drive_repo.list_upload_parts(upload_id).await?;
        let total_size: u64 = parts.iter().map(|part| part.size_bytes as u64).sum();
        let invalid = if total_size == 0 {
            Some(DomainError::Unprocessable {
                code: "EMPTY_FILE",
                message: "업로드된 파트가 없습니다.".to_string(),
            })
        } else if total_size > self.max_upload_bytes {
            Some(DomainError::PayloadTooLarge {
                code: "FILE_TOO_LARGE",
                message: "파일 크기가 최대 한도(1 GiB)를 초과했습니다.".to_string(),
            })
        } else if parts
            .iter()
            .zip(1..)
            .any(|(part, expected)| part.number != expected)
        {
            Some(DomainError::Unprocessable {
                code: "MISSING_UPLOAD_PART",
                message: "누락된 업로드 파트가 있습니다.".to_string(),
            })
        } else if session
            .expected_size_bytes
            .is_some_and(|size| size as u64 != total_size)
        {
            Some(DomainError::Unprocessable {
                code: "UPLOAD_SIZE_MISMATCH",
                message: "처음에 알린 파일 크기와 전송된 크기가 다릅니다.".to_string(),
            })
        } else {
            None
        };
        if let Some(error) = invalid {
            self.abort_upload_session(owner_id, upload_id).await?;
            return Err(error);
        }

        let object_key = format!("objects/{owner_id}/{}", Uuid::new_v4());
        let stored = match self
            .object_store
            .assemble_parts(upload_id, &parts, &object_key, self.max_upload_bytes)
            .await
        {
            Ok(stored) => stored,
            Err(error) => {
                self.abort_upload_session(owner_id, upload_id).await?;
                return Err(error);
            }
        };

        let now = self.clock.now();
        let created = self
            .drive_repo
            .create_file_with_auto_rename(
                NewFileRecord {
                    upload: Some(UploadCompletion {
                        id: upload_id,
                        parts,
                    }),
                    owner_id,
                    parent_id: session.parent_id,
                    desired_name: session.desired_name,
                    mime_type: session.mime_type,
                    object_key: stored.object_key.clone(),
                    size_bytes: stored.size_bytes as i64,
                    sha256: stored.sha256,
                    is_litpage_doc: false,
                },
                now,
            )
            .await;

        match created {
            Ok(item) => {
                let _ = self.object_store.cleanup_upload_parts(upload_id).await;
                Ok(item)
            }
            Err(err) => {
                let _ = self.object_store.delete_if_exists(&stored.object_key).await;
                let _ = self.abort_upload_session(owner_id, upload_id).await;
                Err(err)
            }
        }
    }

    pub async fn abort_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
    ) -> Result<(), DomainError> {
        let now = self.clock.now();
        self.drive_repo
            .abort_upload_session(owner_id, upload_id, now)
            .await?;
        self.object_store.cleanup_upload_parts(upload_id).await
    }

    pub async fn download_file(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<(FileDownloadDescriptor, OutputByteStream), DomainError> {
        let desc = self
            .drive_repo
            .get_download_descriptor(requester_id, file_id)
            .await?;
        let stream = self.object_store.get_stream(&desc.object_key).await?;
        Ok((desc, stream))
    }

    pub async fn trash_item(&self, owner_id: Uuid, item_id: Uuid) -> Result<(), DomainError> {
        let now = self.clock.now();
        self.drive_repo.trash_item(owner_id, item_id, now).await
    }

    pub async fn list_trash(
        &self,
        owner_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<TrashPage, DomainError> {
        let limit = validate_page_limit(limit)?;
        let now = self.clock.now();
        self.drive_repo
            .list_trash(owner_id, cursor, limit, now)
            .await
    }

    pub async fn restore_item(
        &self,
        owner_id: Uuid,
        item_id: Uuid,
    ) -> Result<DriveItemSummary, DomainError> {
        let now = self.clock.now();
        self.drive_repo.restore_item(owner_id, item_id, now).await
    }
}

fn validate_page_limit(limit: i64) -> Result<i64, DomainError> {
    if !(1..=100).contains(&limit) {
        return Err(DomainError::InvalidRequest {
            code: "INVALID_REQUEST",
            message: "limit는 1 이상 100 이하의 정수여야 합니다.".to_string(),
        });
    }
    Ok(limit)
}

fn normalize_mime(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "application/octet-stream".to_string()
    } else {
        trimmed.to_string()
    }
}
