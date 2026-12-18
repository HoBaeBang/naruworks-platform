use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use futures_util::StreamExt;
use naru_adapters::identity::google::{HttpGoogleOidcClient, InMemoryOAuthTxStore};
use naru_adapters::persistence::account_repo::PgAccountRepository;
use naru_adapters::persistence::admin_repo::PgAdminRepository;
use naru_adapters::persistence::{
    auth_repo::PgAuthRepository, catalog_repo::PgCatalogRepository, docs_repo::PgDocsRepository,
    drive_repo::PgDriveRepository, run_migrations, sharing_repo::PgSharingRepository,
};
use naru_adapters::storage::local::LocalObjectStore;
use naru_core::application::account_service::AccountService;
use naru_core::application::admin_service::AdminService;
use naru_core::application::{
    auth_service::AuthService, catalog_service::CatalogService, drive_service::DriveService,
    ports::SystemClock, sharing_service::SharingService,
};
use naru_core::domain::auth::{compute_csrf_token, sha256_bytes};
use naru_http::{AppState, build_router};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Error, Message, client::IntoClientRequest},
};
use tower::ServiceExt;
use uuid::Uuid;

struct Client {
    member: Uuid,
    cookie: String,
    csrf: String,
}

impl Client {
    async fn new(pool: &PgPool, key: &str, member: Uuid) -> Self {
        let raw = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO members(id,google_subject,google_name,google_email)
            VALUES ($1,$1::text,'테스트',$1::text) ON CONFLICT(id) DO NOTHING",
        )
        .bind(member)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sessions(id,member_id,credential_digest,login_started_at,last_activity_at)
            VALUES (gen_random_uuid(),$1,$2,now(),now())",
        )
        .bind(member)
        .bind(sha256_bytes(&raw).as_slice())
        .execute(pool)
        .await
        .unwrap();
        Self {
            member,
            cookie: format!("naru_session={raw}"),
            csrf: compute_csrf_token(key, &raw),
        }
    }

    async fn request(&self, app: &Router, path: &str, body: Option<&Value>) -> (StatusCode, Value) {
        self.send(app, "POST", path, body).await
    }

    async fn send(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .uri(path)
            .header(header::COOKIE, &self.cookie);
        let body = if let Some(value) = body {
            req = req
                .method(method)
                .header("x-csrf-token", &self.csrf)
                .header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        } else {
            Body::empty()
        };
        let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 256 * 1024).await.unwrap();
        if status == StatusCode::NO_CONTENT {
            assert!(bytes.is_empty());
            return (status, Value::Null);
        }
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn socket(&self, addr: &str, path: &str, origin: &str) -> Result<Socket, Error> {
        let mut req = format!("ws://{addr}{path}/live")
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert(header::COOKIE, self.cookie.parse().unwrap());
        req.headers_mut()
            .insert(header::ORIGIN, origin.parse().unwrap());
        connect_async(req).await.map(|(ws, _)| ws)
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
async fn event(ws: &mut Socket) -> Option<Value> {
    match timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    {
        Message::Close(_) => None,
        Message::Text(t) => Some(serde_json::from_str(&t).unwrap()),
        _ => panic!("예상하지 못한 메시지"),
    }
}

fn router(pool: &PgPool, key: &str) -> Router {
    router_with_store(
        pool,
        key,
        LocalObjectStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string())),
    )
}
fn router_with_store(pool: &PgPool, key: &str, store: LocalObjectStore) -> Router {
    router_with_admin(pool, key, store, None)
}
fn router_with_admin(
    pool: &PgPool,
    key: &str,
    store: LocalObjectStore,
    admin: Option<Uuid>,
) -> Router {
    router_with_clock(pool, key, store, admin, Arc::new(SystemClock))
}
fn router_with_clock(
    pool: &PgPool,
    key: &str,
    store: LocalObjectStore,
    admin: Option<Uuid>,
    clock: Arc<dyn naru_core::application::ports::Clock>,
) -> Router {
    build_router(AppState {
        auth_service: Some(Arc::new(AuthService::new(
            Arc::new(PgAuthRepository::new(pool.clone())),
            Arc::new(HttpGoogleOidcClient::new(
                String::new(),
                String::new(),
                String::new(),
            )),
            Arc::new(InMemoryOAuthTxStore::new()),
            clock.clone(),
            key.to_owned(),
            admin.map(|id| id.to_string()).into_iter().collect(),
        ))),
        admin_service: Some(Arc::new(AdminService::new(
            Arc::new(PgAdminRepository::new(pool.clone())),
            clock.clone(),
        ))),
        sharing_service: Some(Arc::new(SharingService::new(
            Arc::new(PgSharingRepository::new(pool.clone())),
            Arc::new(store.clone()),
            clock.clone(),
            key.to_owned(),
        ))),
        account_service: Some(Arc::new(AccountService::new(
            Arc::new(PgAccountRepository::new(pool.clone())),
            clock.clone(),
        ))),
        catalog_service: Some(Arc::new(CatalogService::new(Arc::new(
            PgCatalogRepository::new(pool.clone()),
        )))),
        drive_service: Some(Arc::new(DriveService::new(
            Arc::new(PgDriveRepository::new(pool.clone())),
            Arc::new(store.clone()),
            clock.clone(),
        ))),
        docs_repo: Some(Arc::new(PgDocsRepository::new(
            pool.clone(),
            clock,
            Arc::new(store),
        ))),
        ..Default::default()
    })
}

