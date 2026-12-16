use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;

async fn public(app: &Router, link: &str, body: Option<&Value>) -> (u16, Value) {
    let req = Request::builder()
        .uri("/api/v1/public/forms")
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header("X-Form-Link", link)
        .header(header::CONTENT_TYPE, "application/json");
    let req = if let Some(input) = body {
        req.method("POST").body(Body::from(input.to_string()))
    } else {
        req.body(Body::empty())
    };
    let res = app.clone().oneshot(req.unwrap()).await.unwrap();
    let status = res.status().as_u16();
    assert!(
        res.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    let bytes = to_bytes(res.into_body(), 64 * 1024).await.unwrap();
    let payload: Value = serde_json::from_slice(&bytes).unwrap();
    if status != 200 {
        assert!(payload == json!({"submitted":false}));
    }
    (status, payload)
}

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let [parent, db, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let source: Uuid = sqlx::query_scalar(
        "UPDATE docs_databases SET structure_locked=false WHERE page_id=$1 RETURNING id",
    )
    .bind(db)
    .fetch_one(pool)
    .await
    .unwrap();
    let title: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_properties WHERE source_id=$1 AND kind='title'")
            .bind(source)
            .fetch_one(pool)
            .await
            .unwrap();
    let amount: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_properties WHERE source_id=$1 AND kind='number'")
            .bind(source)
            .fetch_one(pool)
            .await
            .unwrap();
    let by:Uuid=sqlx::query_scalar("INSERT INTO docs_properties(document_id,source_id,kind,name) VALUES ($1,$2,'createdBy','작성자') RETURNING id")
        .bind(doc).bind(source).fetch_one(pool).await.unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let settings = format!("{path}/forms/{source}");
    let link_path = format!("{settings}/link");
    let mut config = json!({"publish":true,"definition":{"title":"참가 접수","description":"공개 안내","questions":[
        {"id":title,"kind":"title","label":"신청자","required":true,"options":[]},
        {"id":amount,"kind":"number","label":"인원","required":true,"options":[]}
    ]}});
    let save = async |body: &Value| owner.send(&app, "PUT", &settings, Some(body)).await;
    let (status, saved) = save(&config).await;
    assert_eq!(status, 200);
    assert_eq!(saved["linkEnabled"], false);
    let member_path = format!(
        "/api/v1/docs/forms/{}",
        saved["publication"].as_str().unwrap()
    );
    assert_eq!(
        public(&app, saved["publication"].as_str().unwrap(), None)
            .await
            .0,
        404
    );
    let mut command =
        json!({"action":"issue","version":saved["version"],"linkVersion":saved["linkVersion"]});
    let manage = async |input: &Value| owner.request(&app, &link_path, Some(input)).await;
    assert_eq!(guest.request(&app, &link_path, Some(&command)).await.0, 404);
    let (status, issued) = manage(&command).await;
    assert_eq!(status, 200);
    let secret = issued["key"].as_str().unwrap();
    assert_eq!(manage(&command).await.0, 409);
    command["linkVersion"] = issued["linkVersion"].clone();
    command["action"] = json!("copy");
    assert!(manage(&command).await.1["key"] == issued["key"]);
    let stored: String =
        sqlx::query_scalar("SELECT to_jsonb(f)::text FROM docs_forms f WHERE source_id=$1")
            .bind(source)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(!stored.contains(secret));
    let (status, prompt) = public(&app, secret, None).await;
    assert_eq!(status, 200);
    for private in [
        secret,
        &doc.to_string(),
        &source.to_string(),
        &title.to_string(),
        &amount.to_string(),
        "비고",
        "비용",
        "별관",
        "작성자",
        "개막",
    ] {
        assert!(!prompt.to_string().contains(private));
    }
    let body =
        json!({"version":prompt["version"],"requestId":Uuid::new_v4(),"answers":["방문자","12"]});
    let submit = async |input: &Value| public(&app, secret, Some(input)).await.0;
    let blocked = async || {
        assert_eq!(public(&app, secret, None).await.0, 404);
        assert_eq!(submit(&body).await, 404);
    };
    let wrong_origin = Request::post("/api/v1/public/forms")
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "https://other.invalid")
        .header("X-Form-Link", secret)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(wrong_origin).await.unwrap().status(),
        403
    );
    let mut bad = body.clone();
    bad["answers"][0] = json!("가".repeat(25_000));
    assert_eq!(submit(&bad).await, 413);
    bad = body.clone();
    bad["actorId"] = json!(owner.member);
    assert_eq!(submit(&bad).await, 422);
    bad = body.clone();
    bad["answers"][1] = json!("1e3");
    assert_eq!(submit(&bad).await, 422);
    bad["version"] = saved["version"].clone();
    assert_eq!(submit(&bad).await, 409);
    assert_eq!(tokio::join!(submit(&body), submit(&body)), (200, 200));
    let count = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM docs_changes WHERE document_id=$1 AND actor_id IS NULL",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    assert_eq!(count().await, 1);
    let read = async || {
        owner
            .request(&app, &format!("{path}?pageId={db}"), None)
            .await
            .1
    };
    let snapshot = read().await;
    let row = snapshot["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "방문자")
        .unwrap();
    assert_eq!(row["values"][by.to_string()], "비회원");
    assert_eq!(row["values"][amount.to_string()], "12");
    assert!(!snapshot.to_string().contains(secret));
    // 일반 회원과 같은 요청 ID도 별개로 기록한다.
    let mut member = body.clone();
    member["version"] = saved["version"].clone();
    member["answers"][0] = json!("회원 신청");
    assert_eq!(
        guest.request(&app, &member_path, Some(&member)).await.0,
        200
    );
    let data = read().await;
    let row = data["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "회원 신청")
        .unwrap();
    assert_eq!(row["values"][by.to_string()], "테스트");
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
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
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(
        store.get_bytes(&object).await.unwrap(),
    ))
    .unwrap();
    let document: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    for private in [
        secret,
        "linkVersion",
        "link_digest",
        "link_sealed",
        "공개 안내",
    ] {
        assert!(!document.to_string().contains(private));
    }
    for include in [true, false] {
        let snapshot = read().await;
        let copy = json!({"pageId":db,"blockId":snapshot["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"baseSeq":snapshot["headSeq"],
          "operation":{"action":"duplicatePage","id":Uuid::new_v4(),"title":"복제","includeData":include}});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&copy))
                .await
                .0,
            200
        );
    }
    let links: i64 =
        sqlx::query_scalar("SELECT count(*) FROM docs_forms WHERE link_digest IS NOT NULL")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(links, 1);
    for (table, id, field, blocked_value, restore) in [
        ("docs_pages", parent, "state", "'locked'", "'active'"),
        ("docs_pages", db, "state", "'archived'", "'active'"),
        (
            "docs_databases",
            source,
            "structure_locked",
            "true",
            "false",
        ),
        ("members", owner.member, "withdrawn_at", "now()", "null"),
        ("members", owner.member, "suspended", "true", "false"),
        ("drive_items", file, "trashed_at", "now()", "null"),
    ] {
        let set = async |value: &str| {
            sqlx::query(&format!("UPDATE {table} SET {field}={value} WHERE id=$1"))
                .bind(id)
                .execute(pool)
                .await
                .unwrap()
        };
        set(blocked_value).await;
        blocked().await;
        set(restore).await;
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    blocked().await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    for _ in 1..30 {
        let mut next = body.clone();
        next["requestId"] = json!(Uuid::new_v4());
        assert_eq!(submit(&next).await, 200);
    }
    let mut extra = body.clone();
    extra["requestId"] = json!(Uuid::new_v4());
    assert_eq!(submit(&extra).await, 429);
    assert_eq!(submit(&body).await, 200);
    assert_eq!(count().await, 30);
    command["action"] = json!("issue");
    let renewed = manage(&command).await.1;
    blocked().await;
    let new_key = renewed["key"].as_str().unwrap();
    assert_eq!(public(&app, new_key, None).await.0, 200);
    command["action"] = json!("revoke");
    command["linkVersion"] = renewed["linkVersion"].clone();
    let revoked = manage(&command).await.1;
    assert!(revoked["key"].is_null());
    assert_eq!(public(&app, new_key, None).await.0, 404);
    assert_eq!(guest.request(&app, &member_path, None).await.0, 200);
    for publish in [true, false] {
        command["action"] = json!("issue");
        command["linkVersion"] =
            owner.request(&app, &settings, None).await.1["linkVersion"].clone();
        let issued = manage(&command).await.1;
        let key = issued["key"].as_str().unwrap();
        assert_eq!(public(&app, key, None).await.0, 200);
        config["version"] = command["version"].clone();
        config["publish"] = json!(publish);
        config["definition"]["questions"][1]["label"] = json!("변경한 문구");
        let (status, changed) = save(&config).await;
        assert_eq!(status, 200);
        command["version"] = changed["version"].clone();
        assert_eq!(public(&app, key, None).await.0, 404);
    }
    std::fs::remove_dir_all(root).unwrap();
}
