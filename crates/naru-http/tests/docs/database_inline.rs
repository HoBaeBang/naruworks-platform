use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

fn page(data: &Value, id: Uuid) -> &Value {
    data["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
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
    let other = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'edit',true),($1,$3,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .bind(other.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [folder, db, row, nested, leaf, _, note, _] = database_copy::seed(pool, doc).await;
    run_migrations(pool).await.unwrap();
    let read = async |user: &Client, id: Uuid| {
        let url = if id == doc {
            path.clone()
        } else {
            format!("{path}?pageId={id}")
        };
        let (status, data) = user.request(&app, &url, None).await;
        assert_eq!(status, 200);
        data
    };
    let request = async |id: Uuid, op: Value| {
        let snapshot = read(&owner, id).await;
        let mut input = json!({"blockId":snapshot["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":snapshot["headSeq"], "operation":op});
        if id != doc {
            input["pageId"] = json!(id);
        }
        input
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let check = async |user: &Client, id: Uuid, op: Value, code: u16| {
        let input = request(id, op).await;
        assert_eq!(send(user, &input).await, code);
    };
    let before = read(&owner, db).await;
    let source = &page(&before, db)["sourceId"];
    let property = &page(&before, db)["properties"][0]["id"];
    let row_id = &page(&before, row)["rowId"];
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let embed =
        |op: Value| json!({"action":"database","inline":true,"sourceId":source,"change":op});
    let mode = |inline: bool| json!({"action":"setInline","inline":inline});
    let lock = |locked: bool| change(json!({"action":"setStructureLock","locked":locked}));
    let state = |id: Uuid, s: &str| json!({"action":"setPageState","id":id,"state":s});
    let cell = |value: &str| {
        embed(json!({"action":"setValue","rowId":row_id,"propertyId":property,"value":value}))
    };
    let new_row = || json!({"action":"createRow","inline":true,"sourceId":source,"id":Uuid::new_v4(),"title":"개관"});
    let column = |mode: &str| {
        change(
            json!({"action":"setColumnAccess","propertyId":property,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        change(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };
    let sharing =
        |editable: bool| change(json!({"action":"setSharedStructure","editable":editable}));

    // 기존 DB는 전체 페이지로 남는다. 상위 페이지에서 임의로 자식 DB를 선택할 수 없다.
    assert!(page(&before, db)["inline"].is_null());
    assert!(page(&read(&owner, folder).await, db)["properties"].is_null());
    check(&owner, folder, new_row(), 422).await;
    check(&owner, db, change(mode(true)), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&other, db, change(mode(true)), 403).await;
    check(&owner, row, change(mode(true)), 422).await;
    let convert = request(db, change(mode(true))).await;
    assert_eq!(send(&guest, &convert).await, 200);
    assert_eq!(send(&guest, &convert).await, 200);
    let parent = read(&owner, folder).await;
    assert_eq!(page(&parent, db)["inline"], true);
    for key in ["sourceId", "titlePropertyId", "properties"] {
        assert!(page(&parent, db)[key] == page(&before, db)[key]);
    }
    assert!(page(&parent, row) == page(&before, row));
    assert!(page(&parent, nested)["properties"].is_null());
    assert!(page(&parent, leaf)["values"].is_null());
    assert!(page(&read(&owner, doc).await, row)["values"].is_null());
    check(&owner, doc, cell("건너뛰기"), 422).await;
    check(&owner, note, new_row(), 422).await;
    check(
        &owner,
        folder,
        embed(json!({"action":"setStructureLock","locked":true})),
        422,
    )
    .await;
    let mut wrong_anchor = request(folder, new_row()).await;
    wrong_anchor["blockId"] = before["blocks"][0]["blockId"].clone();
    assert_eq!(send(&owner, &wrong_anchor).await, 409);

    let sibling = Uuid::new_v4();
    let create = request(
        folder,
        json!({"action":"createDatabase","id":sibling,"inline":true,"title":"일정"}),
    )
    .await;
    assert_eq!(send(&owner, &create).await, 200);
    assert_eq!(send(&owner, &create).await, 200);
    let both = read(&owner, folder).await;
    let other_source = &page(&both, sibling)["sourceId"];
    let mut wrong = cell("다른 원본");
    wrong["sourceId"] = other_source.clone();
    check(&owner, folder, wrong, 422).await;
    check(&owner,folder,json!({"action":"createRow","sourceId":other_source,"inline":true,"title":"첫날","id":Uuid::new_v4()}),200).await;
    let stale = request(folder, cell("오래된 입력")).await;
    let add = request(folder, new_row()).await;
    assert_eq!(send(&guest, &add).await, 200);
    assert_eq!(send(&guest, &add).await, 200);
    assert_eq!(send(&owner, &stale).await, 409);
    let mut changed = add.clone();
    changed["operation"]["sourceId"] = other_source.clone();
    assert_eq!(send(&guest, &changed).await, 409);
    let write = request(folder, cell("신관")).await;
    assert_eq!(send(&guest, &write).await, 200);
    assert_eq!(send(&guest, &write).await, 200);
    assert_eq!(
        page(&read(&owner, row).await, row)["values"][property.as_str().unwrap()],
        "신관"
    );
    check(&owner, db, lock(true), 200).await;
    assert_eq!(send(&guest, &convert).await, 409);
    check(&owner, folder, embed(mode(false)), 409).await;
    check(&guest, folder, new_row(), 200).await;
    check(&guest, folder, cell("신관"), 200).await;
    check(&owner, db, lock(false), 200).await;
    check(&owner, db, sharing(false), 200).await;
    check(&guest, folder, embed(mode(false)), 403).await;
    assert_eq!(send(&guest, &convert).await, 403);
    check(&owner, db, sharing(true), 200).await;

    for target in [folder, db, row] {
        check(&owner, target, state(target, "locked"), 200).await;
        check(&guest, folder, cell("잠김"), 409).await;
        assert_eq!(send(&guest, &write).await, 409);
        if target != row {
            check(&guest, folder, new_row(), 409).await;
            assert_eq!(send(&guest, &add).await, 409);
        }
        check(&owner, target, state(target, "active"), 200).await;
    }
    for s in ["archived", "trashed"] {
        check(&owner, db, state(db, s), 200).await;
        assert!(page(&read(&owner, doc).await, folder)["properties"].is_null());
        assert!(!read(&guest, folder).await.to_string().contains("신관"));
        check(&guest, folder, new_row(), 409).await;
        assert_eq!(send(&guest, &write).await, 409);
        check(&owner, doc, state(db, "active"), 200).await;
    }
    for access in ["readOnly", "hidden"] {
        for limit in [column(access), restrict(access)] {
            check(&owner, db, limit, 200).await;
            let filtered = read(&guest, folder).await;
            assert_eq!(filtered.to_string().contains("신관"), access == "readOnly");
            check(&guest, folder, cell("금지"), 403).await;
            check(&guest, folder, embed(mode(false)), 403).await;
            assert_eq!(send(&guest, &write).await, 403);
            check(
                &owner,
                db,
                if page(&filtered, db)["columnsLimited"] == true {
                    column("inherit")
                } else {
                    restrict("inherit")
                },
                200,
            )
            .await;
        }
    }
    let remove = request(folder, embed(mode(false))).await;
    assert_eq!(send(&owner, &remove).await, 200);
    assert_eq!(send(&owner, &remove).await, 200);
    assert!(page(&read(&owner, folder).await, row)["values"].is_null());
    assert_eq!(send(&guest, &write).await, 422);
    check(&owner, db, change(mode(true)), 200).await;
    check(
        &owner,
        db,
        json!({"action":"movePage","parentId":null,"position":0}),
        200,
    )
    .await;
    assert_eq!(send(&guest, &write).await, 422);
    assert!(page(&read(&owner, folder).await, row)["values"].is_null());
    check(&guest, doc, cell("대강당"), 200).await;
    check(&owner, db, column("hidden"), 200).await;
    for data in [false, true] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","title":"사본","id":copy,"includeData":data}),
            200,
        )
        .await;
        let root = read(&owner, doc).await;
        let copied = page(&root, copy);
        assert_eq!(copied["inline"], true);
        assert_ne!(&copied["sourceId"], source);
        let prop = copied["properties"][0]["id"].as_str().unwrap();
        assert!(!read(&guest, doc).await.to_string().contains(prop));
        let child = root["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy));
        assert_eq!(child.is_some(), data);
        if let Some(p) = child {
            assert_eq!(p["values"][prop], "대강당");
        }
    }
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&guest, &write).await, 404);
    check(&guest, doc, new_row(), 404).await;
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
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(page(&saved, db)["inline"], true);
    assert_eq!(&page(&saved, db)["sourceId"], source);
    assert_eq!(&page(&saved, row)["rowId"], row_id);
    assert_eq!(
        page(&saved, row)["values"][property.as_str().unwrap()],
        "대강당"
    );
    std::fs::remove_dir_all(root).unwrap();
}
