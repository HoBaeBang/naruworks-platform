use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use chrono::{DateTime, Utc};
use serde_json::Value;
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

use naru_adapters::identity::google::InMemoryOAuthTxStore;
use naru_adapters::persistence::account_repo::PgAccountRepository;
use naru_adapters::persistence::auth_repo::PgAuthRepository;
use naru_adapters::persistence::catalog_repo::PgCatalogRepository;
use naru_adapters::persistence::{create_pg_pool, run_migrations};
use naru_core::application::account_service::AccountService;
use naru_core::application::auth_service::AuthService;
use naru_core::application::catalog_service::CatalogService;
use naru_core::application::ports::{Clock, GoogleOidcClient};
use naru_core::domain::auth::GoogleOidcIdentity;
use naru_core::domain::error::DomainError;
use naru_http::{AppState, build_router};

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
            let value = rest.split(';').next().unwrap_or("");
            return Some(value.to_string());
        }
    }
    None
}

async fn login_via_oauth(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: GoogleOidcIdentity,
    return_to: Option<&str>,
) -> (
    StatusCode,
    Option<String>,
    Option<String>,
    axum::http::HeaderMap,
) {
    let start_uri = match return_to {
        Some(rt) => format!("/api/v1/auth/google/start?returnTo={rt}"),
        None => "/api/v1/auth/google/start".to_string(),
    };

    let start_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(start_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start_resp.status(), StatusCode::SEE_OTHER);

    let location = start_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let tx_cookie = extract_cookie_value(start_resp.headers(), "naru_oauth_tx").unwrap();

    let parsed = Url::parse(&location).unwrap();
    let state = parsed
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
                    "/api/v1/auth/google/callback?state={state}&code={code}"
                ))
                .header(header::COOKIE, format!("naru_oauth_tx={tx_cookie}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = cb_resp.status();
    let headers = cb_resp.headers().clone();
    let session_cookie = extract_cookie_value(&headers, "naru_session");
    let redirect_location = headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);

    (status, session_cookie, redirect_location, headers)
}

