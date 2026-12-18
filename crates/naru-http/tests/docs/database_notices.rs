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
    // 직전 스키마에 이미 실행한 셀 수정 규칙을 남겨 이행 후에도 설정과 이력을 확인한다.
    sqlx::query("INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation,page_id)
        SELECT $1,n,$2,gen_random_uuid(),id,n-1,'',sha256(''::bytea),$3,$4 FROM docs_blocks CROSS JOIN generate_series(1,2) n
        WHERE document_id=$1 AND page_id=$4 AND position=0 AND parent_id IS NULL")
        .bind(doc).bind(owner.member).bind(r#"{"action":"database"}"#).bind(db).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET head_seq=2,structure_seq=2 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_automations(document_id,source_id,member_id,defined_seq,name,field_id,field_kind,argument,paused)
       SELECT $1,p.source_id,$2,1,'기존',p.id,p.kind,'본관',true FROM docs_properties p JOIN docs_databases d ON d.id=p.source_id
       WHERE d.page_id=$3 AND p.name='장소'").bind(doc).bind(owner.member).bind(db).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_automation_runs(document_id,source_id,rule_id,row_id,event_seq,attempt_seq,defined_seq)
       SELECT a.document_id,a.source_id,a.id,r.id,2,2,1 FROM docs_automations a JOIN docs_rows r ON r.source_id=a.source_id WHERE r.page_id=$1")
       .bind(row).execute(pool).await.unwrap();
    run_migrations(pool).await.unwrap();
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
    let props = &page(&before, db)["properties"];
    let place = &props[0]["id"];
    let note = &props[3]["id"];
    let row_id = &page(&before, row)["rowId"];
    let rules = async |client: &Client| page(&read(client, db).await, db)["automations"].clone();
    assert_eq!(rules(&owner).await[0]["runs"][0]["attemptSeq"], 2);
    assert_eq!(rules(&owner).await[0]["fieldId"], *place);
    assert!(rules(&reader).await.is_null());
    assert_eq!(execute(&owner, lock(false)).await, 200);
    let transition = |rule: &Value, t: &str| {
        change(json!({"action":"changeAutomation","ruleId":rule,"transition":t}))
    };
    let retry = |rule: &Value, run: &Value| {
        change(
            json!({"action":"changeAutomation","ruleId":rule,"transition":"retry","attemptSeq":run["attemptSeq"]}),
        )
    };

    let inbox = format!("{path}/notifications");
    let list = async |user: &Client| {
        let (status, data) = user.request(&app, &inbox, None).await;
        assert_eq!(status, 200);
        data
    };
    let mark = async |user: &Client, id: &Value| {
        user.send(
            &app,
            "PUT",
            &format!("{inbox}/{}/read", id.as_str().unwrap()),
            Some(&json!({})),
        )
        .await
    };
    let empty = Value::Null;
    let rule = |id: &Value, watch: &Value, recipient: &str, property: &Value| {
        change(json!({
            "action":"saveAutomation","ruleId":id,"watchId":watch,"notify":recipient,"assigneeId":property,"name":"알림"
        }))
    };
    assert_eq!(
        execute(&guest, rule(&empty, &empty, "creator", &empty)).await,
        200
    );
    let creator = &rules(&owner).await[1]["id"];
    let item = Uuid::new_v4();
    let op = request(
        db,
        json!({"action":"createRow","id":item,"title":"접수","sourceId":source}),
    )
    .await;
    assert_eq!(
        tokio::join!(send(&owner, &op), send(&owner, &op)),
        (200, 200)
    );
    let result = list(&guest).await;
    assert_eq!(result["unread"], 1);
    assert_eq!(result["items"][0]["kind"], "rowAdded");
    assert_eq!(result["items"][0]["pageId"], json!(item));
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(list(&owner).await["unread"], 0);
    // 같은 알림함에 페이지 댓글이 섞이면 시간순 정렬과 읽음·미확인 수를 공유한다.
    let sub = format!("{path}/subscription?pageId={item}");
    let state = guest
        .send(&app, "PUT", &sub, Some(&json!({"enabled":true})))
        .await;
    assert_eq!(state.0, 200);
    assert_eq!(
        owner
            .request(
                &app,
                &format!("{path}/threads?pageId={item}"),
                Some(&json!({"action":"create","text":"접수 확인","changeId":Uuid::new_v4()}))
            )
            .await
            .0,
        200
    );
    let mixed = list(&guest).await;
    assert_eq!(mixed["unread"], 2);
    assert_eq!(mixed["items"][0]["kind"], "comment");
    assert_eq!(mixed["items"][1], result["items"][0]);
    let first = &mixed["items"][0]["id"];
    assert_eq!(mark(&guest, first).await.1["pageId"], json!(item));
    assert_eq!(list(&guest).await["unread"], 1);
    assert_eq!(
        guest
            .send(
                &app,
                "PUT",
                &sub,
                Some(&json!({"enabled":false,"version":state.1["version"]}))
            )
            .await
            .0,
        200
    );
    assert_eq!(list(&guest).await["items"], result["items"]);
    let last = guest
        .request(&app, &format!("{inbox}?offset=50"), None)
        .await
        .1;
    assert_eq!(last["items"], json!([]));
    assert_eq!(last["unread"], 1);
    let id = &result["items"][0]["id"];
    for user in [&owner, &reader] {
        assert_eq!(mark(user, id).await.0, 404);
    }
    let req = Request::builder()
        .uri(format!("{inbox}/{}/read", id.as_str().unwrap()))
        .method("PUT")
        .header(header::COOKIE, &guest.cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    // 편집권이 사라져도 문서 열람이 허용된 수신자는 자신의 읽음 상태를 갱신할 수 있다.
    let role = async |level: &str| {
        sqlx::query(
            "UPDATE member_file_shares SET role=$1 WHERE file_id=$2 AND grantee_member_id=$3",
        )
        .bind(level)
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    };
    role("view").await;
    let seq = read(&owner, db).await["headSeq"].clone();
    let (a, b) = tokio::join!(mark(&guest, id), mark(&guest, id));
    assert_eq!(a.0, 200);
    assert_eq!(a.1["pageId"], json!(item));
    assert_eq!(a, b);
    assert_eq!(list(&guest).await["unread"], 0);
    assert_eq!(read(&owner, db).await["headSeq"], seq);
    role("edit").await;
    assert_eq!(execute(&owner, transition(creator, "remove")).await, 200);
    assert_eq!(mark(&guest, id).await.0, 404);
    for kind in ["assignee", "date"] {
        assert_eq!(
            execute(
                &owner,
                change(json!({"action":"createProperty","name":kind,"kind":kind}))
            )
            .await,
            200
        );
    }
    sqlx::query("UPDATE members SET google_name='접수팀' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    let snapshot = read(&owner, db).await;
    let assignee = &page(&snapshot, db)["properties"][4]["id"];
    let day = &page(&snapshot, db)["properties"][5]["id"];
    let assign = async |user: &Client| {
        let choices = user
            .request(
                &app,
                &format!("{path}/pages/{db}/assignees"),
                Some(&json!({"rowId":row_id,"propertyId":assignee})),
            )
            .await
            .1;
        assert_eq!(execute(user,change(json!({"action":"setValue","propertyId":assignee,"rowId":row_id,"value":choices[0]["choice"]}))).await,200);
    };
    assign(&guest).await;
    for op in [
        rule(&empty, &empty, "assignee", assignee),
        rule(&empty, place, "creator", assignee),
        rule(&empty, place, "assignee", note),
        rule(&empty, place, "other", &empty),
    ] {
        assert_eq!(execute(&owner, op).await, 422);
    }
    assert_eq!(
        execute(&owner, rule(&empty, place, "assignee", assignee)).await,
        200
    );
    let changed = &rules(&owner).await[1]["id"];
    let set = |prop: &Value, value: &str| {
        change(json!({"action":"setValue","rowId":row_id,"propertyId":prop,"value":value}))
    };
    assert_eq!(execute(&owner, set(place, "외부로 보내지 않음")).await, 200);
    let result = list(&guest).await;
    assert_eq!(result["unread"], 1);
    for forbidden in [
        guest.member.to_string(),
        owner.member.to_string(),
        "외부로 보내지 않음".into(),
        "접수팀".into(),
        "@".into(),
    ] {
        assert!(!result.to_string().contains(&forbidden));
    }
    let id = &result["items"][0]["id"];
    let limit = |prop: &Value, mode: &str| {
        change(if prop.is_null() {
            json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode})
        } else {
            json!({"action":"setColumnAccess","propertyId":prop,"memberId":guest.member,"mode":mode})
        })
    };
    for prop in [place, assignee, &empty] {
        assert_eq!(execute(&owner, limit(prop, "hidden")).await, 200);
        assert_eq!(list(&guest).await["items"], json!([]));
        assert_eq!(list(&guest).await["unread"], 0);
        assert_eq!(mark(&guest, id).await.0, 404);
        assert_eq!(execute(&owner, limit(prop, "inherit")).await, 200);
    }
    assert_eq!(execute(&owner, limit(place, "hidden")).await, 200);
    assert_eq!(execute(&owner, set(place, "새 장소")).await, 200);
    let failed = &rules(&owner).await[1]["runs"][0];
    assert_eq!(failed["failure"], "access");
    assert_eq!(execute(&owner, limit(place, "inherit")).await, 200);
    assert_eq!(list(&guest).await["unread"], 1);
    let op = request(db, retry(changed, failed)).await;
    assert_eq!(
        tokio::join!(send(&owner, &op), send(&owner, &op)),
        (200, 200)
    );
    assert_eq!(list(&guest).await["unread"], 2);
    assert_eq!(execute(&owner, retry(changed, failed)).await, 422);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"clearValue","propertyId":assignee,"rowId":row_id}))
        )
        .await,
        200
    );
    assert_eq!(mark(&guest, id).await.0, 404);
    assert_eq!(execute(&owner, set(place, "별관")).await, 200);
    let stale = &rules(&owner).await[1]["runs"][0];
    assert_eq!(stale["failure"], "access");
    assign(&guest).await;
    assert_eq!(execute(&owner, retry(changed, stale)).await, 422);
    assert_eq!(list(&guest).await["items"], json!([]));
    assert_eq!(execute(&owner, transition(changed, "pause")).await, 200);
    assert_eq!(execute(&guest, set(place, "임시 장소")).await, 200);
    assert_eq!(list(&guest).await["items"], json!([]));
    assert_eq!(execute(&owner, transition(changed, "resume")).await, 200);
    assert_eq!(execute(&guest, set(place, "제1전시관")).await, 200);
    let prior = list(&guest).await["items"][0]["id"].clone();
    assert!(!prior.is_null());
    assign(&owner).await;
    assign(&guest).await;
    assert_eq!(mark(&guest, &prior).await.0, 404);
    // 전달 실패만 저장점에서 취소한다. 편집자의 권한 회수 중에는 재시도로 보낼 수 없다.
    sqlx::query(
        "ALTER TABLE docs_notifications ADD CONSTRAINT reject_delivery CHECK(false) NOT VALID",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(execute(&guest, set(place, "제2전시관")).await, 200);
    assert_eq!(
        page(&read(&owner, db).await, row)["values"][place.as_str().unwrap()],
        "제2전시관"
    );
    let failed = &rules(&owner).await[1]["runs"][0];
    assert_eq!(failed["failure"], "save");
    sqlx::query("ALTER TABLE docs_notifications DROP CONSTRAINT reject_delivery")
        .execute(pool)
        .await
        .unwrap();
    role("view").await;
    assert_eq!(execute(&owner, retry(changed, failed)).await, 200);
    assert_eq!(rules(&owner).await[1]["runs"][0]["failure"], "access");
    assert_eq!(list(&guest).await["items"], json!([]));
    role("edit").await;
    assert_eq!(execute(&owner, lock(true)).await, 200);
    assert_eq!(execute(&owner, set(place, "후문")).await, 200);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    let stale = &rules(&owner).await[1]["runs"][0];
    assert_eq!(stale["failure"], "access");
    assert_eq!(
        execute(&owner, rule(changed, place, "creator", &empty)).await,
        200
    );
    assert_eq!(execute(&owner, retry(changed, stale)).await, 422);
    let mut scheduled = rule(&empty, day, "assignee", assignee);
    scheduled["change"]["dueMinute"] = json!(0);
    assert_eq!(execute(&owner, scheduled).await, 200);
    let timer = &rules(&owner).await[2]["id"];
    let today: String = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date::text")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(execute(&owner, set(day, &today)).await, 200);
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_notifications")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    tick(pool).await.unwrap();
    assert_eq!(count().await, 0);
    assert_ne!(guest.request(&app, &inbox, None).await.0, 200);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    database_scheduled::run_worker(pool, &root, count).await;
    tick(pool).await.unwrap();
    assert_eq!(count().await, 1);
    let due = &list(&guest).await["items"][0];
    assert_eq!(due["kind"], "dateReached");
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(mark(&guest, &due["id"]).await.0, 200);
    sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE member_file_shares SET created_at=created_at+interval '1 second' WHERE grantee_member_id=$1").bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(mark(&guest, &due["id"]).await.0, 404);
    assert_eq!(list(&guest).await["unread"], 0);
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

    assert!(!saved.to_string().contains("notifications"));
    assert!(!saved.to_string().contains(due["id"].as_str().unwrap()));
    assert_eq!(count().await, 1);
    assert_eq!(execute(&owner, transition(timer, "remove")).await, 200);
    assert_eq!(count().await, 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_database_notices_buttons_and_schedule() {
    isolated(buttons_and_schedule).await;
}

async fn buttons_and_schedule(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let [_, db, origin, ..] = database_copy::seed(pool, doc).await;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let read = async |user: &Client| {
        let (status, data) = user
            .request(&app, &format!("{path}?pageId={db}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let inbox = async || {
        let (status, data) = guest
            .request(&app, &format!("{path}/notifications"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let before = read(&owner).await;
    let source = &page(&before, db)["sourceId"];
    let request = async |change: Value| {
        let current = read(&owner).await;
        json!({"pageId":db,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":{"action":"database","sourceId":source,"change":change}})
    };
    let send = async |user: &Client, input: &Value| {
        user.request(&app, &format!("{path}/blocks"), Some(input))
            .await
            .0
            .as_u16()
    };
    let save = async |user: &Client, change: Value| {
        assert_eq!(send(user, &request(change).await).await, 200)
    };
    save(&owner, json!({"action":"setStructureLock","locked":false})).await;
    let properties = &page(&before, db)["properties"];
    let place = &properties[0]["id"];
    let note = &properties[3]["id"];
    save(
        &owner,
        json!({"action":"createProperty","kind":"date","name":"반입일"}),
    )
    .await;
    for (name, field, arg) in [
        ("접수", &page(&before, db)["titlePropertyId"], "수묵화"),
        ("배치", place, "전시실"),
    ] {
        save(&owner,json!({"action":"saveButton","name":name,"fieldId":field,"argument":arg,"paused":false})).await;
    }
    let setup = read(&owner).await;
    let properties = &page(&setup, db)["properties"];
    let day = &properties[4]["id"];
    let add = &properties[5]["id"];
    let edit = &properties[6]["id"];
    for rule in [
        json!({"action":"saveAutomation","name":"접수 알림","notify":"creator"}),
        json!({"action":"saveAutomation","name":"배치 알림","notify":"creator","watchId":place}),
        json!({"action":"saveAutomation","name":"반입 알림","notify":"creator","watchId":day,"dueMinute":0}),
    ] {
        save(&guest, rule).await;
    }
    // 행 추가와 날짜 도래가 장소를 바꾸고 장소와 비고가 서로를 가리켜도 직접 입력만 발동한다.
    for rule in [
        json!({"action":"saveAutomation","name":"임시 배치","fieldId":place,"argument":"창고"}),
        json!({"action":"saveAutomation","name":"운반","watchId":place,"fieldId":note,"argument":"운반 요청"}),
        json!({"action":"saveAutomation","name":"회송","watchId":note,"fieldId":place,"argument":"회송"}),
        json!({"action":"saveAutomation","name":"도착","watchId":day,"dueMinute":0,"fieldId":place,"argument":"도착"}),
    ] {
        save(&owner, rule).await;
    }
    let rules = async || page(&read(&owner).await, db)["automations"].clone();
    let run = |button: &Value, row: &Value| json!({"action":"runButton","propertyId":button,"rowId":row,"confirm":true});
    let create = request(run(add, &page(&before, origin)["rowId"])).await;
    assert_eq!(
        tokio::join!(send(&guest, &create), send(&guest, &create)),
        (200, 200)
    );
    let first = inbox().await;
    assert_eq!(first["unread"], 1);
    assert_eq!(first["items"][0]["kind"], "rowAdded");
    let id: Uuid = serde_json::from_value(first["items"][0]["pageId"].clone()).unwrap();
    let item = page(&read(&owner).await, id).clone();
    let row = &item["rowId"];
    assert_eq!(item["values"][place.as_str().unwrap()], "창고");
    let hide_row = |mode: &str| json!({"action":"setRowAccess","rowId":row,"memberId":guest.member,"mode":mode});
    save(&owner, hide_row("hidden")).await;
    let hidden = read(&guest).await;
    assert!(page(&hidden, origin)["buttonRuns"].is_null());
    assert!(page(&hidden, db)["automations"].is_null());
    assert!(!hidden.to_string().contains(&id.to_string()));
    assert_eq!(inbox().await["unread"], 0);
    assert_eq!(send(&guest, &create).await, 403);
    save(&owner, hide_row("inherit")).await;

    let limit = |mode: &str| json!({"action":"setColumnAccess","propertyId":place,"memberId":guest.member,"mode":mode});
    save(&owner, limit("hidden")).await;
    let command = request(run(edit, row)).await;
    assert_eq!(
        tokio::join!(send(&owner, &command), send(&owner, &command)),
        (200, 200)
    );
    let hidden = read(&guest).await;
    assert!(page(&hidden, id)["buttonRuns"].is_null());
    assert!(page(&hidden, db)["automations"].is_null());
    assert!(!hidden.to_string().contains("전시실"));
    assert_eq!(inbox().await["unread"], 1);
    let failed = rules().await;
    let attempt = &failed[1]["runs"][0];
    assert_eq!(attempt["failure"], "access");
    assert_eq!(attempt["retryable"], true);
    assert_eq!(failed[4]["runs"][0]["eventSeq"], attempt["eventSeq"]);
    let now = read(&owner).await;
    assert_eq!(
        page(&now, id)["values"][note.as_str().unwrap()],
        "운반 요청"
    );
    assert_eq!(page(&now, id)["values"][place.as_str().unwrap()], "전시실");
    save(&owner, limit("inherit")).await;
    let retry = json!({"action":"changeAutomation","transition":"retry","ruleId":failed[1]["id"],"attemptSeq":attempt["attemptSeq"]});
    let repeat = request(retry.clone()).await;
    assert_eq!(
        tokio::join!(send(&owner, &repeat), send(&owner, &repeat)),
        (200, 200)
    );
    assert_eq!(send(&owner, &request(retry).await).await, 422);
    save(&owner, run(edit, row)).await;
    assert_eq!(inbox().await["unread"], 2);
    let timer = |transition: &str| json!({"action":"changeAutomation","ruleId":failed[2]["id"],"transition":transition});
    save(&owner, timer("pause")).await;
    let today: String = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date::text")
        .fetch_one(pool)
        .await
        .unwrap();
    save(
        &owner,
        json!({"action":"setValue","rowId":row,"propertyId":day,"value":today}),
    )
    .await;
    tick(pool).await.unwrap();
    assert_eq!(
        page(&read(&owner).await, id)["values"][place.as_str().unwrap()],
        "도착"
    );
    assert_eq!(inbox().await["unread"], 2);
    save(&owner, timer("resume")).await;
    let (a, b) = tokio::join!(tick(pool), tick(pool));
    a.unwrap();
    b.unwrap();
    tick(pool).await.unwrap();
    let all = inbox().await;
    assert_eq!(all["unread"], 3);
    assert_eq!(all["items"][0]["kind"], "dateReached");
    assert_eq!(all["items"][1]["kind"], "valueChanged");
    let history = rules().await;
    for (i, count) in [1, 2, 1, 1, 1, 0, 1].into_iter().enumerate() {
        assert_eq!(history[i]["runs"].as_array().unwrap().len(), count, "{i}");
    }
    assert_eq!(history[1]["runs"][0]["eventSeq"], attempt["eventSeq"]);
    assert!(history[1]["runs"][0]["failure"].is_null());
    assert_eq!(history[1]["runs"][1]["retryable"], false);
    save(&owner, hide_row("hidden")).await;
    assert_eq!(inbox().await["items"], json!([]));
}
