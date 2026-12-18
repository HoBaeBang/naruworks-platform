use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[test]
fn docs_editor_mentions_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let post = &api["paths"]["/api/v1/docs/documents/{id}/threads/editor-mention"]["post"];
    for code in ["200", "401", "403", "404", "409", "422"] {
        assert!(post["responses"][code].is_object());
    }
    let schema = &api["components"]["schemas"];
    for name in ["EditorTarget", "EditorMention"] {
        assert!(schema[name].is_object());
    }
    assert!(schema["ThreadCommand"].to_string().contains("mention"));
    assert!(schema["PageComment"]["properties"]["editorMention"].is_object());
    assert!(schema["Threads"]["properties"]["canMentionEditors"].is_object());
    assert_eq!(
        schema["EditorMention"]["properties"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
}

fn create(choice: &Value) -> Value {
    json!({"action":"create","text":"안내문 검토","mention":choice,"changeId":Uuid::new_v4()})
}

async fn share(pool: &PgPool, file: Uuid, member: Uuid, role: &str) {
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES($1,$2,$3,true)
        ON CONFLICT(file_id,grantee_member_id) DO UPDATE SET role=excluded.role,updated_at=clock_timestamp()")
        .bind(file).bind(member).bind(role).execute(pool).await.unwrap();
}

#[tokio::test]
async fn docs_editor_mentions() {
    isolated_at(Some(20261218000008), verify).await;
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
    let viewer = Client::new(pool, &key, Uuid::new_v4()).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let lookup = format!("{base}/editor-mention");
    let inbox = format!("{path}/notifications");
    let sub = format!("{path}/subscription");

    let preview =
        async |who: &Client, target: Value| who.request(&app, &lookup, Some(&target)).await;
    let choose = async || preview(&owner, json!({})).await.1["choice"].clone();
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

    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    share(pool, file, guest.member, "edit").await;
    share(pool, file, viewer.member, "view").await;
    sqlx::query("WITH t AS (INSERT INTO docs_threads(document_id,id) VALUES ($1,gen_random_uuid()) RETURNING id),
      c AS (INSERT INTO docs_thread_comments(document_id,id,thread_id,author_id,body,mentioned)
          SELECT $1,id,id,$2,'기존 멘션',true FROM t RETURNING id)
      INSERT INTO docs_comment_mentions(document_id,comment_id,recipient_id) SELECT $1,id,$3 FROM c")
      .bind(doc).bind(owner.member).bind(guest.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    let old = archive().await;
    assert_eq!(old["threads"][0]["comments"][0]["mentioned"], true);
    assert!(
        old["threads"][0]["comments"][0]
            .get("editorMention")
            .is_none()
    );
    run_migrations(pool).await.unwrap();
    share(pool, file, guest.member, "view").await;
    assert_eq!(list(&guest).await["items"][0]["kind"], "mention");
    assert_eq!(preview(&owner, json!({})).await.0, 409);
    assert_eq!(preview(&viewer, json!({})).await.0, 403);
    assert_eq!(preview(&editor, json!({})).await.0, 404);
    assert_eq!(
        preview(&owner, json!({"memberId":guest.member})).await.0,
        422
    );
    share(pool, file, guest.member, "edit").await;
    let first = choose().await;
    share(pool, file, editor.member, "edit").await;
    assert_eq!(send(&owner, &create(&first)).await.0, 409);
    let result = preview(&owner, json!({})).await;
    assert_eq!(result.0, 200);
    assert_eq!(result.1.as_object().unwrap().len(), 2);
    let choice = &result.1["choice"];
    assert!(choice.as_str().unwrap().starts_with("editors:"));
    assert_eq!(preview(&guest, json!({})).await.0, 403);
    assert_eq!(send(&guest, &create(choice)).await.0, 403);
    assert_eq!(send(&owner, &create(&json!([first, choice]))).await.0, 422);
    for user in [&owner, &guest] {
        assert_eq!(
            user.send(&app, "PUT", &sub, Some(&json!({"enabled":true})))
                .await
                .0,
            200
        );
    }
    let command = create(choice);
    let (a, b) = tokio::join!(send(&owner, &command), send(&owner, &command));
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(a.1["canMentionEditors"], true);
    let thread = &a.1["threads"][0];
    let id = &thread["id"];
    let comment = &thread["comments"][0];
    assert_eq!(comment["mentioned"], true);
    assert_eq!(comment["editorMention"], true);
    assert_eq!(comment["mentionedMe"], false);
    let mut changed = command.clone();
    changed["mention"] = Value::Null;
    assert_eq!(send(&owner, &changed).await.0, 409);
    assert_eq!(list(&owner).await["unread"], 0);
    assert_eq!(list(&viewer).await["unread"], 0);
    let received = list(&guest).await;
    assert_eq!(received["unread"], 2);
    assert_eq!(received["items"][0]["kind"], "editorMention");
    assert_eq!(received["items"][0]["commentId"], *id);
    assert_eq!(list(&editor).await["unread"], 1);
    let notice = &received["items"][0]["id"];
    assert_eq!(mark(&editor, notice).await.0, 404);
    let (one, two) = tokio::join!(mark(&guest, notice), mark(&other, notice));
    assert_eq!((one.0, two.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(list(&guest).await["unread"], 1);
    assert_eq!(list(&editor).await["unread"], 1);
    let target = json!({"threadId":id});
    let reply_choice = preview(&owner, target.clone()).await.1["choice"].clone();
    let reply = |v: &Value| json!({"action":"reply","text":"답글","mention":v,"threadId":id,"changeId":Uuid::new_v4()});
    assert_eq!(send(&owner, &reply(choice)).await.0, 409);
    assert_eq!(send(&owner, &create(&reply_choice)).await.0, 409);
    let answer = reply(&reply_choice);
    assert_eq!(send(&owner, &answer).await.0, 200);
    assert_eq!(send(&owner, &answer).await.0, 200);
    assert_eq!(list(&guest).await["unread"], 2);
    assert_eq!(list(&editor).await["unread"], 2);
    let saved = archive().await;
    let archived = saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == *id)
        .unwrap();
    assert_eq!(archived["comments"][1]["editorMention"], true);
    for data in [&saved, comment, &result.1] {
        let raw = data.to_string();
        for private in [
            "recipient",
            notice.as_str().unwrap(),
            &guest.member.to_string(),
            &editor.member.to_string(),
        ] {
            assert!(!raw.contains(private));
        }
    }
    for data in [&saved, comment, &received] {
        assert!(!data.to_string().contains(choice.as_str().unwrap()));
    }
    assert!(!saved.to_string().contains("mentionedMe"));
    for user in [&viewer, &guest, &editor] {
        let page = user.request(&app, &base, None).await.1;
        assert_eq!(page["canMentionEditors"], false);
        assert_eq!(
            page["threads"][0]["comments"][1]["mentionedMe"],
            user.member != viewer.member
        );
        assert!(!page.to_string().contains(&editor.member.to_string()));
    }
    share(pool, file, guest.member, "view").await;
    assert_eq!(list(&guest).await["items"].as_array().unwrap().len(), 1);
    assert_eq!(list(&guest).await["items"][0]["kind"], "mention");
    assert_eq!(mark(&guest, notice).await.0, 404);
    share(pool, file, guest.member, "edit").await;
    assert_eq!(mark(&guest, notice).await.0, 404);
    assert_eq!(send(&owner, &create(choice)).await.0, 409);
    assert_eq!(send(&owner, &command).await.0, 200);
    assert_eq!(list(&guest).await["unread"], 1);
    assert_eq!(list(&editor).await["unread"], 2);
    std::fs::remove_dir_all(root).unwrap();
}
#[tokio::test]
async fn docs_editor_mentions_revocation() {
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

    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    share(pool, file, guest.member, "edit").await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let inbox = format!("{path}/notifications");
    let search = async || {
        owner
            .request(&app, &format!("{base}/editor-mention"), Some(&json!({})))
            .await
    };
    let choose = async || search().await.1["choice"].clone();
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
        assert_eq!(search().await.0, 409);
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
    assert_eq!(search().await.0, 409);
    assert_eq!(send(&sent).await, 200);
    assert_eq!(count().await, 0);
    share(pool, file, guest.member, "edit").await;
    assert_eq!(read().await, 404);
    assert_eq!(guest.request(&app, &inbox, None).await.1["unread"], 0);
    assert_eq!(send(&pending).await, 409);
    let renewed = choose().await;
    assert_ne!(renewed, before);
    assert_eq!(send(&create(&renewed)).await, 200);
    sqlx::query("UPDATE members SET withdrawn_at=now()-interval '40 days' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    naru_adapters::persistence::expiry::sweep(pool, chrono::Utc::now())
        .await
        .unwrap();
    assert_eq!(search().await.0, 409);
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
async fn docs_editor_mentions_visibility() {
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
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    for user in [&editor, &guest] {
        share(pool, file, user.member, "edit").await;
    }
    let app = router(pool, &key);
    let [folder, db, row, _, leaf, other, note, ..] = database_copy::seed(pool, doc).await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let lookup = async |who: &Client, id: Uuid, cmd: Value| {
        who.request(
            &app,
            &format!("{path}/threads/editor-mention?pageId={id}"),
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

    let query = || json!({"propertyId":prop});
    let get = async || lookup(&owner, row, query()).await.1["choice"].clone();
    let original = get().await;
    assert!(original.is_string());
    let comment = |v: &Value| json!({"action":"create","propertyId":prop,"changeId":Uuid::new_v4(),"mention":v,"text":"속성 멘션"});
    assert_eq!(send(other, comment(&original)).await.0, 409);
    assert_eq!(send(row, create(&original)).await.0, 409);
    let first = send(row, comment(&original)).await;
    assert_eq!(first.0, 200);
    let thread = &first.1["threads"][0]["id"];
    let reply = || json!({"threadId":thread});
    let reply_choice = lookup(&owner, row, reply()).await.1["choice"].clone();
    assert!(reply_choice.is_string());
    assert_eq!(lookup(&owner, other, reply()).await.0, 404);
    assert_eq!(
        lookup(&owner, row, json!({"threadId":thread,"propertyId":prop}))
            .await
            .0,
        422
    );
    let second = async || {
        editor
            .request(&app, &format!("{path}/notifications"), None)
            .await
            .1["unread"]
            .clone()
    };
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
    assert_ne!(get().await, original);
    assert_eq!(send(row, comment(&original)).await.0, 409);
    assert_eq!(send(row,json!({"action":"reply","text":"숨김","threadId":thread,"mention":reply_choice,"changeId":Uuid::new_v4()})).await.0,409);
    assert_eq!(send(row, comment(&get().await)).await.0, 200);
    assert_eq!(list().await["unread"], 0);
    assert_eq!(second().await, 2);
    assert_eq!(mark().await, 404);
    field("readOnly").await;
    assert_eq!(list().await["unread"], 1);
    assert_eq!(send(row, comment(&get().await)).await.0, 200);
    assert_eq!(list().await["unread"], 2);
    let name = || json!({});
    let nested = lookup(&owner, leaf, name()).await.1["choice"].clone();
    assert_eq!(send(leaf, create(&nested)).await.0, 200);
    assert_eq!(send(note, create(&nested)).await.0, 409);
    limit("hidden").await;
    assert_eq!(list().await["unread"], 0);
    assert_eq!(mark().await, 404);
    assert_eq!(send(leaf, create(&nested)).await.0, 409);
    let visible = lookup(&owner, leaf, name()).await.1["choice"].clone();
    assert_eq!(send(leaf, create(&visible)).await.0, 200);
    assert_eq!(second().await, 5);
    assert_eq!(list().await["unread"], 0);
    limit("readOnly").await;
    assert_eq!(list().await["unread"], 3);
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
    assert_eq!(list().await["unread"], 3);
    change(json!({"action":"setStructureLock","locked":false})).await;
    change(json!({"action":"deleteProperty","propertyId":prop,"confirm":true})).await;
    assert_eq!(list().await["unread"], 1);
    assert_eq!(mark().await, 404);
    assert_eq!(lookup(&owner, row, reply()).await.0, 404);
}
