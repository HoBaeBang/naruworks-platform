use super::*;
use naru_adapters::persistence::{docs_packages, docs_repeat::tick};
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
    let reader = Client::new(pool, &key, Uuid::new_v4()).await;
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
    .bind(reader.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [_, db, row, _, ..] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (status, data) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let before = read(&owner, db).await;

    let source = &page(&before, db)["sourceId"];

    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"pageId":id,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let execute = async |user: &Client, op: Value| send(user, &request(db, op).await).await;

    let lock = |locked: bool| change(json!({"action":"setStructureLock","locked":locked}));
    run_migrations(pool).await.unwrap();
    assert_eq!(before["pages"], read(&owner, db).await["pages"]);
    let props = &page(&before, db)["properties"];
    let (place, checked, cost, note) = (
        &props[0]["id"],
        &props[1]["id"],
        &props[2]["id"],
        &props[3]["id"],
    );
    let row_id = &page(&before, row)["rowId"];
    let set = |target: &Value, value: &str| {
        change(json!({"action":"setValue","propertyId":target,"rowId":row_id,"value":value}))
    };
    let save = |watch: &Value, target: &Value, arg: &str| {
        change(
            json!({"action":"saveAutomation","name":"행사 규칙","watchId":watch,"fieldId":target,"argument":arg}),
        )
    };
    let rules = async |client: &Client| page(&read(client, db).await, db)["automations"].clone();
    let transition = |id: &Value, t: &str| {
        change(json!({"action":"changeAutomation","ruleId":id,"transition":t}))
    };
    let value = async |id: Uuid, field: &Value| {
        page(&read(&owner, db).await, id)["values"][field.as_str().unwrap()].clone()
    };
    let empty = Value::Null;
    let initial = || save(&empty, place, "입구");
    assert_eq!(execute(&owner, initial()).await, 409);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    assert_eq!(execute(&reader, initial()).await, 403);
    for invalid in [
        save(place, place, "입구"),
        save(place, cost, "오류"),
        save(&empty, &page(&before, db)["titlePropertyId"], "새 행"),
    ] {
        assert_eq!(execute(&owner, invalid).await, 422);
    }
    let first = request(db, initial()).await;
    let race = request(db, initial()).await;
    assert_eq!(
        tokio::join!(send(&owner, &first), send(&owner, &first)),
        (200, 200)
    );
    assert_eq!(send(&owner, &race).await, 409);
    let rule = &rules(&owner).await[0]["id"];
    assert_eq!(execute(&guest, transition(rule, "pause")).await, 403);
    assert!(rules(&reader).await.is_null());
    assert_eq!(execute(&guest, save(place, note, "배정")).await, 200);
    assert_eq!(execute(&owner, save(note, place, "역방향")).await, 200);
    assert_eq!(execute(&owner, save(place, cost, "30")).await, 200);
    assert_eq!(execute(&owner, save(place, cost, "40")).await, 200);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"deleteProperty","propertyId":note,"confirm":true}))
        )
        .await,
        409
    );
    let create = |id: Uuid| json!({"action":"createRow","id":id,"title":"안내","sourceId":source});
    let new = Uuid::new_v4();
    let add = request(db, create(new)).await;
    assert_eq!(
        tokio::join!(send(&owner, &add), send(&owner, &add)),
        (200, 200)
    );
    assert_eq!(value(new, place).await, "입구");
    assert!(value(new, note).await.is_null());
    assert_eq!(rules(&owner).await[0]["runs"].as_array().unwrap().len(), 1);
    assert_eq!(execute(&owner, transition(rule, "pause")).await, 200);
    let skipped = Uuid::new_v4();
    assert_eq!(execute(&owner, create(skipped)).await, 200);
    assert!(value(skipped, place).await.is_null());
    assert_eq!(execute(&owner, transition(rule, "resume")).await, 200);
    let write = request(db, set(place, "이동")).await;
    assert_eq!(
        tokio::join!(send(&owner, &write), send(&owner, &write)),
        (200, 200)
    );
    assert_eq!(value(row, place).await, "이동");
    assert_eq!(value(row, note).await, "배정");
    assert_eq!(value(row, cost).await, "40");
    assert_eq!(execute(&owner, set(place, "이동")).await, 200);
    let now = rules(&owner).await;
    assert_eq!(now[1]["runs"].as_array().unwrap().len(), 1);
    assert!(now[2]["runs"].as_array().unwrap().is_empty());
    let guest_rule = &now[1]["id"];
    let restrict = |mode: &str| {
        change(
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":note,"mode":mode}),
        )
    };
    assert_eq!(execute(&owner, restrict("hidden")).await, 200);
    assert!(rules(&guest).await.is_null());
    assert_eq!(execute(&guest, transition(guest_rule, "pause")).await, 403);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"clearValue","propertyId":place,"rowId":row_id}))
        )
        .await,
        200
    );
    assert!(value(row, place).await.is_null());
    let failed = &rules(&owner).await[1]["runs"][0];
    assert_eq!(failed["failure"], "access");
    let retry = |run: &Value| {
        change(
            json!({"action":"changeAutomation","ruleId":guest_rule,"transition":"retry","attemptSeq":run["attemptSeq"]}),
        )
    };
    assert_eq!(execute(&owner, restrict("inherit")).await, 200);
    let retry_request = request(db, retry(failed)).await;
    assert_eq!(
        tokio::join!(send(&owner, &retry_request), send(&owner, &retry_request)),
        (200, 200)
    );
    assert_eq!(execute(&owner, retry(failed)).await, 422);
    let runs = &rules(&owner).await[1]["runs"];
    assert_eq!(runs.as_array().unwrap().len(), 3);
    assert!(runs[0]["failure"].is_null());
    assert_eq!(runs[1]["retryable"], false);
    assert_eq!(execute(&owner, lock(true)).await, 200);
    assert_eq!(execute(&owner, set(place, "잠금 중")).await, 200);
    let stale = &rules(&owner).await[1]["runs"][0];
    assert_eq!(stale["failure"], "access");
    assert_eq!(execute(&owner, lock(false)).await, 200);
    assert_eq!(execute(&owner, set(cost, "10")).await, 200);
    assert_eq!(execute(&owner, retry(stale)).await, 422);
    sqlx::query("ALTER TABLE docs_property_values ADD CONSTRAINT reject_note CHECK (value NOT IN (to_jsonb('배정'::text),to_jsonb('30'::text))) NOT VALID")
        .execute(pool).await.unwrap();
    assert_eq!(execute(&owner, set(place, "실패 주입")).await, 200);
    assert_eq!(value(row, place).await, "실패 주입");
    assert_eq!(value(row, cost).await, "40");
    assert_eq!(rules(&owner).await[1]["runs"][0]["failure"], "save");
    let superseded = &rules(&owner).await[3]["runs"][0];
    assert_eq!(superseded["failure"], "save");
    assert_eq!(superseded["retryable"], false);
    sqlx::query("ALTER TABLE docs_property_values DROP CONSTRAINT reject_note")
        .execute(pool)
        .await
        .unwrap();
    let mut old = retry(superseded);
    old["change"]["ruleId"] = now[3]["id"].clone();
    assert_eq!(execute(&owner, old).await, 422);
    // 편집자가 변경할 수 없는 열은 소유자가 등록한 규칙도 대신 쓰지 않는다.
    let limit = |mode: &str| {
        change(
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":cost,"mode":mode}),
        )
    };
    assert_eq!(execute(&owner, set(cost, "20")).await, 200);
    assert_eq!(execute(&owner, limit("readOnly")).await, 200);
    assert_eq!(execute(&guest, set(place, "권한 확인")).await, 200);
    assert_eq!(value(row, cost).await, "20");
    assert_eq!(rules(&owner).await[4]["runs"][0]["failure"], "access");
    assert_eq!(execute(&owner, limit("inherit")).await, 200);
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(execute(&owner, set(place, "계정 확인")).await, 200);
    assert_eq!(rules(&owner).await[1]["runs"][0]["failure"], "access");
    sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    // 폼, 수동 템플릿, 반복 생성과 버튼을 통해서도 한 번만 실행한다.
    let cfg = json!({"publish":true,"definition":{"title":"신청","description":"","questions":[{"id":page(&before,db)["titlePropertyId"],"kind":"title","required":true,"label":"제목","options":[]}]}});
    let (status, posted) = owner
        .send(
            &app,
            "PUT",
            &format!("{path}/forms/{}", source.as_str().unwrap()),
            Some(&cfg),
        )
        .await;
    assert_eq!(status, 200);
    let form = format!(
        "/api/v1/docs/forms/{}",
        posted["publication"].as_str().unwrap()
    );
    let response =
        json!({"requestId":Uuid::new_v4(),"version":posted["version"],"answers":["신청자"]});
    for _ in 0..2 {
        assert_eq!(reader.request(&app, &form, Some(&response)).await.0, 200);
    }
    assert_eq!(execute(&owner,change(json!({"action":"saveRowTemplate","name":"개막","title":"반복","body":"","fields":[{"propertyId":place,"value":"기본"}]}))).await,200);
    let template = page(&read(&owner, db).await, db)["rowTemplates"][0]["id"].clone();
    let from_template = Uuid::new_v4();
    assert_eq!(
        execute(
            &owner,
            change(
                json!({"action":"applyRowTemplate","templateId":template,"pageId":from_template})
            )
        )
        .await,
        200
    );
    assert_eq!(value(from_template, place).await, "입구");
    assert!(value(from_template, note).await.is_null());
    assert_eq!(execute(&owner,change(json!({"action":"setRowRepeat","templateId":template,"frequency":"daily","day":0,"minute":0}))).await,200);
    sqlx::query("UPDATE docs_row_repeats SET next_at=now()")
        .execute(pool)
        .await
        .unwrap();
    tick(pool).await.unwrap();
    assert_eq!(rules(&owner).await[0]["runs"].as_array().unwrap().len(), 4);
    assert_eq!(execute(&owner,change(json!({"action":"saveButton","name":"이동","fieldId":place,"argument":"야외","paused":false}))).await,200);
    let button = page(&read(&owner, db).await, db)["properties"][4]["id"].clone();
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"runButton","rowId":row_id,"propertyId":button,"confirm":true}))
        )
        .await,
        200
    );
    assert!(rules(&owner).await[1]["runs"][0]["failure"].is_null());
    assert_eq!(execute(&owner,change(json!({"action":"saveButton","propertyId":button,"name":"추가","fieldId":page(&before,db)["titlePropertyId"],"argument":"새 행사","paused":false}))).await,200);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"runButton","rowId":row_id,"propertyId":button,"confirm":true}))
        )
        .await,
        200
    );
    assert_eq!(rules(&owner).await[0]["runs"].as_array().unwrap().len(), 5);
    let mut update = save(&empty, checked, "true");
    update["change"]["ruleId"] = rule.clone();
    assert_eq!(execute(&owner, update).await, 200);
    assert_eq!(
        rules(&owner).await[4]["runs"][0]["previousDefinition"],
        true
    );
    // 선행 작업 날짜를 직접 바꾼 행만 실행한다. 자동 이동한 후행 작업은 제외한다.
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"createProperty","kind":"date","name":"일정"}))
        )
        .await,
        200
    );
    let day = page(&read(&owner, db).await, db)["properties"][5]["id"].clone();
    let successor = page(&read(&owner, db).await, new)["rowId"].clone();
    assert_eq!(execute(&owner,change(json!({"action":"setTaskLink","rowId":successor,"relatedId":row_id,"kind":"predecessor","dateBy":day,"active":true}))).await,200);
    assert_eq!(
        execute(
            &owner,
            change(
                json!({"action":"setValue","rowId":successor,"propertyId":day,"value":"2027-12-31"})
            )
        )
        .await,
        200
    );
    assert_eq!(execute(&owner, save(&day, checked, "true")).await, 200);
    assert_eq!(execute(&owner, set(&day, "2027-12-31")).await, 200);
    assert_eq!(value(new, &day).await, "2028-01-01");
    assert!(value(new, checked).await.is_null());
    assert_eq!(value(row, checked).await, true);
    assert_eq!(rules(&owner).await[5]["runs"].as_array().unwrap().len(), 1);
    for data in [false, true] {
        let copy = Uuid::new_v4();
        assert_eq!(
            execute(
                &owner,
                json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"사본"})
            )
            .await,
            200
        );
        let now = read(&owner, copy).await;
        assert!(page(&now, copy)["automations"].is_null());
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
    assert!(page(&saved, db)["automations"].is_null());
    let remove = request(db, transition(rule, "remove")).await;
    for _ in 0..2 {
        assert_eq!(send(&owner, &remove).await, 200);
    }
    assert_eq!(rules(&owner).await.as_array().unwrap().len(), 5);
    std::fs::remove_dir_all(root).unwrap();
}