#[tokio::test]
async fn catalog_revision_tracks_committed_changes_without_extending_idle_deadline() {
    isolated(verify_catalog_revision).await;
}

async fn verify_catalog_revision(pool: &PgPool, fixture: Fixture) {
    let app = router(pool, &fixture.key);
    let owner = fixture.owner;
    let revision = "/api/v1/catalog/revision";
    let categories = "/api/v1/catalog/categories?poll=true";
    let services = "/api/v1/catalog/services?poll=true";
    let (id, idle): (Uuid, chrono::DateTime<chrono::Utc>) = sqlx::query_as(
        "UPDATE sessions SET login_started_at=now()-interval '8 days',
         last_activity_at=now()-interval '6 days' WHERE member_id=$1 RETURNING id,last_activity_at",
    )
    .bind(owner.member)
    .fetch_one(pool)
    .await
    .unwrap();
    let (status, before) = owner.request(&app, revision, None).await;
    assert_eq!(status, 200);
    assert_eq!(before.as_object().unwrap().len(), 2);
    assert!(before["sessionId"] == json!(id));
    assert!(before["revision"].is_string());
    run_migrations(pool).await.unwrap();
    assert!(owner.request(&app, revision, None).await.1 == before);

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE services SET visible = NOT visible WHERE slug='naru-docs'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(owner.request(&app, revision, None).await.1 == before);
    tx.rollback().await.unwrap();
    assert!(owner.request(&app, revision, None).await.1 == before);
    sqlx::query("UPDATE categories SET sort_order=sort_order+1")
        .execute(pool)
        .await
        .unwrap();
    let (_, current) = owner.request(&app, revision, None).await;
    assert_ne!(current["revision"], before["revision"]);
    for path in [categories, services] {
        let (status, list) = owner.request(&app, path, None).await;
        assert_eq!(status, 200);
        assert!(list["sessionId"] == current["sessionId"]);
        assert_eq!(list["revision"], current["revision"]);
        assert!(list["items"].is_array());
    }
    let after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT last_activity_at FROM sessions WHERE id=$1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(after, idle);
    sqlx::query("UPDATE sessions SET last_activity_at=now()-interval '7 days' WHERE id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    for path in [revision, categories, services] {
        assert_eq!(owner.request(&app, path, None).await.0, 401);
    }
}

#[tokio::test]
async fn document_polling_preserves_idle_deadline() {
    isolated(verify_document_activity).await;
}

