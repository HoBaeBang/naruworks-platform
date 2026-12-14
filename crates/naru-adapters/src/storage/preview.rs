use std::io::{BufRead, Cursor, Seek};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use image::{ImageFormat, ImageReader, Limits};
use naru_core::application::docs::PdfPage;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use naru_core::domain::error::DomainError;
use naru_core::domain::sharing::{RasterSource, ScreenPreview};

const MAX_SIDE: u32 = 1280;
const MAX_PNG_BYTES: u64 = 8 * 1024 * 1024;
static RENDER_SLOTS: Semaphore = Semaphore::const_new(2);

fn unavailable() -> DomainError {
    DomainError::Unprocessable {
        code: "PREVIEW_UNAVAILABLE",
        message: "이 파일 또는 요청한 쪽의 미리보기를 만들 수 없습니다.".into(),
    }
}

pub(super) async fn render(
    path: PathBuf,
    source: RasterSource,
) -> Result<ScreenPreview, DomainError> {
    // 요청이 취소되어도 실제 변환 작업이 끝나야 다음 작업을 시작한다.
    let permit = RENDER_SLOTS
        .acquire()
        .await
        .expect("미리보기 세마포어는 닫지 않음");
    match source {
        RasterSource::Image => tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = ImageReader::open(path).map_err(|_| unavailable())?;
            render_image(reader, MAX_SIDE).map(ScreenPreview::ImageWebp)
        })
        .await
        .map_err(|_| unavailable())?,
        RasterSource::Pdf { page } => timeout(Duration::from_secs(10), render_pdf_page(path, page))
            .await
            .map_err(|_| unavailable())?,
    }
}

pub(crate) async fn image_bytes(
    load: impl Future<Output = Result<Vec<u8>, DomainError>>,
) -> Result<Vec<u8>, DomainError> {
    // 변환 순서를 기다리는 요청마다 원본 전체를 메모리에 쌓지 않는다.
    let permit = RENDER_SLOTS.acquire().await.map_err(|_| unavailable())?;
    let data = load.await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        render_image(ImageReader::new(Cursor::new(data)), MAX_SIDE)
    })
    .await
    .map_err(|_| unavailable())?
}

fn render_image(
    reader: ImageReader<impl BufRead + Seek>,
    side: u32,
) -> Result<Vec<u8>, DomainError> {
    // 확장자나 업로드 시 지정한 MIME이 아닌 실제 바이트로 디코더를 선택한다.
    let mut reader = reader.with_guessed_format().map_err(|_| unavailable())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| unavailable())?;
    let thumbnail = image.thumbnail(side.min(image.width()), side.min(image.height()));
    let mut output = Cursor::new(Vec::new());
    thumbnail
        .write_to(&mut output, ImageFormat::WebP)
        .map_err(|_| unavailable())?;
    Ok(output.into_inner())
}

async fn render_pdf_page(path: PathBuf, page: i32) -> Result<ScreenPreview, DomainError> {
    // 파일명은 저장소에서 해석한 절대 경로만 사용하고 결과는 표준 출력으로 받는다.
    let path = tokio::fs::canonicalize(path)
        .await
        .map_err(|_| unavailable())?;
    let png = convert(
        pdf_command(page, MAX_SIDE).arg(path).stdin(Stdio::null()),
        None,
        MAX_PNG_BYTES,
    )
    .await?;
    check_png(&png)?;
    Ok(ScreenPreview::PdfPng { page, png })
}

pub(crate) async fn pdf_bytes(
    load: impl Future<Output = Result<Vec<u8>, DomainError>>,
    page: i32,
) -> Result<PdfPage, DomainError> {
    let _permit = RENDER_SLOTS.acquire().await.map_err(|_| unavailable())?;
    let data = load.await?;
    if !data.starts_with(b"%PDF-") {
        return Err(unavailable());
    }
    // 검증한 바이트만 전달한다. 쪽 수 확인과 렌더링에 같은 시간 제한을 적용한다.
    timeout(Duration::from_secs(10), async {
        let info = convert(Command::new("pdfinfo").arg("-"), Some(&data), 64 * 1024).await?;
        let pages = String::from_utf8_lossy(&info)
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("Pages:"))
            .and_then(|n| n.trim().parse::<i32>().ok())
            .filter(|&count| count >= page)
            .ok_or_else(unavailable)?;
        let png = convert(
            pdf_command(page, MAX_SIDE).arg("-"),
            Some(&data),
            MAX_PNG_BYTES,
        )
        .await?;
        check_png(&png)?;
        Ok(PdfPage { pages, png })
    })
    .await
    .map_err(|_| unavailable())?
}

fn check_png(data: &[u8]) -> Result<(), DomainError> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(())
    } else {
        Err(unavailable())
    }
}

fn pdf_command(page: i32, side: u32) -> Command {
    let number = page.to_string();
    let mut command = Command::new("pdftoppm");
    command.args([
        "-f",
        &number,
        "-l",
        &number,
        "-singlefile",
        "-scale-to",
        &side.to_string(),
        "-png",
    ]);
    command
}

