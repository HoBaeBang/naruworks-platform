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
    assert!(page(&before, db)["linkedSourceIds"].is_null());
    let [host, destination, external] = std::array::from_fn(|_| Uuid::new_v4());
    for (parent, id, title) in [
        (folder, host, "운영"),
        (folder, destination, "계획"),
        (doc, external, "문서 루트"),
    ] {
        check(
            &owner,
            parent,
            json!({"action":"createDatabase","id":id,"title":title}),
            200,
        )
        .await;
    }
    let tree = read(&owner, doc).await;
    let src = |id: Uuid| page(&tree, id)["sourceId"].clone();
    let op =
        |id: Uuid, change: Value| json!({"action":"database","sourceId":src(id),"change":change});
    let link = |h: Uuid, t: Uuid| op(h, json!({"action":"linkSource","targetId":src(t)}));
    let unlink = |h: Uuid, t: Uuid| op(h, json!({"action":"unlinkSource","targetId":src(t)}));
    let transfer = |h: Uuid, t: Uuid, d: Uuid| {
        op(
            h,
            json!({"action":"moveSource","targetId":src(t),"destinationId":src(d)}),
        )
    };
    let lock =
        |id: Uuid, locked: bool| op(id, json!({"action":"setStructureLock","locked":locked}));
    let state = |id: Uuid, state: &str| json!({"action":"setPageState","id":id,"state":state});
    let column = |mode: &str| {
        op(
            db,
            json!({"action":"setColumnAccess","propertyId":property,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        op(
            db,
            json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}),
        )
    };
    let cell = |value: &str| {
        json!({"action":"database","linked":true,"sourceId":source,
        "change":{"action":"setValue","rowId":row_id,"propertyId":property,"value":value}})
    };
    let add = || json!({"action":"createRow","linked":true,"id":Uuid::new_v4(),"sourceId":source,"title":"추가"});
    let list =
        async |user: &Client, id: Uuid| page(&read(user, id).await, id)["linkedSourceIds"].clone();

    // 새 링크를 만들기 전에는 다른 DB의 행이나 원본을 지정해도 쓸 수 없다.
    check(&guest, host, cell("다른 원본"), 422).await;
    check(&owner, host, add(), 422).await;
    check(&owner, host, link(host, host), 422).await;
    check(&owner, folder, link(host, external), 422).await;
    check(&owner, host, link(host, db), 409).await;
    check(&owner, db, lock(db, false), 200).await;
    check(&other, host, link(host, db), 403).await;
    let foreign = super::fixture(pool).await.doc;
    database_copy::seed(pool, foreign).await;
    let foreign_id: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_databases WHERE document_id=$1 LIMIT 1")
            .bind(foreign)
            .fetch_one(pool)
            .await
            .unwrap();
    check(
        &owner,
        host,
        op(host, json!({"action":"linkSource","targetId":foreign_id})),
        422,
    )
    .await;

    // 같은 순번에 반대 방향으로 연결을 시도해도 하나만 승인한다.
    let forward = request(host, link(host, destination)).await;
    let backward = request(destination, link(destination, host)).await;
    let race = tokio::join!(send(&guest, &forward), send(&owner, &backward));
    match race {
        (200, 409) => check(&owner, host, unlink(host, destination), 200).await,
        (409, 200) => check(&owner, destination, unlink(destination, host), 200).await,
        _ => panic!("연결이 하나만 승인되어야 합니다."),
    }
    let first = request(host, link(host, db)).await;
    let stale = request(host, link(host, external)).await;
    assert_eq!(send(&guest, &first).await, 200);
    assert_eq!(send(&guest, &first).await, 200);
    assert_eq!(send(&owner, &stale).await, 409);
    let mut reused = first.clone();
    reused["operation"] = link(host, external);
    assert_eq!(send(&guest, &reused).await, 409);
    check(&owner, host, link(host, db), 422).await;
    check(&owner, host, link(host, external), 200).await;
    assert_eq!(list(&owner, host).await, json!([source, src(external)]));
    let visible = read(&other, host).await;
    assert!(page(&visible, row) == page(&before, row));
    assert!(page(&visible, leaf)["values"].is_null());
    assert!(page(&read(&owner, folder).await, host)["linkedSourceIds"].is_null());

    // 대상의 연결을 따라가며 다른 값을 읽거나 순환을 만들지 않는다.
    check(&owner, db, link(db, destination), 200).await;
    check(&owner, destination, link(destination, host), 422).await;
    check(&owner, host, transfer(host, db, destination), 422).await;
    assert_eq!(list(&owner, host).await, json!([source, src(external)]));
    check(&owner, db, unlink(db, destination), 200).await;
    check(&owner, destination, link(destination, db), 200).await;
    check(&owner, host, transfer(host, db, destination), 422).await;
    assert_eq!(list(&owner, host).await, json!([source, src(external)]));
    check(&owner, destination, unlink(destination, db), 200).await;
    check(&owner, host, transfer(host, db, host), 422).await;
    check(&owner, host, transfer(host, db, db), 422).await;
    let mut malformed = cell("혼합");
    malformed["inline"] = json!(true);
    check(&owner, host, malformed, 422).await;
    let mut wrong = cell("다른 표");
    wrong["sourceId"] = src(external);
    check(&owner, host, wrong, 422).await;
    check(
        &owner,
        host,
        json!({"action":"database","linked":true,"sourceId":source,
       "change":{"action":"createProperty","name":"우회","kind":"text"}}),
        422,
    )
    .await;
    check(&other, host, add(), 403).await;
    let insert = request(host, add()).await;
    assert_eq!(send(&guest, &insert).await, 200);
    assert_eq!(send(&guest, &insert).await, 200);
    let write = request(host, cell("새 장소")).await;
    assert_eq!(send(&guest, &write).await, 200);
    assert_eq!(send(&guest, &write).await, 200);
    assert_eq!(
        page(&read(&owner, row).await, row)["values"][property.as_str().unwrap()],
        "새 장소"
    );
    let added: Uuid = serde_json::from_value(insert["operation"]["id"].clone()).unwrap();
    assert_eq!(page(&read(&owner, db).await, added)["parentId"], json!(db));

    for p in [host, db, destination] {
        check(&owner, p, lock(p, true), 200).await;
        check(&owner, host, transfer(host, db, destination), 409).await;
        if p != destination {
            assert_eq!(send(&guest, &first).await, 409);
            check(&guest, host, cell("새 장소"), 200).await;
        }
        check(&owner, p, lock(p, false), 200).await;
        let policy = |editable: bool| {
            op(
                p,
                json!({"action":"setSharedStructure","editable":editable}),
            )
        };
        check(&owner, p, policy(false), 200).await;
        check(&guest, host, transfer(host, db, destination), 403).await;
        check(&owner, p, policy(true), 200).await;
    }
    for id in [folder, host, db, row] {
        check(&owner, id, state(id, "locked"), 200).await;
        check(&guest, host, cell("잠금"), 409).await;
        assert_eq!(send(&guest, &write).await, 409);
        if id != row {
            assert_eq!(send(&guest, &insert).await, 409);
            check(&owner, host, unlink(host, db), 409).await;
        }
        check(&owner, id, state(id, "active"), 200).await;
    }
    for next in ["archived", "trashed"] {
        check(&owner, db, state(db, next), 200).await;
        assert_eq!(list(&guest, host).await, json!([src(external)]));
        assert!(!read(&guest, host).await.to_string().contains("새 장소"));
        check(&guest, host, add(), 409).await;
        assert_eq!(send(&guest, &write).await, 409);
        check(&owner, doc, state(db, "active"), 200).await;
    }

    // 외부 페이지를 참조하는 연결에서도 상위 행의 숨김·읽기 전용이 우선한다.
    check(&owner, external, link(external, nested), 200).await;
    let nested_add = || json!({"action":"createRow","linked":true,"id":Uuid::new_v4(),"sourceId":src(nested),"title":"계획"});
    let nested_create = request(external, nested_add()).await;
    assert_eq!(send(&guest, &nested_create).await, 200);
    for mode in ["readOnly", "hidden"] {
        for (limit, reset) in [
            (column(mode), column("inherit")),
            (restrict(mode), restrict("inherit")),
        ] {
            check(&owner, db, limit.clone(), 200).await;
            let filtered = read(&guest, host).await;
            assert_eq!(filtered.to_string().contains("새 장소"), mode == "readOnly");
            check(&guest, host, cell("금지"), 403).await;
            assert_eq!(send(&guest, &write).await, 403);
            assert_eq!(send(&guest, &first).await, 403);
            check(&guest, host, unlink(host, db), 403).await;
            if limit == restrict(mode) {
                let indirect = read(&guest, external).await;
                let hidden = mode == "hidden";
                assert_eq!(
                    indirect.to_string().contains(src(nested).as_str().unwrap()),
                    !hidden
                );
                assert_eq!(indirect.to_string().contains("별관"), !hidden);
                assert_eq!(
                    send(&guest, &nested_create).await,
                    if hidden { 422 } else { 403 }
                );
                check(
                    &guest,
                    external,
                    nested_add(),
                    if hidden { 422 } else { 403 },
                )
                .await;
            }
            check(&owner, db, reset, 200).await;
        }
    }
    let move_link = request(host, transfer(host, db, destination)).await;
    assert_eq!(send(&guest, &move_link).await, 200);
    assert_eq!(send(&guest, &move_link).await, 200);
    assert_eq!(send(&guest, &write).await, 422);
    check(&guest, host, add(), 422).await;
    assert_eq!(list(&owner, host).await, json!([src(external)]));
    assert_eq!(list(&owner, destination).await, json!([source]));
    let remove = request(destination, unlink(destination, db)).await;
    assert_eq!(send(&owner, &remove).await, 200);
    assert_eq!(send(&owner, &remove).await, 200);
    assert_eq!(
        page(&read(&owner, db).await, row)["values"][property.as_str().unwrap()],
        "새 장소"
    );
    check(&owner, host, link(host, db), 200).await;
    check(
        &owner,
        db,
        json!({"action":"movePage","parentId":note,"position":0}),
        200,
    )
    .await;
    assert_eq!(list(&owner, host).await, json!([src(external), source]));
    check(&owner, note, state(note, "locked"), 200).await;
    check(&guest, host, add(), 409).await;
    check(&owner, note, state(note, "active"), 200).await;
    check(&owner, db, column("hidden"), 200).await;
    for data in [true, false] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            folder,
            json!({"action":"duplicatePage","title":"사본","id":copy,"includeData":data}),
            200,
        )
        .await;
        let root = read(&owner, copy).await;
        let child = |parent: Uuid, name: &str| -> Uuid {
            let p = root["pages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["parentId"] == json!(parent) && p["title"] == name)
                .unwrap();
            serde_json::from_value(p["id"].clone()).unwrap()
        };
        let copy_host = child(copy, "운영");
        let copy_db = child(child(copy, "메모"), "행사");
        let new_id = &page(&root, copy_db)["sourceId"];
        assert_ne!(new_id, source);
        let snapshot = read(&owner, copy_host).await;
        assert_eq!(
            page(&snapshot, copy_host)["linkedSourceIds"],
            json!([new_id])
        );
        let new_prop = page(&snapshot, copy_db)["properties"][0]["id"]
            .as_str()
            .unwrap();
        assert!(!read(&guest, copy_host).await.to_string().contains(new_prop));
        let copied = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy_db));
        assert_eq!(copied.is_some(), data);
        if let Some(copied) = copied {
            assert_eq!(copied["values"][new_prop], "새 장소");
            assert_ne!(&copied["rowId"], row_id);
        }
    }
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&guest, &first).await, 404);
    assert_eq!(send(&guest, &write).await, 404);
    check(&guest, host, add(), 404).await;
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
    assert_eq!(
        page(&saved, host)["linkedSourceIds"],
        json!([src(external), source])
    );
    assert_eq!(
        page(&saved, external)["linkedSourceIds"],
        json!([src(nested)])
    );
    assert_eq!(&page(&saved, row)["rowId"], row_id);
    assert_eq!(
        page(&saved, row)["values"][property.as_str().unwrap()],
        "새 장소"
    );
    std::fs::remove_dir_all(root).unwrap();
}