async fn verify_document_activity(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        doc,
        ..
    } = fixture;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();

    // 최초 열기만 활동으로 기록한다. 변경 조회와 재연결은 다른 사용자의 동작으로도 발생한다.
    let activity = |member: Uuid| {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "SELECT last_activity_at FROM sessions WHERE member_id=$1",
        )
        .bind(member)
        .fetch_one(pool)
    };
    sqlx::query(
        "UPDATE sessions SET login_started_at=now()-interval '8 days',
                 last_activity_at=now()-interval '6 days'",
    )
    .execute(pool)
    .await
    .unwrap();
    let previous = activity(guest.member).await.unwrap();
    assert_eq!(
        guest
            .request(&app, "/api/v1/drive/shared-with-me", None)
            .await
            .0,
        200
    );
    assert!(activity(guest.member).await.unwrap() > previous);
    let idle = activity(owner.member).await.unwrap();
    let poll = "/api/v1/drive/shared-with-me?poll=true";
    assert_eq!(owner.request(&app, poll, None).await.0, 200);
    assert_eq!(activity(owner.member).await.unwrap(), idle);
    let changes = format!("{path}?afterSeq=0");
    assert_eq!(owner.request(&app, &changes, None).await.0, 200);
    assert_eq!(activity(owner.member).await.unwrap(), idle);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = app.clone();
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let mut ws = owner
        .socket(&addr, &path, &format!("http://{addr}"))
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":0})));
    assert_eq!(activity(owner.member).await.unwrap(), idle);

    assert_eq!(owner.request(&app, &path, None).await.0, 200);
    assert!(activity(owner.member).await.unwrap() > idle);

    sqlx::query("UPDATE sessions SET last_activity_at=now()-interval '7 days' WHERE member_id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, None);
    let (status, body) = owner.request(&app, &changes, None).await;
    assert_eq!(owner.request(&app, poll, None).await.0, 401);
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "SESSION_EXPIRED");
    handle.abort();
}

#[path = "docs/access_requests.rs"]
mod access_requests;
#[path = "docs/comment_mentions.rs"]
mod comment_mentions;
#[path = "docs/editor_mentions.rs"]
mod editor_mentions;
#[path = "docs/page_reminder.rs"]
mod page_reminder;
#[path = "docs/page_subscriptions.rs"]
mod page_subscriptions;
#[path = "docs/presence.rs"]
mod presence;
#[path = "docs/property_threads.rs"]
mod property_threads;
#[path = "docs/range_threads.rs"]
mod range_threads;
#[path = "docs/review_access.rs"]
mod review_access;
#[path = "docs/suggestions.rs"]
mod suggestions;
#[path = "docs/threads.rs"]
mod threads;

#[tokio::test]
async fn docs_sync_and_access() {
    isolated(verify).await;
}

#[tokio::test]
async fn docs_concurrent_text_and_reconnect() {
    isolated(recovery::verify).await;
}

#[path = "docs/conflicts.rs"]
mod conflicts;

#[path = "docs/recovery.rs"]
mod recovery;

async fn isolated(test: impl AsyncFnOnce(&PgPool, Fixture)) {
    isolated_at(None, test).await;
}

async fn isolated_at(version: Option<i64>, test: impl AsyncFnOnce(&PgPool, Fixture)) {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL이 없어 나루닥스 통합 검사를 건너뜁니다.");
        return;
    };
    // 실제 서비스 등록 상태와 독립된 임시 스키마를 사용한다.
    let schema = format!("docs_test_{}", Uuid::new_v4().simple());
    let admin = PgPool::connect(&url).await.unwrap();
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(&admin)
        .await
        .unwrap();
    let search = format!("SET search_path TO {schema}");
    let pool = PgPoolOptions::new()
        .after_connect(move |conn, _| {
            let search = search.clone();
            Box::pin(async move {
                sqlx::query(&search).execute(conn).await?;
                Ok(())
            })
        })
        .connect(&url)
        .await
        .unwrap();
    if let Some(limit) = version {
        let mut migrator = sqlx::migrate!("../naru-adapters/migrations");
        migrator.migrations.to_mut().retain(|m| m.version <= limit);
        migrator.run(&pool).await.unwrap();
    } else {
        run_migrations(&pool).await.unwrap();
    }
    let fixture = fixture(&pool).await;
    test(&pool, fixture).await;
    pool.close().await;
    sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
        .execute(&admin)
        .await
        .unwrap();
}

struct Fixture {
    key: String,
    owner: Client,
    guest: Client,
    file: Uuid,
    doc: Uuid,
    a: Uuid,
    b: Uuid,
    rev: Uuid,
}

