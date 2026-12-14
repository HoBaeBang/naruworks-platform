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

pub(super) async fn migration(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        doc,
        owner,
        guest,
        a,
        ..
    } = fixture;
    let [_, db, first, _, leaf, second, _, _] = database_copy::seed(pool, doc).await;
    let source: Uuid = sqlx::query_scalar("SELECT id FROM docs_databases WHERE page_id=$1")
        .bind(db)
        .fetch_one(pool)
        .await
        .unwrap();
    let removed = Uuid::new_v4();
    let row_id: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_rows WHERE document_id=$1 AND page_id=$2")
            .bind(doc)
            .bind(second)
            .fetch_one(pool)
            .await
            .unwrap();
    let create = |id: Uuid| json!({"action":"createRow","id":id,"sourceId":source});
    // 첫째 행의 확정 수정 뒤에 있는 지문은 어느 행에서 왔는지 알 수 없다.
    for (seq, id, actor, op) in [
        (1, db, owner.member, create(first)),
        (2, db, guest.member, create(second)),
        (3, first, guest.member, json!({"action":"renamePage"})),
        (
            4,
            db,
            owner.member,
            json!({"action":"database","sha256":"0".repeat(64)}),
        ),
        (5, second, owner.member, json!({"action":"renamePage"})),
        (6, first, owner.member, json!({"action":"setPageState"})),
        (
            7,
            db,
            guest.member,
            json!({"action":"database","sourceId":source,"change":{"action":"clearValue","propertyId":removed,"rowId":row_id}}),
        ),
        (
            8,
            db,
            owner.member,
            json!({"action":"database","sourceId":source,"change":{"action":"deleteProperty","propertyId":removed}}),
        ),
    ] {
        sqlx::query("INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation,page_id)
            VALUES($1,$2,$3,gen_random_uuid(),$4,0,'',sha256(''::bytea),$5,$6)")
        .bind(doc).bind(seq).bind(actor).bind(a).bind(op.to_string()).bind(id).execute(pool).await.unwrap();
    }
    run_migrations(pool).await.unwrap();
    let get = async |page: Uuid| {
        sqlx::query_as::<_,(i64,Option<i64>,Option<i64>)>(
        "SELECT row_number,created_seq,edited_seq FROM docs_rows WHERE document_id=$1 AND page_id=$2"
    ).bind(doc).bind(page).fetch_one(pool).await.unwrap()
    };
    assert_eq!(get(first).await, (1, Some(1), None));
    assert_eq!(get(second).await, (2, Some(2), Some(7)));
    let retained: Uuid = sqlx::query_scalar(
        "SELECT edited_property_id FROM docs_rows WHERE document_id=$1 AND page_id=$2",
    )
    .bind(doc)
    .bind(second)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(retained == removed);
    assert_eq!(get(leaf).await, (1, None, None));
    let current: (i64, bool) =
        sqlx::query_as("SELECT last_number,structure_locked FROM docs_databases WHERE id=$1")
            .bind(source)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(current, (2, true));
    let values: i64 =
        sqlx::query_scalar("SELECT count(*) FROM docs_property_values WHERE document_id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(values, 4);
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
    let [_, db, _, _, _, _, _, _] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (code, result) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(code, 200);
        result
    };
    sqlx::query(
        "INSERT INTO member_settings(member_id,display_name) VALUES ($1,'제작팀'),($2,'진행팀')",
    )
    .bind(owner.member)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let original = read(&owner, db).await;
    let src = page(&original, db);
    let source = &src["sourceId"];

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
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let kinds = [
        "autoNumber",
        "createdBy",
        "createdAt",
        "editedBy",
        "editedAt",
    ];
    let create = |kind: &str| op(json!({"action":"createProperty","kind":kind,"name":kind}));
    let add = |id: Uuid| json!({"action":"createRow","id":id,"title":"접수","sourceId":source});
    check(&owner, db, create(kinds[0]), 409).await;
    let row = Uuid::new_v4();
    let input = request(db, add(row)).await;
    assert_eq!(
        tokio::join!(send(&guest, &input), send(&guest, &input)),
        (200, 200)
    );
    let left = request(db, add(Uuid::new_v4())).await;
    let right = request(db, add(Uuid::new_v4())).await;
    assert!(matches!(
        tokio::join!(send(&guest, &left), send(&owner, &right)),
        (200, 409) | (409, 200)
    ));
    check(&owner, db, lock(false), 200).await;
    for k in kinds {
        check(&owner, db, create(k), 200).await;
    }
    let defined = read(&owner, db).await;
    let fields = &page(&defined, db)["properties"];
    let id = |i: usize| fields[i + 4]["id"].as_str().unwrap();
    let row_id = &page(&defined, row)["rowId"];
    let values = |data: &Value| page(data, row)["values"].clone();
    let before = values(&defined);
    assert_eq!(before[id(0)], "3");
    assert_eq!(before[id(1)], "진행팀");
    assert_eq!(before[id(1)], before[id(3)]);
    assert_eq!(before[id(2)], before[id(4)]);
    assert!(before[id(2)].as_str().unwrap().ends_with('Z'));
    assert!(!defined.to_string().contains(&guest.member.to_string()));
    let set = |property: &str, v: Value| {
        op(json!({"action":"setValue","rowId":row_id,"propertyId":property,"value":v}))
    };
    let clear =
        |property: &str| op(json!({"action":"clearValue","rowId":row_id,"propertyId":property}));
    let remove = |property: &str| {
        op(json!({"action":"deleteProperty","propertyId":property,"confirm":true}))
    };
    for i in 0..5 {
        assert_eq!(fields[i + 4]["readOnly"], true);
        check(&owner, row, set(id(i), json!("임의 값")), 422).await;
        check(&owner, db, clear(id(i)), 422).await;
    }
    let rename = |name: &str| op(json!({"action":"renameProperty","propertyId":id(1),"name":name}));
    check(&owner, db, rename("등록한 회원"), 200).await;
    check(&owner, db, lock(true), 200).await;
    check(
        &owner,
        db,
        op(json!({"action":"setSharedStructure","editable":false})),
        200,
    )
    .await;
    assert!(values(&read(&owner, row).await) == before);
    let title = json!({"action":"renamePage","title":"접수 완료"});
    check(&other, row, title.clone(), 403).await;
    check(&owner, row, title.clone(), 200).await;
    let renamed = read(&guest, row).await;
    assert_eq!(values(&renamed)[id(3)], "제작팀");
    assert_ne!(values(&renamed)[id(4)], before[id(4)]);
    check(&guest, row, title, 200).await;
    assert!(values(&read(&guest, row).await) == values(&renamed));
    let snapshot = read(&guest, row).await;
    let text = json!({"pageId":row,"blockId":snapshot["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"baseSeq":snapshot["headSeq"],"text":"본문"});
    let edit = async || {
        guest
            .request(&app, &format!("{path}/changes"), Some(&text))
            .await
            .0
    };
    assert_eq!(edit().await, 200);
    let body = values(&read(&owner, db).await);
    assert_eq!(body[id(3)], "진행팀");
    assert_eq!(body[id(1)], before[id(1)]);
    assert_eq!(body[id(2)], before[id(2)]);
    let writable = fields[0]["id"].as_str().unwrap();
    let change = set(writable, json!("공연장"));
    check(&owner, db, change.clone(), 200).await;
    let current = values(&read(&owner, row).await);
    assert_eq!(current[id(3)], "제작팀");
    assert_eq!(edit().await, 200);
    check(&guest, row, change, 200).await;
    assert!(values(&read(&guest, row).await) == current);
    let column = |property: &str, mode: &str| {
        op(
            json!({"action":"setColumnAccess","propertyId":property,"memberId":guest.member,"mode":mode}),
        )
    };
    check(&owner, db, column(writable, "hidden"), 200).await;
    let limited = values(&read(&guest, db).await);
    assert_eq!(limited[id(3)], "미확인");
    assert_eq!(limited[id(4)], "미확인");
    check(&owner, db, column(writable, "inherit"), 200).await;
    check(&owner, db, column(id(3), "hidden"), 200).await;
    for target in [db, row] {
        let result = read(&guest, target).await.to_string();
        assert!(!result.contains(id(3)));
    }
    check(&guest, row, set(id(3), json!("거부")), 403).await;
    check(&owner, db, column(id(3), "inherit"), 200).await;
    let limit = |mode: &str| {
        op(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };
    check(&owner, db, limit("readOnly"), 200).await;
    check(&guest, row, clear(writable), 403).await;
    check(&owner, db, limit("hidden"), 200).await;
    assert!(
        !read(&guest, db)
            .await
            .to_string()
            .contains(&row.to_string())
    );
    assert_eq!(
        guest
            .request(&app, &format!("{path}?pageId={row}"), None)
            .await
            .0,
        404
    );
    check(&owner, db, limit("inherit"), 200).await;
    check(&guest, row, clear(writable), 200).await;
    let cleared = values(&read(&owner, row).await);
    assert_eq!(cleared[id(3)], "진행팀");
    check(&owner, db, clear(writable), 200).await;
    assert!(values(&read(&guest, row).await) == cleared);
    let state = |name: &str| json!({"action":"setPageState","id":row,"state":name});
    check(&owner, row, state("trashed"), 200).await;
    check(&owner, db, add(Uuid::new_v4()), 200).await;
    let root_doc = owner.request(&app, &path, None).await.1;
    let restore = json!({"changeId":Uuid::new_v4(),"baseSeq":root_doc["headSeq"],"blockId":root_doc["blocks"][0]["blockId"],"operation":state("active")});
    assert_eq!(send(&owner, &restore).await, 200);
    assert!(values(&read(&owner, row).await) == cleared);
    let counter: i64 =
        sqlx::query_scalar("SELECT last_number FROM docs_databases WHERE page_id=$1")
            .bind(db)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(counter, 5);
    for data in [true, false] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"복제"}),
            200,
        )
        .await;
        let copied = read(&owner, copy).await;
        let def = &page(&copied, copy)["properties"];
        let children: Vec<_> = copied["pages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["parentId"] == json!(copy))
            .collect();
        assert_eq!(children.len(), if data { 5 } else { 0 });
        for (i, child) in children.iter().enumerate() {
            let v = |j: usize| &child["values"][def[j + 4]["id"].as_str().unwrap()];
            assert_eq!(v(0), &(i + 1).to_string());
            assert_eq!(v(1), "제작팀");
            assert_eq!(v(2), v(4));
            assert_eq!(v(3), "제작팀");
        }
        let new_row = Uuid::new_v4();
        let mut command = add(new_row);
        command["sourceId"] = page(&copied, copy)["sourceId"].clone();
        check(&owner, copy, command, 200).await;
        assert_eq!(
            page(&read(&owner, copy).await, new_row)["values"][def[4]["id"].as_str().unwrap()],
            if data { "6" } else { "1" }
        );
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
    assert!(values(&saved) == cleared);
    assert!(!saved.to_string().contains(&guest.member.to_string()));
    check(&owner, db, lock(false), 200).await;
    check(&guest, db, remove(id(0)), 403).await;
    check(&owner, db, remove(id(0)), 200).await;
    check(&owner, db, create(kinds[0]), 200).await;
    let recreated = read(&owner, db).await;
    let fresh = page(&recreated, db)["properties"][8]["id"]
        .as_str()
        .unwrap();
    assert_ne!(fresh, id(0));
    assert_eq!(values(&recreated)[fresh], "3");
    assert_eq!(values(&recreated)[id(4)], cleared[id(4)]);
    // 숨긴 열의 예외가 연쇄 삭제된 뒤에도 공유 회원에게 이전 수정자를 공개하지 않는다.
    check(&owner, db, column(writable, "hidden"), 200).await;
    check(&owner, db, remove(writable), 200).await;
    for target in [row, db] {
        let owner_view = values(&read(&owner, target).await);
        assert_eq!(owner_view[id(3)], "진행팀");
        assert_eq!(owner_view[id(4)], cleared[id(4)]);
        for user in [&guest, &other] {
            let shared = values(&read(user, target).await);
            assert_eq!(shared[id(3)], "미확인");
            assert_eq!(shared[id(4)], "미확인");
        }
    }
    check(
        &owner,
        row,
        json!({"action":"renamePage","title":"검토 완료"}),
        200,
    )
    .await;
    let public_edit = values(&read(&guest, row).await);
    assert_eq!(public_edit[id(3)], "제작팀");
    assert_ne!(public_edit[id(4)], "미확인");
    sqlx::query("UPDATE member_settings SET display_name=$2 WHERE member_id=$1")
        .bind(guest.member)
        .bind(["test", "example.invalid"].join("@"))
        .execute(pool)
        .await
        .unwrap();
    let hidden = read(&owner, row).await;
    assert_eq!(values(&hidden)[id(1)], "미확인");
    assert!(!hidden.to_string().contains("example.invalid"));
    sqlx::query("UPDATE members SET withdrawn_at=now() WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(values(&read(&owner, row).await)[id(1)], "탈퇴 회원");
    std::fs::remove_dir_all(root).unwrap();
}
