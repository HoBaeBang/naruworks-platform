use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderValue, Request, StatusCode, header};
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{Value, json};
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

use naru_adapters::identity::google::InMemoryOAuthTxStore;
use naru_adapters::persistence::account_repo::PgAccountRepository;
use naru_adapters::persistence::auth_repo::PgAuthRepository;
use naru_adapters::persistence::catalog_repo::PgCatalogRepository;
use naru_adapters::persistence::drive_repo::PgDriveRepository;
use naru_adapters::persistence::{create_pg_pool, run_migrations};
use naru_adapters::storage::local::LocalObjectStore;
use naru_core::application::account_service::AccountService;
use naru_core::application::auth_service::AuthService;
use naru_core::application::catalog_service::CatalogService;
use naru_core::application::drive_service::DriveService;
use naru_core::application::ports::{Clock, GoogleOidcClient};
use naru_core::domain::auth::GoogleOidcIdentity;
use naru_core::domain::error::DomainError;
use naru_http::{AppState, build_router};

struct FixedClock(Mutex<DateTime<Utc>>);

impl FixedClock {
    fn new(now: DateTime<Utc>) -> Self {
        Self(Mutex::new(now))
    }

    fn set(&self, now: DateTime<Utc>) {
        *self.0.lock().unwrap() = now;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

struct FakeGoogleOidcClient {
    identities: Mutex<HashMap<String, GoogleOidcIdentity>>,
}

impl FakeGoogleOidcClient {
    fn new() -> Self {
        Self {
            identities: Mutex::new(HashMap::new()),
        }
    }

    fn register_code(&self, code: &str, identity: GoogleOidcIdentity) {
        self.identities
            .lock()
            .unwrap()
            .insert(code.to_string(), identity);
    }
}

#[async_trait]
impl GoogleOidcClient for FakeGoogleOidcClient {
    fn build_authorize_url(
        &self,
        state: &str,
        nonce: &str,
        pkce_challenge: &str,
    ) -> Result<String, DomainError> {
        Ok(format!(
            "https://accounts.google.com/o/oauth2/v2/auth?state={state}&nonce={nonce}&code_challenge={pkce_challenge}"
        ))
    }

    async fn exchange_code_and_verify(
        &self,
        code: &str,
        _pkce_verifier: &str,
        _expected_nonce: &str,
    ) -> Result<GoogleOidcIdentity, DomainError> {
        self.identities
            .lock()
            .unwrap()
            .get(code)
            .cloned()
            .ok_or_else(|| DomainError::Unauthorized {
                code: "GOOGLE_TOKEN_EXCHANGE_FAILED",
                message: "알 수 없는 테스트 코드입니다.".to_string(),
            })
    }
}

fn extract_cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for val in headers.get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str()
            && let Some(rest) = s.strip_prefix(&prefix)
        {
            return Some(rest.split(';').next().unwrap_or("").to_string());
        }
    }
    None
}