async fn fixture(pool: &PgPool) -> Fixture {
    let key = Uuid::new_v4().to_string();
    let owner = Client::new(pool, &key, Uuid::new_v4()).await;
    let guest = Client::new(pool, &key, Uuid::new_v4()).await;

    let (file, doc, a, b, rev) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'file','문서')")
        .bind(file)
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO drive_files(item_id,mime_type) VALUES ($1,'text/plain')")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO file_revisions(id,file_id,revision_no,object_key,size_bytes,sha256) VALUES ($1,$2,1,'test',1,repeat('0',64))")
        .bind(rev).bind(file).execute(pool).await.unwrap();
    sqlx::query("UPDATE drive_files SET current_revision_id=$1 WHERE item_id=$2")
        .bind(rev)
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_documents(id,file_id) VALUES ($1,$2)")
        .bind(doc)
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,id,position,body) VALUES ($1,$2,0,''),($1,$3,1,'')",
    )
    .bind(doc)
    .bind(a)
    .bind(b)
    .execute(pool)
    .await
    .unwrap();
    Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        a,
        b,
        rev,
    }
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        a,
        b,
        rev,
    } = fixture;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let changes = format!("{path}/changes");
    let drive = format!("/api/v1/drive/files/{file}");
    assert_eq!(
        owner
            .request(&app, &format!("{drive}/edit-content"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        owner
            .request(
                &app,
                &format!("{drive}/revisions"),
                Some(&json!({"expectedRevisionId":rev,"contentText":"일반 파일"}))
            )
            .await
            .0,
        404
    );
    assert_eq!(owner.request(&app, &path, None).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs' ")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',false)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    sqlx::query("UPDATE member_file_shares SET download_allowed=true")
        .execute(pool)
        .await
        .unwrap();
    let shared = "/api/v1/drive/shared-with-me";
    let poll = format!("{shared}?poll=true");
    let listed = guest.request(&app, shared, None).await;
    assert_eq!(listed.0, 200);
    assert_eq!(listed.1["items"][0]["fileId"], file.to_string());
    assert_eq!(listed.1["items"][0]["effectiveRole"], "view");
    assert_eq!(guest.request(&app, &poll, None).await, listed);
    assert_eq!(guest.request(&app, &path, None).await.1["canEdit"], false);
    let change = |block: Uuid, base: i64, text: &str| json!({"blockId":block,"changeId":Uuid::new_v4(),"baseSeq":base,"text":text});
    let first = change(a, 0, "첫 문단");
    let mut invalid = Client::new(pool, &key, owner.member).await;
    invalid.csrf.clear();
    assert_eq!(invalid.request(&app, &changes, Some(&first)).await.0, 403);
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name,trashed_at) VALUES ($1,$2,'folder','보관함',now())")
        .bind(folder).bind(owner.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1 WHERE id=$2")
        .bind(folder)
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(owner.request(&app, &changes, Some(&first)).await.0, 404);
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &changes, Some(&first)).await.0, 403);
    sqlx::query("UPDATE member_file_shares SET role='edit'")
        .execute(pool)
        .await
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let origin = format!("http://{addr}");
    let server = app.clone();
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    assert!(
        matches!(guest.socket(&addr,&path,"https://other.invalid").await,Err(Error::Http(r)) if r.status()==403)
    );
    let mut ws = guest.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":0})));

    let (x, y) = tokio::join!(
        guest.request(&app, &changes, Some(&first)),
        guest.request(&app, &changes, Some(&first))
    );
    assert_eq!(x, (StatusCode::OK, json!({"seq":1})));
    assert_eq!(x, y);
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":1})));
    let mut reused = first.clone();
    reused["text"] = json!("다른 본문");
    assert_eq!(guest.request(&app, &changes, Some(&reused)).await.0, 409);
    assert_eq!(
        owner
            .request(&app, &changes, Some(&change(a, 0, "오래된 입력")))
            .await
            .0,
        409
    );
    assert_eq!(
        owner
            .request(&app, &changes, Some(&change(a, 2, "미래")))
            .await
            .0,
        409
    );
    assert_eq!(
        owner
            .request(&app, &changes, Some(&change(a, 1, &"가".repeat(22000))))
            .await
            .0,
        422
    );
    assert_eq!(
        owner
            .request(&app, &changes, Some(&change(b, 0, "다른 문단")))
            .await
            .1["seq"],
        2
    );
    let left = change(a, 2, "왼쪽");
    let right = change(a, 2, "오른쪽");
    let (x, y) = tokio::join!(
        owner.request(&app, &changes, Some(&left)),
        guest.request(&app, &changes, Some(&right))
    );
    assert!(matches!(
        (x.0.as_u16(), y.0.as_u16()),
        (200, 409) | (409, 200)
    ));
    let saved = owner.request(&router(pool, &key), &path, None).await.1;
    assert_eq!(saved["headSeq"], 3);
    assert_eq!(
        saved["blocks"][0]["text"],
        if x.0 == 200 { "왼쪽" } else { "오른쪽" }
    );
    assert_eq!(saved["blocks"][1]["text"], "다른 문단");
    assert_eq!(
        guest.request(&app, &changes, Some(&first)).await.1["seq"],
        1
    );
    drop(ws);
    let mut ws = guest.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":3})));
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, None);
    assert_eq!(guest.request(&app, &changes, Some(&first)).await.0, 404);
    assert_eq!(guest.request(&app, &poll, None).await.1["items"], json!([]));

    let other = Client::new(pool, &key, owner.member).await;
    let mut ws = owner.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":3})));
    let mut ws2 = other.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut ws2).await, Some(json!({"headSeq":3})));
    let mut tab = owner.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut tab).await, Some(json!({"headSeq":3})));
    let logout = Request::post("/api/v1/auth/logout")
        .header(header::COOKIE, &owner.cookie)
        .header("x-csrf-token", &owner.csrf)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(logout).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(event(&mut tab).await, None);
    assert_eq!(
        owner.request(&app, "/api/v1/auth/session", None).await.0,
        401
    );
    assert_eq!(owner.request(&app, &changes, Some(&first)).await.0, 401);
    assert!(matches!(owner.socket(&addr, &path, &origin).await,
        Err(Error::Http(res)) if res.status() == StatusCode::UNAUTHORIZED));
    assert_eq!(event(&mut ws).await, None);
    assert_eq!(
        other
            .request(&app, &changes, Some(&change(b, 3, "다른 기기")))
            .await
            .1["seq"],
        4
    );
    assert_eq!(event(&mut ws2).await, Some(json!({"headSeq":4})));
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(event(&mut ws2).await, None);
    assert_eq!(other.request(&app, &path, None).await.0, 404);
    let denied = change(a, 4, "승인되지 않은 본문");
    assert_eq!(other.request(&app, &changes, Some(&denied)).await.0, 404);
    assert!(matches!(other.socket(&addr, &path, &origin).await,
        Err(Error::Http(res)) if res.status() == StatusCode::NOT_FOUND));
    sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    let mut ws = other.socket(&addr, &path, &origin).await.unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":4})));
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, None);
    assert_eq!(other.request(&app, &path, None).await.0, 404);
    assert_eq!(other.request(&app, &changes, Some(&denied)).await.0, 404);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_changes")
            .fetch_one(pool)
            .await
            .unwrap(),
        4
    );
    handle.abort();
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_sessions() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_sessions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_editor() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_editor).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_member_sharing() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_member_sharing).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_public_links() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_public_links).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_media() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_media).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Linux 한글 입력기 이미지가 필요합니다."]
async fn native_ime() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_ime).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_presentation() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_presentation).await;
}

