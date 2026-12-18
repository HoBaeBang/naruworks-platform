use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[test]
fn docs_page_subscriptions_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let sub = &api["paths"]["/api/v1/docs/documents/{id}/subscription"];
    for method in ["get", "put"] {
        for code in ["200", "401", "403", "404"] {
            assert!(sub[method]["responses"][code].is_object());
        }
    }
    assert!(sub["put"]["responses"]["409"].is_object());
    let schemas = &api["components"]["schemas"];
    for name in ["NoticeItem", "NoticePageLink"] {
        assert!(schemas[name]["properties"]["commentId"].is_object());
    }
    for name in ["SetSubscription", "PageSubscription"] {
        assert!(schemas[name]["properties"]["enabled"].is_object());
        assert!(schemas[name]["properties"]["version"].is_object());
    }
}

fn create(text: &str) -> Value {
    json!({"action":"create","text":text,"changeId":Uuid::new_v4()})
}
fn subscribe() -> Value {
    json!({"enabled":true,"version":null})
}
fn setting(state: &Value, enable: bool) -> Value {
    json!({"enabled":enable,"version":state["version"]})
}

#[tokio::test]
async fn docs_page_subscriptions() {
    isolated_at(Some(20261218000006), verify).await;
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        doc,
        file,
        ..
    } = fixture;
    let other = Client::new(pool, &key, guest.member).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let sub = format!("{path}/subscription");
    let threads = format!("{path}/threads");
    let inbox = format!("{path}/notifications");
    let configure =
        async |client: &Client, input: &Value| client.send(&app, "PUT", &sub, Some(input)).await;
    let read = async |who: &Client| who.request(&app, &sub, None).await;
    let deliver = async |who: &Client, cmd: &Value| who.request(&app, &threads, Some(cmd)).await;
    let list = async |who: &Client| {
        let (status, data) = who.request(&app, &inbox, None).await;
        assert_eq!(status, 200);
        data
    };
    let mark = async |who: &Client, id: &Value| {
        who.send(
            &app,
            "PUT",
            &format!("{inbox}/{}/read", id.as_str().unwrap()),
            Some(&json!({})),
        )
        .await
    };
    let share = async |allow: bool| {
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
            VALUES ($1,$2,'view',$3) ON CONFLICT(file_id,grantee_member_id) DO UPDATE SET download_allowed=excluded.download_allowed")
            .bind(file).bind(guest.member).bind(allow).execute(pool).await.unwrap();
    };
    let visible = async |v: bool| {
        sqlx::query("UPDATE services SET visible=$1 WHERE slug='naru-docs'")
            .bind(v)
            .execute(pool)
            .await
            .unwrap();
    };
    visible(true).await;
    // 직전 스키마의 원문과 댓글에는 과거 구독이나 알림이 생기지 않는다.
    sqlx::query("WITH t AS(INSERT INTO docs_threads(document_id,id) VALUES($1,gen_random_uuid()) RETURNING id)
        INSERT INTO docs_thread_comments(document_id,id,thread_id,author_id,body) SELECT $1,id,id,$2,'이행 이전 댓글' FROM t")
        .bind(doc).bind(owner.member).execute(pool).await.unwrap();
    run_migrations(pool).await.unwrap();
    assert_eq!(read(&guest).await.0, 404);
    share(false).await;
    assert_eq!(configure(&guest, &subscribe()).await.0, 404);
    share(true).await;
    let state = read(&guest).await.1;
    assert_eq!(state["enabled"], false);
    assert!(state["version"].is_null());
    let forged = Request::builder()
        .uri(&sub)
        .method("PUT")
        .header(header::COOKIE, &guest.cookie)
        .header("x-csrf-token", &guest.csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"enabled":true,"memberId":owner.member}).to_string(),
        ))
        .unwrap();
    assert_eq!(app.clone().oneshot(forged).await.unwrap().status(), 422);
    let req = Request::builder()
        .uri(&sub)
        .method("PUT")
        .header(header::COOKIE, &guest.cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    let on = subscribe();
    let (a, b) = tokio::join!(configure(&guest, &on), configure(&other, &on));
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert!(a.1["version"].is_string());
    assert_eq!(a.1["version"], b.1["version"]);
    assert_eq!(configure(&owner, &on).await.0, 200);
    assert_eq!(list(&guest).await["items"], json!([]));
    assert_eq!(deliver(&guest, &create("허용되지 않은 작성")).await.0, 403);
    let q = create("비공개 댓글");
    let (one, two) = tokio::join!(deliver(&owner, &q), deliver(&owner, &q));
    assert_eq!((one.0, two.0), (StatusCode::OK, StatusCode::OK));
    let id = &one.1["threads"][0]["id"];
    let reply =
        json!({"action":"reply","threadId":id,"changeId":Uuid::new_v4(),"text":"비공개 답글"});
    for _ in 0..2 {
        assert_eq!(deliver(&owner, &reply).await.0, 200);
    }
    let react = json!({"action":"react","commentId":id,"changeId":Uuid::new_v4(),"kind":"like","active":true});
    assert_eq!(deliver(&owner, &react).await.0, 200);
    assert_eq!(list(&owner).await["unread"], 0);
    let received = list(&other).await;
    assert_eq!(received["unread"], 2);
    assert_eq!(received["items"].as_array().unwrap().len(), 2);
    assert_eq!(received["items"][0]["kind"], "reply");
    assert_eq!(received["items"][1]["kind"], "comment");
    assert_eq!(received["items"][1]["commentId"], *id);
    assert_eq!(received["items"][1]["pageId"], Value::Null);
    assert!(!received.to_string().contains("비공개"));
    assert!(!received.to_string().contains(&owner.member.to_string()));
    let notice = &received["items"][0]["id"];
    assert_eq!(mark(&owner, notice).await.0, 404);
    let (x, y) = tokio::join!(mark(&guest, notice), mark(&other, notice));
    assert_eq!(x.0, 200);
    assert_eq!(x.1, y.1);
    assert_eq!(x.1["commentId"], received["items"][0]["commentId"]);
    assert_eq!(list(&other).await["unread"], 1);
    assert_eq!(
        guest
            .request(&app, &format!("{inbox}?offset=50"), None)
            .await
            .1["unread"],
        1
    );
    let capture = docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let off = setting(&a.1, false);
    assert_eq!(configure(&other, &off).await.0, 200);
    assert_eq!(configure(&other, &off).await.0, 200);
    assert_eq!(configure(&guest, &on).await.0, 409);
    let resub = setting(&read(&guest).await.1, true);
    assert_eq!(configure(&guest, &resub).await.0, 200);
    assert_eq!(configure(&guest, &off).await.0, 409);
    assert_eq!(mark(&guest, notice).await.0, 404);
    assert_eq!(list(&guest).await["items"], json!([]));
    // 구독만 달라져도 본문·댓글 패키지의 최신성은 그대로다.
    assert!(capture.publish(pool, &store).await.unwrap());
    let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert!(saved["threads"].is_array());
    for private in [
        "subscription",
        "notification",
        notice.as_str().unwrap(),
        a.1["version"].as_str().unwrap(),
        read(&owner).await.1["version"].as_str().unwrap(),
    ] {
        assert!(!saved.to_string().to_lowercase().contains(private));
    }
    for revoke in ["download", "delete"] {
        assert_eq!(deliver(&owner, &create("회수 이전")).await.0, 200);
        let before = list(&guest).await;
        assert_eq!(before["unread"], 1);
        if revoke == "download" {
            share(false).await;
        } else {
            sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
                .bind(file)
                .execute(pool)
                .await
                .unwrap();
        }
        assert_eq!(read(&guest).await.0, 404);
        assert_eq!(guest.request(&app, &inbox, None).await.0, 404);
        assert_eq!(deliver(&owner, &create("회수 중")).await.0, 200);
        share(true).await;
        assert_eq!(mark(&guest, &before["items"][0]["id"]).await.0, 404);
        let current = read(&guest).await.1;
        assert_eq!(current["enabled"], false);
        assert_eq!(configure(&guest, &on).await.0, 409);
        assert_eq!(configure(&guest, &setting(&current, true)).await.0, 200);
        assert_eq!(list(&guest).await["items"], json!([]));
    }
    visible(false).await;
    assert_eq!(read(&guest).await.0, 404);
    assert_eq!(deliver(&owner, &create("중지")).await.0, 404);
    visible(true).await;
    for state in ["suspended=true", "withdrawn_at=now()"] {
        sqlx::query(&format!("UPDATE members SET {state} WHERE id=$1"))
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_ne!(read(&guest).await.0, 200);
        assert_eq!(deliver(&owner, &create("수신 불가")).await.0, 200);
        sqlx::query("UPDATE members SET suspended=false,withdrawn_at=NULL WHERE id=$1")
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(list(&guest).await["unread"], 0);
    }
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&guest).await.0, 401);
    assert_eq!(guest.request(&app, &inbox, None).await.0, 401);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_page_subscriptions_revoke_during_delivery() {
    isolated(revocation).await;
}

