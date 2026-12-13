use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderValue, Request, StatusCode, header};
use chrono::{DateTime, TimeZone, Utc};
use futures_util::FutureExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

use naru_adapters::identity::google::InMemoryOAuthTxStore;
use naru_adapters::persistence::account_repo::PgAccountRepository;
use naru_adapters::persistence::admin_repo::PgAdminRepository;
use naru_adapters::persistence::auth_repo::PgAuthRepository;
use naru_adapters::persistence::catalog_repo::PgCatalogRepository;
use naru_adapters::persistence::drive_repo::PgDriveRepository;
use naru_adapters::persistence::sharing_repo::PgSharingRepository;
use naru_adapters::persistence::{create_pg_pool, run_migrations};
use naru_adapters::storage::local::LocalObjectStore;
use naru_core::application::account_service::AccountService;
use naru_core::application::admin_service::AdminService;
use naru_core::application::auth_service::AuthService;
use naru_core::application::catalog_service::CatalogService;
use naru_core::application::drive_service::DriveService;
use naru_core::application::ports::{Clock, GoogleOidcClient};
use naru_core::application::sharing_service::SharingService;
use naru_core::domain::auth::GoogleOidcIdentity;
use naru_core::domain::error::DomainError;
use naru_http::{AppState, build_router};

#[path = "slice3/preview.rs"]
mod preview;
#[path = "slice3/thumbnail_latency.rs"]
mod thumbnail_latency;

struct FixedClock(Mutex<DateTime<Utc>>);