async fn convert(
    command: &mut Command,
    input: Option<&[u8]>,
    limit: u64,
) -> Result<Vec<u8>, DomainError> {
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| DomainError::Internal("미디어 변환기 실행 실패".into()))?;
    if let Some(data) = input {
        let mut stdin = child.stdin.take().ok_or_else(unavailable)?;
        stdin.write_all(data).await.map_err(|_| unavailable())?;
    }
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .ok_or_else(unavailable)?
        .take(limit + 1)
        .read_to_end(&mut output)
        .await
        .map_err(|_| unavailable())?;
    if output.len() as u64 > limit || !child.wait().await.map_err(|_| unavailable())?.success() {
        return Err(unavailable());
    }
    Ok(output)
}

const THUMBNAIL_SIDE: u32 = 256;

pub(crate) async fn thumbnail(
    store: &super::local::LocalObjectStore,
    key: &str,
    mime: &str,
    size: i64,
    checksum: &str,
) -> Result<Option<Vec<u8>>, DomainError> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncSeekExt;

    let mime = mime.split(';').next().unwrap_or_default().trim();
    let video = matches!(
        mime,
        "video/mp4" | "video/quicktime" | "video/webm" | "video/x-matroska"
    );
    let pdf = mime == "application/pdf";
    let image = matches!(
        mime,
        "image/jpeg" | "image/png" | "image/gif" | "image/bmp" | "image/webp"
    );
    let max_size = if video { 256 } else { 32 } * 1024 * 1024;
    if !(video || pdf || image) || !(1..=max_size).contains(&size) {
        return Ok(None);
    }
    let permit = RENDER_SLOTS.acquire().await.map_err(|_| unavailable())?;
    timeout(Duration::from_secs(15), async move {
        let mut file = store.open_object(key).await?;
        if file.metadata().await.map_err(|_| unavailable())?.len() != size as u64 {
            return Err(unavailable());
        }
        let mut data = Vec::new();
        if video {
            // 같은 파일 핸들을 되감아 넘기므로 끝에 인덱스가 있는 MP4도 탐색 가능하다.
            let mut buf = vec![0; 128 * 1024];
            let mut hash = Sha256::new();
            let mut reader = (&mut file).take(size as u64);
            loop {
                let n = reader.read(&mut buf).await.map_err(|_| unavailable())?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
            if hex::encode(hash.finalize()) != checksum {
                return Err(unavailable());
            }
            file.rewind().await.map_err(|_| unavailable())?;
            let mut cmd = Command::new("ffmpeg");
            cmd.args([
                "-nostdin",
                "-v",
                "error",
                "-max_alloc",
                "67108864",
                "-max_pixels",
                "16777216",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-protocol_whitelist",
                "fd",
            ]);
            if matches!(mime, "video/mp4" | "video/quicktime") {
                cmd.args(["-f", "mov", "-enable_drefs", "0", "-use_absolute_path", "0"]);
            } else {
                cmd.args(["-f", "matroska"]);
            }
            cmd.args([
                "-i",
                "fd:",
                "-map",
                "0:V:0",
                "-frames:v",
                "1",
                "-vf",
                &format!(
                    "scale={THUMBNAIL_SIDE}:{THUMBNAIL_SIDE}:force_original_aspect_ratio=decrease"
                ),
                "-threads",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "png",
                "pipe:1",
            ])
            .stdin(Stdio::from(file.into_std().await));
            data = convert(&mut cmd, None, 1024 * 1024).await?;
            check_png(&data)?;
        } else {
            file.take(size as u64)
                .read_to_end(&mut data)
                .await
                .map_err(|_| unavailable())?;
            if hex::encode(Sha256::digest(&data)) != checksum {
                return Err(unavailable());
            }
            if pdf {
                if !data.starts_with(b"%PDF-") {
                    return Err(unavailable());
                }
                data = convert(
                    pdf_command(1, THUMBNAIL_SIDE).arg("-"),
                    Some(&data),
                    1024 * 1024,
                )
                .await?;
                check_png(&data)?;
            }
        }
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let bytes = render_image(ImageReader::new(Cursor::new(&data)), THUMBNAIL_SIDE)?;
            // 작은 무손실 WebP도 업로드 바이트 그대로 전송하지 않는다.
            if bytes == data {
                return Ok(None);
            }
            Ok(Some(bytes))
        })
        .await
        .map_err(|_| unavailable())?
    })
    .await
    .map_err(|_| unavailable())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::local::LocalObjectStore;
    use naru_core::application::ports::ObjectStore;
    use uuid::Uuid;

    #[tokio::test]
    async fn oversized_or_unsupported_files_do_not_open_storage() {
        let store = LocalObjectStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string()));
        for (mime, size) in [
            ("video/mp4", 256 * 1024 * 1024 + 1),
            ("application/pdf", 32 * 1024 * 1024 + 1),
            ("image/jpeg", 32 * 1024 * 1024 + 1),
            ("image/svg+xml", 42),
            ("application/vnd.naruworks.document", 1000),
        ] {
            assert!(
                thumbnail(&store, "../", mime, size, "")
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn checksum_and_format_are_verified_before_publication() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let store = LocalObjectStore::new(&root);
        let invalid = b"#EXTM3U\n#EXTINF:10\nfile:sample.mp4";
        let digest = store
            .put_bytes("sample", invalid.as_slice().into())
            .await
            .unwrap();
        for (mime, sha) in [
            ("video/mp4", digest.as_str()),
            ("application/pdf", &digest),
            ("image/png", "wrong"),
        ] {
            assert!(
                thumbnail(&store, "sample", mime, invalid.len() as i64, sha)
                    .await
                    .is_err()
            );
        }
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
