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
            render_image(reader).map(ScreenPreview::ImageWebp)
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
        render_image(ImageReader::new(Cursor::new(data)))
    })
    .await
    .map_err(|_| unavailable())?
}

fn render_image(reader: ImageReader<impl BufRead + Seek>) -> Result<Vec<u8>, DomainError> {
    // 확장자나 업로드 시 지정한 MIME이 아닌 실제 바이트로 디코더를 선택한다.
    let mut reader = reader.with_guessed_format().map_err(|_| unavailable())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| unavailable())?;
    let thumbnail = image.thumbnail(MAX_SIDE.min(image.width()), MAX_SIDE.min(image.height()));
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
    let png = poppler(pdf_command(page).arg(path), None, MAX_PNG_BYTES).await?;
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
        let info = poppler(Command::new("pdfinfo").arg("-"), Some(&data), 64 * 1024).await?;
        let pages = String::from_utf8_lossy(&info)
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("Pages:"))
            .and_then(|n| n.trim().parse::<i32>().ok())
            .filter(|&count| count >= page)
            .ok_or_else(unavailable)?;
        let png = poppler(pdf_command(page).arg("-"), Some(&data), MAX_PNG_BYTES).await?;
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

fn pdf_command(page: i32) -> Command {
    let number = page.to_string();
    let mut command = Command::new("pdftoppm");
    command.args([
        "-f",
        &number,
        "-l",
        &number,
        "-singlefile",
        "-scale-to",
        &MAX_SIDE.to_string(),
        "-png",
    ]);
    command
}

async fn poppler(
    command: &mut Command,
    input: Option<&[u8]>,
    limit: u64,
) -> Result<Vec<u8>, DomainError> {
    let mut child = command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| DomainError::Internal("PDF 변환기 실행 실패".into()))?;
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
