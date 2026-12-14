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
    let [folder, db, row, nested, leaf, second, _, _] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (code, result) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(code, 200);
        result
    };
    let original = read(&owner, db).await;
    let src = page(&original, db);
    let source = &src["sourceId"];
    let row_id = &page(&original, row)["rowId"];
    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"baseSeq":current["headSeq"],"pageId":id,"blockId":current["blocks"][0]["blockId"],
            "changeId":Uuid::new_v4(),"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let check = async |user: &Client, id: Uuid, op: Value, code: u16| {
        let input = request(id, op).await;
        assert_eq!(send(user, &input).await, code);
    };
    let op = |change: Value| json!({"action":"database","sourceId":source,"change":change});
    let create = |kind: &str, name: &str, options: Value| {
        op(json!({"action":"createProperty","kind":kind,"name":name,"options":options}))
    };
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let positions = async || {
        sqlx::query_as::<_, (Uuid, i64)>(
            "SELECT id,position FROM docs_properties WHERE document_id=$1 ORDER BY position",
        )
        .bind(doc)
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let previous = positions().await;
    run_migrations(pool).await.unwrap();
    assert_eq!(positions().await, previous);
    let after = read(&owner, db).await;
    assert!(src == page(&after, db));
    assert!(page(&original, row)["values"] == page(&after, row)["values"]);

    let property = &src["properties"][0]["id"];
    let move_to = |id: &Value, position: i32| {
        op(json!({"action":"moveProperty","propertyId":id,"position":position}))
    };
    let shift = || move_to(property, 2);
    let state = |id: Uuid, next: &str| json!({"action":"setPageState","id":id,"state":next});
    let policy = |editable: bool| op(json!({"action":"setSharedStructure","editable":editable}));
    let column = |mode: &str| {
        op(
            json!({"action":"setColumnAccess","propertyId":property,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        op(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };

    check(&owner, db, shift(), 409).await;
    check(&owner, row, shift(), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&other, db, shift(), 403).await;
    check(&other, row, shift(), 403).await;
    check(&owner, row, lock(true), 422).await;
    check(&owner, row, create("text", "행에서 추가", Value::Null), 422).await;
    for target in [folder, nested, leaf] {
        check(&owner, target, shift(), 422).await;
    }
    let nested_data = read(&owner, nested).await;
    let foreign = &page(&nested_data, nested)["properties"][0]["id"];
    for invalid in [foreign, &src["titlePropertyId"], &json!(Uuid::new_v4())] {
        check(&owner, db, move_to(invalid, 1), 422).await;
    }
    for invalid in [-1, 0, 4, i32::MAX] {
        check(&owner, db, move_to(property, invalid), 422).await;
    }
    for target in [folder, db, row] {
        check(&owner, target, state(target, "locked"), 200).await;
        check(&owner, row, shift(), 409).await;
        check(&owner, target, state(target, "active"), 200).await;
    }
    check(&owner, db, policy(false), 200).await;
    check(&guest, row, shift(), 403).await;
    check(&owner, db, policy(true), 200).await;
    for mode in ["hidden", "readOnly"] {
        check(&owner, db, column(mode), 200).await;
        check(&guest, row, shift(), 403).await;
        check(&guest, db, move_to(&src["properties"][1]["id"], 0), 403).await;
        check(&owner, db, column("inherit"), 200).await;
        check(&owner, db, restrict(mode), 200).await;
        check(&guest, db, shift(), 403).await;
        check(&guest, second, shift(), 403).await;
        check(
            &guest,
            row,
            shift(),
            if mode == "hidden" { 404 } else { 403 },
        )
        .await;
        check(&owner, db, restrict("inherit"), 200).await;
    }
    assert_eq!(positions().await, previous);
    check(
        &owner,
        db,
        create("select", "진행", json!([{"name":"준비"},{"name":"완료"}])),
        200,
    )
    .await;
    check(
        &owner,
        db,
        create("editedAt", "수정 시각", Value::Null),
        200,
    )
    .await;
    let defined = read(&owner, db).await;
    let props = &page(&defined, db)["properties"];
    let selected = &props[4]["id"];
    let option = &props[4]["options"][1]["id"];
    check(
        &owner,
        db,
        op(json!({"action":"setValue","propertyId":selected,"rowId":row_id,"value":[option]})),
        200,
    )
    .await;
    let before = read(&owner, db).await;
    let values = &page(&before, row)["values"];
    let first = request(row, move_to(selected, 0)).await;
    let stale = request(db, shift()).await;
    let (one, two) = tokio::join!(
        guest.request(&app, &ops, Some(&first)),
        guest.request(&app, &ops, Some(&first))
    );
    assert_eq!((one.0.as_u16(), two.0.as_u16()), (200, 200));
    assert_eq!(one.1["seq"], two.1["seq"]);
    assert_eq!(one.1["seq"], before["headSeq"].as_i64().unwrap() + 1);
    assert_eq!(send(&owner, &stale).await, 409);
    let mut reused = first.clone();
    reused["operation"] = shift();
    assert_eq!(send(&guest, &reused).await, 409);
    let moved = read(&guest, row).await;
    let mut expected = props.as_array().unwrap().clone();
    expected[..=4].rotate_right(1);
    assert!(page(&moved, db)["properties"] == json!(expected));
    assert!(page(&moved, row)["values"] == *values);
    assert_eq!(page(&moved, db)["titlePropertyId"], src["titlePropertyId"]);
    check(&owner, db, lock(true), 200).await;
    assert_eq!(send(&guest, &first).await, 409);
    check(&owner, db, lock(false), 200).await;
    check(&owner, db, policy(false), 200).await;
    assert_eq!(send(&guest, &first).await, 403);
    check(&owner, db, policy(true), 200).await;
    check(&owner, db, column("hidden"), 200).await;
    assert_eq!(send(&guest, &first).await, 403);
    check(&owner, db, move_to(property, 4), 200).await;
    expected[1..=4].rotate_left(1);
    let filtered = read(&guest, db).await;
    assert!(!filtered.to_string().contains(property.as_str().unwrap()));
    assert!(
        page(&filtered, db)["properties"]
            == json!(
                expected
                    .iter()
                    .filter(|p| p["id"] != *property)
                    .collect::<Vec<_>>()
            )
    );
    check(&owner, db, column("inherit"), 200).await;
    check(
        &guest,
        db,
        op(json!({"action":"deleteProperty","propertyId":props[3]["id"],"confirm":true})),
        200,
    )
    .await;
    expected.remove(3);
    check(&guest, db, create("text", "추가 열", Value::Null), 200).await;
    let latest = read(&owner, db).await;
    let order = page(&latest, db)["properties"].as_array().unwrap();
    assert!(order[..5] == expected);
    assert_eq!(order[5]["name"], "추가 열");
    assert_eq!(json!(positions().await.last().unwrap().0), order[5]["id"]);
    assert!(page(&latest, row)["values"] == *values);
    assert!(
        page(&read(&owner, nested).await, nested)["properties"]
            == page(&nested_data, nested)["properties"]
    );
    for data in [true, false] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"사본"}),
            200,
        )
        .await;
        let snapshot = read(&owner, copy).await;
        let defs = page(&snapshot, copy)["properties"].as_array().unwrap();
        assert_eq!(defs.len(), order.len());
        for (old, new) in order.iter().zip(defs) {
            assert_ne!(old["id"], new["id"]);
            assert!(old["name"] == new["name"] && old["kind"] == new["kind"]);
        }
        let child = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy));
        assert_eq!(child.is_some(), data);
        if let Some(child) = child {
            assert!(
                child["values"][defs[0]["id"].as_str().unwrap()]
                    == json!([defs[0]["options"][1]["id"]])
            );
        }
    }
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
    // ZIP에는 요청자별 읽기 전용 표시를 저장하지 않는다.
    let mut exported = order.clone();
    for field in &mut exported {
        field.as_object_mut().unwrap().remove("readOnly");
    }
    assert!(page(&saved, db)["properties"] == json!(exported));
    assert!(page(&saved, row)["values"] == *values);
    std::fs::remove_dir_all(root).unwrap();
}