impl FixedClock {
    fn new(now: DateTime<Utc>) -> Self {
        Self(Mutex::new(now))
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

async fn login_and_get_session(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: GoogleOidcIdentity,
) -> (String, String, String) {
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

    let tx_cookie = extract_cookie_value(start_resp.headers(), "naru_oauth_tx").unwrap();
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
    let session_cookie = extract_cookie_value(cb_resp.headers(), "naru_session").unwrap();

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
    let sess_json = read_json(sess_resp).await;
    let member_id = sess_json["memberId"].as_str().unwrap().to_string();

    (session_cookie, csrf, member_id)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 10 * 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn build_single_file_multipart(
    boundary: &str,
    filename: &str,
    content_type: &str,
    data: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[tokio::test]
async fn slice3_sharing_public_links_and_admin_e2e_flow() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set; skipping slice3 PG E2E test");
        return;
    };

    isolated_sharing(&database_url, sharing_flow).await;
}

struct SharingFixture {
    pool: sqlx::PgPool,
    storage_root: PathBuf,
    object_store: Arc<LocalObjectStore>,
    app: Router,
    fake_google: Arc<FakeGoogleOidcClient>,
    admin_email: String,
    base_now: DateTime<Utc>,
}

async fn isolated_sharing(database_url: &str, test: impl AsyncFnOnce(SharingFixture)) {
    // 워커가 테스트 밖의 대기 작업을 선점하지 않도록 별도 스키마에 격리한다.
    let control = create_pg_pool(database_url).await.expect("connect pg");
    let schema = format!("sharing_test_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(&control)
        .await
        .unwrap();
    let options = database_url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", schema.as_str())]);
    let pool = sqlx::PgPool::connect_with(options).await.unwrap();
    run_migrations(&pool).await.expect("run migrations");

    let storage_root: PathBuf =
        std::env::temp_dir().join(format!("naru-slice3-e2e-{}", Uuid::new_v4()));
    let object_store = Arc::new(LocalObjectStore::new(&storage_root));

    let base_now = Utc.with_ymd_and_hms(2026, 12, 8, 3, 0, 0).unwrap();
    let clock = Arc::new(FixedClock::new(base_now));
    let fake_google = Arc::new(FakeGoogleOidcClient::new());

    let admin_email = format!("s3-admin-{}@example.com", Uuid::new_v4());
    let auth_service = Arc::new(AuthService::new(
        Arc::new(PgAuthRepository::new(pool.clone())),
        fake_google.clone(),
        Arc::new(InMemoryOAuthTxStore::new()),
        clock.clone(),
        "slice3-test-csrf-secret".to_string(),
        vec![admin_email.clone()],
    ));
    let account_service = Arc::new(AccountService::new(
        Arc::new(PgAccountRepository::new(pool.clone())),
        clock.clone(),
    ));
    let catalog_service = Arc::new(CatalogService::new(Arc::new(PgCatalogRepository::new(
        pool.clone(),
    ))));
    let drive_service = Arc::new(DriveService::new(
        Arc::new(PgDriveRepository::new(pool.clone())),
        object_store.clone(),
        clock.clone(),
    ));
    let sharing_service = Arc::new(SharingService::new(
        Arc::new(PgSharingRepository::new(pool.clone())),
        object_store.clone(),
        clock.clone(),
        "slice3-test-link-secret".to_string(),
    ));
    let admin_service = Arc::new(AdminService::new(
        Arc::new(PgAdminRepository::new(pool.clone())),
        clock.clone(),
    ));

    let app = build_router(AppState {
        db_pool: Some(pool.clone()),
        auth_service: Some(auth_service),
        account_service: Some(account_service),
        catalog_service: Some(catalog_service),
        drive_service: Some(drive_service),
        docs_repo: None,
        sharing_service: Some(sharing_service),
        admin_service: Some(admin_service),
        cookie_secure: false,
    });

    let result = std::panic::AssertUnwindSafe(test(SharingFixture {
        pool: pool.clone(),
        storage_root: storage_root.clone(),
        object_store,
        app,
        fake_google,
        admin_email,
        base_now,
    }))
    .catch_unwind()
    .await;
    let _ = tokio::fs::remove_dir_all(&storage_root).await;
    pool.close().await;
    sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
        .execute(&control)
        .await
        .unwrap();
    if let Err(cause) = result {
        std::panic::resume_unwind(cause);
    }
}

async fn sharing_flow(fixture: SharingFixture) {
    let SharingFixture {
        pool,
        storage_root,
        object_store,
        app,
        fake_google,
        admin_email,
        base_now,
    } = fixture;
    let admin_sub = format!("s3-admin-{}", Uuid::new_v4());
    let owner_sub = format!("s3-owner-{}", Uuid::new_v4());
    let owner_email = format!("s3-owner-{}@example.com", Uuid::new_v4());
    let guest_sub = format!("s3-guest-{}", Uuid::new_v4());
    let guest_email = format!("s3-guest-{}@example.com", Uuid::new_v4());

    let (sess_admin, csrf_admin, admin_id) = login_and_get_session(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: admin_sub.clone(),
            email: admin_email.clone(),
            email_verified: true,
            name: "운영관리자".to_string(),
            photo_url: None,
        },
    )
    .await;

    let (sess_owner, csrf_owner, owner_id) = login_and_get_session(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: owner_sub.clone(),
            email: owner_email.clone(),
            email_verified: true,
            name: "파일소유자".to_string(),
            photo_url: None,
        },
    )
    .await;

    let (sess_guest, csrf_guest, guest_id) = login_and_get_session(
        &app,
        &fake_google,
        GoogleOidcIdentity {
            subject: guest_sub.clone(),
            email: guest_email.clone(),
            email_verified: true,
            name: "협업수신자".to_string(),
            photo_url: None,
        },
    )
    .await;

    // 1. 소유자가 폴더와 텍스트 파일(`회의록.md`) 업로드
    let folder_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/drive/folders")
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": "팀회의"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(folder_resp.status(), StatusCode::CREATED);
    let folder_id = read_json(folder_resp).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let boundary = "----NaruS3Boundary";
    let mp = build_single_file_multipart(boundary, "회의록.md", "text/markdown", b"# v1 initial");
    let up_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/uploads/file?parentId={folder_id}"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_resp.status(), StatusCode::CREATED);
    let file_id = read_json(up_resp).await["id"].as_str().unwrap().to_string();

    // 2. 회원 공유 이메일 완전 일치 조회(대소문자 무시, 부분/본인 거부)
    let bad_email = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/drive/files/{file_id}/share-recipient-lookup"
                ))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"email": "s3-guest"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_email.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let self_lookup = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/drive/files/{file_id}/share-recipient-lookup"
                ))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"email": owner_email}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(self_lookup.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let ok_lookup = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/drive/files/{file_id}/share-recipient-lookup"
                ))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"email": guest_email.to_ascii_uppercase()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_lookup.status(), StatusCode::OK);
    assert_eq!(read_json(ok_lookup).await["memberId"], guest_id);

    // 3. 보기 전용(다운로드 금지) 공유 부여 -> 원본 다운로드 403 차단 & 화면용 /view 허용
    let share_view = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/shares/{guest_id}"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"role": "view", "downloadAllowed": false}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(share_view.status(), StatusCode::OK);

    let guest_dl_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file_id}/download"))
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(guest_dl_blocked.status(), StatusCode::FORBIDDEN);

    let guest_edit_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file_id}/edit-content"))
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(guest_edit_blocked.status(), StatusCode::FORBIDDEN);

    let guest_view_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/drive/files/{file_id}/view"))
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(guest_view_ok.status(), StatusCode::OK);
    assert_eq!(
        guest_view_ok.headers().get(header::CONTENT_DISPOSITION),
        Some(&HeaderValue::from_static("inline"))
    );
    let view_json = read_json(guest_view_ok).await;
    assert_eq!(view_json["renderMode"], "text_preview");
    assert_eq!(view_json["downloadAllowed"], false);
    assert_eq!(view_json["previewText"], "# v1 initial");

    preview::verify(
        &pool,
        &object_store,
        &app,
        &sess_owner,
        &csrf_owner,
        &sess_guest,
        &guest_id,
    )
    .await;

    // 4. 편집 권한 부여 -> 동시 편집 충돌 사본 생성(DEC-124) + 최근 10개 버전 유지(DEC-123)
    let share_edit = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/shares/{guest_id}"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"role": "edit"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(share_edit.status(), StatusCode::OK);

    let guest_edit_content = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/files/{file_id}/edit-content"))
                    .header(header::COOKIE, format!("naru_session={sess_guest}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let rev1_id = guest_edit_content["currentRevisionId"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(guest_edit_content["contentText"], "# v1 initial");

    sqlx::query(
        "UPDATE drive_files SET thumbnail_status='ready',thumbnail_key=$2 WHERE item_id::text=$1",
    )
    .bind(&file_id)
    .bind(format!("thumbnails/{file_id}/{rev1_id}.webp"))
    .execute(&pool)
    .await
    .unwrap();

    // 소유자가 먼저 v2 저장 -> 200 OK
    let save_v2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/files/{file_id}/revisions"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"expectedRevisionId": rev1_id, "contentText": "# v2 by owner"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(save_v2.status(), StatusCode::OK);
    let updated = read_json(save_v2).await;
    assert_eq!(updated["file"]["thumbnailStatus"], "pending");
    let mut latest_rev_id = updated["revisionId"].as_str().unwrap().to_string();

    // 협업 수신자가 구버전(rev1) 기준으로 저장 시도 -> 201 Created 충돌 사본 `회의록 (충돌 사본).md` 생성
    let conflict1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/files/{file_id}/revisions"))
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .header("x-csrf-token", &csrf_guest)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"expectedRevisionId": rev1_id, "contentText": "# conflict edit 1"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict1.status(), StatusCode::CREATED);
    let conflict1_json = read_json(conflict1).await;
    assert_eq!(conflict1_json["outcome"], "conflict_copy_created");
    assert_eq!(conflict1_json["file"]["name"], "회의록 (충돌 사본).md");
    assert_eq!(conflict1_json["file"]["parentId"], folder_id);
    let conflict1_id = conflict1_json["file"]["id"].as_str().unwrap().to_string();

    for target in [&file_id, &conflict1_id] {
        let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM background_jobs j JOIN drive_files f
            ON j.payload->>'revisionId'=f.current_revision_id::text WHERE j.job_type='generate_thumbnail'
            AND j.status='pending' AND f.thumbnail_key IS NULL AND f.item_id::text=$1")
            .bind(target).fetch_one(&pool).await.unwrap();
        assert_eq!(jobs, 1);
    }

    preview::verify_cleanup(&pool, &storage_root, &file_id, &rev1_id, &latest_rev_id).await;

    // 두 번째 동시 편집 충돌 -> `회의록 (충돌 사본 2).md`
    let conflict2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/files/{file_id}/revisions"))
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .header("x-csrf-token", &csrf_guest)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"expectedRevisionId": rev1_id, "contentText": "# conflict edit 2"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict2.status(), StatusCode::CREATED);
    assert_eq!(
        read_json(conflict2).await["file"]["name"],
        "회의록 (충돌 사본 2).md"
    );

    // 충돌 사본이 수신자의 「공유받은 파일」 목록에 자동 노출되고 편집 가능한지 검증
    let shared_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/drive/shared-with-me")
                    .header(header::COOKIE, format!("naru_session={sess_guest}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        shared_list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["fileId"] == conflict1_id && i["canEdit"] == true),
        "conflict copy must be shared back with conflicting editor"
    );

    // 버전 보관 10개 상한 검증: 10회 추가 저장(총 12회 생성) -> 최근 10개만 유지
    for idx in 3..=12 {
        let save_n = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/drive/files/{file_id}/revisions"))
                    .header(header::COOKIE, format!("naru_session={sess_owner}"))
                    .header("x-csrf-token", &csrf_owner)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"expectedRevisionId": latest_rev_id, "contentText": format!("# v{idx}")})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(save_n.status(), StatusCode::OK);
        latest_rev_id = read_json(save_n).await["revisionId"]
            .as_str()
            .unwrap()
            .to_string();
    }

    let rev_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/files/{file_id}/revisions"))
                    .header(header::COOKIE, format!("naru_session={sess_owner}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let revs = rev_list["items"].as_array().unwrap();
    assert_eq!(revs.len(), 10);
    assert_eq!(revs[0]["revisionNo"], 12);
    assert_eq!(revs[9]["revisionNo"], 3);

    // 5. 비회원 공개 링크: 보기 전용(다운로드 403) -> 다운로드 허용 -> 휴지통/꺼짐/삭제 단일 404 안내
    let put_link = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/link"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"enabled": true, "downloadAllowed": false}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_link.status(), StatusCode::OK);
    let link_key = read_json(put_link).await["linkKey"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(link_key.len() >= 32);

    // 소유자 재조회(주소 복사) 시 동일 linkKey 복원 확인
    let get_link = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/files/{file_id}/link"))
                    .header(header::COOKIE, format!("naru_session={sess_owner}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(get_link["linkKey"], link_key);

    // 비회원 접근: 메타 + 화면용 보기 성공, 다운로드 403
    let pub_meta = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/links/{link_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_meta.status(), StatusCode::OK);
    let pub_meta_json = read_json(pub_meta).await;
    assert_eq!(pub_meta_json["viewOnly"], true);
    assert_eq!(pub_meta_json["downloadAllowed"], false);

    let pub_view = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/links/{link_key}/view"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_view.status(), StatusCode::OK);
    assert_eq!(read_json(pub_view).await["previewText"], "# v12");

    let pub_dl_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/links/{link_key}/download"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_dl_blocked.status(), StatusCode::FORBIDDEN);

    // 다운로드 허용으로 변경 -> 비회원 다운로드 200 OK
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/link"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"enabled": true, "downloadAllowed": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let pub_dl_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/links/{link_key}/download"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_dl_ok.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(pub_dl_ok.into_body(), 1024)
            .await
            .unwrap()
            .as_ref(),
        b"# v12"
    );

    // 불가 링크 단일 안내 검증: (1) 미존재 키 vs (2) 링크 꺼짐 vs (3) 휴지통 이동 -> 모두 동일한 404 PUBLIC_LINK_UNAVAILABLE
    let unavail_unknown = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/public/links/non-existent-random-key")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(unavail_unknown["code"], "PUBLIC_LINK_UNAVAILABLE");

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/link"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"enabled": false, "downloadAllowed": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let unavail_disabled = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/public/links/{link_key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(unavail_disabled["code"], unavail_unknown["code"]);
    assert_eq!(unavail_disabled["message"], unavail_unknown["message"]);

    // 다시 켜고 휴지통으로 이동 -> 공개 링크·회원 공유 즉시 차단, 복원 시 즉시 재개(DEC-130)
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/drive/files/{file_id}/link"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"enabled": true, "downloadAllowed": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let trash_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/drive/items/{file_id}"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trash_resp.status(), StatusCode::NO_CONTENT);

    let unavail_trashed = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/public/links/{link_key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(unavail_trashed["code"], unavail_unknown["code"]);
    assert_eq!(unavail_trashed["message"], unavail_unknown["message"]);

    let restore_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/drive/trash/{file_id}/restore"))
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore_resp.status(), StatusCode::OK);
    assert_eq!(read_json(restore_resp).await["shared"], true);

    // 6. 소유자 탈퇴 30일 보관 중: 공유받은 사람·비회원 모두 보기만 가능, 편집/다운로드 403 차단 (DEC-111)
    let withdraw_owner = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/account")
                .header(header::COOKIE, format!("naru_session={sess_owner}"))
                .header("x-csrf-token", &csrf_owner)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(withdraw_owner.status(), StatusCode::NO_CONTENT);

    let shared_during_retention = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/drive/shared-with-me")
                    .header(header::COOKIE, format!("naru_session={sess_guest}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let retained_entry = shared_during_retention["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fileId"] == file_id)
        .expect("file must remain viewable during owner withdrawal retention");
    assert_eq!(retained_entry["effectiveRole"], "view");
    assert_eq!(retained_entry["canEdit"], false);
    assert_eq!(retained_entry["downloadAllowed"], false);

    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/files/{file_id}/view"))
                    .header(header::COOKIE, format!("naru_session={sess_guest}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/drive/files/{file_id}/download"))
                    .header(header::COOKIE, format!("naru_session={sess_guest}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/public/links/{link_key}/view"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/public/links/{link_key}/download"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // 7. 관리자 영역: 비관리자 차단(403), 회원 20명 고정 페이지네이션(FR-ADM-001)
    let non_admin_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/admin/members")
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(non_admin_blocked.status(), StatusCode::FORBIDDEN);

    // 20명 페이지 경계 검증을 위해 더미 활성 회원 21명 삽입
    let mut dummy_member_ids = Vec::new();
    for i in 0..21 {
        let mid = Uuid::new_v4();
        dummy_member_ids.push(mid);
        sqlx::query(
            r#"
            INSERT INTO members (id, google_subject, google_name, google_email, suspended, withdrawn_at, created_at, updated_at)
            VALUES ($1, $2, $3, $4, FALSE, NULL, $5, $5)
            "#,
        )
        .bind(mid)
        .bind(format!("s3-dummy-sub-{i}-{mid}"))
        .bind(format!("더미회원{i}"))
        .bind(format!("dummy-{i}-{mid}@example.com"))
        .bind(base_now)
        .execute(&pool)
        .await
        .unwrap();
    }

    let page1 = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/members?page=1")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(page1["pageSize"], 20);
    assert_eq!(page1["items"].as_array().unwrap().len(), 20);
    assert!(page1["totalPages"].as_i64().unwrap() >= 2);
    // 가입일(createdAt) 열이 노출되지 않아야 함
    assert!(page1["items"][0].get("createdAt").is_none());

    let page2 = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/members?page=2")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(!page2["items"].as_array().unwrap().is_empty());

    // 내장 서비스는 새 경로에서만 변경하고 드라이브는 항상 제외한다.
    let managed = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/services")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let services = managed["items"].as_array().unwrap();
    assert!(!services.iter().any(|s| s["slug"] == "drive"));
    let docs = services.iter().find(|s| s["slug"] == "naru-docs").unwrap();
    let docs_id = docs["id"].as_str().unwrap();
    let initial = docs["visible"].as_bool().unwrap();
    let drive: Uuid = sqlx::query_scalar("SELECT id FROM services WHERE slug='drive'")
        .fetch_one(&pool)
        .await
        .unwrap();
    for (path, token, csrf, visible, status) in [
        (
            format!("open-sources/{docs_id}"),
            &sess_admin,
            &csrf_admin,
            true,
            404,
        ),
        (
            format!("services/{drive}"),
            &sess_admin,
            &csrf_admin,
            false,
            404,
        ),
        (
            format!("services/{docs_id}"),
            &sess_guest,
            &csrf_guest,
            true,
            403,
        ),
        (
            format!("services/{docs_id}"),
            &sess_admin,
            &csrf_guest,
            true,
            403,
        ),
        (
            format!("services/{docs_id}"),
            &sess_admin,
            &csrf_admin,
            !initial,
            200,
        ),
        (
            format!("services/{docs_id}"),
            &sess_admin,
            &csrf_admin,
            initial,
            200,
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/v1/admin/{path}/visibility"))
                    .header(header::COOKIE, format!("naru_session={token}"))
                    .header("x-csrf-token", csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"visible":visible}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), status);
        if status == 200 {
            let catalog = read_json(
                app.clone()
                    .oneshot(
                        Request::builder()
                            .uri("/api/v1/catalog/services")
                            .header(header::COOKIE, format!("naru_session={sess_admin}"))
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap(),
            )
            .await;
            let items = catalog["items"].as_array().unwrap();
            assert_eq!(items.iter().any(|s| s["slug"] == "naru-docs"), visible);
            assert_eq!(items.iter().any(|s| s["slug"] == "litpage"), !visible);
        }
    }
    // 8. 회원 정지·해제 + 열린 세션 refresh 즉시 차단 + 감사 기록 (FR-ADM-002)
    let self_suspend = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/admin/members/{admin_id}/suspension"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"suspended": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(self_suspend.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let suspend_guest = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/admin/members/{guest_id}/suspension"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"suspended": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(suspend_guest.status(), StatusCode::OK);
    assert_eq!(read_json(suspend_guest).await["suspended"], true);

    // 정지된 회원의 열린 세션이 갱신(refresh) 시 즉시 403 MEMBER_SUSPENDED 차단
    let guest_refresh_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/session/refresh")
                .header(header::COOKIE, format!("naru_session={sess_guest}"))
                .header("x-csrf-token", &csrf_guest)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(guest_refresh_blocked.status(), StatusCode::FORBIDDEN);

    let unsuspend_guest = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/admin/members/{guest_id}/suspension"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"suspended": false}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unsuspend_guest.status(), StatusCode::OK);

    // 9. 오픈소스(Litpage) 숨김/노출 + 카탈로그 즉시 반영 + 감사 기록 (FR-ADM-003)
    let oss_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/open-sources")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        !oss_list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["slug"] == "naru-docs")
    );
    let litpage_id = oss_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slug"] == "litpage")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let litpage_orig_cat = oss_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slug"] == "litpage")
        .unwrap()["categoryId"]
        .as_str()
        .unwrap()
        .to_string();

    let hide_litpage = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/v1/admin/open-sources/{litpage_id}/visibility"
                ))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"visible": false}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hide_litpage.status(), StatusCode::OK);

    let catalog_hidden = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/catalog/services")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        !catalog_hidden["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["slug"] == "litpage"),
        "hidden OSS must immediately disappear from catalog"
    );

    let show_litpage = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/v1/admin/open-sources/{litpage_id}/visibility"
                ))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"visible": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show_litpage.status(), StatusCode::OK);

    // 감사 로그(member_suspend, member_unsuspend, oss_hide, oss_show) 확인
    let audit_logs = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/audit-logs?limit=20")
                    .header(header::COOKIE, format!("naru_session={sess_admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let actions: Vec<&str> = audit_logs["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["actorId"] == admin_id)
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    assert!(actions.contains(&"member_suspend"));
    assert!(actions.contains(&"member_unsuspend"));
    assert!(actions.contains(&"oss_hide"));
    assert!(actions.contains(&"oss_show"));
    assert!(actions.contains(&"service_show"));
    assert!(actions.contains(&"service_hide"));

    // 10. 카테고리 CRUD · 배정 서비스 있는 카테고리 삭제 차단(409) · 서비스 배정 변경 (FR-ADM-004)
    let unique_cat_name = format!("협업테스트-{}", &Uuid::new_v4().to_string()[..8]);
    let create_cat = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/admin/categories")
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": unique_cat_name}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_cat.status(), StatusCode::CREATED);
    let new_cat_id = read_json(create_cat).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 중복 카테고리 거부 -> 409
    let dup_cat = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/admin/categories")
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"name": unique_cat_name}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_cat.status(), StatusCode::CONFLICT);

    // Litpage를 새 카테고리에 배정
    let assign_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/admin/services/{litpage_id}/category"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"categoryId": new_cat_id}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(assign_resp.status(), StatusCode::OK);

    // 서비스가 배정된 카테고리 삭제 차단 -> 409 CATEGORY_HAS_ASSIGNED_SERVICES
    let del_blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/admin/categories/{new_cat_id}"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_blocked.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(del_blocked).await["code"],
        "CATEGORY_HAS_ASSIGNED_SERVICES"
    );

    // Litpage를 원래 카테고리로 복구 후 새 카테고리 삭제 -> 204 No Content
    let restore_assign = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/admin/services/{litpage_id}/category"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"categoryId": litpage_orig_cat}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore_assign.status(), StatusCode::OK);

    let del_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/admin/categories/{new_cat_id}"))
                .header(header::COOKIE, format!("naru_session={sess_admin}"))
                .header("x-csrf-token", &csrf_admin)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_ok.status(), StatusCode::NO_CONTENT);

    // 테스트 데이터 정리 (admin_audit_logs는 actor_id RESTRICT FK이므로 먼저 제거)
    let admin_uuid = Uuid::parse_str(&admin_id).unwrap();
    let owner_uuid = Uuid::parse_str(&owner_id).unwrap();
    let guest_uuid = Uuid::parse_str(&guest_id).unwrap();
    sqlx::query("DELETE FROM admin_audit_logs WHERE actor_id = $1")
        .bind(admin_uuid)
        .execute(&pool)
        .await
        .ok();
    let mut all_test_members = dummy_member_ids;
    all_test_members.extend_from_slice(&[admin_uuid, owner_uuid, guest_uuid]);
    sqlx::query("DELETE FROM members WHERE id = ANY($1)")
        .bind(&all_test_members)
        .execute(&pool)
        .await
        .ok();
}