async fn revocation(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        doc,
        file,
        ..
    } = fixture;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(
        guest
            .send(
                &app,
                "PUT",
                &format!("{path}/subscription"),
                Some(&subscribe())
            )
            .await
            .0,
        200
    );
    // 회수가 커밋 전인 동안 다른 트랜잭션이 예전 구독을 읽는다. 실제 잠금 대기를 보고 회수를 확정한다.
    let mut revoke = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(&mut *revoke)
        .await
        .unwrap();
    let commit = async {
        timeout(Duration::from_secs(6), async {
            loop {
                if sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE NOT granted
                     AND pg_backend_pid()=ANY(pg_blocking_pids(pid)))",
                )
                .fetch_one(&mut *revoke)
                .await
                .unwrap()
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("댓글 전달이 공유 회수를 기다려야 한다");
        revoke.commit().await.unwrap();
    };
    let threads = format!("{path}/threads");
    let cmd = create("공유 회수 중 저장");
    let (saved, ()) = tokio::join!(owner.request(&app, &threads, Some(&cmd)), commit);
    assert_eq!(saved.0, 200);
    assert_eq!(saved.1["threads"].as_array().unwrap().len(), 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_comment_notifications")
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
}

fn page(snapshot: &Value, id: Uuid) -> &Value {
    snapshot["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
}

#[tokio::test]
async fn docs_page_subscriptions_visibility() {
    isolated(visibility).await;
}

async fn visibility(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        doc,
        file,
        key,
        owner,
        guest,
        ..
    } = fixture;
    let app = router(pool, &key);
    let [folder, db, row, _, leaf, other, note, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let sub = |id: Uuid| format!("{path}/subscription?pageId={id}");
    let watch = async |id: Uuid| {
        guest
            .send(&app, "PUT", &sub(id), Some(&subscribe()))
            .await
            .0
    };
    let state = async |id: Uuid| guest.request(&app, &sub(id), None).await;
    let inbox = format!("{path}/notifications");
    let notify = async |page: Uuid, cmd: Value| {
        let res = owner
            .request(&app, &format!("{path}/threads?pageId={page}"), Some(&cmd))
            .await;
        assert_eq!(res.0, 200);
        res.1["threads"][0]["id"].clone()
    };
    let list = async || {
        let (status, items) = guest.request(&app, &inbox, None).await;
        assert_eq!(status, 200);
        items
    };
    let mark = async |id: &Value| {
        guest
            .send(
                &app,
                "PUT",
                &format!("{inbox}/{}/read", id.as_str().unwrap()),
                Some(&json!({})),
            )
            .await
            .0
    };
    let snap = async |id: Uuid| {
        owner
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await
            .1
    };
    let initial = snap(db).await;
    let source = &page(&initial, db)["sourceId"];
    let prop = &page(&initial, db)["properties"][0]["id"];
    let row_id = &page(&initial, row)["rowId"];
    let op = async |operation: Value| {
        let current = snap(db).await;
        let cmd = json!({"baseSeq":current["headSeq"],"pageId":db,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"operation":operation});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200
        );
    };
    let change =
        async |c: Value| op(json!({"action":"database","sourceId":source,"change":c})).await;
    let field = async |mode: &str| {
        change(json!({"action":"setColumnAccess","propertyId":prop,"memberId":guest.member,"mode":mode})).await
    };
    let limit = async |mode: &str| {
        change(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
            .await
    };
    let comment = || json!({"action":"create","changeId":Uuid::new_v4(),"propertyId":prop,"text":"보이는 속성에만 알림"});
    assert_eq!(watch(Uuid::new_v4()).await, 404);
    for id in [row, leaf, note] {
        assert_eq!(watch(id).await, 200);
    }
    notify(other, create("다른 행")).await;
    notify(folder, create("다른 페이지")).await;
    assert_eq!(list().await["unread"], 0);
    let thread = notify(row, comment()).await;
    let first = list().await;
    assert_eq!(first["unread"], 1);
    let id = &first["items"][0]["id"];
    assert_eq!(first["items"][0]["commentId"], thread);
    assert!(!first.to_string().contains(prop.as_str().unwrap()));
    field("hidden").await;
    assert_eq!(list().await["items"], json!([]));
    assert_eq!(mark(id).await, 404);
    notify(row,json!({"action":"reply","threadId":thread,"changeId":Uuid::new_v4(),"text":"숨긴 속성의 답글"})).await;
    notify(row, comment()).await;
    field("readOnly").await;
    assert_eq!(list().await["unread"], 1);
    notify(row, comment()).await;
    assert_eq!(list().await["unread"], 2);
    limit("hidden").await;
    assert_eq!(watch(leaf).await, 404);
    assert_eq!(state(row).await.0, 404);
    assert_eq!(list().await["unread"], 0);
    assert_eq!(mark(id).await, 404);
    notify(leaf, create("숨긴 행의 하위 페이지")).await;
    notify(row, comment()).await;
    limit("readOnly").await;
    assert_eq!(list().await["unread"], 2);
    let nested = notify(leaf, create("하위 페이지")).await;
    assert_eq!(list().await["unread"], 3);
    assert_eq!(list().await["items"][0]["commentId"], nested);
    // 같은 행을 복제해도 개인 구독과 알림이 따라오지 않는다.
    let copy = Uuid::new_v4();
    op(json!({"action":"duplicatePage","id":copy,"title":"사본","includeData":true})).await;
    let copied = snap(copy).await;
    let copied_row = serde_json::from_value(
        copied["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy))
            .unwrap()["id"]
            .clone(),
    )
    .unwrap();
    assert_eq!(state(copied_row).await.1["enabled"], false);
    notify(copied_row, create("사본")).await;
    assert_eq!(list().await["unread"], 3);
    for value in ["archived", "trashed", "locked", "active"] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(value)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap();
        if matches!(value, "archived" | "trashed") {
            assert_eq!(list().await["unread"], 0);
            assert_eq!(state(leaf).await.0, 404);
            assert_eq!(mark(id).await, 404);
        } else {
            assert_eq!(list().await["unread"], 3);
            assert_eq!(state(leaf).await.1["enabled"], true);
        }
    }
    field("inherit").await;
    limit("inherit").await;
    change(json!({"action":"setStructureLock","locked":false})).await;
    change(json!({"action":"deleteProperty","propertyId":prop,"confirm":true})).await;
    assert_eq!(list().await["unread"], 1);
    assert_eq!(mark(id).await, 404);
    notify(note, create("메모")).await;
    assert_eq!(list().await["unread"], 2);
    sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND page_id=$2")
        .bind(doc)
        .bind(note)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM docs_pages WHERE document_id=$1 AND id=$2")
        .bind(doc)
        .bind(note)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(list().await["unread"], 1);
    assert_eq!(state(note).await.0, 404);
}