#[path = "docs/browser.rs"]
mod browser;

#[tokio::test]
async fn docs_creation_storage_and_ownership() {
    isolated(async |pool,Fixture{key,owner,guest,..}|{
    let app=router(pool,&key);
    let storage="/api/v1/docs/storage-folder";
    let docs="/api/v1/docs/documents";
    let new=json!({"title":"회의록","folderId":null});
    assert_eq!(owner.request(&app,docs,Some(&new)).await.0,404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'").execute(pool).await.unwrap();
    assert_eq!(owner.request(&app,storage,None).await.1["folderId"],Value::Null);
    let (code,created)=owner.request(&app,docs,Some(&new)).await;
    assert_eq!(code,201);
    let folder=owner.request(&app,storage,None).await.1["folderId"].clone();
    assert!(folder.is_string());
    assert_eq!(guest.request(&app,docs,Some(&json!({"title":"다른 소유자","folderId":folder}))).await.0,404);
    assert_eq!(guest.request(&app,storage,None).await.1["folderId"],Value::Null);
    let path=format!("{docs}/{}",created["documentId"].as_str().unwrap());
    let doc=owner.request(&app,&path,None).await.1;
    assert_eq!(doc["title"],"회의록");
    assert_eq!(doc["headSeq"],0);
    assert_eq!(doc["blocks"][0]["text"],"");
    let file=Uuid::parse_str(doc["driveFileId"].as_str().unwrap()).unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let shared=guest.request(&app,"/api/v1/drive/shared-with-me",None).await.1;
    assert_eq!(shared["items"][0]["documentId"],created["documentId"]);
    let received=guest.request(&app,&path,None).await.1;
    assert_eq!(received["canEdit"],true);
    assert_eq!(received["isOwner"],false);
    let rename=json!({"expectedTitle":"회의록","title":"새 제목"});
    assert_eq!(guest.send(&app,"PATCH",&path,Some(&rename)).await.0,403);
    assert_eq!(owner.send(&app,"PATCH",&path,Some(&rename)).await.0,200);
    assert_eq!(owner.send(&app,"PATCH",&path,Some(&rename)).await.0,409);
    assert_eq!(guest.request(&app,&path,None).await.1["title"],"새 제목");
    assert_eq!(guest.request(&app,storage,None).await.1["folderId"],Value::Null);
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(Uuid::parse_str(folder.as_str().unwrap()).unwrap()).execute(pool).await.unwrap();
    assert_eq!(owner.request(&app,storage,None).await.1["folderId"],Value::Null);
    assert_eq!(guest.request(&app,&path,None).await.0,404);
    assert_eq!(owner.request(&app,docs,Some(&json!({"folderId":folder,"title":"보류"}))).await.0,404);
 }).await
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_templates() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_templates).await;
}

