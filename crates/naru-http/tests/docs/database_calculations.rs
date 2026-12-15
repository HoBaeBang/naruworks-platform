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
    let [folder, db, row, nested, leaf, second, note, _] = database_copy::seed(pool, doc).await;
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
        assert_eq!(
            send(user, &input).await,
            code,
            "{}",
            input["operation"]["change"]["action"]
        );
    };
    // 두 표가 같은 복제 범위에 들어오되 한쪽 상위 페이지만 잠글 수 있게 한다.
    check(
        &owner,
        nested,
        json!({"action":"movePage","parentId":note,"position":0}),
        200,
    )
    .await;
    let before = read(&owner, db).await;
    let source = &page(&before, db)["sourceId"];
    let target = &page(&before, nested)["sourceId"];
    let first = &page(&before, row)["rowId"];
    let last = &page(&before, second)["rowId"];
    let recording = &page(&before, leaf)["rowId"];
    let change =
        |source: &Value, c: Value| json!({"action":"database","sourceId":source,"change":c});
    let lock = |s: &Value, locked| change(s, json!({"action":"setStructureLock","locked":locked}));
    let create = |t: &Value| {
        change(
            source,
            json!({"action":"createRelation","targetId":t,"name":"촬영 목록","inverseName":"행사 목록"}),
        )
    };
    let state = |id: Uuid, state: &str| json!({"action":"setPageState","id":id,"state":state});
    check(&owner, db, lock(source, false), 200).await;
    check(&owner, db, create(target), 200).await;
    let property = async |id: Uuid, name: &str| {
        page(&read(&owner, id).await, id)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let cell = async |id: Uuid, row: Uuid, prop: &str| {
        page(&read(&owner, id).await, row)["values"][prop].clone()
    };
    let cost = property(db, "비용").await;
    let forward = property(db, "촬영 목록").await;
    let reverse = property(nested, "행사 목록").await;
    let link = |add: Value, remove: Value| {
        change(
            target,
            json!({"action":"changeRelations","propertyId":reverse,"rowId":recording,"add":add,"remove":remove}),
        )
    };
    check(&owner, nested, link(json!([first, last]), json!([])), 200).await;
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"createProperty","kind":"autoNumber","name":"번호"}),
        ),
        200,
    )
    .await;
    let number = property(db, "번호").await;
    run_migrations(pool).await.unwrap();
    assert_eq!(cell(db, row, &forward).await, json!([recording]));
    assert_eq!(property(nested, "행사 목록").await, reverse);
    let formula = |s: &Value, name: &str, expr: &str, ids: Value| {
        change(
            s,
            json!({"action":"saveCalculation","kind":"formula","name":name,"expression":expr,"inputIds":ids}),
        )
    };
    let rollup = |s: &Value, name: &str, expr: &str, ids: Value| {
        change(
            s,
            json!({"action":"saveCalculation","kind":"rollup","name":name,"expression":expr,"inputIds":ids}),
        )
    };
    let edit = |mut cmd: Value, id: &str| {
        cmd["change"]["propertyId"] = json!(id);
        cmd
    };
    let delete = |s: &Value, id: &str| {
        change(
            s,
            json!({"action":"deleteCalculation","propertyId":id,"confirm":true}),
        )
    };
    let set = |r: &Value, value: &str| {
        change(
            source,
            json!({"action":"setValue","propertyId":cost,"rowId":r,"value":value}),
        )
    };
    let calc = || formula(source, "예산", "($1 + $2) * 2", json!([cost, number]));
    for cmd in [
        formula(source, "실행", "alert(1)", json!([])),
        formula(source, "실행", "$1", json!([reverse])),
        formula(source, "실행", "$1", json!([Uuid::new_v4()])),
        rollup(source, "합계", "sum", json!([forward, cost])),
        rollup(source, "개수", "count", json!([reverse])),
    ] {
        check(&owner, db, cmd, 422).await;
    }
    let input = request(db, calc()).await;
    assert_eq!(send(&other, &input).await, 403);
    assert_eq!(send(&guest, &input).await, 200);
    assert_eq!(send(&guest, &input).await, 200);
    let budget = property(db, "예산").await;
    assert_eq!(cell(db, row, &budget).await, "18014398509481988.002");
    assert!(cell(db, second, &budget).await.is_null());
    assert!(!read(&other, db).await.to_string().contains("($1"));
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"setValue","propertyId":budget,"rowId":first,"value":"1"}),
        ),
        422,
    )
    .await;
    check(&owner, db, set(first, "4"), 200).await;
    check(&owner, db, set(last, "8"), 200).await;
    for (op, want) in [
        ("sum", "30"),
        ("average", "15"),
        ("min", "10"),
        ("max", "20"),
        ("count", "2"),
    ] {
        let ids = if op == "count" {
            json!([reverse])
        } else {
            json!([reverse, budget])
        };
        check(&owner, nested, rollup(target, op, op, ids), 200).await;
        let p = property(nested, op).await;
        assert_eq!(cell(leaf, leaf, &p).await, want);
    }
    let sum = property(nested, "sum").await;
    let count = property(nested, "count").await;
    check(
        &owner,
        nested,
        formula(target, "할인", "$1 / 3", json!([sum])),
        200,
    )
    .await;
    let discount = property(nested, "할인").await;
    check(
        &owner,
        db,
        rollup(source, "결과", "max", json!([forward, discount])),
        200,
    )
    .await;
    let result = property(db, "결과").await;
    assert_eq!(cell(db, row, &result).await, "10");
    let stamp = async || {
        sqlx::query_scalar::<_,String>("SELECT xmin::text FROM docs_calculated_values WHERE document_id=$1 AND property_id::text=$2 AND row_id::text=$3")
        .bind(doc).bind(&budget).bind(last.as_str().unwrap()).fetch_one(pool).await.unwrap()
    };
    let edited = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT edited_seq FROM docs_rows WHERE document_id=$1 AND page_id=$2",
        )
        .bind(doc)
        .bind(leaf)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let old = stamp().await;
    let original = edited().await;
    check(&owner, db, set(first, "7"), 200).await;
    assert_eq!(cell(db, second, &result).await, "12");
    assert_eq!(stamp().await, old);
    assert_eq!(edited().await, original);
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"renameProperty","propertyId":cost,"name":"비용 변경"}),
        ),
        200,
    )
    .await;
    assert_eq!(cell(db, second, &result).await, "12");
    check(&owner, nested, link(json!([]), json!([last])), 200).await;
    assert_eq!(cell(nested, leaf, &sum).await, "16");
    assert!(cell(db, second, &result).await.is_null());
    check(&owner, nested, link(json!([last]), json!([])), 200).await;
    for state_name in ["locked", "archived", "trashed"] {
        check(&owner, second, state(second, state_name), 200).await;
        assert_eq!(
            cell(nested, leaf, &sum).await,
            if state_name == "locked" { "36" } else { "16" }
        );
        check(
            &owner,
            if state_name == "locked" { second } else { doc },
            state(second, "active"),
            200,
        )
        .await;
        assert_eq!(cell(nested, leaf, &sum).await, "36");
    }
    let cycle = edit(formula(source, "예산", "$1", json!([result])), &budget);
    check(&owner, db, cycle, 200).await;
    assert_eq!(cell(nested, leaf, &sum).await, "#CYCLE!");
    assert_eq!(cell(nested, leaf, &count).await, "2");
    check(&owner, db, edit(calc(), &budget), 200).await;
    assert_eq!(cell(nested, leaf, &sum).await, "36");
    let divide = edit(formula(source, "예산", "1 / 0", json!([])), &budget);
    let over = edit(
        formula(
            source,
            "예산",
            &format!("{} * 10", "9".repeat(128)),
            json!([]),
        ),
        &budget,
    );
    for (op, err) in [(divide, "#DIV/0!"), (over, "#RANGE!")] {
        check(&owner, db, op, 200).await;
        assert_eq!(cell(nested, leaf, &sum).await, err);
        check(&owner, db, set(first, "7"), 200).await;
    }
    check(&owner, db, edit(calc(), &budget), 200).await;
    let same = request(db, edit(calc(), &budget)).await;
    let concurrent = request(db, edit(calc(), &budget)).await;
    let race = tokio::join!(send(&guest, &same), send(&owner, &concurrent));
    assert!(matches!(race, (200, 409) | (409, 200)));
    check(&owner, db, lock(source, true), 200).await;
    check(&owner, db, delete(source, &budget), 409).await;
    assert_eq!(send(&guest, &input).await, 409);
    check(&owner, db, lock(source, false), 200).await;
    let col = |mode: &str| {
        change(
            source,
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":cost,"mode":mode}),
        )
    };
    check(&owner, db, col("hidden"), 200).await;
    let restricted = read(&guest, nested).await.to_string();
    for denied in [
        &sum,
        &discount,
        &result,
        &cost,
        &budget,
        "비용 변경",
        "$1 / 3",
    ] {
        assert!(!restricted.contains(denied));
    }
    assert!(restricted.contains(&count));
    assert_eq!(send(&guest, &input).await, 403);
    check(&owner, db, col("readOnly"), 200).await;
    assert_eq!(
        page(&read(&guest, nested).await, leaf)["values"][&sum],
        "36"
    );
    check(&owner, db, col("inherit"), 200).await;
    let hide = |mode: &str| {
        change(
            source,
            json!({"action":"setRowAccess","memberId":guest.member,"rowId":last,"mode":mode}),
        )
    };
    check(&owner, db, hide("hidden"), 200).await;
    let restricted = read(&guest, nested).await.to_string();
    for denied in [&sum, &discount, &result, &count, "폐막", "$1 / 3"] {
        assert!(!restricted.contains(denied));
    }
    assert!(!read(&guest, db).await.to_string().contains(&result));
    check(&owner, db, hide("inherit"), 200).await;
    check(&owner, nested, delete(target, &discount), 200).await;
    assert_eq!(cell(db, row, &result).await, "#REF!");
    check(
        &owner,
        nested,
        formula(target, "할인", "$1 / 3", json!([sum])),
        200,
    )
    .await;
    let new_discount = property(nested, "할인").await;
    assert_ne!(new_discount, discount);
    assert_eq!(cell(db, row, &result).await, "#REF!");
    check(
        &owner,
        db,
        edit(
            rollup(source, "결과", "max", json!([forward, new_discount])),
            &result,
        ),
        200,
    )
    .await;
    assert_eq!(cell(db, row, &result).await, "12");
    // 32개 계산 이후는 오류로 남기고 다른 셀은 계속 저장한다.
    let mut prev = cost.clone();
    for n in 1..=33 {
        let name = format!("단계 {n}");
        check(
            &owner,
            db,
            formula(source, &name, "$1 + 1", json!([prev])),
            200,
        )
        .await;
        prev = property(db, &name).await;
        if n == 32 {
            assert_eq!(cell(db, row, &prev).await, "39");
        }
    }
    assert_eq!(cell(db, row, &prev).await, "#DEPTH!");
    check(
        &owner,
        db,
        edit(formula(source, "단계 33", "$1", json!([cost])), &prev),
        200,
    )
    .await;
    assert_eq!(cell(db, row, &prev).await, "7");
    let structure = |editable: bool| {
        change(
            source,
            json!({"action":"setSharedStructure","editable":editable}),
        )
    };
    check(&owner, db, structure(false), 200).await;
    assert_eq!(send(&guest, &input).await, 403);
    check(&guest, db, delete(source, &budget), 403).await;
    assert!(!read(&guest, db).await.to_string().contains("inputIds"));
    check(&owner, db, structure(true), 200).await;
    check(&owner, note, state(note, "archived"), 200).await;
    assert!(cell(db, row, &result).await.is_null());
    let archived = read(&guest, db).await.to_string();
    for id in [&forward, &new_discount, &result] {
        assert!(!archived.contains(id));
    }
    check(&owner, doc, state(note, "active"), 200).await;
    assert_eq!(cell(db, row, &result).await, "12");
    check(&owner, note, state(note, "locked"), 200).await;
    check(&owner, nested, delete(target, &sum), 409).await;
    check(&owner, note, state(note, "active"), 200).await;
    for (origin, data) in [(folder, false), (folder, true), (db, true)] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            origin,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"계산 사본"}),
            200,
        )
        .await;
        let table: Uuid = if origin == db {
            copy
        } else {
            sqlx::query_scalar("SELECT id FROM docs_pages WHERE parent_id=$1 AND title='행사'")
                .bind(copy)
                .fetch_one(pool)
                .await
                .unwrap()
        };
        let snapshot = read(&owner, table).await;
        let copied = page(&snapshot, table)["properties"].as_array().unwrap();
        let new_budget = copied.iter().find(|p| p["name"] == "예산").unwrap();
        assert_ne!(new_budget["id"], budget);
        assert_eq!(new_budget["expression"], "($1 + $2) * 2");
        assert_eq!(
            new_budget["inputIds"],
            json!([
                property(table, "비용 변경").await,
                property(table, "번호").await
            ])
        );
        let new_result = property(table, "결과").await;
        let rows: Vec<_> = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["parentId"] == json!(table))
            .collect();
        assert_eq!(rows.len(), if data { 2 } else { 0 });
        for r in rows {
            assert_eq!(
                r["values"][&new_result],
                if origin == db { "#REF!" } else { "12" }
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

    assert_eq!(page(&saved, row)["values"][&result], "12");
    let saved_budget = page(&saved, db)["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == budget)
        .unwrap();
    assert_eq!(saved_budget["inputIds"], json!([cost, number]));
    assert_eq!(saved_budget["expression"], "($1 + $2) * 2");
    check(&owner,db,change(source,json!({"action":"deleteRelation","targetId":target,"propertyId":forward,"confirm":true})),200).await;
    assert_eq!(cell(nested, leaf, &count).await, "#REF!");
    assert_eq!(cell(db, row, &result).await, "#REF!");
    let stale = request(db, edit(calc(), &budget)).await;
    assert_eq!(send(&guest, &stale).await, 403);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &input).await, 200);
    std::fs::remove_dir_all(root).unwrap();
}
