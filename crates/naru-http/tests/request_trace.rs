use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use axum::{body::Body, http::Request};
use naru_http::{AppState, build_router};
use tower::ServiceExt;
use tracing_subscriber::fmt::format::FmtSpan;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn debug_traces_only_contain_route_templates() {
    let capture = Capture::default();
    let writer = capture.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_span_events(FmtSpan::NEW)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let app = build_router(AppState::default());
    let marker = uuid::Uuid::new_v4().to_string();
    for suffix in ["", "/view", "/download", "/unmatched"] {
        let req = Request::builder()
            .uri(format!("/api/v1/public/links/{marker}{suffix}?q={marker}"))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap();
    }
    let bytes = capture.0.lock().unwrap();
    let log = std::str::from_utf8(&bytes).unwrap();
    assert!(log.contains("/api/v1/public/links/{linkKey}/view"));
    assert!(log.contains("/api/v1/public/links/{linkKey}/download"));
    assert!(!log.contains(&marker));
}
