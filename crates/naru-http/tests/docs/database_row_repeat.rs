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
    let [_, db, _, inner, ..] = database_copy::seed(pool, doc).await;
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
    let save = |id: &Value, title: &str, fields: Value| {
        change(
            json!({"action":"saveRowTemplate","templateId":id,"name":"점검","title":title,"body":"현장 {{date}}\n기록 {{time}}","fields":fields}),
        )
    };

    assert_eq!(execute(&owner, lock(false)).await, 200);
    let field = &page(&before, db)["properties"][0]["id"];
    let values = json!([{"propertyId":field,"value":"예약 {{time}}"}]);
    assert_eq!(
        execute(&owner, save(&Value::Null, "점검 {{date}}", values.clone())).await,
        200
    );
    let original = read(&owner, db).await;
    let id = &page(&original, db)["rowTemplates"][0]["id"];
    run_migrations(pool).await.unwrap();
    assert_eq!(original["pages"], read(&owner, db).await["pages"]);
    let set = |frequency: &str, day: i32, minute: i32| {
        change(
            json!({"action":"setRowRepeat","templateId":id,"frequency":frequency,"day":day,"minute":minute}),
        )
    };
    let daily = || set("daily", 0, 550);
    let update = |transition: &str| {
        change(json!({"action":"changeRowRepeat","templateId":id,"transition":transition}))
    };
    let state =
        async |user: &Client| page(&read(user, db).await, db)["rowTemplates"][0]["repeat"].clone();
    let due = async || {
        let result = sqlx::query(
            "UPDATE docs_row_repeats SET next_at=now()-interval '97 days' WHERE state='active'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(result.rows_affected(), 1);
    };
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_rows")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(send(&guest, &request(inner, daily()).await).await, 403);
    assert_eq!(execute(&reader, daily()).await, 403);
    for bad in [
        set("daily", 1, 540),
        set("weekly", 0, 540),
        set("monthly", 32, 540),
        set("daily", 0, 1440),
        set("custom", 0, 0),
        update("retry"),
    ] {
        assert_eq!(execute(&owner, bad).await, 422);
    }
    let first = request(db, daily()).await;
    let race = request(db, set("weekly", 7, 540)).await;
    let (a, b) = tokio::join!(send(&guest, &first), send(&guest, &first));
    assert_eq!((a, b), (200, 200));
    assert_eq!(send(&owner, &race).await, 409);
    assert_eq!(state(&guest).await["mine"], true);
    assert_eq!(state(&owner).await["mine"], false);
    assert!(state(&reader).await.is_null());
    assert_eq!(execute(&guest, update("pause")).await, 200);
    assert!(state(&guest).await["nextAt"].is_null());
    assert_eq!(execute(&guest, update("resume")).await, 200);
    assert_eq!(execute(&guest, set("monthly", 31, 370)).await, 200);
    assert!(
        state(&guest).await["nextAt"]
            .as_str()
            .unwrap()
            .ends_with("06:10")
    );
    let prev = count().await;
    due().await;
    let mut locked = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM docs_documents WHERE id=$1 FOR UPDATE")
        .bind(doc)
        .execute(&mut *locked)
        .await
        .unwrap();
    tick(pool).await.unwrap();
    assert_eq!(count().await, prev);
    locked.rollback().await.unwrap();
    let (a, b) = tokio::join!(tick(pool), tick(pool));
    a.unwrap();
    b.unwrap();
    tick(pool).await.unwrap();
    assert_eq!(count().await, prev + 1);
    let created = read(&owner, db).await;
    let row = created["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"].as_str().is_some_and(|s| s.starts_with("점검 ")))
        .unwrap();
    let row_id = Uuid::parse_str(row["id"].as_str().unwrap()).unwrap();
    let data = read(&owner, row_id).await;
    let stamp = state(&guest).await;
    let time = stamp["lastAt"].as_str().unwrap();
    assert_eq!(row["title"], format!("점검 {}", &time[..10]));
    assert_eq!(
        row["values"][field.as_str().unwrap()],
        format!("예약 {}", &time[11..])
    );
    assert_eq!(data["blocks"][1]["text"], format!("기록 {}", &time[11..]));
    assert!(stamp["nextAt"].as_str().unwrap() > time);
    assert!(!stamp.to_string().contains(&guest.member.to_string()));

    // 실패한 회차에서는 문서·행·승인 순번을 건드리지 않고 예약 상태만 기록한다.
    let failed = async || {
        let before: i64 = sqlx::query_scalar("SELECT head_seq FROM docs_documents")
            .fetch_one(pool)
            .await
            .unwrap();
        let n = count().await;
        tick(pool).await.unwrap();
        tick(pool).await.unwrap();
        assert_eq!(count().await, n);
        assert_eq!(
            before,
            sqlx::query_scalar::<_, i64>("SELECT head_seq FROM docs_documents")
                .fetch_one(pool)
                .await
                .unwrap()
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT state FROM docs_row_repeats")
                .fetch_one(pool)
                .await
                .unwrap(),
            "failed"
        );
    };
    for (block, restore) in [
        (
            "UPDATE services SET visible=false WHERE slug='naru-docs'",
            "UPDATE services SET visible=true WHERE slug='naru-docs'",
        ),
        (
            "UPDATE members SET suspended=true WHERE id IN (SELECT member_id FROM docs_row_repeats)",
            "UPDATE members SET suspended=false",
        ),
        (
            "UPDATE members SET withdrawn_at=now() WHERE id IN (SELECT member_id FROM docs_row_repeats)",
            "UPDATE members SET withdrawn_at=NULL",
        ),
        (
            "UPDATE members SET suspended=true WHERE id IN (SELECT owner_id FROM drive_items)",
            "UPDATE members SET suspended=false",
        ),
        (
            "UPDATE member_file_shares SET role='view'",
            "UPDATE member_file_shares SET role='edit' WHERE grantee_member_id IN (SELECT member_id FROM docs_row_repeats)",
        ),
        (
            "UPDATE docs_databases SET shared_structure_editable=false",
            "UPDATE docs_databases SET shared_structure_editable=true",
        ),
        (
            "UPDATE docs_databases SET structure_locked=true",
            "UPDATE docs_databases SET structure_locked=false",
        ),
        (
            "UPDATE drive_items SET trashed_at=now()",
            "UPDATE drive_items SET trashed_at=NULL",
        ),
        (
            "UPDATE docs_pages SET state='archived' WHERE parent_id IS NULL",
            "UPDATE docs_pages SET state='active' WHERE parent_id IS NULL",
        ),
        (
            "UPDATE docs_pages SET state='locked' WHERE parent_id IS NULL",
            "UPDATE docs_pages SET state='active' WHERE parent_id IS NULL",
        ),
        (
            "UPDATE docs_pages SET state='trashed' WHERE parent_id IS NULL",
            "UPDATE docs_pages SET state='active' WHERE parent_id IS NULL",
        ),
        (
            "ALTER TABLE docs_property_values ADD CONSTRAINT reject_repeat CHECK(false) NOT VALID",
            "ALTER TABLE docs_property_values DROP CONSTRAINT reject_repeat",
        ),
    ] {
        due().await;
        sqlx::query(block).execute(pool).await.unwrap();
        failed().await;
        sqlx::query(restore).execute(pool).await.unwrap();
        assert_eq!(
            state(&owner).await["failure"],
            if block.starts_with("ALTER") {
                "save"
            } else {
                "access"
            }
        );
        let retry = request(db, update("retry")).await;
        assert_eq!(send(&owner, &retry).await, 200);
        assert_eq!(send(&owner, &retry).await, 200);
    }
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name,trashed_at) VALUES ($1,$2,'folder','상위 폴더',now())")
        .bind(folder).bind(owner.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$2 WHERE id=$1")
        .bind(file)
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    failed().await;
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(execute(&guest, update("retry")).await, 200);
    for mode in ["hidden", "readOnly"] {
        let limit = |mode: &str| {
            change(
                json!({"action":"setRowAccess","memberId":guest.member,"rowId":row["rowId"],"mode":mode}),
            )
        };
        assert_eq!(execute(&owner, limit(mode)).await, 200);
        assert!(state(&guest).await.is_null());
        failed().await;
        assert_eq!(execute(&guest, update("retry")).await, 403);
        assert_eq!(execute(&owner, limit("inherit")).await, 200);
        assert_eq!(execute(&guest, update("retry")).await, 200);
        let restrict = |mode: &str| {
            change(
                json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":field,"mode":mode}),
            )
        };
        assert_eq!(execute(&owner, restrict(mode)).await, 200);
        assert!(state(&guest).await.is_null());
        failed().await;
        assert_eq!(execute(&guest, update("retry")).await, 403);
        assert_eq!(execute(&owner, restrict("inherit")).await, 200);
        assert_eq!(execute(&guest, update("retry")).await, 200);
    }
    let rows = count().await;
    tick(pool).await.unwrap();
    assert_eq!(count().await, rows + 1);
    assert_eq!(state(&guest).await["state"], "active");
    due().await;
    assert_eq!(execute(&owner, save(id, "새 제목", values)).await, 200);
    tick(pool).await.unwrap();
    assert_eq!(count().await, rows + 1);
    assert_eq!(state(&owner).await["state"], "paused");
    assert_eq!(execute(&owner, update("resume")).await, 200);
    assert_eq!(execute(&guest, update("remove")).await, 403);
    assert_eq!(execute(&guest, daily()).await, 403);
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
        let template = &page(&now, copy)["rowTemplates"][0];
        assert!(template["id"].is_string());
        assert!(template["repeat"].is_null());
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

    assert!(page(&saved, db)["rowTemplates"][0]["repeat"].is_null());
    let remove = request(db, update("remove")).await;
    assert_eq!(send(&owner, &remove).await, 200);
    assert_eq!(send(&owner, &remove).await, 200);
    assert!(state(&owner).await.is_null());
    assert_eq!(execute(&guest, daily()).await, 200);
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
        due().await;
        for _ in 0..2 {
            let mut worker = tokio::process::Command::new(&bin)
                .env("DATABASE_URL", &url)
                .env("NARU_STORAGE_ROOT", &root)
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
    }
    due().await;
    sqlx::query("DELETE FROM member_file_shares WHERE grantee_member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    failed().await;
    let n = count().await;
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"deleteRowTemplate","templateId":id}))
        )
        .await,
        200
    );
    tick(pool).await.unwrap();
    assert_eq!(count().await, n);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_row_repeats")
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
    std::fs::remove_dir_all(root).unwrap();
}