#[path = "docs/templates.rs"]
mod templates;

#[tokio::test]
async fn docs_templates_permissions_copy_and_export() {
    isolated(templates::verify).await;
}

#[path = "docs/packages.rs"]
mod packages;
#[tokio::test]
async fn docs_package_publication_and_recovery() {
    isolated(packages::verify).await;
}

#[path = "docs/blocks.rs"]
mod blocks;
#[tokio::test]
async fn docs_block_operations() {
    isolated(blocks::verify).await;
}

#[path = "docs/selection.rs"]
mod selection;
#[tokio::test]
async fn docs_selection_is_atomic() {
    isolated(selection::verify).await;
}

#[path = "docs/nesting.rs"]
mod nesting;
#[tokio::test]
async fn docs_nested_operations_and_export() {
    isolated(nesting::verify).await;
}

#[path = "docs/history.rs"]
mod history;
#[tokio::test]
async fn docs_undo_redo_across_text_and_structure() {
    isolated(history::verify).await;
}

#[path = "docs/content.rs"]
mod content;
#[tokio::test]
async fn docs_content_blocks_and_export() {
    isolated(content::verify).await;
}

#[path = "docs/inline.rs"]
mod inline;
#[tokio::test]
async fn docs_inline_format_and_export() {
    isolated(inline::verify).await;
}

#[path = "docs/mentions.rs"]
mod mentions;
#[tokio::test]
async fn docs_date_and_page_mentions() {
    isolated(mentions::verify).await;
}

#[path = "docs/table.rs"]
mod table;
#[tokio::test]
async fn docs_table_permissions_history_and_export() {
    isolated(table::verify).await;
}

#[path = "docs/source.rs"]
mod source;
#[tokio::test]
async fn docs_source_blocks_and_export() {
    isolated(source::verify).await;
}

#[path = "docs/format_ranges.rs"]
mod format_ranges;
#[tokio::test]
async fn docs_format_ranges_are_atomic() {
    isolated(format_ranges::verify).await;
}

#[path = "docs/markdown.rs"]
mod markdown;
#[tokio::test]
async fn docs_markdown_conversion_and_history() {
    isolated(markdown::verify).await;
}

#[path = "docs/paste.rs"]
mod paste;
#[tokio::test]
async fn docs_paste_formats_and_history() {
    isolated(paste::verify).await;
}

#[path = "docs/attachments.rs"]
mod attachments;
#[tokio::test]
async fn docs_attachment_access_history_and_package() {
    isolated(attachments::verify).await;
}

#[tokio::test]
async fn docs_attachment_size_limits() {
    isolated(attachments::limits).await;
}

#[path = "docs/replace.rs"]
mod replace;
#[tokio::test]
async fn docs_replace_is_atomic_and_undoable() {
    isolated(replace::verify).await;
}

#[tokio::test]
async fn docs_image_preview_description_and_export() {
    isolated(attachments::images).await;
}

#[tokio::test]
async fn docs_pdf_pages_permissions_and_export() {
    isolated(attachments::pdf).await;
}

#[path = "docs/synced.rs"]
mod synced;
#[tokio::test]
async fn docs_synced_row_limits() {
    isolated(synced::rows).await;
}

#[tokio::test]
async fn docs_synced_migration_history_and_export() {
    isolated_at(Some(20261216000013), synced::verify).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_synced() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    isolated(browser::verify_synced).await;
}

