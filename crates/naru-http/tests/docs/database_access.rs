use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::{docs::Page, ports::ObjectStore};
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
        a,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [folder, db, row, nested, _, _, _, _] = database_copy::seed(pool, doc).await;
    let read = async |client: &Client, id: Uuid| {
        let (status, data) = client
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let original = read(&owner, db).await;
    // 빈 스키마 전체 적용에 더해 구조 잠금과 값이 있는 이전 원본에 마이그레이션을 적용한다.
    sqlx::query("ALTER TABLE docs_databases DROP COLUMN shared_structure_editable")
        .execute(pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../naru-adapters/migrations/20261215000003_docs_database_access.sql"
    ))
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(read(&owner, db).await, original);
    let source = page(&original, db);
    let property = &source["properties"][0]["id"];
    assert_eq!(source["sharedStructureEditable"], true);
    assert_eq!(source["structureLocked"], true);
    let mut legacy = source.clone();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("sharedStructureEditable");
    assert!(
        serde_json::from_value::<Page>(legacy)
            .unwrap()
            .shared_structure_editable
            .unwrap_or(true)
    );
    let request = async |id: Uuid, action: Value| {
        let current = read(&owner, id).await;
        json!({"baseSeq":current["headSeq"],"pageId":id,"blockId":current["blocks"][0]["blockId"],
            "changeId":Uuid::new_v4(),"operation":action})
    };
    let command =
        |change: Value| json!({"action":"database","sourceId":source["sourceId"],"change":change});
    let policy =
        |editable: bool| command(json!({"action":"setSharedStructure","editable":editable}));
    let lock = |locked: bool| command(json!({"action":"setStructureLock","locked":locked}));
    let create = || command(json!({"action":"createProperty","name":"담당","kind":"text"}));
    let state = |id: Uuid, next: &str| json!({"action":"setPageState","id":id,"state":next});
    let duplicate = |id: Uuid, include: bool| json!({"action":"duplicatePage","id":id,"title":"사본","includeData":include});
    let send = async |client: &Client, input: &Value| {
        client.request(&app, &ops, Some(input)).await.0.as_u16()
    };
    let check = async |client: &Client, id: Uuid, op: Value, expected: u16| {
        let input = request(id, op).await;
        assert_eq!(
            send(client, &input).await,
            expected,
            "{}",
            input["operation"]
        );
    };
    let restrict = request(db, policy(false)).await;
    assert_eq!(send(&guest, &restrict).await, 403);
    check(&guest, db, lock(false), 403).await;
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&guest, &restrict).await, 403);
    check(&owner, nested, policy(false), 422).await;
    check(&owner, row, policy(false), 422).await;
    let other = owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"별도 문서","folderId":null})),
        )
        .await
        .1;
    let foreign = format!(
        "/api/v1/docs/documents/{}/blocks",
        other["documentId"].as_str().unwrap()
    );
    assert_eq!(guest.request(&app, &foreign, Some(&restrict)).await.0, 404);
    assert_eq!(owner.request(&app, &foreign, Some(&restrict)).await.0, 404);
    let (first, retry) = tokio::join!(
        owner.request(&app, &ops, Some(&restrict)),
        owner.request(&app, &ops, Some(&restrict))
    );
    assert_eq!(first.0, 200);
    assert_eq!(first.1["seq"], 1);
    assert_eq!(retry, first);
    let mut reused = restrict.clone();
    reused["operation"] = policy(true);
    assert_eq!(send(&owner, &reused).await, 409);
    check(&owner, db, policy(false), 409).await;
    check(&guest, db, lock(false), 403).await;
    check(&owner, db, create(), 409).await;
    check(&owner, db, lock(false), 200).await;
    let limited = read(&guest, db).await;
    assert_eq!(limited["canEdit"], true);
    assert_eq!(page(&limited, db)["sharedStructureEditable"], false);
    for id in [folder, db, row] {
        assert_eq!(page(&limited, id)["protectedBranch"], true);
        for next in ["locked", "archived", "trashed"] {
            check(&guest, id, state(id, next), 403).await;
        }
    }
    for id in [folder, db] {
        for include in [false, true] {
            check(&guest, id, duplicate(Uuid::new_v4(), include), 403).await;
        }
        check(
            &guest,
            id,
            json!({"action":"movePage","parentId":null,"position":0}),
            403,
        )
        .await;
    }
    for op in [
        policy(true),
        lock(true),
        create(),
        command(json!({"action":"renameProperty","propertyId":property,"name":"우회"})),
        command(json!({"action":"deleteProperty","propertyId":property,"confirm":true})),
        json!({"action":"renamePage","title":"우회"}),
    ] {
        check(&guest, db, op, 403).await;
    }
    assert_eq!(read(&guest, db).await, limited);
    assert_eq!(page(&limited, nested)["sharedStructureEditable"], true);
    check(
        &guest,
        nested,
        json!({"action":"database","sourceId":page(&limited,nested)["sourceId"],
        "change":{"action":"createProperty","name":"독립","kind":"text"}}),
        200,
    )
    .await;
    let added = Uuid::new_v4();
    check(
        &guest,
        db,
        json!({"action":"createRow","sourceId":source["sourceId"],"title":"안내","id":added}),
        200,
    )
    .await;
    check(
        &guest,
        added,
        json!({"action":"renamePage","title":"안내문"}),
        200,
    )
    .await;
    let detail = read(&guest, added).await;
    let text = json!({"pageId":added,"blockId":detail["blocks"][0]["blockId"],"text":"오전 10시",
        "changeId":Uuid::new_v4(),"baseSeq":detail["headSeq"]});
    assert_eq!(
        guest
            .request(&app, &format!("{path}/changes"), Some(&text))
            .await
            .0,
        200
    );
    let set = command(
        json!({"action":"setValue","rowId":page(&detail,added)["rowId"],"propertyId":property,"value":"홀"}),
    );
    check(&guest, added, set.clone(), 200).await;
    assert_eq!(read(&owner, added).await["blocks"][0]["text"], "오전 10시");
    // 제한된 원본 아래의 잠긴 행과 상위 페이지의 잠금은 소유자가 직접 해제할 수 있다.
    for id in [added, folder] {
        check(&owner, id, state(id, "locked"), 200).await;
        check(&guest, added, set.clone(), 409).await;
        check(&guest, id, state(id, "active"), 403).await;
        if id == folder {
            check(&owner, db, policy(true), 409).await;
        }
        check(&owner, id, state(id, "active"), 200).await;
    }
    for (id, next) in [(db, "archived"), (folder, "trashed")] {
        check(&owner, id, state(id, next), 200).await;
        let hidden = guest.request(&app, &path, None).await.1;
        // 비활성 원본에는 블록이 내려오지 않으므로 보관 전 기준 블록으로 우회를 시도한다.
        let mut stale = restrict.clone();
        stale["changeId"] = json!(Uuid::new_v4());
        stale["baseSeq"] = hidden["headSeq"].clone();
        stale["operation"] = policy(true);
        assert_eq!(send(&owner, &stale).await, 409);
        assert!(hidden["inactivePages"].as_array().is_none_or(Vec::is_empty));
        assert!(
            !hidden["pages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["id"] == json!(db))
        );
        if id == db {
            // 보관한 원본을 숨긴 뒤에도 상위 가지를 옮기거나 휴지통으로 보낼 수 없다.
            check(&guest, folder, state(folder, "trashed"), 403).await;
            check(
                &guest,
                folder,
                json!({"action":"movePage","parentId":null,"position":1}),
                403,
            )
            .await;
        }
        let restore = json!({"baseSeq":hidden["headSeq"],"blockId":a,"changeId":Uuid::new_v4(),"operation":state(id,"active")});
        assert_eq!(send(&guest, &restore).await, 403);
        assert_eq!(send(&owner, &restore).await, 200);
        assert_eq!(
            page(&read(&owner, db).await, db)["sharedStructureEditable"],
            false
        );
    }
    let [copy, empty] = std::array::from_fn(|_| Uuid::new_v4());
    for id in [copy, empty] {
        check(&owner, db, duplicate(id, id == copy), 200).await;
        let result = read(&guest, id).await;
        let dest = page(&result, id);
        assert_eq!(dest["sharedStructureEditable"], false);
        assert_eq!(dest["protectedBranch"], true);
        check(
            &guest,
            id,
            json!({"action":"database","sourceId":dest["sourceId"],
            "change":{"action":"setStructureLock","locked":true}}),
            403,
        )
        .await;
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
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    for id in [db, copy, empty] {
        assert_eq!(page(&saved, id)["sharedStructureEditable"], false);
        assert!(page(&saved, id).get("protectedBranch").is_none());
    }
    assert_eq!(page(&saved, nested)["sharedStructureEditable"], true);
    assert_eq!(
        page(&saved, added)["values"][property.as_str().unwrap()],
        "홀"
    );
    check(&owner, db, policy(true), 200).await;
    assert_eq!(
        page(&read(&guest, copy).await, copy)["sharedStructureEditable"],
        false
    );
    // 권한 회수와 속성 추가는 같은 문서 순번에서 하나만 성공한다.
    let change = request(db, create()).await;
    let revoke = request(db, policy(false)).await;
    let approvals = tokio::join!(send(&guest, &change), send(&owner, &revoke));
    assert!(matches!(approvals, (200, 409) | (409, 200)));
    let after = read(&owner, db).await;
    assert_eq!(
        page(&after, db)["sharedStructureEditable"],
        approvals.0 == 200
    );
    assert_eq!(
        page(&after, db)["properties"].as_array().unwrap().len(),
        4 + usize::from(approvals.0 == 200)
    );
    if approvals.0 == 200 {
        check(&owner, db, policy(false), 200).await;
    }
    let approved = request(added, set).await;
    assert_eq!(send(&guest, &approved).await, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&guest, &approved).await, 404);
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    std::fs::remove_dir_all(root).unwrap();
}
