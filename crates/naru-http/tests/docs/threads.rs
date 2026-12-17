use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::{Cursor, Read};

#[tokio::test]
async fn docs_page_threads() {
    isolated_at(Some(20261218000001), verify).await;
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        file,
        doc,
        key,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let target = |page: Uuid| format!("{base}?pageId={page}");
    let download = async |client: &Client| {
        let request = Request::get(format!("/api/v1/drive/files/{file}/download"))
            .header(header::COOKIE, &client.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request).await.unwrap().status()
    };
    let capture = async || docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let publish = async || assert!(capture().await.publish(pool, &store).await.unwrap());
    let visible = async |visible: bool| {
        sqlx::query("UPDATE services SET visible=$1 WHERE slug='naru-docs'")
            .bind(visible)
            .execute(pool)
            .await
            .unwrap();
    };
    visible(true).await;
    // 이행 이전 문서도 이전 ZIP을 읽고, 본문을 바꾸지 않고 댓글만 저장해도 다시 패키징한다.
    assert!(docs_packages::pending(pool).await.unwrap().contains(&doc));
    publish().await;
    assert_eq!(download(&owner).await, 200);
    run_migrations(pool).await.unwrap();
    assert!(!docs_packages::pending(pool).await.unwrap().contains(&doc));
    assert_eq!(download(&owner).await, 200);
    let grant = format!("/api/v1/drive/files/{file}/shares/{}", guest.member);
    let share = async |role: &str, read: bool, comment: bool, suggest: bool| {
        let body = json!({"role":role,"downloadAllowed":read,"commentAllowed":comment,"suggestionAllowed":suggest});
        assert_eq!(owner.send(&app, "PUT", &grant, Some(&body)).await.0, 200);
    };
    let create = |text: &str| json!({"action":"create","changeId":Uuid::new_v4(),"text":text});
    let send =
        async |client: &Client, url: &str, cmd: &Value| client.request(&app, url, Some(cmd)).await;
    let read = async |client: &Client, url: &str| client.request(&app, url, None).await;
    let first = create("<img src=x onerror=alert(1)>");
    assert_eq!(read(&guest, &base).await.0, 404);
    share("view", false, false, false).await;
    assert_eq!(send(&guest, &base, &first).await.0, 404);
    share("view", true, false, true).await;
    assert_eq!(send(&guest, &base, &first).await.0, 403);
    assert_eq!(read(&guest, &base).await.1["canWrite"], false);
    share("view", true, true, false).await;
    for text in ["", "  \t\r\n", "\0", &"가".repeat(2001)] {
        assert_eq!(send(&guest, &base, &create(text)).await.0, 422);
    }
    let (a, b) = tokio::join!(send(&guest, &base, &first), send(&guest, &base, &first));
    assert_eq!(a.0, 200);
    assert_eq!(b.0, 200);
    let state = a.1;
    assert_eq!(state["threads"].as_array().unwrap().len(), 1);
    let thread = state["threads"][0]["id"].clone();
    let msg = &state["threads"][0]["comments"][0];
    assert_eq!(msg["text"], first["text"]);
    assert_eq!(msg["mine"], true);
    assert!(msg.get("authorId").is_none() && msg.get("email").is_none());
    assert!(!state.to_string().contains(&guest.member.to_string()));
    let mut other = first.clone();
    other["text"] = json!("다른 본문");
    assert_eq!(send(&guest, &base, &other).await.0, 409);
    assert_eq!(download(&owner).await, 404);
    assert!(docs_packages::pending(pool).await.unwrap().contains(&doc));
    let stale = capture().await;
    let reply = |text: &str| json!({"action":"reply","threadId":thread,"changeId":Uuid::new_v4(),"text":text});
    let react = |active: bool| json!({"action":"react","commentId":thread,"kind":"like","active":active,"changeId":Uuid::new_v4()});
    let close = |version: i64, resolved: bool| json!({"action":"resolve","threadId":thread,"version":version,"resolved":resolved,"changeId":Uuid::new_v4()});
    let one = reply("회신 하나");
    let two = reply("회신 둘");
    let (a, b) = tokio::join!(send(&guest, &base, &one), send(&owner, &base, &two));
    assert_eq!(a.0, 200);
    assert_eq!(b.0, 200);
    assert!(!stale.publish(pool, &store).await.unwrap());
    assert_eq!(send(&owner, &base, &close(1, true)).await.0, 409);
    let add = react(true);
    let reaction = send(&guest, &base, &add).await.1;
    let reactions = |data: &Value| data["threads"][0]["comments"][0]["reactions"].clone();
    assert_eq!(
        reactions(&reaction),
        json!([{"kind":"like","count":1,"mine":true}])
    );
    assert_eq!(reactions(&read(&owner, &base).await.1)[0]["mine"], false);
    assert_eq!(send(&guest, &base, &react(false)).await.0, 200);
    assert_eq!(reactions(&send(&guest, &base, &add).await.1), json!([]));
    let version = send(&owner, &base, &react(true)).await.1["threads"][0]["version"]
        .as_i64()
        .unwrap();
    let close1 = close(version, true);
    let close2 = close(version, true);
    let (a, b) = tokio::join!(send(&guest, &base, &close1), send(&owner, &base, &close2));
    assert!(matches!(
        (a.0.as_u16(), b.0.as_u16()),
        (200, 409) | (409, 200)
    ));
    assert_eq!(send(&owner, &base, &reply("해결 후")).await.0, 409);
    assert_eq!(send(&owner, &base, &react(false)).await.0, 409);
    assert_eq!(send(&guest, &base, &close(version + 1, false)).await.0, 200);
    let state = read(&owner, &base).await.1;
    assert_eq!(state["threads"][0]["comments"].as_array().unwrap().len(), 3);
    assert_eq!(state["threads"][0]["resolved"], false);
    sqlx::query("UPDATE members SET google_name='@' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert!(read(&owner, &base).await.1["threads"][0]["comments"][0]["author"].is_null());
    let snapshot = read(&owner, &path).await.1;
    assert_eq!(snapshot["headSeq"], 0);
    assert!(snapshot.get("threads").is_none() && !snapshot.to_string().contains("회신"));
    let [folder, db, row, inner, leaf, ..] = database_copy::seed(pool, doc).await;
    assert_eq!(send(&guest, &target(row), &first).await.0, 409);
    assert_eq!(
        send(&guest, &target(row), &reply("다른 페이지")).await.0,
        404
    );
    assert_eq!(send(&guest, &target(row), &react(true)).await.0, 404);
    let own = send(&owner, &target(row), &create("행의 스레드")).await.1;
    let row_thread = &own["threads"][0]["id"];
    assert_eq!(send(&guest,&target(row),&json!({"action":"resolve","threadId":row_thread,"version":1,"resolved":true,"changeId":Uuid::new_v4()})).await.0,403);
    assert_eq!(
        send(&guest, &target(leaf), &create(&"가".repeat(2000)))
            .await
            .0,
        200
    );
    assert_eq!(
        send(&owner, &target(folder), &create("페이지의 스레드"))
            .await
            .0,
        200
    );
    for state in ["locked", "archived", "trashed", "active"] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(inner)
            .execute(pool)
            .await
            .unwrap();
        let code = if state == "locked" {
            403
        } else if state == "active" {
            200
        } else {
            404
        };
        assert_eq!(
            send(&owner, &target(leaf), &create("상위 상태")).await.0,
            code
        );
        assert_eq!(
            read(&guest, &target(leaf)).await.0,
            if code == 404 { 404 } else { 200 }
        );
    }
    publish().await;
    assert_eq!(download(&owner).await, 200);
    assert_eq!(download(&guest).await, 404);
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["threadSeq"], saved["threadSeq"]);
    assert_eq!(saved["snapshotSeq"], 0);
    let entries = &saved["threads"];
    assert_eq!(entries.as_array().unwrap().len(), 5);
    assert_eq!(entries[0]["comments"].as_array().unwrap().len(), 3);
    assert_eq!(entries[0]["comments"][0]["reactions"][0]["kind"], "like");
    assert_eq!(entries[1]["pageId"], json!(row));
    assert!(!entries.to_string().contains(&guest.member.to_string()));
    for f in ["document.md", "blocks.csv"] {
        let mut data = String::new();
        zip.by_name(f).unwrap().read_to_string(&mut data).unwrap();
        assert!(!data.contains("스레드") && !data.contains("onerror"));
    }
    let page = read(&owner, &format!("{path}?pageId={folder}")).await.1;
    let copy = Uuid::new_v4();
    let duplicate = json!({"baseSeq":page["headSeq"],"pageId":folder,"blockId":page["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"operation":{"action":"duplicatePage","id":copy,"title":"사본","includeData":true}});
    assert_eq!(
        send(&owner, &format!("{path}/blocks"), &duplicate).await.0,
        200
    );
    assert_eq!(read(&owner, &target(copy)).await.1["threads"], json!([]));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_threads")
            .fetch_one(pool)
            .await
            .unwrap(),
        5
    );
    share("edit", true, false, false).await;
    assert_eq!(download(&guest).await, 404);
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,'readOnly',1 FROM docs_rows WHERE page_id=$2",
    )
    .bind(guest.member)
    .bind(row)
    .execute(pool)
    .await
    .unwrap();
    for id in [row, inner, leaf] {
        assert_eq!(read(&guest, &target(id)).await.1["canWrite"], false);
        assert_eq!(send(&guest, &target(id), &create("읽기 전용")).await.0, 403);
    }
    sqlx::query("UPDATE docs_row_limits SET mode='hidden'")
        .execute(pool)
        .await
        .unwrap();
    for id in [row, inner, leaf] {
        assert_eq!(read(&guest, &target(id)).await.0, 404);
        assert_eq!(send(&guest, &target(id), &create("숨김")).await.0, 404);
    }
    let table = read(&guest, &format!("{path}?pageId={db}")).await.1;
    assert!(!table.to_string().contains("스레드") && !table.to_string().contains("threadCount"));
    assert_eq!(send(&guest, &base, &create("편집자")).await.0, 200);
    let entry = read(&guest, &target(folder)).await.1["threads"][0].clone();
    let resolved = json!({"action":"resolve","threadId":entry["id"],"version":entry["version"],
        "resolved":true,"changeId":Uuid::new_v4()});
    for _ in 0..2 {
        assert_eq!(send(&guest, &target(folder), &resolved).await.0, 200);
    }
    publish().await;
    assert_eq!(download(&guest).await, 404);
    assert_eq!(download(&owner).await, 200);
    share("view", true, true, false).await;
    assert_eq!(send(&guest, &target(folder), &resolved).await.0, 403);
    share("view", true, false, false).await;
    assert_eq!(send(&guest, &base, &first).await.0, 403);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&guest, &base).await.0, 404);
    // 만료 정리의 실제 두 경로에서 댓글·반응·재전송 기록과 ZIP 최신성을 대조한다.
    for retained in [false, true] {
        let client = Client::new(pool, &key, Uuid::new_v4()).await;
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'edit',true)")
            .bind(file).bind(client.member).execute(pool).await.unwrap();
        if retained {
            sqlx::query("INSERT INTO admin_audit_logs(actor_id,action,target_type,target_id,request_id) VALUES($1,'member_suspend','member',$2,'정리 시험')")
                .bind(client.member).bind(guest.member).execute(pool).await.unwrap();
        }
        let posted = send(&client, &base, &create("익명화할 글")).await.1;
        let original = posted["threads"][0]["id"].clone();
        let reaction = json!({"action":"react","commentId":original,"kind":"heart","active":true,"changeId":Uuid::new_v4()});
        assert_eq!(send(&client, &base, &reaction).await.0, 200);
        publish().await;
        assert_eq!(download(&owner).await, 200);
        sqlx::query("UPDATE members SET withdrawn_at=now()-interval '40 days' WHERE id=$1")
            .bind(client.member)
            .execute(pool)
            .await
            .unwrap();
        naru_adapters::persistence::expiry::sweep(pool, chrono::Utc::now())
            .await
            .unwrap();
        let purged =
            sqlx::query_scalar::<_, bool>("SELECT purged_at IS NOT NULL FROM members WHERE id=$1")
                .bind(client.member)
                .fetch_optional(pool)
                .await
                .unwrap();
        assert_eq!(purged, retained.then_some(true));
        assert_eq!(download(&owner).await, 404);
        assert!(docs_packages::pending(pool).await.unwrap().contains(&doc));
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM docs_thread_changes WHERE member_id=$1"
            )
            .bind(client.member)
            .fetch_one(pool)
            .await
            .unwrap(),
            0
        );
        let fresh = read(&owner, &base).await.1;
        let entry = &fresh["threads"][0]["comments"][0];
        assert_eq!(entry["id"], original);
        assert!(entry["author"].is_null());
        assert_eq!(entry["reactions"], json!([]));
        publish().await;
        let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut after =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
        let saved: Value =
            serde_json::from_reader(after.by_name("document.json").unwrap()).unwrap();
        let item = saved["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == original)
            .unwrap();
        assert!(item["comments"][0]["authorKey"].is_null());
        assert_eq!(item["comments"][0]["reactions"], json!([]));
        assert_eq!(download(&owner).await, 200);
    }
    visible(false).await;
    assert_eq!(read(&owner, &base).await.0, 404);
    visible(true).await;
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&owner, &base).await.0, 401);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn docs_page_threads_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let schema = api["components"]["schemas"]["ThreadCommand"].to_string();
    for name in ["changeId", "threadId", "commentId", "resolved", "version"] {
        assert!(schema.contains(name), "필드 이름 불일치 {name}");
    }
    let path = &api["paths"]["/api/v1/docs/documents/{id}/threads"];
    for verb in ["get", "post"] {
        assert!(path[verb]["responses"]["200"].is_object());
        assert!(path[verb]["parameters"].to_string().contains("pageId"));
    }
}
