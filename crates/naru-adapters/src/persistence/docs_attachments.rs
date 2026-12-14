use super::*;

pub(super) fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_ATTACHMENT",
        message:
            "파일 이름과 크기를 확인해 주세요. 파일당 10 MiB, 문서당 32 MiB까지 첨부할 수 있습니다."
                .into(),
    }
}

fn key(doc: Uuid, id: Uuid) -> String {
    format!("docs-packages/{doc}/attachments/{id}")
}

fn damaged() -> DomainError {
    DomainError::Internal("첨부 파일을 검증할 수 없습니다.".into())
}

// 파일명과 브라우저의 MIME은 원본 정보로만 보관한다. 재생 형식은 바이트에서 판별한다.
fn media(data: &[u8]) -> Option<Media> {
    use file_format::FileFormat as Format;
    let mime = match Format::from_bytes(data) {
        Format::Mpeg4Part14Video | Format::AppleItunesVideo => "video/mp4",
        Format::AppleQuicktime => "video/quicktime",
        Format::Webm => "video/webm",
        Format::OggTheora => "video/ogg",
        Format::Mpeg4Part14Audio | Format::AppleItunesAudio => "audio/mp4",
        Format::Mpeg12AudioLayer3 => "audio/mpeg",
        Format::AdvancedAudioCoding => "audio/aac",
        Format::OggVorbis | Format::OggOpus | Format::OggFlac => "audio/ogg",
        Format::WaveformAudio => "audio/wav",
        Format::FreeLosslessAudioCodec => "audio/flac",
        _ => return None,
    };
    Some(Media {
        mime: mime.into(),
        description: String::new(),
    })
}

pub(super) enum Preview {
    Image,
    Pdf,
}

impl PgDocsRepository {
    pub(super) async fn upload_attachment(
        &self,
        access: DocumentAccess,
        upload: FileUpload,
    ) -> Result<BlockApproval, DomainError> {
        let name = validate_entry_name(&upload.name)?;
        let size = upload.data.len();
        if !(1..=MAX_ATTACHMENT_BYTES).contains(&size)
            || upload.mime.len() > 255
            || upload.mime.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        // 파일 I/O 중에는 문서 잠금을 잡지 않는다. 확정 시 권한과 순번을 다시 확인한다.
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, true).await?;
        if upload.base_seq > head.head_seq {
            return Err(resync());
        }
        let id = Uuid::new_v4();
        let sha256 = hex::encode(Sha256::digest(&upload.data));
        let pdf = upload.data.starts_with(b"%PDF-");
        let image = matches!(
            image::guess_format(&upload.data),
            Ok(image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::Gif
                | image::ImageFormat::WebP
                | image::ImageFormat::Bmp)
        );
        let change = BlockChange {
            block_id: upload.block_id,
            change_id: upload.change_id,
            base_seq: upload.base_seq,
            operation: BlockOperation::Attach {
                media: if image || pdf {
                    None
                } else {
                    media(&upload.data)
                },
                image,
                pdf,
                id,
                name,
                mime: upload.mime,
                sha256: sha256.clone(),
                size: size as i64,
            },
        };
        // 오래된 순번은 재전송이거나 충돌이다. 승인 기록을 대조할 때는 파일을 다시 쓰지 않는다.
        if upload.base_seq < head.head_seq {
            tx.commit().await.map_err(db_error)?;
            return self.apply_structure(access, change).await;
        }
        let doc = access.document_id;
        pages::ensure_body_editable(&mut tx, doc, access.page_id).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3)",
        )
        .bind(doc)
        .bind(upload.block_id).bind(access.page_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        if !exists {
            return Err(resync());
        }
        // 복제 블록은 원본을 공유한다. 현재 순번에서 고유 첨부 합계를 검사하고 순번이 바뀌면 확정을 거부한다.
        let total:i64=sqlx::query_scalar("SELECT COALESCE(SUM(size_bytes),0)::bigint FROM docs_attachments
            WHERE document_id=$1 AND id IN (SELECT attachment_id FROM docs_blocks WHERE document_id=$1)")
            .bind(doc).fetch_one(&mut *tx).await.map_err(db_error)?;
        if total + size as i64 > 32 * 1024 * 1024 {
            return Err(invalid());
        }
        let object_key = key(doc, id);
        sqlx::query("INSERT INTO docs_package_cleanup(object_key,due_at) VALUES ($1,now()+interval '1 hour')")
            .bind(&object_key).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        let bytes = bytes::Bytes::from(upload.data);
        if self.store.put_bytes(&object_key, bytes.clone()).await? != sha256
            || self.store.get_bytes(&object_key).await? != bytes
        {
            return Err(damaged());
        }
        self.apply_structure(access, change).await
    }

    pub(super) async fn attachment_metadata(
        &self,
        access: DocumentAccess,
        id: Uuid,
        preview: Option<Preview>,
    ) -> Result<sqlx::postgres::PgRow, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, false).await?;
        // 이력에서만 참조하는 파일은 다운로드 대상에서 제외한다.
        let row = sqlx::query(
            "WITH RECURSIVE visible(id) AS (
                SELECT id FROM docs_pages WHERE document_id=$1 AND parent_id IS NULL AND state IN ('active','locked')
                UNION ALL
                SELECT p.id FROM docs_pages p JOIN visible v ON p.parent_id=v.id
                WHERE p.document_id=$1 AND p.state IN ('active','locked')
             )
             SELECT a.name,a.size_bytes,a.sha256,a.object_key FROM docs_attachments a
          WHERE a.document_id=$1 AND a.id=$2 AND EXISTS(
            SELECT 1 FROM docs_blocks WHERE document_id=$1 AND attachment_id=$2
                AND (page_id IS NULL OR (page_id IN (SELECT id FROM visible) AND page_id<>ALL($4))) AND ($3::text IS NULL
                OR ($3='image' AND image IS NOT NULL) OR ($3='pdf' AND a.pdf)))",
        )
        .bind(access.document_id)
        .bind(id)
        .bind(preview.map(|kind| match kind { Preview::Image => "image", Preview::Pdf => "pdf" }))
        .bind(&head.rows.hidden)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        tx.commit().await.map_err(db_error)?;
        Ok(row)
    }

    pub(super) async fn download_attachment(
        &self,
        access: DocumentAccess,
        id: Uuid,
        preview: Option<Preview>,
    ) -> Result<(String, Vec<u8>), DomainError> {
        let row = self.attachment_metadata(access, id, preview).await?;
        let data = self.store.get_bytes(row.get("object_key")).await?;
        if data.len() as i64 != row.get::<i64, _>("size_bytes")
            || hex::encode(Sha256::digest(&data)) != row.get::<String, _>("sha256")
        {
            return Err(damaged());
        }
        Ok((row.get("name"), data.to_vec()))
    }
}

pub(super) async fn claim(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    file: Attachment,
) -> Result<(), DomainError> {
    let object_key = key(doc, file.id);
    if sqlx::query("DELETE FROM docs_package_cleanup WHERE object_key=$1 AND due_at>now()")
        .bind(&object_key)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?
        .rows_affected()
        != 1
    {
        return Err(damaged());
    }
    sqlx::query("INSERT INTO docs_attachments(document_id,id,object_key,name,mime,size_bytes,sha256,pdf) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(doc).bind(file.id).bind(object_key).bind(file.name).bind(file.mime).bind(file.size).bind(file.sha256).bind(file.pdf)
        .execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}
