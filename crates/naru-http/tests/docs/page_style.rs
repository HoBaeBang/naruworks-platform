use super::*;

#[tokio::test]
async fn docs_page_style() {
    isolated(verify_style).await;
}

async fn verify_style(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        file,
        key,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'edit',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let [parent, database, row, _, _, _, child, _] = database_copy::seed(pool, doc).await;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async |who: &Client, page: Option<Uuid>| {
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, data) = who.request(&app, &url, None).await;
        assert_eq!(status, 200);
        data
    };
    let request = async |page: Option<Uuid>, operation: &Value| {
        let current = read(&owner, page).await;
        json!({"pageId":page,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":operation})
    };
    let send = async |who: &Client, input: &Value, expected: u16| {
        let (status, data) = who.request(&app, &ops, Some(input)).await;
        assert_eq!(status, expected);
        data["seq"].clone()
    };
    let style = json!({"action":"setPageStyle","style":{"icon":"book","cover":"sea","font":"serif","width":"wide"}});
    let reset = json!({"action":"setPageStyle","style":{"icon":"none","cover":"none","font":"default","width":"normal"}});
    let state = |value: &str| json!({"action":"setPageState","id":parent,"state":value});
    let original = read(&owner, Some(child)).await;
    let stale = request(None, &style).await;
    let edit = request(Some(child), &style).await;
    assert_eq!(send(&guest, &edit, 200).await, 1);
    assert_eq!(send(&guest, &edit, 200).await, 1);
    send(&owner, &stale, 409).await;
    assert!(read(&owner, None).await["pageStyle"].is_null());
    let saved = read(&owner, Some(child)).await;
    assert_eq!(saved["pageStyle"], style["style"]);
    assert_eq!(saved["blocks"], original["blocks"]);
    assert_eq!(saved["undo"], original["undo"]);
    for field in ["icon", "cover", "font", "width"] {
        let mut invalid = style.clone();
        invalid["style"][field] = json!("url(unknown)");
        send(&owner, &request(None, &invalid).await, 422).await;
    }
    for id in [database, row] {
        send(&owner, &request(Some(id), &style).await, 422).await;
    }
    let lock = async |value: &str| {
        send(&owner, &request(Some(parent), &state(value)).await, 200).await;
    };
    lock("locked").await;
    assert_eq!(read(&guest, Some(child)).await["pageStyle"], style["style"]);
    send(&guest, &edit, 409).await;
    send(&owner, &request(Some(child), &reset).await, 409).await;
    lock("active").await;
    lock("archived").await;
    assert!(read(&owner, Some(child)).await["pageStyle"].is_null());
    send(&owner, &request(None, &state("active")).await, 200).await;
    let pending = request(Some(child), &reset).await;
    sqlx::query("UPDATE member_file_shares SET role='view' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    send(&guest, &pending, 403).await;
    assert_eq!(read(&guest, Some(child)).await["pageStyle"], style["style"]);
    send(&owner, &pending, 200).await;
    assert!(read(&guest, Some(child)).await["pageStyle"].is_null());
    send(&owner, &request(None, &style).await, 200).await;
    assert_eq!(read(&guest, None).await["pageStyle"], style["style"]);
    assert!(read(&guest, Some(child)).await["pageStyle"].is_null());
}

#[tokio::test]
async fn docs_page_style_package_and_copy() {
    isolated(verify_package).await;
}

async fn verify_package(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        doc,
        file,
        key,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let [parent, db, row, _, _, _, child, _] = database_copy::seed(pool, doc).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let path = format!("/api/v1/docs/documents/{doc}");
    let read = async |page: Option<Uuid>| {
        let app = router_with_store(pool, &key, LocalObjectStore::new(&root));
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, data) = owner.request(&app, &url, None).await;
        assert_eq!(status, 200);
        data
    };
    let app = router_with_store(pool, &key, store.clone());
    let edit = async |page: Option<Uuid>, op: Value| {
        let snapshot = read(page).await;
        let request = json!({"pageId":page,"changeId":Uuid::new_v4(),"baseSeq":snapshot["headSeq"],
            "blockId":snapshot["blocks"][0]["blockId"],"operation":op});
        let (status, data) = owner
            .request(&app, &format!("{path}/blocks"), Some(&request))
            .await;
        assert_eq!(status, 200);
        data["seq"].clone()
    };
    let set = |style: &Value| json!({"action":"setPageStyle","style":style});
    let first = json!({"icon":"leaf","cover":"forest","font":"mono","width":"narrow"});
    let second = json!({"icon":"flag","cover":"sea","font":"default","width":"wide"});
    let third = json!({"icon":"none","cover":"none","font":"serif","width":"normal"});
    let reset = json!({"icon":"none","cover":"none","font":"default","width":"normal"});
    edit(None, set(&first)).await;
    edit(Some(parent), set(&second)).await;
    edit(Some(child), set(&third)).await;
    let copy = Uuid::new_v4();
    edit(
        Some(parent),
        json!({"action":"duplicatePage","id":copy,"includeData":false,"title":"복제본"}),
    )
    .await;
    let copied_child: Uuid = sqlx::query_scalar(
        "SELECT id FROM docs_pages WHERE document_id=$1 AND parent_id=$2 AND title='메모'",
    )
    .bind(doc)
    .bind(copy)
    .fetch_one(pool)
    .await
    .unwrap();
    for (page, style) in [
        (None, &first),
        (Some(parent), &second),
        (Some(child), &third),
        (Some(copy), &second),
        (Some(copied_child), &third),
    ] {
        assert_eq!(read(page).await["pageStyle"], *style);
    }
    // 사본의 기본값 복구와 원본 보관 이후에도 원본 자손의 설정은 복원용 ZIP에 남는다.
    edit(Some(copied_child), set(&reset)).await;
    assert!(read(Some(copied_child)).await.get("pageStyle").is_none());
    let seq = edit(
        Some(parent),
        json!({"action":"setPageState","id":parent,"state":"archived"}),
    )
    .await;
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_packages WHERE document_id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    if std::env::var_os("DOCS_TEST_WORKER_BIN").is_some() {
        database_scheduled::run_worker(pool, &root, count).await;
    } else {
        docs_packages::tick(pool, &store).await.unwrap();
    }
    let package = async || {
        let object: String = sqlx::query_scalar(
            "SELECT r.object_key FROM file_revisions r
            JOIN drive_files f ON f.current_revision_id=r.id WHERE f.item_id=$1",
        )
        .bind(file)
        .fetch_one(pool)
        .await
        .unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
        serde_json::from_reader::<_, Value>(zip.by_name("document.json").unwrap()).unwrap()
    };
    let saved = package().await;
    assert_eq!(saved["snapshotSeq"], seq);
    assert_eq!(saved["schemaVersion"], 1);
    let styles = saved["pageStyles"].as_array().unwrap();
    assert_eq!(styles.len(), 4);
    assert_eq!(styles[0], json!({"pageId":null,"style":first}));
    for (id, style) in [(parent, &second), (child, &third), (copy, &second)] {
        assert!(styles.contains(&json!({"pageId":id,"style":style})));
        assert!(
            saved["pages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["id"] == json!(id))
        );
    }
    edit(
        None,
        json!({"action":"setPageState","id":parent,"state":"active"}),
    )
    .await;
    for page in [None, Some(parent), Some(child), Some(copy)] {
        edit(page, set(&reset)).await;
        assert!(read(page).await.get("pageStyle").is_none());
    }
    docs_packages::tick(pool, &store).await.unwrap();
    assert_eq!(count().await, 2);
    assert!(package().await.get("pageStyles").is_none());
    // 잘못 연결된 DB·행의 설정을 조용히 누락하거나 다른 페이지에 붙이지 않는다.
    edit(None, set(&first)).await;
    for page in [db, row] {
        sqlx::query("INSERT INTO docs_page_styles(document_id,page_id,style) VALUES($1,$2,$3)")
            .bind(doc)
            .bind(page)
            .bind(&second)
            .execute(pool)
            .await
            .unwrap();
        assert!(docs_packages::capture(pool, doc).await.is_err());
        sqlx::query("DELETE FROM docs_page_styles WHERE document_id=$1 AND page_id=$2")
            .bind(doc)
            .bind(page)
            .execute(pool)
            .await
            .unwrap();
    }
    assert!(docs_packages::capture(pool, doc).await.unwrap().is_some());
    std::fs::remove_dir_all(root).unwrap();
}
