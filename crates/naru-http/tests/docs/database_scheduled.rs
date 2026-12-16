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
    let template = |id: &Value, title: &str| {
        change(
            json!({"action":"saveRowTemplate","templateId":id,"name":"점검표","title":title,"body":"첫 문단\n둘째 문단","fields":[{"propertyId":note,"value":"현장 기록"}]}),
        )
    };
    let empty = Value::Null;
    assert_eq!(
        execute(&owner, template(&empty, "후속 {{date}}")).await,
        200
    );
    let tid = page(&read(&owner, db).await, db)["rowTemplates"][0]["id"].clone();
    let create = |id: &Value, watch: &Value| {
        change(
            json!({"action":"saveAutomation","ruleId":id,"name":"추가","watchId":watch,"templateId":tid}),
        )
    };
    assert_eq!(execute(&guest, create(&empty, &empty)).await, 200);
    let creator = &rules(&owner).await[1]["id"];
    let add = |id: Uuid| json!({"action":"createRow","id":id,"title":"일정","sourceId":source});
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_rows")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let n = count().await;
    let item = Uuid::new_v4();
    let input = request(db, add(item)).await;
    assert_eq!(
        tokio::join!(send(&owner, &input), send(&owner, &input)),
        (200, 200)
    );
    assert_eq!(count().await, n + 2);
    let created = rules(&owner).await[1]["runs"][0]["createdRowId"].clone();
    let result = read(&owner, db).await;
    let derived = result["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["rowId"] == created)
        .unwrap();
    assert_eq!(derived["values"][note.as_str().unwrap()], "현장 기록");
    assert!(derived["title"].as_str().unwrap().starts_with("후속 "));
    assert_eq!(
        read(
            &owner,
            serde_json::from_value(derived["id"].clone()).unwrap()
        )
        .await["blocks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let delete = || change(json!({"action":"deleteRowTemplate","templateId":tid}));
    assert_eq!(execute(&owner, delete()).await, 409);
    assert_eq!(execute(&owner, template(&tid, "수정한 제목")).await, 200);
    assert_eq!(rules(&owner).await[1]["templateChanged"], true);
    assert_eq!(execute(&guest, transition(creator, "resume")).await, 422);
    assert_eq!(execute(&guest, create(creator, place)).await, 200);
    assert_eq!(execute(&guest, transition(creator, "resume")).await, 200);
    let set = |target: &Value, prop: &Value, value: &str| {
        change(json!({"action":"setValue","rowId":target,"propertyId":prop,"value":value}))
    };
    let limit = |mode: &str| {
        change(
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":note,"mode":mode}),
        )
    };
    assert_eq!(execute(&owner, limit("hidden")).await, 200);
    assert!(rules(&guest).await.is_null());
    assert_eq!(execute(&owner, set(row_id, place, "동관")).await, 200);
    let failed = &rules(&owner).await[1]["runs"][0];
    assert_eq!(failed["failure"], "access");
    assert_eq!(count().await, n + 2);
    assert_eq!(execute(&owner, limit("inherit")).await, 200);
    let retry_add = request(db, retry(creator, failed)).await;
    assert_eq!(
        tokio::join!(send(&owner, &retry_add), send(&owner, &retry_add)),
        (200, 200)
    );
    assert_eq!(count().await, n + 3);
    assert_eq!(execute(&owner, retry(creator, failed)).await, 422);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"createProperty","kind":"date","name":"마감일"}))
        )
        .await,
        200
    );
    let day = page(&read(&owner, db).await, db)["properties"][4]["id"].clone();
    let schedule = |prop: &Value, minute: i32| {
        change(
            json!({"action":"saveAutomation","name":"기한","watchId":prop,"dueMinute":minute,"fieldId":note,"argument":"기한 도래"}),
        )
    };
    let mut both = create(&empty, &day);
    both["change"]["dueMinute"] = json!(0);
    for invalid in [
        schedule(place, 0),
        schedule(&day, -1),
        schedule(&day, 1440),
        schedule(&empty, 0),
        both,
    ] {
        assert_eq!(execute(&owner, invalid).await, 422);
    }
    let daily = schedule(&day, 0);
    assert_eq!(execute(&guest, daily).await, 200);
    let timer = &rules(&owner).await[2]["id"];
    let date = async |offset: i32| {
        sqlx::query_scalar::<_, String>("SELECT ((now() AT TIME ZONE 'Asia/Seoul')::date+$1)::text")
            .bind(offset)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let today = date(0).await;
    let runs = async || rules(&owner).await[2]["runs"].clone();
    for day_text in [date(-1).await, date(1).await] {
        assert_eq!(execute(&owner, set(row_id, &day, &day_text)).await, 200);
        tick(pool).await.unwrap();
        assert_eq!(runs().await, json!([]));
    }
    assert_eq!(execute(&owner, set(row_id, &day, &today)).await, 200);
    assert_eq!(runs().await, json!([]));
    assert_eq!(execute(&guest, transition(timer, "pause")).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(runs().await, json!([]));
    assert_eq!(execute(&guest, transition(timer, "resume")).await, 200);
    for (off, on) in [
        (
            "UPDATE services SET visible=false WHERE slug='naru-docs'",
            "UPDATE services SET visible=true WHERE slug='naru-docs'",
        ),
        (
            "UPDATE members SET suspended=true WHERE id IN (SELECT member_id FROM docs_automations WHERE due_minute IS NOT NULL)",
            "UPDATE members SET suspended=false",
        ),
        (
            "UPDATE member_file_shares SET role='view'",
            "UPDATE member_file_shares SET role='edit' WHERE grantee_member_id IN (SELECT member_id FROM docs_automations WHERE due_minute IS NOT NULL)",
        ),
        (
            "UPDATE drive_items SET trashed_at=now() WHERE kind='file'",
            "UPDATE drive_items SET trashed_at=NULL WHERE kind='file'",
        ),
    ] {
        sqlx::query(off).execute(pool).await.unwrap();
        tick(pool).await.unwrap();
        sqlx::query(on).execute(pool).await.unwrap();
        assert_eq!(runs().await, json!([]));
    }
    assert_eq!(execute(&owner, lock(true)).await, 200);
    let (a, b) = tokio::join!(tick(pool), tick(pool));
    a.unwrap();
    b.unwrap();
    let failed = &runs().await[0];
    assert_eq!(failed["failure"], "access");
    assert_eq!(failed["dueOn"], today);
    assert_eq!(runs().await.as_array().unwrap().len(), 1);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    assert_eq!(execute(&owner, retry(timer, failed)).await, 200);
    assert_eq!(
        page(&read(&owner, db).await, row)["values"][note.as_str().unwrap()],
        "기한 도래"
    );
    assert_eq!(execute(&owner, retry(timer, failed)).await, 422);
    // 같은 날의 날짜를 재입력해도 새 회차가 아니다.
    assert_eq!(
        execute(&owner, set(row_id, &day, &date(1).await)).await,
        200
    );
    assert_eq!(execute(&owner, set(row_id, &day, &today)).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(runs().await.as_array().unwrap().len(), 2);
    let item_id = page(&read(&owner, db).await, item)["rowId"].clone();
    assert_eq!(execute(&owner, set(&item_id, &day, &today)).await, 200);
    assert_eq!(execute(&owner, limit("readOnly")).await, 200);
    tick(pool).await.unwrap();
    let stale = &runs().await[0];
    assert_eq!(stale["failure"], "access");
    assert_eq!(execute(&owner, limit("inherit")).await, 200);
    assert_eq!(
        execute(&owner, set(&item_id, &day, &date(1).await)).await,
        200
    );
    assert_eq!(execute(&owner, retry(timer, stale)).await, 422);
    let worker_row = Uuid::new_v4();
    assert_eq!(execute(&owner, add(worker_row)).await, 200);
    let worker_id = page(&read(&owner, db).await, worker_row)["rowId"].clone();
    assert_eq!(execute(&owner, set(&worker_id, &day, &today)).await, 200);
    let count = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM docs_automation_runs WHERE due_on IS NOT NULL",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    };
    run_worker(pool, &root, count).await;
    assert_eq!(count().await, 4);
    // 자동 생성한 행에 들어간 날짜 기본값은 새 예약을 실행하지 않는다.
    assert_eq!(execute(&owner,change(json!({"action":"saveRowTemplate","templateId":tid,"name":"점검표","title":"안내","body":"","fields":[{"propertyId":day,"value":"{{date}}"}]}))).await,200);
    assert_eq!(execute(&guest, create(creator, place)).await, 200);
    assert_eq!(execute(&guest, transition(creator, "resume")).await, 200);
    assert_eq!(execute(&owner, set(row_id, place, "서관")).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(count().await, 4);
    // 소유자 규칙도 입력자의 권한 회수 후 제한 열에 대신 쓸 수 없다.
    let mut owner_rule = schedule(&day, 0);
    owner_rule["change"]["ruleId"] = timer.clone();
    assert_eq!(execute(&owner, owner_rule).await, 200);
    let restricted = Uuid::new_v4();
    assert_eq!(execute(&owner, add(restricted)).await, 200);
    let restricted_id = page(&read(&owner, db).await, restricted)["rowId"].clone();
    assert_eq!(
        execute(&guest, set(&restricted_id, &day, &today)).await,
        200
    );
    assert_eq!(execute(&owner, limit("hidden")).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(count().await, 5);
    assert!(page(&read(&owner, db).await, restricted)["values"][note.as_str().unwrap()].is_null());
    assert_eq!(execute(&owner, limit("inherit")).await, 200);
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
    assert_eq!(execute(&owner, transition(creator, "remove")).await, 200);
    assert_eq!(execute(&owner, delete()).await, 200);
    assert_eq!(execute(&owner, transition(timer, "remove")).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(count().await, 0);
    std::fs::remove_dir_all(root).unwrap();
}

pub(super) async fn run_worker(
    pool: &PgPool,
    root: &std::path::Path,
    count: impl AsyncFn() -> i64,
) {
    if let Ok(bin) = std::env::var("DOCS_TEST_WORKER_BIN") {
        let schema: String = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(pool)
            .await
            .unwrap();
        assert!(schema.starts_with("docs_test_"));
        let mut url = std::env::var("DATABASE_URL").unwrap();
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&format!("options=-csearch_path%3D{schema}"));
        let check = PgPool::connect(&url).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT current_schema()")
                .fetch_one(&check)
                .await
                .unwrap(),
            schema
        );
        check.close().await;
        let n = count().await;
        for _ in 0..2 {
            let mut worker = tokio::process::Command::new(&bin)
                .env("DATABASE_URL", &url)
                .env("NARU_STORAGE_ROOT", root)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            for _ in 0..50 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                if count().await == n + 1 {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            assert!(worker.try_wait().unwrap().is_none());
            worker.kill().await.unwrap();
            assert_eq!(count().await, n + 1);
        }
    } else {
        tick(pool).await.unwrap();
    }
}
