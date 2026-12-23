use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::response::Response;
use axum_extra::extract::cookie::{Cookie, SameSite};
use chrono::{DateTime, Duration, Utc};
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
    fn advance(&self, elapsed: Duration) {
        *self.0.lock().unwrap() += elapsed;
    }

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

const NAVIGATION: &[(&str, &str)] = &[
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-dest", "document"),
    ("accept", "text/html,application/xhtml+xml,*/*;q=0.8"),
];

async fn login_via_oauth(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: &GoogleOidcIdentity,
    return_to: Option<&str>,
) -> String {
    let response = google_callback(app, fake_google, Some(identity), return_to, NAVIGATION).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response.headers()[header::LOCATION],
        return_to.unwrap_or("/")
    );
    extract_cookie_value(response.headers(), "naru_session").unwrap()
}

async fn google_callback(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: Option<&GoogleOidcIdentity>,
    return_to: Option<&str>,
    headers: &[(&str, &str)],
) -> Response {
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

    let result = if let Some(identity) = identity {
        let code = format!("code-{}", Uuid::new_v4());
        fake_google.register_code(&code, identity.clone());
        format!("code={code}")
    } else {
        "error=access_denied".to_string()
    };
    let mut callback = Request::builder()
        .uri(format!(
            "/api/v1/auth/google/callback?state={state}&{result}"
        ))
        .header(header::COOKIE, format!("naru_oauth_tx={tx_cookie}"));
    for &(name, value) in headers {
        callback = callback.header(name, value);
    }
    app.clone()
        .oneshot(callback.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn assert_error(response: Response, status: StatusCode, code: &str) {
    assert_eq!(response.status(), status);
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], code);
}

// 실패 시 헤더나 쿠키 원문을 출력하지 않고 속성만 검증한다.
fn secure_session_cookie(response: &Response, deleted: bool) -> String {
    let cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| Cookie::parse(value.to_str().ok()?).ok())
        .find(|cookie| cookie.name() == "naru_session")
        .expect("세션 쿠키 누락");
    assert!(cookie.secure() == Some(true) && cookie.http_only() == Some(true));
    assert!(cookie.same_site() == Some(SameSite::Lax));
    assert!(cookie.path() == Some("/") && cookie.domain().is_none());
    assert!(cookie.value().is_empty() == deleted);
    let age = cookie.max_age().expect("세션 쿠키 만료 시간 누락");
    if deleted {
        assert!(age.is_zero());
    } else {
        assert!(age.is_positive());
    }
    cookie.value().to_owned()
}

