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
    let [folder, db, row, nested, _, _, _, _] = database_copy::seed(pool, doc).await;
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
    let before = read(&owner, db).await;
    let source = &page(&before, db)["sourceId"];
    let first = &page(&before, row)["rowId"];

    let change =
        |source: &Value, c: Value| json!({"action":"database","sourceId":source,"change":c});
    let lock = |s: &Value, locked| change(s, json!({"action":"setStructureLock","locked":locked}));
    let state = |id: Uuid, state: &str| json!({"action":"setPageState","id":id,"state":state});
    check(&owner, db, lock(source, false), 200).await;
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

    let title = page(&before, db)["titlePropertyId"].as_str().unwrap();
    let checked = property(db, "확정").await;
    let other_field = property(nested, "장소").await;
    let action = |cmd: Value| change(source, cmd);
    let calc = action(
        json!({"action":"saveCalculation","kind":"formula","name":"총액","expression":"$1 * 2","inputIds":[cost]}),
    );
    check(&owner, db, calc, 200).await;
    let total = property(db, "총액").await;
    run_migrations(pool).await.unwrap();
    assert_eq!(property(db, "총액").await, total);
    check(
        &owner,
        db,
        action(json!({"action":"createProperty","kind":"verification","name":"검수"})),
        200,
    )
    .await;
    let review = property(db, "검수").await;
    let rename = |id: &str, name: &str| {
        action(json!({"action":"renameProperty","propertyId":id,"name":name}))
    };
    let delete =
        |id: &str| action(json!({"action":"deleteProperty","propertyId":id,"confirm":true}));
    let verify = |date: &str| {
        action(json!({"action":"verifyRow","propertyId":review,"rowId":first,"expiresOn":date}))
    };
    let cancel =
        || action(json!({"action":"cancelVerification","propertyId":review,"rowId":first}));
    let stamp = async || page(&read(&owner, db).await, row)["verifications"][&review].clone();
    for invalid in ["", "2025-02-29", "0000-01-01", "0001-05-01", "2026-13-29"] {
        check(&owner, db, verify(invalid), 422).await;
    }
    let today: String = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date::text")
        .fetch_one(pool)
        .await
        .unwrap();
    let input = request(row, verify(&today)).await;
    assert_eq!(send(&guest, &input).await, 200);
    assert_eq!(send(&guest, &input).await, 200);
    let stamp1 = stamp().await;
    assert_eq!(stamp1["expired"], false);
    assert_eq!(stamp1["expiresOn"], today);
    assert!(!stamp1["actor"].as_str().unwrap().contains('@'));
    assert!((1..=86400000).contains(&stamp1["remainingMs"].as_i64().unwrap()));
    sqlx::query("UPDATE docs_verifications SET expires_on=expires_on-1 WHERE document_id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stamp().await["expired"], true);
    check(&owner, db, cancel(), 200).await;
    assert_eq!(stamp().await["cancelled"], true);
    check(&owner, db, cancel(), 422).await;
    check(&owner, db, verify("2099-11-30"), 200).await;
    check(&owner, db, rename(&review, "승인"), 200).await;
    assert_eq!(stamp().await["cancelled"], false);
    let define = |id: Option<&str>, target: &str, value: &str, paused: bool| {
        action(
            json!({"action":"saveButton","propertyId":id,"fieldId":target,"name":"적용","argument":value,"paused":paused}),
        )
    };
    for (bad, arg) in [
        (&other_field, "가짜"),
        (&review, "가짜"),
        (&cost, "NaN"),
        (&checked, "1"),
        (&total, "7"),
    ] {
        check(&owner, db, define(None, bad, arg, false), 422).await;
    }
    check(&owner, db, define(None, &cost, "762.50", false), 200).await;
    let button = property(db, "적용").await;
    let edit = |field: &str, arg: &str, paused| define(Some(&button), field, arg, paused);
    check(&owner, db, edit(&button, "실행", false), 422).await;
    let run =
        || action(json!({"action":"runButton","propertyId":button,"rowId":first,"confirm":true}));
    let mut unconfirmed = run();
    unconfirmed["change"]["confirm"] = json!(false);
    check(&owner, db, unconfirmed, 422).await;
    for id in [&review, &button] {
        check(
            &owner,
            db,
            action(json!({"action":"setValue","propertyId":id,"rowId":first,"value":"직접"})),
            422,
        )
        .await;
        check(
            &owner,
            db,
            action(json!({"action":"clearValue","propertyId":id,"rowId":first})),
            422,
        )
        .await;
    }
    check(&owner, db, delete(&cost), 409).await;
    let input2 = request(db, run()).await;
    let race = tokio::join!(send(&guest, &input2), send(&guest, &input2));
    assert_eq!(race, (200, 200));
    assert_eq!(cell(db, row, &cost).await, "762.50");
    assert_eq!(cell(db, row, &total).await, "1525");
    // 처음 실행과 재시도 모두 현재 서비스와 드라이브 상태를 검사한다.
    let unapproved = request(db, run()).await;
    for (deny, restore) in [
        (
            "UPDATE services SET visible=false WHERE slug='naru-docs'",
            "UPDATE services SET visible=true WHERE slug='naru-docs'",
        ),
        (
            "UPDATE drive_items SET trashed_at=now() WHERE kind='file'",
            "UPDATE drive_items SET trashed_at=NULL WHERE kind='file'",
        ),
    ] {
        sqlx::query(deny).execute(pool).await.unwrap();
        for req in [&input2, &unapproved] {
            assert_ne!(send(&guest, req).await, 200);
        }
        sqlx::query(restore).execute(pool).await.unwrap();
    }
    assert_eq!(send(&guest, &input2).await, 200);
    check(&other, db, run(), 403).await;
    let runs = async || page(&read(&owner, db).await, row)["buttonRuns"][&button].clone();
    assert_eq!(runs().await.as_array().unwrap().len(), 1);
    assert_eq!(runs().await[0]["executionId"], input2["changeId"]);
    let col = |id: &str, mode: &str| {
        action(
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":id,"mode":mode}),
        )
    };
    let limit = |id: &Value, mode: &str| {
        action(json!({"action":"setRowAccess","memberId":guest.member,"rowId":id,"mode":mode}))
    };
    for (id, req) in [(&cost, &input2), (&button, &input2), (&review, &input)] {
        for mode in ["hidden", "readOnly"] {
            check(&owner, db, col(id, mode), 200).await;
            assert_eq!(send(&guest, req).await, 403);
            let data = read(&guest, db).await;
            if mode == "hidden" {
                assert!(!data.to_string().contains(id));
            }
            if id != &review {
                if id == &cost && mode == "hidden" {
                    assert!(!data.to_string().contains("762.50"));
                }
                assert!(!page(&data, db)["properties"].to_string().contains("762.50"));
                assert!(page(&data, row)["buttonRuns"].is_null());
            }
        }
        check(&owner, db, col(id, "inherit"), 200).await;
    }
    for mode in ["hidden", "readOnly"] {
        check(&owner, db, limit(first, mode), 200).await;
        assert_eq!(send(&guest, &input2).await, 403);
        assert_eq!(
            send(&guest, &input).await,
            if mode == "hidden" { 404 } else { 403 }
        );
        if mode == "hidden" {
            let data = read(&guest, db).await;
            assert!(!data.to_string().contains("buttonRuns"));
            assert!(!data.to_string().contains("2099-11-30"));
        }
    }
    check(&owner, db, limit(first, "inherit"), 200).await;
    let readonly = read(&other, db).await;
    assert!(page(&readonly, row)["buttonRuns"].is_null());
    check(&owner, db, edit(&checked, "true", true), 200).await;
    check(&owner, db, run(), 409).await;
    assert_eq!(send(&guest, &input2).await, 409);
    check(&owner, db, edit(&checked, "true", false), 200).await;
    check(&owner, db, lock(source, true), 200).await;
    check(&owner, db, edit(&cost, "8", false), 409).await;
    check(&guest, row, run(), 200).await;
    assert_eq!(cell(db, row, &checked).await, true);
    check(&owner, db, lock(source, false), 200).await;
    check(&owner, folder, state(folder, "locked"), 200).await;
    check(&owner, db, run(), 409).await;
    check(&owner, db, cancel(), 409).await;
    check(&owner, folder, state(folder, "active"), 200).await;
    for inactive in ["archived", "trashed"] {
        check(&owner, folder, state(folder, inactive), 200).await;
        assert_eq!(send(&guest, &input2).await, 409);
        check(&owner, doc, state(folder, "active"), 200).await;
    }
    check(&owner, row, state(row, "locked"), 200).await;
    check(&owner, db, run(), 409).await;
    check(&owner, db, delete(&review), 409).await;
    check(&owner, db, delete(&button), 409).await;
    check(&owner, row, state(row, "active"), 200).await;
    let access =
        |editable: bool| action(json!({"action":"setSharedStructure","editable":editable}));
    check(&owner, db, access(false), 200).await;
    check(&guest, db, edit(&checked, "false", false), 403).await;
    check(&owner, db, edit(title, "추가 행", false), 200).await;
    let new = request(row, run()).await;
    assert_eq!(send(&guest, &new).await, 200);
    assert_eq!(send(&guest, &new).await, 200);
    let created = runs().await[0]["createdRowId"].clone();
    assert!(created.is_string());
    check(&owner, db, limit(&created, "hidden"), 200).await;
    assert_eq!(send(&guest, &new).await, 403);
    let data = read(&guest, db).await;
    assert!(!data.to_string().contains(created.as_str().unwrap()));
    assert!(!data.to_string().contains(new["changeId"].as_str().unwrap()));
    check(&owner, db, limit(&created, "inherit"), 200).await;
    check(&owner, db, edit(title, "다른 행", false), 200).await;
    assert_eq!(send(&guest, &new).await, 409);
    assert_eq!(runs().await.as_array().unwrap().len(), 3);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_rows WHERE source_page_id=$1")
        .bind(db)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
    check(&owner, db, access(true), 200).await;
    let one = json!({"name":"대기","stage":"todo"});
    let two = json!({"name":"완료","stage":"done"});
    check(
        &owner,
        db,
        action(
            json!({"action":"createProperty","name":"상태","kind":"status","options":[one,two]}),
        ),
        200,
    )
    .await;
    let status = property(db, "상태").await;
    let opt = async |tbl: Uuid| {
        page(&read(&owner, tbl).await, tbl)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "상태")
            .unwrap()["options"]
            .clone()
    };
    let opts = opt(db).await;
    let option = opts[1]["id"].as_str().unwrap();
    check(
        &owner,
        db,
        edit(&status, &Uuid::new_v4().to_string(), false),
        422,
    )
    .await;
    check(&owner, db, edit(&status, option, false), 200).await;
    check(&owner,db,action(json!({"action":"renameProperty","propertyId":status,"name":"상태","options":[opts[0]]})),409).await;
    check(&owner, db, delete(&status), 409).await;
    let new_run = request(db, run()).await;
    let race = request(db, verify("2098-02-11")).await;
    let result = tokio::join!(send(&guest, &new_run), send(&owner, &race));
    assert!(matches!(result, (200, 409) | (409, 200)));
    if result.0 == 409 {
        check(&owner, db, run(), 200).await;
    }
    assert_eq!(cell(db, row, &status).await, json!([option]));
    check(&owner, db, edit(&status, option, true), 200).await;
    for data in [false, true] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"행사 사본"}),
            200,
        )
        .await;
        let snapshot = read(&owner, copy).await;
        let table = page(&snapshot, copy);
        let config = &table["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "적용")
            .unwrap()["button"];
        let copy_option = opt(copy).await;
        assert_eq!(config["fieldId"], property(copy, "상태").await);
        assert_ne!(config["fieldId"], status);
        assert_eq!(config["argument"], copy_option[1]["id"]);
        assert_ne!(config["argument"], option);
        assert_eq!(config["paused"], true);
        let rows: Vec<_> = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["parentId"] == json!(copy))
            .collect();
        assert_eq!(rows.len(), if data { 3 } else { 0 });
        if data {
            let copied_button = property(copy, "적용").await;
            let new_status = property(copy, "상태").await;
            let copied_source = &table["sourceId"];
            let new_row = rows.iter().find(|r| r["title"] == "개막").unwrap();
            check(&owner,copy,change(copied_source,json!({"action":"saveButton","propertyId":copied_button,"name":"적용","fieldId":new_status,"argument":copy_option[0]["id"],"paused":false})),200).await;
            check(&owner,copy,change(copied_source,json!({"action":"runButton","propertyId":copied_button,"rowId":new_row["rowId"],"confirm":true})),200).await;
            let new_page: Uuid = serde_json::from_value(new_row["id"].clone()).unwrap();
            assert_eq!(
                cell(copy, new_page, &new_status).await,
                json!([copy_option[0]["id"]])
            );
            assert_eq!(cell(db, row, &status).await, json!([option]));
        }
        for r in rows {
            assert!(r["verifications"].is_null() && r["buttonRuns"].is_null());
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

    assert_eq!(page(&saved, row)["buttonRuns"][&button], runs().await);
    assert_eq!(
        page(&saved, row)["verifications"][&review]["cancelled"],
        false
    );
    assert!(page(&saved, row)["verifications"][&review]["remainingMs"].is_null());
    assert!(
        page(&saved, db)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["button"]["argument"] == option)
    );
    check(&owner, db, edit(&checked, "false", false), 200).await;
    let approved = request(db, run()).await;
    assert_eq!(send(&guest, &approved).await, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &approved).await, 200);
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(send(&guest, &approved).await, 200);

    sqlx::query("UPDATE sessions SET login_started_at=now()-interval '8 days',last_activity_at=now()-interval '7 days' WHERE member_id=$1").bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(send(&guest, &approved).await, 401);
    check(&owner, db, delete(&button), 200).await;
    check(&owner, db, delete(&status), 200).await;
    check(&owner, db, delete(&review), 200).await;
    assert!(page(&read(&owner, db).await, row)["buttonRuns"].is_null());

    std::fs::remove_dir_all(root).unwrap();
}
