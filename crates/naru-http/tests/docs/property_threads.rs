use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[tokio::test]
async fn docs_property_threads() {
    isolated_at(Some(20261218000003), verify).await;
}

fn page(data: &Value, id: Uuid) -> &Value {
    data["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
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
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/threads");
    let endpoint = |id| format!("{base}?pageId={id}");
    let [folder, db, row, nested, leaf, second, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,comment_allowed)
        VALUES ($1,$2,'view',true,true),($1,$3,'edit',true,false)").bind(file).bind(guest.member).bind(editor.member).execute(pool).await.unwrap();
    let download = async |who: &Client| {
        let request = Request::get(format!("/api/v1/drive/files/{file}/download"))
            .header(header::COOKIE, &who.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request).await.unwrap().status()
    };
    let capture = async || docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let export = async || {
        assert!(capture().await.publish(pool, &store).await.unwrap());
        let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
        let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
        saved["threads"].clone()
    };
    // 이전 선택 댓글이 이행 뒤에도 그대로 남는다.
    sqlx::query("WITH t AS (INSERT INTO docs_threads(document_id,id,page_id,anchor_block_id,anchor_base_seq,anchor_state)
        VALUES($1,gen_random_uuid(),$2,gen_random_uuid(),0,'deleted') RETURNING id)
        INSERT INTO docs_thread_comments(document_id,thread_id,id,body) SELECT $1,id,id,'예전 기록' FROM t").bind(doc).bind(folder).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    let old = export().await;
    assert_eq!(old[0]["anchor"]["state"], "deleted");
    run_migrations(pool).await.unwrap();
    let snap = async |page: Uuid| {
        owner
            .request(&app, &format!("{path}?pageId={page}"), None)
            .await
            .1
    };
    let read = async |who: &Client, id: Uuid| who.request(&app, &endpoint(id), None).await;
    let post = async |who: &Client, id: Uuid, cmd: &Value| {
        who.request(&app, &endpoint(id), Some(cmd)).await
    };
    let initial = snap(db).await;
    let source = &page(&initial, db)["sourceId"];
    let prop = &page(&initial, db)["properties"][0]["id"];
    let other = &page(&initial, db)["properties"][1]["id"];
    let row_id = &page(&initial, row)["rowId"];
    let op = async |operation: Value| {
        let current = snap(db).await;
        let cmd = json!({"baseSeq":current["headSeq"],"pageId":db,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"operation":operation});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200,
            "작업 {}",
            cmd["operation"]["change"]["action"]
        );
    };
    let change =
        async |c: Value| op(json!({"action":"database","sourceId":source,"change":c})).await;
    let limit = async |who: &Client, mode: &str| {
        change(
            json!({"action":"setColumnAccess","propertyId":prop,"memberId":who.member,"mode":mode}),
        )
        .await
    };
    let create = |p: &Value| json!({"action":"create","changeId":Uuid::new_v4(),"propertyId":p,"text":"좌석 배치 확인"});
    let first = create(prop);
    assert_eq!(
        read(&owner, folder).await.1["threads"][0]["anchor"]["state"],
        "deleted"
    );
    assert_eq!(owner.request(&app, &base, Some(&first)).await.0, 404);
    for id in [db, folder, leaf] {
        assert_eq!(post(&owner, id, &first).await.0, 404);
    }
    let mut invalid = first.clone();
    invalid["anchor"] =
        json!({"blockId":Uuid::new_v4(),"start":0,"end":1,"baseSeq":0,"quote":"문"});
    assert_eq!(post(&owner, row, &invalid).await.0, 422);
    // 구조 잠금 중에도 허용된 속성에서만 대화를 쓸 수 있다.
    let (a, b) = tokio::join!(post(&guest, row, &first), post(&guest, row, &first));
    assert_eq!((a.0.as_u16(), b.0.as_u16()), (200, 200));
    assert_eq!(a.1["threads"].as_array().unwrap().len(), 1);
    let thread = &a.1["threads"][0];
    let anchor = json!({"state":"property","propertyId":prop});
    assert_eq!(thread["anchor"], anchor);
    let id = &thread["id"];
    let reply =
        json!({"action":"reply","threadId":id,"text":"승인 대기","changeId":Uuid::new_v4()});
    let like = json!({"action":"react","commentId":id,"kind":"like","active":true,"changeId":Uuid::new_v4()});
    let resolve = |version: i64, closed: bool| json!({"action":"resolve","threadId":id,"resolved":closed,"version":version,"changeId":Uuid::new_v4()});
    let done = resolve(3, true);
    let mut clash = first.clone();
    clash["propertyId"] = other.clone();
    assert_eq!(post(&guest, row, &clash).await.0, 409);
    for cmd in [&reply, &like, &done] {
        assert_eq!(post(&owner, second, cmd).await.0, 404);
    }
    for cmd in [&reply, &like, &done] {
        assert_eq!(post(&guest, row, cmd).await.0, 200);
    }
    assert_eq!(post(&editor, row, &resolve(4, false)).await.0, 200);
    assert_eq!(
        read(&guest, row).await.1["threads"][0]["comments"][0]["reactions"][0]["count"],
        1
    );
    assert_eq!(export().await[1]["anchor"], anchor);
    change(json!({"action":"setStructureLock","locked":false})).await;
    change(json!({"action":"renameProperty","propertyId":prop,"name":"바뀐 장소"})).await;
    change(json!({"action":"setValue","propertyId":prop,"rowId":row_id,"value":"신관"})).await;
    change(json!({"action":"moveProperty","propertyId":prop,"position":2})).await;
    assert_eq!(read(&guest, row).await.1["threads"][0]["anchor"], anchor);
    let copy = Uuid::new_v4();
    op(json!({"action":"duplicatePage","id":copy,"title":"사본","includeData":true})).await;
    let copied = snap(copy).await;
    let copy_row = copied["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["parentId"] == json!(copy))
        .unwrap();
    assert_eq!(
        read(
            &owner,
            serde_json::from_value(copy_row["id"].clone()).unwrap()
        )
        .await
        .1["threads"],
        json!([])
    );
    // 상위 잠금에서는 소유자도 읽기만 하고, 상위 숨김이면 하위 속성 대화도 열리지 않는다.
    let child_snapshot = snap(nested).await;
    let child = &page(&child_snapshot, nested)["properties"][0]["id"];
    assert_eq!(post(&guest, leaf, &create(child)).await.0, 200);
    sqlx::query("UPDATE docs_pages SET state='locked' WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post(&owner, row, &create(prop)).await.0, 403);
    assert_eq!(read(&guest, leaf).await.1["threads"][0]["canWrite"], false);
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    for mode in ["readOnly", "hidden", "inherit"] {
        change(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
            .await;
        let result = post(&guest, leaf, &create(child)).await;
        assert_eq!(
            result.0,
            match mode {
                "readOnly" => 403,
                "hidden" => 404,
                _ => 200,
            }
        );
    }
    for actor in [&guest, &editor] {
        limit(actor, "readOnly").await;
        let after = read(actor, row).await.1;
        assert_eq!(after["threads"][0]["canWrite"], false);
        assert_eq!(after["threads"][0]["canResolve"], false);
        assert_eq!(post(actor, row, &create(prop)).await.0, 403);
        for cmd in [&first, &reply, &like, &done] {
            assert_eq!(post(actor, row, cmd).await.0, 403);
        }
        limit(actor, "hidden").await;
        let hidden = read(actor, row).await.1;
        assert_eq!(hidden["threads"], json!([]));
        for marker in [
            id.as_str().unwrap(),
            prop.as_str().unwrap(),
            "좌석 배치",
            "승인 대기",
        ] {
            assert!(!hidden.to_string().contains(marker));
        }
        for cmd in [&first, &reply, &like, &done] {
            assert_eq!(post(actor, row, cmd).await.0, 404);
        }
    }
    assert_eq!(post(&guest, row, &create(other)).await.0, 200);
    let pending = capture().await;
    change(json!({"action":"deleteProperty","propertyId":prop,"confirm":true})).await;
    assert!(!pending.publish(pool, &store).await.unwrap());
    let current = read(&owner, row).await.1;
    let archived = &current["threads"][1];
    assert_eq!(archived["anchor"], json!({"state":"deletedProperty"}));
    assert_eq!(archived["canWrite"], false);
    assert_eq!(archived["canResolve"], false);
    for actor in [&guest, &editor] {
        let hidden = read(actor, row).await.1;
        assert_eq!(hidden["threads"].as_array().unwrap().len(), 1);
        assert!(!hidden.to_string().contains(id.as_str().unwrap()));
        for cmd in [&first, &reply, &like, &done] {
            assert_eq!(post(actor, row, cmd).await.0, 404);
        }
    }
    assert_eq!(post(&owner, row, &reply).await.0, 404);
    assert_eq!(download(&owner).await, 404);
    let package = export().await;
    assert_eq!(download(&owner).await, 200);
    assert_eq!(download(&guest).await, 404);
    assert_eq!(download(&editor).await, 404);
    assert_eq!(package[1]["anchor"], json!({"state":"deletedProperty"}));
    assert_eq!(package[0], old[0]);
    assert!(!package.to_string().contains(prop.as_str().unwrap()));
    assert!(!package.to_string().contains("바뀐 장소"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn docs_property_threads_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let schema = &api["components"]["schemas"];
    assert!(schema["ThreadCommand"].to_string().contains("propertyId"));
    assert!(schema["ThreadAnchor"].to_string().contains("propertyId"));
    assert!(
        schema["ThreadAnchor"]
            .to_string()
            .contains("deletedProperty")
    );
    assert!(schema["Threads"]["properties"]["writableProperties"].is_object());
    assert!(schema["Discussion"]["properties"]["canWrite"].is_object());
}
