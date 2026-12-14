use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::{Cursor, Read};

fn uuid(value: &Value) -> Uuid {
    serde_json::from_value(value.clone()).unwrap()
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
    let changes = format!("{path}/changes");
    let [folder, db, row] = std::array::from_fn(|_| Uuid::new_v4());
    let read = async |id: Uuid| {
        let (status, data) = owner
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let op = |seq: i64, page: Option<Uuid>, block: Uuid, action: Value| json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"pageId":page,"blockId":block,"operation":action});
    let check = async |req: &Value, status: u16| {
        let (code, data) = owner.request(&app, &ops, Some(req)).await;
        assert_eq!(code, status, "{}", req["operation"]);
        if status == 200 {
            assert_eq!(data["seq"], req["baseSeq"].as_i64().unwrap() + 1);
        }
    };
    let state = |seq, id: Uuid, block: Uuid, next: &str| {
        op(
            seq,
            (next != "active" || block != a).then_some(id),
            block,
            json!({"action":"setPageState","id":id,"state":next}),
        )
    };
    check(
        &op(
            0,
            None,
            a,
            json!({"action":"createPage","id":folder,"title":"기획"}),
        ),
        200,
    )
    .await;
    let first = uuid(&read(folder).await["blocks"][0]["blockId"]);
    let create = op(
        1,
        Some(folder),
        first,
        json!({"action":"createDatabase","id":db,"title":"준비"}),
    );
    assert_eq!(guest.request(&app, &ops, Some(&create)).await.0, 403);
    check(&create, 200).await;
    check(&create, 200).await;
    let source_page = read(db).await;
    let source = uuid(&source_page["pages"][1]["sourceId"]);
    let title_property = uuid(&source_page["pages"][1]["titlePropertyId"]);
    let anchor = uuid(&source_page["blocks"][0]["blockId"]);
    let add = |id: Uuid, source_id: Uuid| json!({"action":"createRow","id":id,"title":"안내","sourceId":source_id});
    let copy = || json!({"action":"duplicatePage","id":Uuid::new_v4(),"title":"복사"});
    let move_to =
        |parent: Option<Uuid>| json!({"action":"movePage","parentId":parent,"position":0});
    for action in [
        add(row, Uuid::new_v4()),
        json!({"action":"createPage","id":row,"title":"우회"}),
        json!({"action":"createDatabase","id":row,"title":"우회"}),
        json!({"action":"add"}),
        json!({"action":"delete"}),
        copy(),
    ] {
        check(&op(2, Some(db), anchor, action), 422).await;
    }
    check(&op(2, Some(folder), first, copy()), 422).await;
    check(&op(2, None, a, add(row, source)), 422).await;
    let text = |seq: i64, page: Uuid, block: Uuid| json!({"pageId":page,"blockId":block,"changeId":Uuid::new_v4(),"baseSeq":seq,"text":"관람 시간"});
    assert_eq!(
        owner
            .request(&app, &changes, Some(&text(2, db, anchor)))
            .await
            .0,
        422
    );
    let url = format!(
        "{path}/attachments?pageId={db}&blockId={anchor}&baseSeq=2&changeId={}",
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(&app, &owner, &url, "안내.txt", "본문")
            .await
            .0,
        422
    );

    // 같은 승인 순번에서 같은 변경을 동시에 보내도 한 행만 생긴다.
    let insert = op(2, Some(db), anchor, add(row, source));
    assert_eq!(guest.request(&app, &ops, Some(&insert)).await.0, 403);
    tokio::join!(check(&insert, 200), check(&insert, 200));
    // 다른 문서의 페이지 주소와 다른 문서 ID로 바꾼 행 연결을 모두 거절한다.
    let another = owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"다른 문서","folderId":null})),
        )
        .await
        .1;
    let other = uuid(&another["documentId"]);
    let other_path = format!("/api/v1/docs/documents/{other}");
    assert_eq!(
        owner
            .request(&app, &format!("{other_path}?pageId={row}"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        owner
            .request(&app, &format!("{other_path}/blocks"), Some(&insert))
            .await
            .0,
        404
    );
    let invalid_link = sqlx::query("UPDATE docs_rows SET document_id=$1 WHERE page_id=$2")
        .bind(other)
        .bind(row)
        .execute(pool)
        .await
        .unwrap_err();
    assert!(
        invalid_link
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    let mut reused = insert.clone();
    reused["operation"]["title"] = json!("다른 요청");
    check(&reused, 409).await;
    check(&op(2, Some(db), anchor, add(Uuid::new_v4(), source)), 409).await;
    let data = read(row).await;
    assert_eq!(data["pages"].as_array().unwrap().len(), 3);
    let row_id = uuid(&data["pages"][2]["rowId"]);
    let body = uuid(&data["blocks"][0]["blockId"]);
    assert_eq!(data["pages"][2]["sourceId"], json!(source));
    assert_eq!(
        [db, source, title_property, row, row_id]
            .into_iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
    check(&op(3, Some(row), body, move_to(None)), 422).await;
    check(&op(3, Some(folder), first, move_to(Some(db))), 422).await;
    check(&op(3, Some(row), body, copy()), 422).await;
    assert_eq!(
        guest
            .request(&app, &changes, Some(&text(3, row, body)))
            .await
            .0,
        403
    );
    assert_eq!(
        owner
            .request(&app, &changes, Some(&text(3, row, body)))
            .await
            .0,
        200
    );
    check(
        &op(
            4,
            Some(row),
            body,
            json!({"action":"renamePage","title":"전시 일정"}),
        ),
        200,
    )
    .await;
    check(&state(5, db, anchor, "locked"), 200).await;
    check(&op(6, Some(db), anchor, add(Uuid::new_v4(), source)), 409).await;
    assert_eq!(
        owner
            .request(&app, &changes, Some(&text(6, row, body)))
            .await
            .0,
        409
    );
    assert_eq!(read(row).await["canEdit"], false);
    check(&state(6, db, anchor, "active"), 200).await;
    check(&state(7, row, body, "trashed"), 200).await;
    assert_eq!(read(db).await["pages"].as_array().unwrap().len(), 2);
    let row_url = format!("{path}?pageId={row}");
    let hidden = guest.request(&app, &row_url, None).await.1;
    assert_eq!(hidden["blocks"], json!([]));
    assert!(!hidden.to_string().contains("전시 일정"));
    let stale = docs_packages::capture(pool, doc).await.unwrap().unwrap();
    check(&state(8, db, anchor, "archived"), 200).await;
    assert!(!stale.publish(pool, &store).await.unwrap());
    assert_eq!(read(db).await["pages"].as_array().unwrap().len(), 1);
    assert_eq!(read(row).await["pageState"], "archived");
    check(&state(9, row, a, "active"), 409).await;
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
    assert_eq!(saved["pages"][1]["titlePropertyId"], json!(title_property));
    assert_eq!(saved["pages"][1]["sourceId"], json!(source));
    assert_eq!(saved["pages"][2]["sourceId"], json!(source));
    assert_eq!(saved["pages"][2]["rowId"], json!(row_id));
    assert_eq!(saved["pages"][2]["id"], json!(row));
    assert_eq!(saved["pages"][2]["title"], "전시 일정");
    assert!(saved["blocks"].to_string().contains("관람 시간"));
    for name in ["document.md", "blocks.csv"] {
        let mut data = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        assert!(!data.contains("전시 일정") && !data.contains("관람 시간"));
    }
    check(&state(9, db, a, "active"), 200).await;
    check(&state(10, row, a, "active"), 200).await;
    check(&op(11, Some(db), anchor, move_to(None)), 200).await;
    let restored = guest.request(&app, &row_url, None).await.1;
    assert_eq!(restored["blocks"][0]["text"], "관람 시간");
    assert_eq!(restored["pages"][1]["rowId"], json!(row_id));
    assert_eq!(restored["pages"][1]["title"], "전시 일정");
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let extra_row = Uuid::new_v4();
    let shared = op(12, Some(db), anchor, add(extra_row, source));
    assert_eq!(guest.request(&app, &ops, Some(&shared)).await.0, 200);
    assert_eq!(read(extra_row).await["pages"][2]["sourceId"], json!(source));
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &row_url, None).await.0, 404);
    assert_eq!(guest.request(&app, &ops, Some(&shared)).await.0, 404);
    std::fs::remove_dir_all(root).unwrap();
}