async fn login_and_get_session_csrf(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: GoogleOidcIdentity,
) -> (String, String) {
    let start_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/google/start")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start_resp.status(), StatusCode::SEE_OTHER);

    let tx_cookie =
        extract_cookie_value(start_resp.headers(), "naru_oauth_tx").expect("oauth tx cookie");
    let auth_url = Url::parse(
        start_resp
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let state = auth_url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.to_string())
        .unwrap();

    let code = format!("code-{}", Uuid::new_v4());
    fake_google.register_code(&code, identity);

    let cb_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/auth/google/callback?code={code}&state={state}"
                ))
                .header(header::COOKIE, format!("naru_oauth_tx={tx_cookie}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb_resp.status(), StatusCode::SEE_OTHER);
    let session_cookie =
        extract_cookie_value(cb_resp.headers(), "naru_session").expect("naru_session cookie");

    let sess_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/session")
                .header(header::COOKIE, format!("naru_session={session_cookie}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sess_resp.status(), StatusCode::OK);
    let csrf = sess_resp
        .headers()
        .get("x-csrf-token")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    (session_cookie, csrf)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 10 * 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn build_multipart_body(boundary: &str, parts: &[MultipartPart<'_>]) -> Vec<u8> {
    let mut body = Vec::new();
    for part in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match part {
            MultipartPart::Text { name, value } => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                );
                body.extend_from_slice(value.as_bytes());
                body.extend_from_slice(b"\r\n");
            }
            MultipartPart::File {
                name,
                filename,
                content_type,
                data,
            } => {
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
                body.extend_from_slice(data);
                body.extend_from_slice(b"\r\n");
            }
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

enum MultipartPart<'a> {
    Text {
        name: &'a str,
        value: &'a str,
    },
    File {
        name: &'a str,
        filename: &'a str,
        content_type: &'a str,
        data: &'a [u8],
    },
}

fn drive_app(
    pool: &sqlx::PgPool,
    object_store: Arc<LocalObjectStore>,
    clock: Arc<FixedClock>,
    fake_google: Arc<FakeGoogleOidcClient>,
    limit: Option<u64>,
) -> Router {
    let auth_service = Arc::new(AuthService::new(
        Arc::new(PgAuthRepository::new(pool.clone())),
        fake_google,
        Arc::new(InMemoryOAuthTxStore::new()),
        clock.clone(),
        "slice2-test-csrf-secret".to_string(),
        vec![],
    ));
    let account_service = Arc::new(AccountService::new(
        Arc::new(PgAccountRepository::new(pool.clone())),
        clock.clone(),
    ));
    let catalog_service = Arc::new(CatalogService::new(Arc::new(PgCatalogRepository::new(
        pool.clone(),
    ))));
    let repo = Arc::new(PgDriveRepository::new(pool.clone()));
    let drive_service = Arc::new(match limit {
        Some(bytes) => DriveService::with_max_upload_bytes(repo, object_store, clock, bytes),
        None => DriveService::new(repo, object_store, clock),
    });

    build_router(AppState {
        db_pool: Some(pool.clone()),
        auth_service: Some(auth_service),
        account_service: Some(account_service),
        catalog_service: Some(catalog_service),
        drive_service: Some(drive_service),
        docs_repo: None,
        sharing_service: None,
        admin_service: None,
        cookie_secure: false,
    })
}

#[tokio::test]
#[ignore = "독립 PostgreSQL과 2 GiB 이상 여유 공간 필요"]
async fn drive_upload_boundaries() {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    let url = std::env::var("DATABASE_URL").expect("별도 테스트 DB 필요");
    let pool = create_pg_pool(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let root = std::env::temp_dir().join(format!("naru-boundary-{}", Uuid::new_v4()));
    let fake_google = Arc::new(FakeGoogleOidcClient::new());
    let app = drive_app(
        &pool,
        Arc::new(LocalObjectStore::new(&root)),
        Arc::new(FixedClock::new(Utc::now())),
        fake_google.clone(),
        None,
    );
    let subject = Uuid::new_v4().to_string();
    let (session, csrf) = login_and_get_session_csrf(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: subject.clone(),
            email: [subject.as_str(), "example.invalid"].join("@"),
            email_verified: true,
            name: "전송검사".into(),
            photo_url: None,
        },
    )
    .await;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(axum::serve(listener, app).into_future());

    // 클라이언트 메모리는 측정에서 제외한다. 세션 정보는 표준 입력으로만 전달한다.
    let mut child = tokio::process::Command::new("python3")
        .args(["-I", "tests/drive/boundaries.py"])
        .env_remove("DATABASE_URL")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let config = json!([port, root, session, csrf]);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(config.to_string().as_bytes())
        .await
        .unwrap();
    let status = child.wait().await.unwrap();
    server.abort();
    sqlx::query("DELETE FROM members WHERE google_subject = $1")
        .bind(subject)
        .execute(&pool)
        .await
        .unwrap();
    if root.exists() {
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
    assert!(status.success(), "실제 업로드 경계 검증 실패");
}

#[tokio::test]
async fn slice2_drive_and_trash_e2e_flow() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set; skipping slice2 PG E2E test");
        return;
    };

    let pool = create_pg_pool(&database_url).await.expect("connect pg");
    run_migrations(&pool).await.expect("run migrations");

    let storage_root: PathBuf =
        std::env::temp_dir().join(format!("naru-slice2-e2e-{}", Uuid::new_v4()));
    let object_store = Arc::new(LocalObjectStore::new(&storage_root));

    // KST 2026-12-08 09:00:00 (= UTC 2026-12-08 00:00:00)
    let base_now = Utc.with_ymd_and_hms(2026, 12, 8, 0, 0, 0).unwrap();
    let clock = Arc::new(FixedClock::new(base_now));
    let fake_google = Arc::new(FakeGoogleOidcClient::new());

    let app = drive_app(
        &pool,
        object_store,
        clock.clone(),
        fake_google.clone(),
        Some(2048),
    );

    let sub_a = format!("drive-a-{}", Uuid::new_v4());
    let email_a = format!("drive-a-{}@example.com", Uuid::new_v4());
    let (sess_a, csrf_a) = login_and_get_session_csrf(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: sub_a.clone(),
            email: email_a.clone(),
            email_verified: true,
            name: "드라이브유저A".to_string(),
            photo_url: None,
        },
    )
    .await;

    let sub_b = format!("drive-b-{}", Uuid::new_v4());
    let email_b = format!("drive-b-{}@example.com", Uuid::new_v4());
    let (sess_b, csrf_b) = login_and_get_session_csrf(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: sub_b.clone(),
            email: email_b.clone(),
            email_verified: true,
            name: "드라이브유저B".to_string(),
            photo_url: None,
        },
    )
    .await;

    // 1. CSRF 누락 거부 검증
    let no_csrf_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": "실패폴더"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_csrf_resp.status(), StatusCode::FORBIDDEN);

    // 2. 폴더 CRUD, 브레드크럼, 중복 차단, 순환 이동 차단, 루트 이동(parentId: null)
    let f_proj = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": "프로젝트"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(f_proj.status(), StatusCode::CREATED);
    let proj_json = read_json(f_proj).await;
    let proj_id = proj_json["id"].as_str().unwrap().to_string();

    // 동일 위치 중복 -> 409
    let dup_folder = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": "프로젝트"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_folder.status(), StatusCode::CONFLICT);

    // 하위 폴더 디자인 -> 시안 생성
    let f_design = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"parentId": proj_id, "name": "디자인"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(f_design.status(), StatusCode::CREATED);
    let design_id = read_json(f_design).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let f_draft = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"parentId": design_id, "name": "시안"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(f_draft.status(), StatusCode::CREATED);
    let draft_id = read_json(f_draft).await["id"].as_str().unwrap().to_string();

    // 브레드크럼 확인
    let list_draft = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/items?parentId={draft_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_draft.status(), StatusCode::OK);
    let list_draft_json = read_json(list_draft).await;
    let crumbs: Vec<&str> = list_draft_json["breadcrumbs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(crumbs, vec!["프로젝트", "디자인", "시안"]);

    // 자기 하위 이동 차단 -> 422
    let cycle_move = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/drive/folders/{proj_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"parentId": draft_id}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cycle_move.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 이름 변경 + 루트로 이동(parentId: null)
    let move_root = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/drive/folders/{draft_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"name": "최종시안", "parentId": null}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(move_root.status(), StatusCode::OK);
    let moved_json = read_json(move_root).await;
    assert_eq!(moved_json["name"], "최종시안");
    assert!(moved_json["parentId"].is_null());

    // 3. 단일 파일 업로드, 0B/한도초과 차단, 충돌 자동 넘버링, 다운로드, 썸네일 잡 확인
    let boundary = "----NaruBoundarySingle";
    let file_bytes = b"hello naru drive!";
    let mp_ok = build_multipart_body(
        boundary,
        &[MultipartPart::File {
            name: "file",
            filename: "보고서.txt",
            content_type: "text/plain; charset=utf-8",
            data: file_bytes,
        }],
    );

    let up1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/uploads/file?parentId={design_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_ok.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up1.status(), StatusCode::CREATED);
    let up1_json = read_json(up1).await;
    let file1_id = up1_json["id"].as_str().unwrap().to_string();
    assert_eq!(up1_json["name"], "보고서.txt");
    assert_eq!(up1_json["sizeBytes"], file_bytes.len() as i64);
    assert_eq!(up1_json["thumbnailStatus"], "pending");

    // background_jobs에 썸네일 생성 잡이 등록되었는지 DB 직접 확인
    let thumb_jobs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM background_jobs WHERE job_type = 'generate_thumbnail' AND payload->>'fileId' = $1",
    )
    .bind(&file1_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(thumb_jobs, 1);

    // 같은 이름으로 재업로드 -> 자동 넘버링 (1), (2)
    let up2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/uploads/file?parentId={design_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_ok.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up2.status(), StatusCode::CREATED);
    assert_eq!(read_json(up2).await["name"], "보고서 (1).txt");

    let up3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/uploads/file?parentId={design_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_ok))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up3.status(), StatusCode::CREATED);
    assert_eq!(read_json(up3).await["name"], "보고서 (2).txt");

    // 0바이트 파일 거부 -> 422
    let mp_empty = build_multipart_body(
        boundary,
        &[MultipartPart::File {
            name: "file",
            filename: "empty.txt",
            content_type: "text/plain",
            data: b"",
        }],
    );
    let up_empty = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/file")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_empty))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_empty.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 한도 초과(2049 B > 2048 B) 거부 -> 413 + 임시 파일 잔여 없음
    let big_data = vec![b'X'; 2049];
    let mp_big = build_multipart_body(
        boundary,
        &[MultipartPart::File {
            name: "file",
            filename: "too_big.bin",
            content_type: "application/octet-stream",
            data: &big_data,
        }],
    );
    let up_big = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/file")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_big))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_big.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let mut tmp_entries = tokio::fs::read_dir(storage_root.join(".tmp"))
        .await
        .unwrap();
    assert!(
        tmp_entries.next_entry().await.unwrap().is_none(),
        "failed upload must not leave temp files"
    );

    // 스트리밍 다운로드 + 한글 파일명 Content-Disposition 확인
    let dl1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file1_id}/download"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl1.status(), StatusCode::OK);
    assert_eq!(
        dl1.headers().get(header::CACHE_CONTROL),
        Some(&HeaderValue::from_static("no-store"))
    );
    assert_eq!(
        dl1.headers().get(header::CONTENT_LENGTH).unwrap(),
        &file_bytes.len().to_string()
    );
    let cd = dl1
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cd.contains("attachment;"));
    assert!(cd.contains("filename*=UTF-8''"));
    let dl_body = to_bytes(dl1.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(dl_body.as_ref(), file_bytes);

    // 4. 폴더 통째 업로드 (초과·0B 파일만 제외, 하위 계층 보존, 루트 충돌 시 (1) 자동 부여)
    let folder_boundary = "----NaruBoundaryFolder";
    let mp_folder = build_multipart_body(
        folder_boundary,
        &[
            MultipartPart::Text {
                name: "relativePath",
                value: "업로드묶음/oversized.bin",
            },
            MultipartPart::File {
                name: "files",
                filename: "oversized.bin",
                content_type: "application/octet-stream",
                data: &big_data,
            },
            MultipartPart::Text {
                name: "relativePath",
                value: "업로드묶음/empty.txt",
            },
            MultipartPart::File {
                name: "files",
                filename: "empty.txt",
                content_type: "text/plain",
                data: b"",
            },
            MultipartPart::Text {
                name: "relativePath",
                value: "업로드묶음/readme.md",
            },
            MultipartPart::File {
                name: "files",
                filename: "readme.md",
                content_type: "text/markdown",
                data: b"# hello",
            },
            MultipartPart::File {
                name: "files",
                filename: "업로드묶음/sub/deep/note.txt",
                content_type: "text/plain",
                data: b"nested content",
            },
        ],
    );
    let folder_up1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/folder")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={folder_boundary}"),
                )
                .body(Body::from(mp_folder.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(folder_up1.status(), StatusCode::CREATED);
    let folder_up1_json = read_json(folder_up1).await;
    assert_eq!(folder_up1_json["rootFolder"]["name"], "업로드묶음");
    assert_eq!(folder_up1_json["uploadedCount"], 2);
    let skipped = folder_up1_json["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2);
    assert_eq!(skipped[0]["reason"], "FILE_TOO_LARGE");
    assert_eq!(skipped[1]["reason"], "EMPTY_FILE");

    // 하위 계층(업로드묶음 -> sub -> deep -> note.txt) 확인
    let root_bundle_id = folder_up1_json["rootFolder"]["id"].as_str().unwrap();
    let list_bundle = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/items?parentId={root_bundle_id}"))
                    .header(header::COOKIE, format!("naru_session={sess_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let sub_id = list_bundle["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "sub" && i["kind"] == "folder")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let list_sub = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/items?parentId={sub_id}"))
                    .header(header::COOKIE, format!("naru_session={sess_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let deep_id = list_sub["items"][0]["id"].as_str().unwrap().to_string();
    let list_deep = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/items?parentId={deep_id}"))
                    .header(header::COOKIE, format!("naru_session={sess_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list_deep["items"][0]["name"], "note.txt");

    // 동일 폴더명 재업로드 -> 루트 폴더 자동 넘버링 `업로드묶음 (1)`
    let folder_up2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/folder")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={folder_boundary}"),
                )
                .body(Body::from(mp_folder))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(folder_up2.status(), StatusCode::CREATED);
    assert_eq!(
        read_json(folder_up2).await["rootFolder"]["name"],
        "업로드묶음 (1)"
    );

    // 5. Cloudflare 분할 업로드 예외(DEC-122): 시작 -> 파트 1·2 -> 완료 + 취소 세션 정리
    let start_sess = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/sessions")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "chunked.bin",
                        "mimeType": "application/octet-stream",
                        "expectedSizeBytes": 1500
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start_sess.status(), StatusCode::CREATED);
    let upload_id = read_json(start_sess).await["uploadId"]
        .as_str()
        .unwrap()
        .to_string();

    // 파트 업로드 전에는 드라이브 목록에 미노출
    let part1_data = vec![b'A'; 800];
    let part2_data = vec![b'B'; 700];
    let p1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/v1/drive/uploads/sessions/{upload_id}/parts/1"
                ))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::from(part1_data.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p1.status(), StatusCode::OK);

    let p2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/v1/drive/uploads/sessions/{upload_id}/parts/2"
                ))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::from(part2_data.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p2.status(), StatusCode::OK);

    let root_before_complete = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/drive/items")
                    .header(header::COOKIE, format!("naru_session={sess_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        !root_before_complete["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"] == "chunked.bin"),
        "incomplete upload session must not appear in drive listing"
    );

    let complete_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/drive/uploads/sessions/{upload_id}/complete"
                ))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(complete_resp.status(), StatusCode::CREATED);
    let chunked_item = read_json(complete_resp).await;
    let chunked_file_id = chunked_item["id"].as_str().unwrap().to_string();
    assert_eq!(chunked_item["sizeBytes"], 1500);
    assert!(
        !storage_root.join(".uploads").join(&upload_id).exists(),
        "upload parts directory must be cleaned after complete"
    );

    let dl_chunked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{chunked_file_id}/download"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_chunked.status(), StatusCode::OK);
    let dl_chunked_bytes = to_bytes(dl_chunked.into_body(), 1024 * 1024).await.unwrap();
    let mut expected_chunked = part1_data;
    expected_chunked.extend_from_slice(&part2_data);
    assert_eq!(dl_chunked_bytes.as_ref(), expected_chunked.as_slice());

    // 중단/취소 세션 정리 검증
    let abort_sess = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/sessions")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": "cancelled.bin"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let abort_id = read_json(abort_sess).await["uploadId"]
        .as_str()
        .unwrap()
        .to_string();
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/uploads/sessions/{abort_id}/parts/1"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::from(vec![b'Z'; 100]))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(storage_root.join(".uploads").join(&abort_id).exists());

    let del_sess = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/drive/uploads/sessions/{abort_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_sess.status(), StatusCode::NO_CONTENT);
    assert!(
        !storage_root.join(".uploads").join(&abort_id).exists(),
        "aborted upload parts directory must be cleaned"
    );

    let request = |method: &str, path: &str, body: Body| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(format!("/api/v1/drive/{path}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(body)
                .unwrap(),
        )
    };
    let create_part = |name: &'static str, part: i32, size: i64| async move {
        let start = request(
            "POST",
            "uploads/sessions",
            Body::from(
                json!({
                    "name": name, "expectedSizeBytes": size
                })
                .to_string(),
            ),
        )
        .await
        .unwrap();
        assert_eq!(start.status(), StatusCode::CREATED);
        let id = read_json(start).await["uploadId"]
            .as_str()
            .unwrap()
            .to_owned();
        let path = format!("uploads/sessions/{id}");
        let put = request("PUT", &format!("{path}/parts/{part}"), Body::from("x"))
            .await
            .unwrap();
        assert_eq!(put.status(), StatusCode::OK);
        (id, path)
    };
    // 중복 완료·완료 직후 취소가 한 세션에서 파일 또는 상태를 다시 만들지 않는다.
    let (id, path) = create_part("once.bin", 1, 1).await;
    let complete = format!("{path}/complete");
    let (first, second) = tokio::join!(
        request("POST", &complete, Body::empty()),
        request("POST", &complete, Body::empty()),
    );
    let mut statuses = [first.unwrap().status(), second.unwrap().status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    let late_cancel = request("DELETE", &path, Body::empty()).await.unwrap();
    assert_eq!(late_cancel.status(), StatusCode::CONFLICT);
    assert!(!storage_root.join(".uploads").join(id).exists());

    let (id, path) = create_part("race.bin", 1, 1).await;
    let complete = format!("{path}/complete");
    let (finish, cancel) = tokio::join!(
        request("POST", &complete, Body::empty()),
        request("DELETE", &path, Body::empty()),
    );
    let finished = finish.unwrap().status();
    let cancelled = cancel.unwrap().status();
    if cancelled == StatusCode::NO_CONTENT {
        assert!(matches!(
            finished,
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY
        ));
    } else {
        assert_eq!(
            (finished, cancelled),
            (StatusCode::CREATED, StatusCode::CONFLICT)
        );
    }
    assert!(!storage_root.join(".uploads").join(id).exists());
    let list = read_json(request("GET", "items", Body::empty()).await.unwrap()).await;
    let count = |prefix: &str| {
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["name"].as_str().unwrap().starts_with(prefix))
            .count()
    };
    assert_eq!(count("once"), 1);
    assert_eq!(count("race"), usize::from(finished == StatusCode::CREATED));

    // 조립이 끝나 세션 잠금을 기다리는 동안 파트 기록이 바뀐 경우를 재현한다.
    let (id, path) = create_part("partial.bin", 1, 1).await;
    let mut tx = pool.begin().await.unwrap();
    let upload_uuid = Uuid::parse_str(&id).unwrap();
    sqlx::query("SELECT id FROM upload_sessions WHERE id = $1 FOR UPDATE")
        .bind(upload_uuid)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let change_part = async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))"
            ).fetch_one(&mut *tx).await.unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        sqlx::query("UPDATE upload_parts SET sha256 = repeat('0', 64) WHERE upload_id = $1")
            .bind(upload_uuid)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let complete = format!("{path}/complete");
    let (finish, ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(request("POST", &complete, Body::empty()), change_part)
    })
    .await
    .unwrap();
    let finish = finish.unwrap();
    assert_eq!(finish.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read_json(finish).await["code"], "UPLOAD_PART_MISMATCH");
    assert!(!storage_root.join(".uploads").join(id).exists());

    // 신고 크기, 번호, 저장소의 실제 크기·해시 중 하나라도 다르면 파일을 확정하지 않는다.
    for (part, size, replacement, code) in [
        (1, 2, None, "UPLOAD_SIZE_MISMATCH"),
        (2, 1, None, "MISSING_UPLOAD_PART"),
        (1, 1, Some("xx"), "UPLOAD_SIZE_MISMATCH"),
        (1, 1, Some("y"), "UPLOAD_PART_MISMATCH"),
    ] {
        let (id, path) = create_part("partial.bin", part, size).await;
        if let Some(data) = replacement {
            tokio::fs::write(
                storage_root.join(".uploads").join(&id).join("part-00001"),
                data,
            )
            .await
            .unwrap();
        }
        let finish = request("POST", &format!("{path}/complete"), Body::empty())
            .await
            .unwrap();
        assert_eq!(finish.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(read_json(finish).await["code"], code);
        assert!(!storage_root.join(".uploads").join(&id).exists());
        assert!(
            tokio::fs::read_dir(storage_root.join(".tmp"))
                .await
                .unwrap()
                .next_entry()
                .await
                .unwrap()
                .is_none()
        );
        let list = request("GET", "items", Body::empty()).await.unwrap();
        assert_eq!(list.status(), StatusCode::OK);
        assert!(
            read_json(list).await["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["name"] != "partial.bin")
        );
        let retry = request("POST", &format!("{path}/complete"), Body::empty())
            .await
            .unwrap();
        assert_eq!(retry.status(), StatusCode::CONFLICT);
    }

    // 6. 휴지통 이동, 남은 일수(30일)·원래 위치, 다운로드 차단, 복원 및 원폴더 소멸 시 루트 복원(DEC-129)
    let trash_file1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/drive/items/{file1_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trash_file1.status(), StatusCode::NO_CONTENT);

    // 휴지통 항목은 다운로드 차단 (404)
    let dl_trashed = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file1_id}/download"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_trashed.status(), StatusCode::NOT_FOUND);

    // 휴지통 목록 확인: remainingCalendarDays == 30, originalPath == "/프로젝트/디자인"
    let trash_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/drive/trash")
                    .header(header::COOKIE, format!("naru_session={sess_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let trashed_entry = trash_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == file1_id)
        .expect("file1 in trash");
    assert_eq!(trashed_entry["remainingCalendarDays"], 30);
    assert_eq!(trashed_entry["originalPath"], "/프로젝트/디자인");

    // 루트에 충돌 이름 `보고서.txt` 먼저 업로드해 두고, 원래 부모 폴더 `디자인`까지 휴지통으로 이동
    let mp_root_conflict = build_multipart_body(
        boundary,
        &[MultipartPart::File {
            name: "file",
            filename: "보고서.txt",
            content_type: "text/plain",
            data: b"root version",
        }],
    );
    let root_conflict_up = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/uploads/file")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_root_conflict))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(root_conflict_up.status(), StatusCode::CREATED);

    let trash_design = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/drive/items/{design_id}"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trash_design.status(), StatusCode::NO_CONTENT);

    // 원폴더(`디자인`)가 휴지통에 있는 상태에서 `보고서.txt` 복원 -> 루트(parentId: null) + 자동 넘버링 `보고서 (1).txt`
    let restore_file1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/trash/{file1_id}/restore"))
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore_file1.status(), StatusCode::OK);
    let restored_json = read_json(restore_file1).await;
    assert!(restored_json["parentId"].is_null());
    assert_eq!(restored_json["name"], "보고서 (1).txt");

    // 7. 타 사용자(User B) 격리 검증 (404)
    let b_list_a = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/items?parentId={proj_id}"))
                .header(header::COOKIE, format!("naru_session={sess_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(b_list_a.status(), StatusCode::NOT_FOUND);

    let b_dl_a = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file1_id}/download"))
                .header(header::COOKIE, format!("naru_session={sess_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(b_dl_a.status(), StatusCode::NOT_FOUND);

    let b_trash_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/drive/items/{file1_id}"))
                .header(header::COOKIE, format!("naru_session={sess_b}"))
                .header("x-csrf-token", &csrf_b)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(b_trash_a.status(), StatusCode::NOT_FOUND);

    let b_restore_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/trash/{design_id}/restore"))
                .header(header::COOKIE, format!("naru_session={sess_b}"))
                .header("x-csrf-token", &csrf_b)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(b_restore_a.status(), StatusCode::NOT_FOUND);

    // 8. Asia/Seoul 자정 경계 30일 경과 시 휴지통 만료 검증
    // 유휴 세션 만료(7일)을 피하기 위해 새 세션 로그인 후 시계를 30일 경과 시점으로 이동해 검증
    let expired_now = base_now + Duration::days(30);
    clock.set(expired_now);
    let (sess_a2, csrf_a2) = login_and_get_session_csrf(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: sub_a.clone(),
            email: email_a.clone(),
            email_verified: true,
            name: "드라이브유저A".to_string(),
            photo_url: None,
        },
    )
    .await;

    let trash_after_30d = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/drive/trash")
                    .header(header::COOKIE, format!("naru_session={sess_a2}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        trash_after_30d["items"].as_array().unwrap().is_empty(),
        "expired trash items must not appear after 30 KST days"
    );

    let restore_expired = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/trash/{design_id}/restore"))
                .header(header::COOKIE, format!("naru_session={sess_a2}"))
                .header("x-csrf-token", &csrf_a2)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore_expired.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        read_json(restore_expired).await["code"],
        "TRASH_ITEM_EXPIRED"
    );

    // 테스트 데이터 및 임시 스토리지 정리
    sqlx::query("DELETE FROM background_jobs WHERE job_type = 'generate_thumbnail' AND payload->>'fileId' = $1")
        .bind(&file1_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM members WHERE google_subject IN ($1, $2)")
        .bind(&sub_a)
        .bind(&sub_b)
        .execute(&pool)
        .await
        .ok();
    let _ = tokio::fs::remove_dir_all(&storage_root).await;
}
