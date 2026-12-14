use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::{docs::Page, ports::ObjectStore};
use std::io::Cursor;

fn uuid(value: &Value) -> Uuid {
    serde_json::from_value(value.clone()).unwrap()
}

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
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'view')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [folder, db, other, row] = std::array::from_fn(|_| Uuid::new_v4());
    let read = async |id: Uuid| {
        let (status, data) = owner
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let request = |seq: i64, id: Option<Uuid>, block: Uuid, operation: Value| {
        json!({
            "baseSeq":seq,"pageId":id,"blockId":block,"changeId":Uuid::new_v4(),"operation":operation
        })
    };
    let check = async |input: &Value, expected: u16| {
        let (status, data) = owner.request(&app, &ops, Some(input)).await;
        assert_eq!(status, expected, "{}", input["operation"]);
        if expected == 200 {
            assert_eq!(data["seq"], input["baseSeq"].as_i64().unwrap() + 1);
        }
    };
    let create = |id: Uuid| json!({"action":"createDatabase","id":id,"title":"일정"});
    check(
        &request(
            0,
            None,
            a,
            json!({"action":"createPage","id":folder,"title":"기획"}),
        ),
        200,
    )
    .await;
    check(&request(1, None, a, create(other)), 200).await;
    let parent = uuid(&read(folder).await["blocks"][0]["blockId"]);
    check(&request(2, Some(folder), parent, create(db)), 200).await;
    let original = read(db).await;
    let anchor = uuid(&original["blocks"][0]["blockId"]);
    let source = uuid(&page(&original, db)["sourceId"]);
    let second = uuid(&page(&original, other)["sourceId"]);
    let second_block = uuid(&read(other).await["blocks"][0]["blockId"]);
    assert_eq!(page(&original, db)["structureLocked"], false);
    let mut old = page(&original, db).clone();
    old.as_object_mut().unwrap().remove("structureLocked");
    assert!(
        !serde_json::from_value::<Page>(old)
            .unwrap()
            .structure_locked
            .unwrap_or_default()
    );

    let op = |source: Uuid, change: Value| json!({"action":"database","sourceId":source,"change":change});
    let lock = |locked: bool| op(source, json!({"action":"setStructureLock","locked":locked}));
    let change = |seq, action| request(seq, Some(db), anchor, action);
    let prop = |name: &str| json!({"action":"createProperty","name":name,"kind":"text"});
    check(&change(3, op(source, prop("장소"))), 200).await;
    let property = uuid(&page(&read(db).await, db)["properties"][0]["id"]);
    let acquire = change(4, lock(true));
    assert_eq!(guest.request(&app, &ops, Some(&acquire)).await.0, 403);
    check(&request(4, Some(other), second_block, lock(true)), 422).await;
    check(&request(4, None, a, lock(true)), 422).await;
    tokio::join!(check(&acquire, 200), check(&acquire, 200));
    let mut reused = acquire.clone();
    reused["operation"] = lock(false);
    check(&reused, 409).await;
    check(&change(5, lock(true)), 409).await;
    let rename = json!({"action":"renameProperty","propertyId":property,"name":"전시장"});
    check(&change(4, op(source, rename.clone())), 409).await;
    for command in [
        prop("설명"),
        rename.clone(),
        json!({"action":"deleteProperty","propertyId":property,"confirm":true}),
    ] {
        let (status, response) = owner
            .request(&app, &ops, Some(&change(5, op(source, command))))
            .await;
        assert_eq!(status, 409);
        assert!(response.to_string().contains("DATABASE_STRUCTURE_LOCKED"));
    }
    let view = guest
        .request(&app, &format!("{path}?pageId={db}"), None)
        .await
        .1;
    assert_eq!(page(&view, db)["structureLocked"], true);
    assert_eq!(page(&view, other)["structureLocked"], false);
    assert_eq!(view["canEdit"], false);
    check(
        &change(
            5,
            json!({"action":"createRow","id":row,"sourceId":source,"title":"행"}),
        ),
        200,
    )
    .await;
    let detail = read(row).await;
    let body = uuid(&detail["blocks"][0]["blockId"]);
    let row_id = uuid(&page(&detail, row)["rowId"]);
    assert_eq!(detail["canEdit"], true);
    assert!(page(&detail, row).get("structureLocked").is_none());
    let entry = |seq, action| request(seq, Some(row), body, action);
    check(&entry(6, lock(false)), 422).await;
    check(
        &entry(6, json!({"action":"renamePage","title":"개막식"})),
        200,
    )
    .await;
    let text = json!({"pageId":row,"blockId":body,"changeId":Uuid::new_v4(),"baseSeq":7,"text":"행사 본문"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&text))
            .await
            .0,
        200
    );
    let set = op(
        source,
        json!({"action":"setValue","propertyId":property,"rowId":row_id,"value":"본관"}),
    );
    let clear = op(
        source,
        json!({"action":"clearValue","propertyId":property,"rowId":row_id}),
    );
    check(&entry(8, set.clone()), 200).await;
    check(
        &request(9, Some(other), second_block, op(second, prop("별도 속성"))),
        200,
    )
    .await;
    let state = |id: Uuid, next: &str| json!({"action":"setPageState","id":id,"state":next});
    check(&entry(10, state(row, "locked")), 200).await;
    check(&change(11, clear.clone()), 409).await;
    check(&entry(11, state(row, "active")), 200).await;
    check(&change(12, clear), 200).await;
    check(&change(13, set.clone()), 200).await;
    // 상위 잠금·보관은 구조 잠금보다 우선하며 복원해도 원본 자체의 잠금은 남는다.
    check(
        &request(14, Some(folder), parent, state(folder, "locked")),
        200,
    )
    .await;
    check(&change(15, lock(false)), 409).await;
    check(&entry(15, set.clone()), 409).await;
    assert_eq!(read(row).await["canEdit"], false);
    check(
        &request(15, Some(folder), parent, state(folder, "active")),
        200,
    )
    .await;
    check(
        &request(16, Some(folder), parent, state(folder, "archived")),
        200,
    )
    .await;
    check(&change(17, lock(false)), 409).await;
    assert_eq!(read(row).await["pages"].as_array().unwrap().len(), 1);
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
    assert_eq!(saved["snapshotSeq"], 17);
    assert_eq!(page(&saved, db)["structureLocked"], true);
    assert_eq!(page(&saved, other)["structureLocked"], false);
    assert_eq!(page(&saved, row)["values"][property.to_string()], "본관");
    check(&request(17, None, a, state(folder, "active")), 200).await;
    check(&change(18, state(db, "trashed")), 200).await;
    check(&change(19, lock(false)), 409).await;
    check(&request(19, None, a, state(db, "active")), 200).await;
    let restored = read(row).await;
    assert_eq!(page(&restored, db)["structureLocked"], true);
    assert_eq!(page(&restored, row)["title"], "개막식");
    assert_eq!(restored["blocks"][0]["text"], "행사 본문");

    let release = change(20, lock(false));
    assert_eq!(guest.request(&app, &ops, Some(&release)).await.0, 403);
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &ops, Some(&release)).await.0, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &ops, Some(&release)).await.0, 404);
    // 예전 승인 응답을 재생해도 현재 잠금은 바꾸지 않는다.
    check(&acquire, 200).await;
    assert_eq!(page(&read(db).await, db)["structureLocked"], false);
    let left = change(21, lock(true));
    let right = change(21, op(source, rename));
    let (l, r) = tokio::join!(
        owner.request(&app, &ops, Some(&left)),
        owner.request(&app, &ops, Some(&right))
    );
    let mut statuses = [l.0.as_u16(), r.0.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    let result = read(db).await;
    let state = page(&result, db);
    assert_eq!(result["headSeq"], 22);
    assert_eq!(state["structureLocked"], l.0 == 200);
    assert_eq!(
        state["properties"][0]["name"],
        if r.0 == 200 { "전시장" } else { "장소" }
    );
    std::fs::remove_dir_all(root).unwrap();
}
