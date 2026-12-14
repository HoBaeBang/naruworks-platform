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
        doc,
        file,
        a,
        key,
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
    let [
        db,
        other,
        regular,
        one,
        two,
        elsewhere,
        source,
        other_source,
        row,
        sibling,
        foreign,
    ] = std::array::from_fn(|_| Uuid::new_v4());
    let mut blocks = std::collections::HashMap::new();
    for (id, parent, pos) in [
        (db, None, 0),
        (other, None, 1),
        (regular, None, 2),
        (one, Some(db), 0),
        (two, Some(db), 1),
        (elsewhere, Some(other), 0),
    ] {
        sqlx::query("INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES($1,$2,$3,$4,'페이지')")
            .bind(doc).bind(id).bind(parent).bind(pos).execute(pool).await.unwrap();
        let block = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO docs_blocks(document_id,id,page_id,position,body) VALUES($1,$2,$3,0,'')",
        )
        .bind(doc)
        .bind(block)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
        blocks.insert(id, block);
    }
    for (id, p) in [(source, db), (other_source, other)] {
        sqlx::query("INSERT INTO docs_databases(document_id,id,page_id) VALUES($1,$2,$3)")
            .bind(doc)
            .bind(id)
            .bind(p)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO docs_properties(document_id,source_id,kind) VALUES($1,$2,'title')",
        )
        .bind(doc)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    }
    for (id, s, src, p) in [
        (row, source, db, one),
        (sibling, source, db, two),
        (foreign, other_source, other, elsewhere),
    ] {
        sqlx::query("INSERT INTO docs_rows(document_id,id,source_id,source_page_id,page_id) VALUES($1,$2,$3,$4,$5)")
            .bind(doc).bind(id).bind(s).bind(src).bind(p).execute(pool).await.unwrap();
    }
    let path = format!("/api/v1/docs/documents/{doc}");
    let url = format!("{path}/blocks");
    let read = async |client: &Client, id: Option<Uuid>| {
        let target = id.map_or_else(|| path.clone(), |p| format!("{path}?pageId={p}"));
        let (status, result) = client.request(&app, &target, None).await;
        assert_eq!(status, 200);
        result
    };
    let request = |seq: i64, id: Option<Uuid>, operation: Value| {
        json!({
            "baseSeq":seq,"changeId":Uuid::new_v4(),"pageId":id,
            "blockId":id.map_or(a,|p|blocks[&p]),"operation":operation
        })
    };
    let op = |seq: i64, p: Uuid, s: Uuid, change: Value| {
        request(
            seq,
            Some(p),
            json!({"action":"database","sourceId":s,"change":change}),
        )
    };
    let check = async |req: &Value, expected: u16| {
        let (status, body) = owner.request(&app, &url, Some(req)).await;
        assert_eq!(status, expected, "{}", req["operation"]);
        if expected == 200 {
            assert_eq!(body["seq"], req["baseSeq"].as_i64().unwrap() + 1);
        }
    };
    let add = |name: &str, kind: &str| json!({"action":"createProperty","kind":kind,"name":name});
    let rename =
        |id: Uuid, name: &str| json!({"action":"renameProperty","propertyId":id,"name":name});
    let remove = |id: Uuid, confirm: bool| json!({"action":"deleteProperty","propertyId":id,"confirm":confirm});
    let set = |id: Uuid, r: Uuid, v: Value| json!({"action":"setValue","propertyId":id,"rowId":r,"value":v});
    let clear = |id: Uuid, r: Uuid| json!({"action":"clearValue","propertyId":id,"rowId":r});
    let state = |seq, p: Option<Uuid>, id: Uuid, next: &str| {
        request(
            seq,
            p,
            json!({"action":"setPageState","id":id,"state":next}),
        )
    };
    let title: Uuid =
        serde_json::from_value(page(&read(&owner, Some(db)).await, db)["titlePropertyId"].clone())
            .unwrap();
    for change in [
        add("제목", "text"),
        add("새 제목", "title"),
        add(" ", "number"),
        add("미지원", "unknown"),
        rename(title, "변경"),
        remove(title, true),
        set(title, row, json!("우회")),
        clear(title, row),
    ] {
        check(&op(0, db, source, change), 422).await;
    }
    let first = op(0, db, source, add("담당", "text"));
    assert_eq!(guest.request(&app, &url, Some(&first)).await.0, 403);
    tokio::join!(check(&first, 200), check(&first, 200));
    let mut reused = first.clone();
    reused["operation"]["change"]["name"] = json!("중복 요청");
    check(&reused, 409).await;
    for (seq, name, kind) in [
        (1, "금액", "number"),
        (2, "확인", "checkbox"),
        (3, "공간", "text"),
        (4, "정산", "number"),
    ] {
        check(&op(seq, db, source, add(name, kind)), 200).await;
    }
    let defs = read(&owner, Some(db)).await;
    let props = page(&defs, db)["properties"].as_array().unwrap();
    assert_eq!(props.len(), 5);
    let prop = |index: usize| serde_json::from_value::<Uuid>(props[index]["id"].clone()).unwrap();
    let (text, number, flag) = (prop(0), prop(1), prop(2));
    // 정밀도를 잃을 수 있는 JSON 숫자와 null은 요청 역직렬화 단계에서 거부한다.
    for value in [json!(3.2), Value::Null] {
        assert!(
            serde_json::from_value::<naru_http::routes::docs::DatabaseCommand>(set(
                number, row, value
            ))
            .is_err()
        );
    }
    for change in [
        set(number, row, json!("NaN")),
        set(number, row, json!("1e9")),
        set(number, row, json!("1".repeat(129))),
        set(text, row, json!("")),
        set(text, row, json!(false)),
        set(text, row, json!("긴".repeat(2049))),
        set(flag, row, json!("false")),
        set(text, foreign, json!("다른 원본")),
        remove(text, false),
    ] {
        check(&op(5, db, source, change), 422).await;
    }
    check(
        &op(5, one, source, set(text, sibling, json!("다른 행"))),
        422,
    )
    .await;
    check(
        &op(5, other, source, set(text, row, json!("잘못된 원본"))),
        422,
    )
    .await;
    check(&op(5, one, source, rename(text, "행에서 변경")), 422).await;
    check(&op(5, db, source, rename(text, "공간")), 409).await;
    let long = "-9007199254740993.000000000000010";
    let write = op(5, one, source, set(text, row, json!("첫째 값")));
    assert_eq!(guest.request(&app, &url, Some(&write)).await.0, 403);
    check(&write, 200).await;
    check(&write, 200).await;
    // 지문 도입 전 직렬화한 명령도 같은 변경 ID로 재전송할 수 있다.
    let previous = format!(
        r#"{{"action":"database","sourceId":"{source}","change":{{"action":"setValue","propertyId":"{text}","rowId":"{row}","value":"첫째 값"}}}}"#
    );
    sqlx::query("UPDATE docs_changes SET block_operation=$2 WHERE document_id=$1 AND seq=6")
        .bind(doc)
        .bind(previous)
        .execute(pool)
        .await
        .unwrap();
    check(&op(6, db, source, set(number, row, json!(long))), 200).await;
    check(&write, 200).await;
    let mut reused = write.clone();
    reused["operation"]["change"]["value"] = json!("다른 값");
    check(&reused, 409).await;
    check(&op(7, one, source, set(flag, row, json!(false))), 200).await;
    check(
        &op(8, db, source, set(text, sibling, json!("둘째 값"))),
        200,
    )
    .await;
    check(&op(9, other, other_source, add("별도 속성", "text")), 200).await;
    let foreign_prop = serde_json::from_value(
        page(&read(&owner, Some(other)).await, other)["properties"][0]["id"].clone(),
    )
    .unwrap();
    check(
        &op(
            10,
            other,
            other_source,
            set(foreign_prop, foreign, json!("외부 값")),
        ),
        200,
    )
    .await;
    check(&op(11, db, source, rename(text, "장소")), 200).await;

    // 페이지 트리는 유지하지만 현재 원본/행 밖의 속성과 값은 응답에서 제외한다.
    for id in [None, Some(regular)] {
        let doc = read(&owner, id).await;
        assert!(
            doc["pages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p.get("values").is_none() && p.get("properties").is_none())
        );
    }
    let table = read(&guest, Some(db)).await;
    assert_eq!(page(&table, db)["titlePropertyId"], json!(title));
    assert_eq!(page(&table, db)["properties"][0]["name"], "장소");
    assert_eq!(page(&table, two)["values"][text.to_string()], "둘째 값");
    assert!(page(&table, other).get("properties").is_none());
    assert!(page(&table, elsewhere).get("values").is_none());
    let detail = read(&guest, Some(one)).await;
    assert_eq!(
        page(&detail, db)["properties"],
        page(&table, db)["properties"]
    );
    assert_eq!(page(&detail, one)["values"][text.to_string()], "첫째 값");
    assert_eq!(page(&detail, one)["values"][number.to_string()], long);
    assert_eq!(page(&detail, one)["values"][flag.to_string()], false);
    assert!(page(&detail, two).get("values").is_none());
    assert!(
        !read(&owner, Some(other))
            .await
            .to_string()
            .contains("첫째 값")
    );
    for (col, id) in [
        ("source_id", other_source),
        ("row_id", foreign),
        ("property_id", foreign_prop),
        ("document_id", Uuid::new_v4()),
    ] {
        let err = sqlx::query(&format!(
            "UPDATE docs_property_values SET {col}=$1 WHERE row_id=$2 AND property_id=$3"
        ))
        .bind(id)
        .bind(row)
        .bind(text)
        .execute(pool)
        .await
        .unwrap_err();
        assert!(err.as_database_error().unwrap().is_foreign_key_violation());
    }
    for (seq, next) in [(12, "locked"), (14, "archived"), (16, "trashed")] {
        check(&state(seq, Some(one), one, next), 200).await;
        check(&op(seq + 1, db, source, clear(text, row)), 409).await;
        check(&op(seq + 1, db, source, remove(text, true)), 409).await;
        check(
            &op(seq + 1, one, source, set(text, row, json!("우회"))),
            409,
        )
        .await;
        if next != "locked" {
            for id in [Some(db), Some(one), None] {
                assert!(!read(&owner, id).await.to_string().contains("첫째 값"));
                assert!(!read(&guest, id).await.to_string().contains("첫째 값"));
            }
        } else {
            assert_eq!(
                page(&read(&guest, Some(db)).await, one)["values"][flag.to_string()],
                false
            );
        }
        if next == "trashed" {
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
            let saved: Value =
                serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
            assert_eq!(
                page(&saved, db)["properties"],
                page(&table, db)["properties"]
            );
            assert_eq!(page(&saved, one)["values"], page(&detail, one)["values"]);
            assert_eq!(
                page(&saved, elsewhere)["values"][foreign_prop.to_string()],
                "외부 값"
            );
        }
        check(
            &state(seq + 1, (next == "locked").then_some(one), one, "active"),
            200,
        )
        .await;
    }
    check(&state(18, Some(db), db, "locked"), 200).await;
    check(&op(19, one, source, clear(text, row)), 409).await;
    check(&op(19, db, source, remove(text, true)), 409).await;
    check(&state(19, Some(db), db, "active"), 200).await;
    let left = op(20, db, source, set(number, row, json!("0")));
    let right = op(20, one, source, set(number, row, json!("10")));
    let (l, r) = tokio::join!(
        owner.request(&app, &url, Some(&left)),
        owner.request(&app, &url, Some(&right))
    );
    let mut statuses = [l.0.as_u16(), r.0.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    check(&op(21, db, source, clear(number, row)), 200).await;
    assert!(
        page(&read(&owner, Some(db)).await, one)["values"]
            .get(number.to_string())
            .is_none()
    );
    let delete = op(22, db, source, remove(text, true));
    check(&delete, 200).await;
    check(&delete, 200).await;
    let after = read(&owner, Some(db)).await;
    assert_eq!(page(&after, db)["properties"].as_array().unwrap().len(), 4);
    assert_eq!(page(&after, one)["values"], json!({flag.to_string():false}));
    assert!(page(&after, two).get("values").is_none());
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let edit = op(23, one, source, set(number, row, json!("0")));
    assert_eq!(guest.request(&app, &url, Some(&edit)).await.0, 200);
    assert_eq!(
        page(&read(&owner, Some(db)).await, one)["values"][number.to_string()],
        "0"
    );
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &url, Some(&edit)).await.0, 404);
    std::fs::remove_dir_all(root).unwrap();
}
