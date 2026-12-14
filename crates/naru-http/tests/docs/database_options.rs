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
    let [_, db, row, nested, _, second, _, _] = database_copy::seed(pool, doc).await;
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
        assert_eq!(send(user, &input).await, code, "{}", input["operation"]);
    };
    let op = |change: Value| json!({"action":"database","sourceId":source,"change":change});
    let create = |kind: &str, name: &str, options: Value| {
        op(json!({"action":"createProperty","kind":kind,"name":name,"options":options}))
    };
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let single = create("select", "방식", json!([{"name":"방문"},{"name":"온라인"}]));
    check(&owner, db, single.clone(), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&other, db, single.clone(), 403).await;
    check(&owner, row, single.clone(), 422).await;
    for bad in [
        create("status", "오류", json!([{"name":"임시"}])),
        create("status", "오류", json!([{"name":"임시","stage":"pending"}])),
        create("text", "오류", json!([])),
        create("select", "오류", json!([{"name":"임시","stage":"done"}])),
        create("multiSelect", "오류", json!([{"name":" "}])),
        create(
            "multiSelect",
            "오류",
            json!([{"name":"취소","id":Uuid::new_v4()}]),
        ),
    ] {
        check(&owner, db, bad, 422).await;
    }
    check(
        &owner,
        db,
        create("select", "오류", json!([{"name":" Hall "},{"name":"hall"}])),
        409,
    )
    .await;
    let first = request(db, single).await;
    let (left, right) = tokio::join!(send(&guest, &first), send(&guest, &first));
    assert_eq!((left, right), (200, 200));
    let multi = create(
        "multiSelect",
        "장비",
        json!([{"name":"음향"},{"name":"조명"},{"name":"무대"}]),
    );
    let mut remote = multi.clone();
    remote["sourceId"] = page(&original, nested)["sourceId"].clone();
    check(&owner, nested, remote, 200).await;
    check(&owner, db, multi, 200).await;
    check(&owner,db,create("status","진행",json!([{"name":"섭외","stage":"todo"},{"name":"리허설","stage":"inProgress"},{"name":"공연 종료","stage":"done"}])),200).await;
    let defined = read(&guest, db).await;
    let props = &page(&defined, db)["properties"];
    assert_eq!(props.as_array().unwrap().len(), 7);
    let one = &props[4]["id"];
    let many = &props[5]["id"];
    let status = &props[6]["id"];
    let visit = &props[4]["options"][0]["id"];
    let online = &props[4]["options"][1]["id"];
    let audio = &props[5]["options"][0]["id"];
    let light = &props[5]["options"][1]["id"];
    let rehearsal = &props[6]["options"][1]["id"];
    let remote = read(&owner, nested).await;
    let foreign = &page(&remote, nested)["properties"][1]["options"][0]["id"];
    let set = |id: &Value, value: Value| {
        op(json!({"action":"setValue","rowId":row_id,"propertyId":id,"value":value}))
    };
    let clear = |id: &Value| op(json!({"action":"clearValue","rowId":row_id,"propertyId":id}));
    let change = |id: &Value, name: &str, options: Value| {
        op(json!({"action":"renameProperty","propertyId":id,"name":name,"options":options}))
    };
    let delete = |id: &Value| op(json!({"action":"deleteProperty","propertyId":id,"confirm":true}));
    let policy = |editable: bool| op(json!({"action":"setSharedStructure","editable":editable}));
    check(&owner, db, lock(true), 200).await;
    check(&owner, db, policy(false), 200).await;
    check(&guest, db, set(one, json!([visit])), 200).await;
    check(&guest, row, set(status, json!([rehearsal])), 200).await;
    check(&guest, db, set(many, json!([light, audio])), 200).await;
    check(&other, db, set(one, json!([online])), 403).await;
    for bad in [
        set(one, json!([online, visit])),
        set(one, json!(visit)),
        set(one, json!([])),
        set(many, json!([audio, audio])),
        set(status, json!([visit])),
        set(many, json!([foreign])),
        set(&props[0]["id"], json!([visit])),
        set(one, json!(false)),
    ] {
        check(&guest, db, bad, 422).await;
    }
    let renamed = change(
        many,
        "설비",
        json!([{"id":light,"name":"특수 조명"},{"id":audio,"name":"음향"},{"name":"영상"}]),
    );
    check(&owner, db, renamed.clone(), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&guest, db, renamed.clone(), 403).await;
    check(&owner, db, policy(true), 200).await;
    for bad in [
        change(
            many,
            "무효",
            json!([{"id":audio,"name":"가"},{"id":audio,"name":"나"}]),
        ),
        change(many, "무효", json!([{"id":foreign,"name":"가"}])),
        change(many, "무효", json!([{"id":visit,"name":"가"}])),
    ] {
        check(&guest, db, bad, 422).await;
    }
    let before = read(&guest, row).await;
    let values = &page(&before, row)["values"];
    assert_eq!(values[many.as_str().unwrap()], json!([audio, light]));
    assert_eq!(values[status.as_str().unwrap()], json!([rehearsal]));
    assert!(page(&before, second)["values"].is_null());
    check(&guest, db, renamed, 200).await;
    let updated = read(&owner, db).await;
    let option = &page(&updated, db)["properties"][5]["options"];
    assert_eq!(option[0]["id"], *light);
    assert_eq!(option[0]["name"], "특수 조명");
    assert_eq!(
        page(&updated, row)["values"][many.as_str().unwrap()],
        json!([light, audio])
    );
    let remove = change(many, "삭제 차단", json!([option[0], option[2]]));
    check(&guest, db, remove.clone(), 409).await;
    assert_eq!(
        page(&read(&owner, db).await, db)["properties"][5]["name"],
        "설비"
    );
    let state = |state: &str| json!({"action":"setPageState","id":row,"state":state});
    check(&owner, row, state("locked"), 200).await;
    check(&guest, db, clear(many), 409).await;
    check(&owner, db, delete(many), 409).await;
    check(&owner, db, remove.clone(), 409).await;
    check(&owner, row, state("active"), 200).await;
    // 화면에서 보이지 않는 행의 연결도 보호한다.
    for inactive in ["archived", "trashed"] {
        check(&owner, row, state(inactive), 200).await;
        check(&owner, db, remove.clone(), 409).await;
        check(&owner, db, delete(many), 409).await;
        let snapshot = owner.request(&app, &path, None).await.1;
        let restore = json!({"changeId":Uuid::new_v4(),"baseSeq":snapshot["headSeq"],
            "blockId":snapshot["blocks"][0]["blockId"],"operation":state("active")});
        assert_eq!(send(&owner, &restore).await, 200);
    }
    let column = |mode: &str| {
        op(
            json!({"action":"setColumnAccess","propertyId":many,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        op(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };
    let edit = request(db, set(many, json!([audio, light]))).await;
    assert_eq!(send(&guest, &edit).await, 200);
    check(&owner, db, column("readOnly"), 200).await;
    assert_eq!(send(&guest, &edit).await, 403);
    check(&guest, row, clear(many), 403).await;
    check(&owner, db, column("hidden"), 200).await;
    for id in [db, row] {
        let data = read(&guest, id).await.to_string();
        for private in [
            "특수 조명",
            "설비",
            audio.as_str().unwrap(),
            many.as_str().unwrap(),
        ] {
            assert!(!data.contains(private));
        }
    }
    check(&owner, db, column("inherit"), 200).await;
    check(&owner, db, restrict("readOnly"), 200).await;
    check(&guest, db, set(one, json!([online])), 403).await;
    check(&owner, db, restrict("hidden"), 200).await;
    assert!(
        !read(&guest, db)
            .await
            .to_string()
            .contains(&row.to_string())
    );
    check(&owner, db, restrict("inherit"), 200).await;
    let copy = Uuid::new_v4();
    let empty = Uuid::new_v4();
    for (id, data) in [(copy, true), (empty, false)] {
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":id,"title":"사본","includeData":data}),
            200,
        )
        .await;
        let snapshot = read(&owner, id).await;
        let def = &page(&snapshot, id)["properties"];
        assert_ne!(def[5]["id"], *many);
        assert_ne!(def[5]["options"][0]["id"], *light);
        assert_eq!(def[6]["options"][1]["stage"], "inProgress");
        let child = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(id));
        assert_eq!(child.is_some(), data);
        if let Some(child) = child {
            assert_eq!(
                child["values"][def[5]["id"].as_str().unwrap()],
                json!([def[5]["options"][0]["id"], def[5]["options"][1]["id"]])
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
    assert_eq!(page(&saved, db)["properties"][5]["options"], *option);
    assert_eq!(
        page(&saved, row)["values"][many.as_str().unwrap()],
        json!([light, audio])
    );
    check(&guest, row, clear(many), 200).await;
    let modify = request(db, set(many, json!([audio]))).await;
    let omit = request(db, remove.clone()).await;
    let race = tokio::join!(send(&guest, &modify), send(&owner, &omit));
    assert!(matches!(race, (409, 200) | (200, 409)));
    if race.0 == 200 {
        check(&owner, db, remove.clone(), 409).await;
        check(&guest, row, clear(many), 200).await;
        check(&owner, db, remove, 200).await;
    }
    check(&guest, row, set(many, json!([audio])), 422).await;
    check(&owner, db, delete(status), 200).await;
    check(&guest, row, set(one, json!([online])), 200).await;
    check(&guest, db, clear(one), 200).await;
    let final_view = read(&guest, row).await;
    assert!(page(&final_view, row)["values"][one.as_str().unwrap()].is_null());
    assert_eq!(
        page(&read(&owner, copy).await, copy)["properties"][5]["options"][1]["name"],
        "음향"
    );
    std::fs::remove_dir_all(root).unwrap();
}
