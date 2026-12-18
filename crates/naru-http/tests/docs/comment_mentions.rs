use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[test]
fn docs_comment_mentions_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let post = &api["paths"]["/api/v1/docs/documents/{id}/threads/mention-choices"]["post"];
    for code in ["200", "401", "403", "404", "409", "422"] {
        assert!(post["responses"][code].is_object());
    }
    let schema = &api["components"]["schemas"];
    for name in ["CommentSearch", "CommentChoices"] {
        assert!(schema[name].is_object());
    }
    assert!(schema["ThreadCommand"].to_string().contains("mention"));
    assert!(schema["PageComment"]["properties"]["mentionedMe"].is_object());
    assert!(!schema["CommentChoices"].to_string().contains("memberId"));
}

fn create(choice: &Value) -> Value {
    json!({"action":"create","text":"안내문 검토","mention":choice,"changeId":Uuid::new_v4()})
}

async fn prepare(pool: &PgPool, owner: &Client, guest: &Client, file: Uuid) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    for (id, name) in [(owner.member, "전시 담당"), (guest.member, "홍보 담당")] {
        sqlx::query("UPDATE members SET google_name=$2 WHERE id=$1")
            .bind(id)
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES($1,$2,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn docs_comment_mentions() {
    isolated_at(Some(20261218000007), verify).await;
}
async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    let other = Client::new(pool, &key, guest.member).await;
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    let outsider = Client::new(pool, &key, Uuid::new_v4()).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let lookup = format!("{base}/mention-choices");
    let inbox = format!("{path}/notifications");
    let sub = format!("{path}/subscription");
    let search = async |who: &Client, name: &str| {
        who.request(&app, &lookup, Some(&json!({"name":name})))
            .await
    };
    let send = async |who: &Client, cmd: &Value| who.request(&app, &base, Some(cmd)).await;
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
    let archive = async || {
        assert!(
            docs_packages::capture(pool, doc)
                .await
                .unwrap()
                .unwrap()
                .publish(pool, &store)
                .await
                .unwrap()
        );
        let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
        serde_json::from_reader::<_, Value>(zip.by_name("document.json").unwrap()).unwrap()
    };
    prepare(pool, &owner, &guest, file).await;
    sqlx::query("WITH t AS (INSERT INTO docs_threads(document_id,id) VALUES ($1,gen_random_uuid()) RETURNING id)
        INSERT INTO docs_thread_comments(document_id,id,thread_id,author_id,body) SELECT $1,id,id,$2,'기존 댓글' FROM t")
        .bind(doc).bind(owner.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    assert!(
        archive().await["threads"][0]["comments"][0]
            .get("mentioned")
            .is_none()
    );
    run_migrations(pool).await.unwrap();
    assert_eq!(
        owner.request(&app, &base, None).await.1["threads"][0]["comments"][0]["mentioned"],
        false
    );
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'edit',true)")
        .bind(file).bind(editor.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE members SET google_name='홍보 담당' WHERE id=$1")
        .bind(outsider.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&outsider, "홍보 담당").await.0, 404);
    assert_eq!(search(&guest, "전시 담당").await.0, 403);
    let req = Request::builder()
        .uri(&lookup)
        .method("POST")
        .header(header::COOKIE, &guest.cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    for invalid in ["", "  ", "＠", "@", "가\n나", &"가".repeat(101)] {
        assert_eq!(search(&owner, invalid).await.0, 422);
    }
    for unknown in ["전시 담당", "홍보", "없음"] {
        let (status, data) = search(&owner, unknown).await;
        assert_eq!(status, 200);
        assert_eq!(data["items"], json!([]));
    }
    // 표시 이름 자체가 계정 식별자처럼 보여도 검색 후보와 작성자에 노출하지 않는다.
    let private_name = editor.member.to_string();
    sqlx::query("UPDATE members SET google_name=$2 WHERE id=$1")
        .bind(editor.member)
        .bind(&private_name)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&owner, &private_name).await.1["items"], json!([]));
    let malformed = send(&owner, &create(&json!({"memberId":editor.member}))).await;
    assert_eq!(malformed.0, 422);
    assert!(!malformed.1.to_string().contains(&private_name));
    let plain = send(&editor, &create(&Value::Null)).await;
    assert_eq!(plain.0, 200);
    assert!(plain.1["threads"][0]["comments"][0]["author"].is_null());
    assert!(!plain.1.to_string().contains(&private_name));
    let found = search(&owner, "홍보 담당").await.1;
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    let item = &found["items"][0];
    assert!(item["label"].as_str().unwrap().starts_with("홍보 담당 · "));
    assert!(!found.to_string().contains(&guest.member.to_string()));
    let choice = &item["choice"];
    assert_eq!(choice.as_str().unwrap().len(), 64);
    assert_eq!(send(&owner, &create(&json!("잘못된 선택"))).await.0, 422);
    assert_eq!(send(&owner, &create(&json!("0".repeat(64)))).await.0, 409);
    assert_eq!(send(&editor, &create(choice)).await.0, 409);
    let toggle = async |user: &Client, enabled: bool, version: &Value| {
        user.send(
            &app,
            "PUT",
            &sub,
            Some(&json!({"enabled":enabled,"version":version})),
        )
        .await
        .1
    };
    let watching = toggle(&guest, true, &Value::Null).await;
    toggle(&editor, true, &Value::Null).await;
    let command = create(choice);
    let (a, b) = tokio::join!(send(&owner, &command), send(&owner, &command));
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    let id = &a.1["threads"][0]["id"];
    let comment = &a.1["threads"][0]["comments"][0];
    assert_eq!(comment["mentioned"], true);
    assert_eq!(comment["mentionedMe"], false);
    for marker in [
        "홍보 담당",
        choice.as_str().unwrap(),
        &guest.member.to_string(),
    ] {
        assert!(!comment.to_string().contains(marker));
    }
    let mut changed = command.clone();
    changed["mention"] = Value::Null;
    assert_eq!(send(&owner, &changed).await.0, 409);
    assert_eq!(
        guest.request(&app, &base, None).await.1["threads"][0]["comments"][0]["mentionedMe"],
        true
    );
    assert_eq!(
        editor.request(&app, &base, None).await.1["threads"][0]["comments"][0]["mentionedMe"],
        false
    );
    assert_eq!(list(&owner).await["unread"], 0);
    let received = list(&guest).await;
    assert_eq!(received["unread"], 1);
    assert_eq!(received["items"][0]["kind"], "mention");
    assert_eq!(received["items"][0]["commentId"], *id);
    assert!(!received.to_string().contains("안내문 검토"));
    assert_eq!(list(&editor).await["items"][0]["kind"], "comment");
    toggle(&guest, false, &watching["version"]).await;
    let notice = &received["items"][0]["id"];
    assert_eq!(mark(&owner, notice).await.0, 404);
    let (a, b) = tokio::join!(mark(&guest, notice), mark(&other, notice));
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(a.1["commentId"], *id);
    assert_eq!(list(&guest).await["unread"], 0);
    let reply_target = json!({"name":"홍보 담당","threadId":id});
    let reply_choice =
        owner.request(&app, &lookup, Some(&reply_target)).await.1["items"][0]["choice"].clone();
    let reply = |value: &Value| json!({"action":"reply","threadId":id,"text":"답글 확인","changeId":Uuid::new_v4(),"mention":value});
    assert_eq!(send(&owner, &reply(choice)).await.0, 409);
    assert_eq!(send(&owner, &create(&reply_choice)).await.0, 409);
    let ans = reply(&reply_choice);
    assert_eq!(send(&owner, &ans).await.0, 200);
    assert_eq!(send(&owner, &ans).await.0, 200);
    let after = list(&guest).await;
    assert_eq!(after["unread"], 1);
    assert_eq!(after["items"].as_array().unwrap().len(), 2);
    assert_eq!(after["items"][0]["kind"], "mention");
    let saved = archive().await;
    assert_eq!(
        saved["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == *id)
            .unwrap()["comments"][1]["mentioned"],
        true
    );
    for private in [
        "홍보 담당",
        "recipient",
        "mentionedMe",
        choice.as_str().unwrap(),
        notice.as_str().unwrap(),
        &guest.member.to_string(),
    ] {
        assert!(!saved.to_string().contains(private));
    }
    assert_eq!(send(&owner,&json!({"action":"resolve","threadId":id,"version":2,"resolved":true,"changeId":Uuid::new_v4()})).await.0,200);
    assert_eq!(
        owner.request(&app, &lookup, Some(&reply_target)).await.0,
        409
    );
    sqlx::query("UPDATE members SET google_name='홍보 담당' WHERE id=$1")
        .bind(editor.member)
        .execute(pool)
        .await
        .unwrap();
    let same = search(&owner, "홍보 담당").await.1;
    assert_eq!(same["items"].as_array().unwrap().len(), 2);
    assert_ne!(same["items"][0]["label"], same["items"][1]["label"]);
    assert_ne!(same["items"][0]["choice"], same["items"][1]["choice"]);
    sqlx::query("UPDATE members SET google_name='홍보실' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&owner, &create(choice)).await.0, 409);
    assert_eq!(outsider.request(&app, &path, None).await.0, 404);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM member_file_shares WHERE file_id=$1")
            .bind(file)
            .fetch_one(pool)
            .await
            .unwrap(),
        2
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_comment_mentions_revocation() {
    isolated(revocation).await;
}
async fn revocation(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    let app = router(pool, &key);
    prepare(pool, &owner, &guest, file).await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let inbox = format!("{path}/notifications");
    let lookup = format!("{base}/mention-choices");
    let search = async || {
        owner
            .request(&app, &lookup, Some(&json!({"name":"홍보 담당"})))
            .await
    };
    let choose = async || search().await.1["items"][0]["choice"].clone();
    let send = async |cmd: &Value| owner.request(&app, &base, Some(cmd)).await.0;
    let count = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM docs_comment_mentions WHERE document_id=$1",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let before = choose().await;
    let sent = create(&before);
    assert_eq!(send(&sent).await, 200);
    assert_eq!(count().await, 1);
    let notice = guest.request(&app, &inbox, None).await.1["items"][0]["id"].clone();
    let read = async || {
        guest
            .send(
                &app,
                "PUT",
                &format!("{inbox}/{}/read", notice.as_str().unwrap()),
                Some(&json!({})),
            )
            .await
            .0
    };
    for state in ["suspended=true", "withdrawn_at=now()"] {
        sqlx::query(&format!("UPDATE members SET {state} WHERE id=$1"))
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(search().await.1["items"], json!([]));
        assert_ne!(read().await, 200);
        assert_eq!(send(&create(&before)).await, 409);
        sqlx::query("UPDATE members SET suspended=false,withdrawn_at=NULL WHERE id=$1")
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search().await.0, 404);
    assert_eq!(read().await, 404);
    assert_eq!(send(&create(&before)).await, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();

    // 조회 후 공유 삭제가 진행되는 구간을 실제 잠금 대기로 재현한다.
    let mut revoke = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(&mut *revoke)
        .await
        .unwrap();
    let commit = async {
        timeout(Duration::from_secs(6),async{
            loop {
                if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE NOT granted AND pg_backend_pid()=ANY(pg_blocking_pids(pid)))")
                    .fetch_one(&mut *revoke).await.unwrap(){break;}
                tokio::task::yield_now().await;
            }
        }).await.expect("멘션 확정 전에 현재 공유를 다시 확인해야 한다");
        revoke.commit().await.unwrap();
    };
    let pending = create(&before);
    let (status, ()) = tokio::join!(send(&pending), commit);
    assert_eq!(status, 409);
    assert_eq!(count().await, 0);
    assert_eq!(
        owner.request(&app, &base, None).await.1["threads"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(search().await.1["items"], json!([]));
    assert_eq!(send(&sent).await, 200);
    assert_eq!(count().await, 0);
    prepare(pool, &owner, &guest, file).await;
    assert_eq!(read().await, 404);
    assert_eq!(guest.request(&app, &inbox, None).await.1["unread"], 0);
    assert_eq!(send(&pending).await, 409);
    let renewed = choose().await;
    assert_ne!(renewed, before);
    assert_eq!(send(&create(&renewed)).await, 200);
    let grant = format!("/api/v1/drive/files/{file}/shares/{}", guest.member);
    let allow = async |value: bool| {
        owner
            .send(
                &app,
                "PUT",
                &grant,
                Some(&json!({"role":"view","downloadAllowed":value})),
            )
            .await
            .0
    };
    assert_eq!(allow(false).await, 200);
    assert_eq!(count().await, 0);
    assert_eq!(search().await.1["items"], json!([]));
    assert_eq!(allow(true).await, 200);
    assert_eq!(send(&create(&renewed)).await, 409);
    assert_eq!(send(&create(&choose().await)).await, 200);
    assert_eq!(count().await, 1);
    sqlx::query("UPDATE members SET withdrawn_at=now()-interval '40 days' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    naru_adapters::persistence::expiry::sweep(pool, chrono::Utc::now())
        .await
        .unwrap();
    assert_eq!(search().await.1["items"], json!([]));
    assert_eq!(count().await, 0);
    let surviving = owner.request(&app, &base, None).await.1;
    assert_eq!(surviving["threads"][0]["comments"][0]["mentioned"], true);
    assert!(!surviving.to_string().contains("홍보 담당"));
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search().await.0, 401);
}

#[tokio::test]
async fn docs_comment_mentions_visibility() {
    isolated(visibility).await;
}

fn page(snapshot: &Value, id: Uuid) -> &Value {
    snapshot["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
}

async fn visibility(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    prepare(pool, &owner, &guest, file).await;
    sqlx::query("UPDATE member_file_shares SET comment_allowed=true WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let app = router(pool, &key);
    let [folder, db, row, _, leaf, other, note, ..] = database_copy::seed(pool, doc).await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let lookup = async |who: &Client, id: Uuid, cmd: Value| {
        who.request(
            &app,
            &format!("{path}/threads/mention-choices?pageId={id}"),
            Some(&cmd),
        )
        .await
    };
    let send = async |id: Uuid, cmd: Value| {
        owner
            .request(&app, &format!("{path}/threads?pageId={id}"), Some(&cmd))
            .await
    };
    let list = async || {
        guest
            .request(&app, &format!("{path}/notifications"), None)
            .await
            .1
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
    let query = || json!({"name":"홍보 담당","propertyId":prop});
    let get = async || lookup(&owner, row, query()).await.1["items"].clone();
    let original = get().await[0]["choice"].clone();
    assert!(original.is_string());
    let comment = || json!({"action":"create","propertyId":prop,"changeId":Uuid::new_v4(),"mention":original,"text":"속성 멘션"});
    assert_eq!(send(other, comment()).await.0, 409);
    assert_eq!(send(row, create(&original)).await.0, 409);
    let first = send(row, comment()).await;
    assert_eq!(first.0, 200);
    let thread = &first.1["threads"][0]["id"];
    let reply = || json!({"name":"홍보 담당","threadId":thread});
    let reply_choice = lookup(&owner, row, reply()).await.1["items"][0]["choice"].clone();
    assert!(reply_choice.is_string());
    assert_eq!(lookup(&owner, other, reply()).await.0, 404);
    assert_eq!(
        lookup(
            &owner,
            row,
            json!({"name":"홍보 담당","threadId":thread,"propertyId":prop})
        )
        .await
        .0,
        422
    );
    let inbox = list().await;
    assert_eq!(inbox["unread"], 1);
    let notice = inbox["items"][0]["id"].as_str().unwrap();
    let mark = async || {
        guest
            .send(
                &app,
                "PUT",
                &format!("{path}/notifications/{notice}/read"),
                Some(&json!({})),
            )
            .await
            .0
    };
    field("hidden").await;
    assert_eq!(get().await, json!([]));
    assert_eq!(lookup(&owner, row, reply()).await.1["items"], json!([]));
    assert_eq!(lookup(&guest, row, query()).await.0, 404);
    assert_eq!(send(row, comment()).await.0, 409);
    assert_eq!(send(row,json!({"action":"reply","text":"숨김","threadId":thread,"mention":reply_choice,"changeId":Uuid::new_v4()})).await.0,409);
    assert_eq!(list().await["unread"], 0);
    assert_eq!(mark().await, 404);
    field("readOnly").await;
    assert_eq!(lookup(&guest, row, query()).await.0, 403);
    assert_eq!(get().await.as_array().unwrap().len(), 1);
    assert_eq!(list().await["unread"], 1);
    let name = || json!({"name":"홍보 담당"});
    let nested = lookup(&owner, leaf, name()).await.1["items"][0]["choice"].clone();
    assert_eq!(send(leaf, create(&nested)).await.0, 200);
    assert_eq!(send(note, create(&nested)).await.0, 409);
    limit("hidden").await;
    assert_eq!(list().await["unread"], 0);
    assert_eq!(mark().await, 404);
    assert_eq!(lookup(&owner, leaf, name()).await.1["items"], json!([]));
    assert_eq!(lookup(&guest, leaf, name()).await.0, 404);
    assert_eq!(send(leaf, create(&nested)).await.0, 409);
    limit("readOnly").await;
    assert_eq!(list().await["unread"], 2);
    assert_eq!(lookup(&guest, leaf, name()).await.0, 403);
    for state in ["locked", "archived", "trashed", "active"] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap();
        if state == "locked" {
            assert_eq!(lookup(&owner, leaf, name()).await.0, 403);
        }
        if matches!(state, "archived" | "trashed") {
            assert_eq!(lookup(&owner, leaf, name()).await.0, 404);
            assert_eq!(list().await["unread"], 0);
        }
    }
    let copy = Uuid::new_v4();
    op(json!({"action":"duplicatePage","id":copy,"title":"사본","includeData":true})).await;
    let copied = snap(copy).await;
    let copied_row: Uuid = serde_json::from_value(
        copied["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy))
            .unwrap()["id"]
            .clone(),
    )
    .unwrap();
    assert_eq!(
        owner
            .request(&app, &format!("{path}/threads?pageId={copied_row}"), None)
            .await
            .1["threads"],
        json!([])
    );
    assert_eq!(list().await["unread"], 2);
    change(json!({"action":"setStructureLock","locked":false})).await;
    change(json!({"action":"deleteProperty","propertyId":prop,"confirm":true})).await;
    assert_eq!(list().await["unread"], 1);
    assert_eq!(mark().await, 404);
    assert_eq!(lookup(&owner, row, reply()).await.0, 404);
}