async fn check_secure_cookie_rotation(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: &GoogleOidcIdentity,
) {
    let login = google_callback(app, fake_google, Some(identity), None, NAVIGATION).await;
    assert_eq!(login.status(), StatusCode::SEE_OTHER);
    let issued = secure_session_cookie(&login, false);
    let request = |path: &str, cookie: &str, csrf: Option<&HeaderValue>| {
        let mut builder = Request::builder()
            .uri(path)
            .header(header::COOKIE, format!("naru_session={cookie}"));
        if let Some(csrf) = csrf {
            builder = builder.method("POST").header("x-csrf-token", csrf);
        }
        app.clone().oneshot(builder.body(Body::empty()).unwrap())
    };
    let session_path = "/api/v1/auth/session";
    let session = request(session_path, &issued, None).await.unwrap();
    assert_eq!(session.status(), StatusCode::OK);
    let old = &session.headers()["x-csrf-token"];
    let refresh = "/api/v1/auth/session/refresh";
    let first = request(refresh, &issued, Some(old)).await.unwrap();
    assert_eq!(first.status(), StatusCode::NO_CONTENT);
    let rotated = secure_session_cookie(&first, false);
    assert!(rotated != issued);

    let stale = request(refresh, &rotated, Some(old)).await.unwrap();
    assert!(!stale.headers().contains_key(header::SET_COOKIE));
    assert_error(stale, StatusCode::FORBIDDEN, "CSRF_REJECTED").await;
    let fresh = &first.headers()["x-csrf-token"];
    let next = request(refresh, &rotated, Some(fresh)).await.unwrap();
    assert_eq!(next.status(), StatusCode::NO_CONTENT);
    let current = secure_session_cookie(&next, false);
    assert!(current != rotated);
    let latest = &next.headers()["x-csrf-token"];
    let logout = request("/api/v1/auth/logout", &current, Some(latest))
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    secure_session_cookie(&logout, true);
    let revoked = request(session_path, &current, None).await.unwrap();
    assert_error(revoked, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;
}

async fn check_session_deadlines(
    app: &Router,
    fake_google: &FakeGoogleOidcClient,
    identity: &GoogleOidcIdentity,
    clock: &FixedClock,
) {
    for days in [7, 30] {
        let cookie = login_via_oauth(app, fake_google, identity, None).await;
        let get = |path: &str, token: &str| {
            app.clone().oneshot(
                Request::builder()
                    .uri(path)
                    .header(header::COOKIE, format!("naru_session={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
        };

        // 절대 만료 시험은 6일마다 실제 활동을 남겨 유휴 만료와 구분한다.
        let mut elapsed = 0;
        while days - elapsed > 7 {
            clock.advance(Duration::days(6));
            elapsed += 6;
            let catalog = get("/api/v1/catalog/services", &cookie).await.unwrap();
            assert_eq!(catalog.status(), StatusCode::OK);
        }
        clock.advance(Duration::days(days - elapsed) - Duration::seconds(1));
        let session = get("/api/v1/auth/session", &cookie).await.unwrap();
        assert_eq!(session.status(), StatusCode::OK);
        let refresh = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/session/refresh")
                    .header(header::COOKIE, format!("naru_session={cookie}"))
                    .header("x-csrf-token", &session.headers()["x-csrf-token"])
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refresh.status(), StatusCode::NO_CONTENT);
        let rotated = extract_cookie_value(refresh.headers(), "naru_session").unwrap();

        // 자동 조회·갱신이 유휴 시각이나 절대 기한을 바꾸지 않는다.
        clock.advance(Duration::seconds(1));
        let expired = get("/api/v1/auth/session", &rotated).await.unwrap();
        assert_error(expired, StatusCode::UNAUTHORIZED, "SESSION_EXPIRED").await;
        let revoked = get("/api/v1/auth/session", &rotated).await.unwrap();
        assert_error(revoked, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;
    }
}

#[tokio::test]
async fn private_owner_only() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = create_pg_pool(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let google = Arc::new(FakeGoogleOidcClient::new());
    let service = || {
        AuthService::new(
            Arc::new(PgAuthRepository::new(pool.clone())),
            google.clone(),
            Arc::new(InMemoryOAuthTxStore::new()),
            Arc::new(FixedClock::new(Utc::now())),
            Uuid::new_v4().to_string(),
            vec![],
        )
    };
    let router = |auth| {
        build_router(AppState {
            auth_service: Some(Arc::new(auth)),
            ..Default::default()
        })
    };
    let identity = || GoogleOidcIdentity {
        subject: Uuid::new_v4().to_string(),
        email: format!("{}@gmail.com", Uuid::new_v4().simple()),
        email_verified: true,
        name: "개인용 시험".into(),
        photo_url: None,
    };
    let owner = identity();
    let other = identity();
    for invalid in ["", "*", "a@b.invalid", "@gmail.com", "a,b@gmail.com", " "] {
        assert!(service().with_private_owner(invalid).is_err());
    }
    let app = router(service().with_private_owner(&owner.email).unwrap());
    let mut unverified = owner.clone();
    unverified.email_verified = false;
    for denied in [&unverified, &other] {
        let res = google_callback(&app, &google, Some(denied), None, NAVIGATION).await;
        assert_eq!(res.headers()[header::LOCATION], "/login");
        assert!(extract_cookie_value(res.headers(), "naru_session").is_none());
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM members WHERE google_subject=$1")
            .bind(&denied.subject)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
    let old = login_via_oauth(&router(service()), &google, &other, None).await;
    let valid = login_via_oauth(&app, &google, &owner, None).await;
    let request = |method, path: &'static str, token: &str| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::COOKIE, format!("naru_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let ok = request("GET", "/api/v1/auth/session", &valid)
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    for token in ["", old.as_str()] {
        for (method, path) in [
            ("GET", "/api/v1/auth/session"),
            ("POST", "/api/v1/auth/session/refresh"),
            ("GET", "/api/v1/public/links/test/download"),
            ("GET", "/api/v1/public/reading"),
            ("POST", "/api/v1/public/forms"),
            ("GET", "/api/v1/drive/items"),
            ("GET", "/api/v1/docs/documents/test/live"),
            ("GET", "/api/v1/docs/documents/test"),
        ] {
            let res = request(method, path, token).await.unwrap();
            assert_error(res, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;
        }
    }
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

    let state = AppState {
        db_pool: Some(pool.clone()),
        auth_service: Some(auth_service),
        account_service: Some(account_service),
        catalog_service: Some(catalog_service),
        drive_service: None,
        docs_repo: None,
        sharing_service: None,
        admin_service: None,
        cookie_secure: false,
    };
    let app = build_router(state.clone());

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

    let sess_a = login_via_oauth(&app, &fake_google, &identity_a, Some("/drive")).await;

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
    assert!(session_json["email"] == email_a);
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
    assert!(sess_a != sess_a_rotated);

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
    let sess_a_device2 = login_via_oauth(&app, &fake_google, &identity_a, None).await;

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

    let sess_rejoin = login_via_oauth(&app, &fake_google, &identity_a, None).await;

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
    assert_error(suspended_refresh, StatusCode::FORBIDDEN, "MEMBER_SUSPENDED").await;

    // 8. 브라우저의 문서 이동과 일반 API를 구분하고 정지 상태에서 복구만 허용
    let cancel = google_callback(&app, &fake_google, None, Some("/drive"), NAVIGATION).await;
    assert_eq!(cancel.status(), StatusCode::SEE_OTHER);
    assert_eq!(cancel.headers()[header::LOCATION], "/login");

    for (headers, redirect, restored) in [
        (NAVIGATION, true, false),
        (NAVIGATION, true, true),
        (&[("accept", "application/json")], false, true),
        (
            &[NAVIGATION[0], NAVIGATION[1], ("accept", "text/html;q=0")],
            false,
            false,
        ),
        (
            &[NAVIGATION[0], ("sec-fetch-dest", "iframe"), NAVIGATION[2]],
            false,
            false,
        ),
        (
            &[("accept", "text/html"), ("sec-fetch-mode", "cors")],
            false,
            false,
        ),
        (&[], false, false),
    ] {
        if restored {
            sqlx::query("UPDATE members SET withdrawn_at = $2 WHERE id = $1")
                .bind(member_a_id)
                .bind(clock.now())
                .execute(&pool)
                .await
                .unwrap();
        }
        let response = google_callback(
            &app,
            &fake_google,
            Some(&identity_a),
            Some("/drive"),
            headers,
        )
        .await;
        let fields = response.headers();
        assert_eq!(fields[header::CACHE_CONTROL], "no-store");
        assert_eq!(fields[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            fields
                .get("x-naru-data-restored")
                .map(|value| value.as_bytes()),
            restored.then_some("true".as_bytes())
        );
        assert!(extract_cookie_value(fields, "naru_session").is_none());
        assert_eq!(
            extract_cookie_value(fields, "naru_oauth_tx").as_deref(),
            Some("")
        );
        assert!(
            fields[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        if redirect {
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(fields[header::LOCATION], "/login/blocked");
        } else {
            assert!(!fields.contains_key(header::LOCATION));
            assert_error(response, StatusCode::FORBIDDEN, "MEMBER_SUSPENDED").await;
        }
    }
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE member_id = $1")
        .bind(member_a_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);

    // 9. 정지 해제 후 7일 유휴와 30일 절대 만료를 각각 검증
    sqlx::query("UPDATE members SET suspended = FALSE WHERE id = $1")
        .bind(member_a_id)
        .execute(&pool)
        .await
        .unwrap();
    check_session_deadlines(&app, &fake_google, &identity_a, &clock).await;

    // 10. 동일한 모의 인증·DB로 HTTPS용 쿠키 설정을 검증한다. 실제 TLS 연결은 사용하지 않는다.
    let secure = build_router(AppState {
        cookie_secure: true,
        ..state
    });
    check_secure_cookie_rotation(&secure, &fake_google, &identity_a).await;

    // 11. 웹에서 사용하는 문서·설정 주소로만 복귀하고 임의 하위 경로는 홈으로 보낸다.
    let document = format!("/docs/{}", Uuid::new_v4());
    for path in ["/docs", document.as_str(), "/profile/settings"] {
        login_via_oauth(&app, &fake_google, &identity_a, Some(path)).await;
    }
    let invalid = google_callback(
        &app,
        &fake_google,
        Some(&identity_a),
        Some("/docs/unknown"),
        NAVIGATION,
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::SEE_OTHER);
    assert_eq!(invalid.headers()[header::LOCATION], "/");

    // 테스트 회원 정리
    sqlx::query("DELETE FROM members WHERE id = $1")
        .bind(member_a_id)
        .execute(&pool)
        .await
        .unwrap();
}
