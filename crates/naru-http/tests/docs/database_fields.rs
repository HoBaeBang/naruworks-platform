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
    let [_, db, row, _, _, second, _, _] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (code, result) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(code, 200);
        result
    };
    let original = read(&owner, db).await;
    run_migrations(pool).await.unwrap();
    let migrated = read(&owner, db).await;
    assert!(page(&original, db)["properties"] == page(&migrated, db)["properties"]);
    assert!(page(&original, row)["values"] == page(&migrated, row)["values"]);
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
        let (status, response) = user.request(&app, &ops, Some(&input)).await;
        assert_eq!(status, code);
        if let Some(value) = input["operation"]["change"]["value"]
            .as_str()
            .filter(|v| v.len() > 3)
        {
            assert!(!response.to_string().contains(value));
        }
    };
    let op = |change: Value| json!({"action":"database","sourceId":source,"change":change});
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let create = |kind: &str| op(json!({"action":"createProperty","kind":kind,"name":kind}));
    let kinds = [
        "date",
        "dateRange",
        "url",
        "email",
        "phone",
        "location",
        "place",
    ];
    check(&owner, db, create("date"), 409).await;
    check(&owner, db, lock(false), 200).await;
    for kind in kinds {
        check(&owner, db, create(kind), 200).await;
    }
    let defined = read(&owner, db).await;
    let props = &page(&defined, db)["properties"];
    let id = |i: usize| props[i + 4]["id"].as_str().unwrap();
    let set = |i: usize, v: Value| {
        op(json!({"action":"setValue","propertyId":id(i),"rowId":row_id,"value":v}))
    };
    let clear = |i: usize| op(json!({"action":"clearValue","propertyId":id(i),"rowId":row_id}));
    let delete =
        |i: usize| op(json!({"action":"deleteProperty","propertyId":id(i),"confirm":true}));
    let rename = |i: usize| {
        op(json!({"action":"renameProperty","propertyId":id(i),"name":format!("수정 {i}")}))
    };
    let email = |local: &str| [local, "example.invalid"].join("@");
    let phone = ["+000", "(00)", "0000-0000"].join(" ");
    let initial = [
        json!("2000-02-29"),
        json!("2028-02-29/2028-02-29"),
        json!("http://example.invalid/일정"),
        json!(email("Test+event")),
        json!(["000", "0000", "0000"].join("-")),
        json!("0,0"),
        json!("한글, 공연장"),
    ];
    let updated = [
        json!("0001-01-01"),
        json!("2028-02-29/2028-03-01"),
        json!("HTTPS://example.invalid/path?day=1#week"),
        json!(email("Tour.Team")),
        json!(phone),
        json!("-90.00,180"),
        json!("한글, 공연장\n90,-180.000"),
    ];
    check(&owner, db, lock(true), 200).await;
    check(
        &owner,
        db,
        op(json!({"action":"setSharedStructure","editable":false})),
        200,
    )
    .await;
    check(&other, db, set(0, initial[0].clone()), 403).await;
    for (i, v) in initial.iter().enumerate() {
        check(&guest, db, set(i, v.clone()), 200).await;
        check(&guest, row, set(i, json!(false)), 422).await;
    }
    let snapshot = read(&owner, row).await;
    for (i, v) in initial.iter().enumerate() {
        assert!(page(&snapshot, row)["values"][id(i)] == *v);
    }
    assert!(page(&snapshot, second)["values"].is_null());
    for (i, bad) in [
        (0, json!("1900-02-29")),
        (0, json!("0000-01-01")),
        (0, json!("2028-2-29")),
        (0, json!("2028-02-29T00:00:00Z")),
        (1, json!("2028-03-01/2028-02-29")),
        (1, json!("2028-04-31/2028-05-01")),
        (1, json!("2028-02-29/")),
        (2, json!("javascript:void(0)")),
        (2, json!("data:text/plain,test")),
        (2, json!("https:///example.invalid")),
        (2, json!("https://example.invalid/\npath")),
        (2, json!(format!("https://{}", email("user")))),
        (2, json!("https://example.invalid:99999")),
        (3, json!(email("test..test"))),
        (3, json!(["test", "-host.invalid"].join("@"))),
        (3, json!("잘못된 주소")),
        (3, json!(email(&"a".repeat(65)))),
        (4, json!("++000")),
        (4, json!("0".repeat(16))),
        (4, json!("(000")),
        (4, json!("000abc")),
        (4, json!(123)),
        (4, json!(null)),
        (4, json!(["unknown"])),
        (5, json!("90.00000000000000000001,0")),
        (5, json!("0,-180.00000000000000000001")),
        (5, json!("0,")),
        (5, json!("1e1,2")),
        (5, json!("1,2,3")),
        (5, json!("NaN,0")),
        (5, json!("1.,0")),
        (5, json!("0,-181")),
        (6, json!("\n0,0")),
        (6, json!("   ")),
        (6, json!("가".repeat(201))),
        (6, json!("공연장\n0")),
        (6, json!("공연장\n")),
        (6, json!("공연장\n-91,0")),
        (6, json!("공연장\n0,0\n0,0")),
        (6, json!("공연\t장")),
    ] {
        check(&guest, row, set(i, bad), 422).await;
    }
    // 요청이 거부될 때 필드명으로 잘못 들어온 주소도 응답에 반사하지 않는다.
    let mut malformed = request(row, set(3, initial[3].clone())).await;
    malformed["operation"]["change"][email("private")] = json!(true);
    let (status, error) = guest.request(&app, &ops, Some(&malformed)).await;
    assert_eq!(status, 422);
    assert!(!error.to_string().contains("example.invalid"));
    let race = request(db, set(0, updated[0].clone())).await;
    let concurrent = request(row, clear(0)).await;
    assert!(matches!(
        tokio::join!(send(&owner, &race), send(&guest, &concurrent)),
        (200, 409) | (409, 200)
    ));
    for (i, v) in updated.iter().enumerate() {
        check(&guest, row, set(i, v.clone()), 200).await;
    }
    let replay = request(row, set(3, updated[3].clone())).await;
    let first = guest.request(&app, &ops, Some(&replay)).await;
    assert_eq!(first.0, 200);
    let repeated = guest.request(&app, &ops, Some(&replay)).await;
    assert_eq!(repeated.1["seq"], first.1["seq"]);
    let mut reused = replay.clone();
    reused["operation"] = set(3, initial[3].clone());
    assert_eq!(send(&guest, &reused).await, 409);
    let history: Vec<String> = sqlx::query_scalar("SELECT block_operation FROM docs_changes WHERE document_id=$1 AND block_operation IS NOT NULL")
        .bind(doc).fetch_all(pool).await.unwrap();
    assert!(!history.iter().any(|s| s.contains("example.invalid")
        || s.contains(&phone)
        || s.contains("공연장")
        || s.contains("-90.00")));
    check(&owner, db, delete(1), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&guest, db, rename(0), 403).await;
    for i in 0..kinds.len() {
        check(&owner, db, rename(i), 200).await;
    }
    let column = |mode: &str| {
        op(
            json!({"action":"setColumnAccess","propertyId":id(3),"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        op(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };
    for i in [5, 6] {
        let change = request(row, set(i, updated[i].clone())).await;
        let first = guest.request(&app, &ops, Some(&change)).await;
        assert_eq!(first.0, 200);
        let repeat = guest.request(&app, &ops, Some(&change)).await;
        assert_eq!(repeat.1["seq"], first.1["seq"]);
        let access = |mode: &str| {
            op(
                json!({"action":"setColumnAccess","propertyId":id(i),"memberId":guest.member,"mode":mode}),
            )
        };
        check(&owner, db, access("readOnly"), 200).await;
        assert_eq!(send(&guest, &change).await, 403);
        check(&guest, row, clear(i), 403).await;
        check(&owner, db, access("hidden"), 200).await;
        for target in [db, row] {
            let response = read(&guest, target).await.to_string();
            assert!(
                !response.contains(id(i))
                    && !response.contains(if i == 5 { "-90.00" } else { "공연장" })
            );
        }
        check(&owner, db, access("inherit"), 200).await;
    }
    check(&owner, db, column("readOnly"), 200).await;
    assert_eq!(send(&guest, &replay).await, 403);
    check(&guest, db, clear(3), 403).await;
    check(&owner, db, column("hidden"), 200).await;
    for target in [db, row] {
        let response = read(&guest, target).await.to_string();
        assert!(!response.contains(id(3)) && !response.contains(updated[3].as_str().unwrap()));
    }
    check(&owner, db, column("inherit"), 200).await;
    check(&owner, db, restrict("readOnly"), 200).await;
    check(&guest, db, clear(4), 403).await;
    check(&owner, db, restrict("hidden"), 200).await;
    let hidden = read(&guest, db).await.to_string();
    assert!(!hidden.contains(&phone) && !hidden.contains("공연장") && !hidden.contains("-90.00"));
    assert_eq!(
        guest
            .request(&app, &format!("{path}?pageId={row}"), None)
            .await
            .0,
        404
    );
    check(&owner, db, restrict("inherit"), 200).await;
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
        let defs = &page(&snapshot, copy)["properties"];
        let child = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy));
        assert_eq!(child.is_some(), data);
        for (i, kind) in kinds.iter().enumerate() {
            let prop = &defs[4 + i];
            assert_eq!(prop["kind"], *kind);
            assert_ne!(prop["id"], id(i));
            assert_eq!(prop["name"], format!("수정 {i}"));
            if let Some(child) = child {
                assert!(child["values"][prop["id"].as_str().unwrap()] == updated[i]);
            }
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
    for (i, v) in updated.iter().enumerate() {
        assert!(page(&saved, row)["values"][id(i)] == *v);
        check(&guest, row, clear(i), 200).await;
        assert!(page(&read(&owner, db).await, row)["values"][id(i)].is_null());
        check(&owner, db, delete(i), 200).await;
    }
    assert!(page(&read(&owner, db).await, db)["properties"] == src["properties"]);
    std::fs::remove_dir_all(root).unwrap();
}