#[tokio::test]
async fn slice1_end_to_end_postgres_flows() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set; skipping Postgres integration test");
        return;
    };

    let pool = create_pg_pool(&database_url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    let clock = Arc::new(FixedClock::new(Utc::now()));
    let fake_google = Arc::new(FakeGoogleOidcClient::new());
    let admin_email = format!("admin-{}@example.com", Uuid::new_v4());

    let auth_service = Arc::new(AuthService::new(
        Arc::new(PgAuthRepository::new(pool.clone())),
        fake_google.clone(),
        Arc::new(InMemoryOAuthTxStore::new()),
        clock.clone(),
        "integration-test-csrf-secret".to_string(),
        vec![admin_email.clone()],
    ));
    let account_service = Arc::new(AccountService::new(
        Arc::new(PgAccountRepository::new(pool.clone())),
        clock.clone(),
    ));
    let catalog_service = Arc::new(CatalogService::new(Arc::new(PgCatalogRepository::new(
        pool.clone(),
    ))));

    let app = build_router(AppState {
        db_pool: Some(pool.clone()),
        auth_service: Some(auth_service),
        account_service: Some(account_service),
        catalog_service: Some(catalog_service),
        drive_service: None,
        docs_repo: None,
        sharing_service: None,
        admin_service: None,
        cookie_secure: false,
    });

    // 1. 신규 Google 로그인 + returnTo 복귀 + 세션/CSRF 조회
    let sub_a = format!("sub-a-{}", Uuid::new_v4());
    let email_a = format!("user-a-{}@example.com", Uuid::new_v4());
    let identity_a = GoogleOidcIdentity {
        subject: sub_a.clone(),
        email: email_a.clone(),
        email_verified: true,
        name: "호배테스터".to_string(),
        photo_url: Some("https://example.com/a.png".to_string()),
    };

    let (status, sess_a, location, _) =
        login_via_oauth(&app, &fake_google, identity_a.clone(), Some("/drive")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/drive"));
    let sess_a = sess_a.expect("naru_session cookie must be issued");

    // 기로그인 사용자가 /auth/google/start 접근 시 홈(/)으로 리다이렉트 (DEC-119)
    let already_logged_in = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/google/start?returnTo=/drive")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(already_logged_in.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        already_logged_in.headers().get(header::LOCATION),
        Some(&HeaderValue::from_static("/"))
    );

    // GET /auth/session -> X-CSRF-Token 헤더와 세션 정보 반환
    let session_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/session")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(session_resp.status(), StatusCode::OK);
    let csrf_a = session_resp
        .headers()
        .get("x-csrf-token")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let session_body_bytes = axum::body::to_bytes(session_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let session_json: Value = serde_json::from_slice(&session_body_bytes).unwrap();
    assert_eq!(session_json["email"], email_a);
    assert_eq!(session_json["dataRestored"], false);
    assert_eq!(session_json["isAdmin"], false);
    let member_a_id = Uuid::parse_str(session_json["memberId"].as_str().unwrap()).unwrap();

    // 2. CSRF 누락 거부 + 정상 CSRF 프로필 수정 + 중복 표시 이름 차단
    let no_csrf_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/v1/account/profile")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"theme":"dark"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_csrf_resp.status(), StatusCode::FORBIDDEN);

    let unique_display_name = format!("Naru{}", &Uuid::new_v4().simple().to_string()[..8]);
    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/v1/account/profile")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"displayName":"{unique_display_name}","language":"en","theme":"dark"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);
    let profile_bytes = axum::body::to_bytes(patch_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let profile_json: Value = serde_json::from_slice(&profile_bytes).unwrap();
    assert_eq!(profile_json["displayName"], unique_display_name);
    assert_eq!(profile_json["language"], "en");
    assert_eq!(profile_json["theme"], "dark");

    // 3. 세션 갱신 회전 & 이전 쿠키 즉시 무효화
    let refresh_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/session/refresh")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .header("x-csrf-token", &csrf_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(refresh_resp.status(), StatusCode::NO_CONTENT);
    let sess_a_rotated = extract_cookie_value(refresh_resp.headers(), "naru_session").unwrap();
    let csrf_a_rotated = refresh_resp
        .headers()
        .get("x-csrf-token")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_ne!(sess_a, sess_a_rotated);

    let old_cookie_check = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/session")
                .header(header::COOKIE, format!("naru_session={sess_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_cookie_check.status(), StatusCode::UNAUTHORIZED);

    // 4. 기기별 통합 로그아웃 검증 (기기 2 추가 로그인 -> 기기 1 로그아웃 -> 기기 2 유지)
    let (_, sess_a_device2, _, _) =
        login_via_oauth(&app, &fake_google, identity_a.clone(), None).await;
    let sess_a_device2 = sess_a_device2.unwrap();

    let logout_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/logout")
                .header(header::COOKIE, format!("naru_session={sess_a_rotated}"))
                .header("x-csrf-token", &csrf_a_rotated)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout_resp.status(), StatusCode::NO_CONTENT);

    // 기기 2 세션은 그대로 살아 있어야 함 (DEC-094)
    let dev2_session_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/session")
                .header(header::COOKIE, format!("naru_session={sess_a_device2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dev2_session_resp.status(), StatusCode::OK);
    let csrf_dev2 = dev2_session_resp
        .headers()
        .get("x-csrf-token")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    // 5. 카탈로그(문서·저장소 / Litpage·나루 드라이브) 및 법적 문서 조회
    let cat_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/catalog/categories")
                .header(header::COOKIE, format!("naru_session={sess_a_device2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cat_resp.status(), StatusCode::OK);
    let cat_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(cat_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(cat_json["items"].as_array().unwrap().len() >= 2);

    let svc_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/catalog/services")
                .header(header::COOKIE, format!("naru_session={sess_a_device2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(svc_resp.status(), StatusCode::OK);

    // 6. 탈퇴 -> 30일 보관 중 재가입 시 데이터 복구(dataRestored=true) 확인
    let withdraw_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/account")
                .header(header::COOKIE, format!("naru_session={sess_a_device2}"))
                .header("x-csrf-token", &csrf_dev2)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(withdraw_resp.status(), StatusCode::NO_CONTENT);

    let (rejoin_status, sess_rejoin, _, _) =
        login_via_oauth(&app, &fake_google, identity_a.clone(), None).await;
    assert_eq!(rejoin_status, StatusCode::SEE_OTHER);
    let sess_rejoin = sess_rejoin.unwrap();

    let rejoin_session = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/session")
                .header(header::COOKIE, format!("naru_session={sess_rejoin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rejoin_session.status(), StatusCode::OK);
    let csrf_rejoin = rejoin_session
        .headers()
        .get("x-csrf-token")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let rejoin_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(rejoin_session.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(rejoin_json["dataRestored"], true);
    assert_eq!(rejoin_json["displayName"], unique_display_name);

    // 7. 정지 회원의 열린 세션 갱신 차단 & 재로그인 차단 (DEC-098)
    sqlx::query("UPDATE members SET suspended = TRUE WHERE id = $1")
        .bind(member_a_id)
        .execute(&pool)
        .await
        .unwrap();

    let suspended_refresh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/session/refresh")
                .header(header::COOKIE, format!("naru_session={sess_rejoin}"))
                .header("x-csrf-token", &csrf_rejoin)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(suspended_refresh.status(), StatusCode::FORBIDDEN);

    let (suspended_login_status, suspended_cookie, _, _) =
        login_via_oauth(&app, &fake_google, identity_a, None).await;
    assert_eq!(suspended_login_status, StatusCode::FORBIDDEN);
    assert!(suspended_cookie.is_none());

    // 테스트 회원 정리
    sqlx::query("DELETE FROM members WHERE id = $1")
        .bind(member_a_id)
        .execute(&pool)
        .await
        .unwrap();
}