#[path = "docs/layout.rs"]
mod layout;
#[tokio::test]
async fn docs_layout_migration_history_and_export() {
    isolated_at(Some(20261216000012), layout::verify).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_layout() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    isolated(browser::verify_layout).await;
}

#[path = "docs/toc.rs"]
mod toc;
#[tokio::test]
async fn docs_toc_access_history_and_export() {
    isolated(toc::verify).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_toc() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_toc).await;
}

#[path = "docs/bookmarks.rs"]
mod bookmarks;
#[tokio::test]
async fn docs_bookmark_access_history_and_export() {
    isolated(bookmarks::verify).await;
}

#[path = "docs/pages.rs"]
mod pages;

#[tokio::test]
async fn docs_page_tree_isolation_and_package() {
    isolated(pages::verify).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_pages() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    isolated(browser::verify_pages).await;
}

#[tokio::test]
async fn docs_media_permissions_history_and_export() {
    isolated(attachments::media).await;
}

#[path = "docs/page_state.rs"]
mod page_state;

#[tokio::test]
async fn docs_page_lifecycle_preserves_subtrees() {
    isolated(page_state::verify).await;
}

#[path = "docs/page_copy.rs"]
mod page_copy;

#[tokio::test]
async fn docs_page_copy_is_atomic_and_independent() {
    isolated(page_copy::verify).await;
}

#[path = "docs/database.rs"]
mod database;

#[tokio::test]
async fn docs_database_source_rows_and_package() {
    isolated(database::verify).await;
}

#[path = "docs/properties.rs"]
mod properties;

#[tokio::test]
async fn docs_database_property_values_and_access() {
    isolated(properties::verify).await;
}

#[path = "docs/structure.rs"]
mod structure;

#[tokio::test]
async fn docs_database_structure_lock_and_rows() {
    isolated(structure::verify).await;
}

#[path = "docs/database_copy.rs"]
mod database_copy;

#[tokio::test]
async fn docs_database_copy_modes_and_atomicity() {
    isolated(database_copy::verify).await;
}

#[path = "docs/database_access.rs"]
mod database_access;

#[tokio::test]
async fn docs_database_owner_controls_structure_access() {
    isolated(database_access::verify).await;
}

#[path = "docs/database_columns.rs"]
mod database_columns;

#[tokio::test]
async fn docs_database_member_column_limits() {
    isolated(database_columns::verify).await;
}

#[path = "docs/database_rows.rs"]
mod database_rows;

#[tokio::test]
async fn docs_database_member_row_limits() {
    isolated(database_rows::verify).await;
}

#[path = "docs/database_options.rs"]
mod database_options;

#[tokio::test]
async fn docs_database_property_options() {
    isolated(database_options::verify).await;
}

#[path = "docs/database_order.rs"]
mod database_order;

#[tokio::test]
async fn docs_database_property_order() {
    isolated_at(Some(20261215000010), database_order::verify).await;
}

#[path = "docs/database_fields.rs"]
mod database_fields;

#[tokio::test]
async fn docs_database_schedule_contacts_and_locations() {
    isolated_at(Some(20261215000009), database_fields::verify).await;
}

#[path = "docs/database_records.rs"]
mod database_records;

#[tokio::test]
async fn docs_database_record_migration() {
    isolated_at(Some(20261215000007), database_records::migration).await;
}

#[tokio::test]
async fn docs_database_row_records() {
    isolated(database_records::verify).await;
}

#[path = "docs/database_assignees.rs"]
mod database_assignees;

#[tokio::test]
async fn docs_database_assignees_and_visibility() {
    isolated(database_assignees::verify).await;
}

#[path = "docs/database_inline.rs"]
mod database_inline;

#[tokio::test]
async fn docs_database_inline() {
    isolated_at(Some(20261215000011), database_inline::verify).await;
}

#[path = "docs/database_sources.rs"]
mod database_sources;

#[tokio::test]
async fn docs_database_sources() {
    isolated_at(Some(20261215000012), database_sources::verify).await;
}

#[path = "docs/database_files.rs"]
mod database_files;

#[tokio::test]
async fn docs_database_files() {
    isolated_at(Some(20261215000013), database_files::verify).await;
}

#[tokio::test]
async fn docs_database_files_storage() {
    isolated_at(Some(20261215000013), database_files::storage).await;
}

#[path = "docs/database_relations.rs"]
mod database_relations;

#[tokio::test]
async fn docs_database_relations() {
    isolated_at(Some(20261215000014), database_relations::verify).await;
}

#[path = "docs/database_actions.rs"]
mod database_actions;

#[tokio::test]
async fn docs_database_actions() {
    isolated_at(Some(20261215000016), database_actions::verify).await;
}

#[path = "docs/database_calculations.rs"]
mod database_calculations;

#[tokio::test]
async fn docs_database_calculations() {
    isolated_at(Some(20261215000015), database_calculations::verify).await;
}

#[path = "docs/database_notices.rs"]
mod database_notices;

#[tokio::test]
async fn docs_database_notices() {
    isolated_at(Some(20261216000011), database_notices::verify).await;
}

#[path = "docs/database_scheduled.rs"]
mod database_scheduled;

#[tokio::test]
async fn docs_database_scheduled() {
    isolated_at(Some(20261216000010), database_scheduled::verify).await;
}

#[path = "docs/database_automations.rs"]
mod database_automations;

#[tokio::test]
async fn docs_database_automations() {
    isolated_at(Some(20261216000009), database_automations::verify).await;
}

#[path = "docs/database_row_repeat.rs"]
mod database_row_repeat;

#[tokio::test]
async fn docs_database_row_repeat() {
    isolated_at(Some(20261216000008), database_row_repeat::verify).await;
}

#[path = "docs/database_row_templates.rs"]
mod database_row_templates;

#[tokio::test]
async fn docs_database_row_templates() {
    isolated_at(Some(20261216000007), database_row_templates::verify).await;
}

#[path = "docs/database_sprints.rs"]
mod database_sprints;

#[tokio::test]
async fn docs_database_sprints() {
    isolated_at(Some(20261216000006), database_sprints::verify).await;
}

#[path = "docs/database_tasks.rs"]
mod database_tasks;

#[tokio::test]
async fn docs_database_tasks() {
    isolated_at(Some(20261216000005), database_tasks::verify).await;
}

#[path = "docs/database_feed.rs"]
mod database_feed;

#[tokio::test]
async fn docs_database_feed() {
    isolated_at(Some(20261216000003), database_feed::verify).await;
}

#[path = "docs/database_views.rs"]
mod database_views;

#[tokio::test]
async fn docs_database_views() {
    isolated_at(Some(20261215000017), database_views::verify).await;
}

#[tokio::test]
async fn docs_database_view_groups_upgrade() {
    isolated_at(Some(20261215000018), database_views::upgrade).await;
}

#[tokio::test]
async fn docs_database_view_cards_upgrade() {
    isolated_at(Some(20261215000019), database_views::cards_upgrade).await;
}

#[tokio::test]
async fn docs_database_view_map_upgrade() {
    isolated_at(Some(20261216000002), database_views::upgrade_with_chart).await;
}

#[tokio::test]
async fn docs_database_view_dashboard_upgrade() {
    isolated_at(Some(20261215000022), database_views::upgrade_with_chart).await;
}

#[tokio::test]
async fn docs_database_view_charts_upgrade() {
    isolated_at(Some(20261215000021), database_views::calendar_upgrade).await;
}

#[tokio::test]
async fn docs_database_view_calendar_upgrade() {
    isolated_at(Some(20261215000020), database_views::calendar_upgrade).await;
}

#[path = "docs/home.rs"]
mod home;

#[tokio::test]
async fn docs_home_first_visit_and_permissions() {
    isolated(home::verify).await;
}

#[tokio::test]
async fn docs_home_existing_documents() {
    isolated_at(Some(20261215000023), home::upgrade).await;
}

#[path = "docs/database_forms.rs"]
mod database_forms;
#[tokio::test]
async fn docs_database_forms() {
    isolated(database_forms::verify).await;
}

#[path = "docs/public_forms.rs"]
mod public_forms;
#[path = "docs/public_reading.rs"]
mod public_reading;
#[path = "docs/retained_view.rs"]
mod retained_view;
#[tokio::test]
async fn docs_public_forms() {
    isolated(public_forms::verify).await;
}

#[path = "docs/wiki.rs"]
mod wiki;

#[tokio::test]
async fn docs_wiki() {
    isolated_at(Some(20261216000004), wiki::verify).await;
}

#[path = "docs/drive_outline.rs"]
mod drive_outline;

#[path = "docs/readership.rs"]
mod readership;
#[path = "docs/restore_paragraph.rs"]
mod restore_paragraph;
#[path = "docs/versions.rs"]
mod versions;
