use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[test]
fn docs_page_reminder_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let sub = &api["paths"]["/api/v1/docs/documents/{id}/reminder"];
    for method in ["get", "put"] {
        for code in ["200", "401", "403", "404"] {
            assert!(sub[method]["responses"][code].is_object());
        }
    }
    assert!(sub["put"]["responses"]["409"].is_object());
    let schemas = &api["components"]["schemas"];

    assert!(sub["put"]["responses"]["422"].is_object());
    assert!(schemas["ReminderCommand"].is_object());
    for field in ["timeZone", "version", "at", "read", "due"] {
        assert!(schemas["PageReminder"]["properties"][field].is_object());
    }
    assert!(schemas["NoticeItem"]["properties"]["timeZone"].is_object());
}
fn set(r: &Value, local: &str, zone: &str) -> Value {
    json!({"action":"set","version":r["version"],"timeZone":zone,"local":local})
}
fn schedule(r: &Value) -> Value {
    set(r, "2099-07-01T09:15", "Asia/Seoul")
}
async fn arrive(pool: &PgPool, member: Uuid) {
    assert!(sqlx::query("UPDATE docs_page_reminders SET due_at=date_trunc('minute',now()) WHERE member_id=$1 AND due_at>now()").bind(member).execute(pool).await.unwrap().rows_affected()>0);
}
#[tokio::test]
async fn docs_page_reminder() {
    isolated_at(Some(20261218000009), verify).await;
}
async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    let other = Client::new(pool, &key, guest.member).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");

    let base = format!("{path}/reminder");
    let inbox = format!("{path}/notifications");
    let read = async |who: &Client| who.request(&app, &base, None).await;
    let save = async |who: &Client, cmd: &Value| who.send(&app, "PUT", &base, Some(cmd)).await;
    let list = async |who: &Client| {
        let (status, data) = who.request(&app, &inbox, None).await;
        assert_eq!(status, 200);
        data
    };
    let mark = async |who: &Client, id: &Value| {
        who.send(
            &app,
            "PUT",
            &format!("{inbox}/{}/read", id.as_str().unwrap()),
            Some(&json!({})),
        )
        .await
    };
    let archive = async || {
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
        serde_json::from_reader::<_, Value>(zip.by_name("document.json").unwrap()).unwrap()
    };

    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();

    let grant = async || {
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',true)").bind(file).bind(guest.member).execute(pool).await.unwrap()
    };
    grant().await;
    let old = archive().await;
    assert!(old.get("reminder").is_none());
    run_migrations(pool).await.unwrap();
    let first = read(&guest).await.1;
    assert!(first["at"].is_null() && first["version"].is_string());
    for (local, zone) in [
        ("2000-01-01T10:00", "UTC"),
        ("2099-02-29T09:00", "UTC"),
        ("2099-07-01T09:00", "Asia/Unknown"),
        ("2099-07-01T09:00Z", "UTC"),
        ("2035-03-11T02:30", "America/New_York"),
        ("2035-11-04T01:30", "America/New_York"),
    ] {
        assert_eq!(save(&guest, &set(&first, local, zone)).await.0, 422);
    }
    let cmd = schedule(&first);
    for key in ["memberId", "repeat", "email"] {
        let mut invalid = cmd.clone();
        invalid[key] = Value::Bool(true);
        assert_eq!(save(&guest, &invalid).await.0, 422);
    }
    assert_eq!(save(&owner, &cmd).await.0, 409);
    let (l, r) = tokio::join!(save(&guest, &cmd), save(&other, &cmd));
    assert_eq!((l.0, r.0), (StatusCode::OK, StatusCode::OK));
    let state = l.1;
    assert_eq!(state["at"], "2099-07-01T00:15:00Z");
    assert_eq!(state["version"], r.1["version"]);
    assert_eq!(list(&guest).await["unread"], 0);
    assert!(read(&owner).await.1["at"].is_null());
    let a = set(&state, "2099-07-01T10:00", "America/New_York");
    let b = set(&state, "2099-07-01T11:00", "America/New_York");
    let (left, right) = tokio::join!(save(&guest, &a), save(&other, &b));
    let mut codes = [left.0.as_u16(), right.0.as_u16()];
    codes.sort();
    assert_eq!(codes, [200, 409]);
    let current = read(&guest).await.1;
    assert!(matches!(
        current["at"].as_str(),
        Some("2099-07-01T14:00:00Z" | "2099-07-01T15:00:00Z")
    ));
    assert_eq!(save(&guest, &cmd).await.0, 409);
    let cancel = json!({"action":"cancel","version":current["version"]});
    for _ in 0..2 {
        assert_eq!(save(&guest, &cancel).await.0, 200);
    }
    assert_eq!(save(&guest, &a).await.0, 409);
    let saved = save(&guest, &schedule(&read(&guest).await.1)).await.1;
    assert_eq!(save(&guest, &cancel).await.0, 409);
    arrive(pool, guest.member).await;
    let notice = &saved["version"];
    for who in [&guest, &other] {
        assert_eq!(read(who).await.1["due"], true);
        let item = list(who).await;
        assert_eq!(item["unread"], 1);
        assert_eq!(item["items"].as_array().unwrap().len(), 1);
        assert_eq!(item["items"][0]["kind"], "reminder");
        assert_eq!(item["items"][0]["timeZone"], "Asia/Seoul");
        assert_eq!(item["items"][0]["id"], *notice);
        assert_eq!(item["items"][0].get("pageId"), Some(&Value::Null));
    }
    assert_eq!(mark(&owner, notice).await.0, 404);
    assert_eq!(list(&owner).await["unread"], 0);
    let (m, n) = tokio::join!(mark(&guest, notice), mark(&other, notice));
    assert_eq!((m.0, n.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(m.1.get("pageId"), Some(&Value::Null));
    assert_eq!(read(&guest).await.1["read"], true);
    assert_eq!(list(&other).await["unread"], 0);
    assert!(!docs_packages::pending(pool).await.unwrap().contains(&doc));
    let post = json!({"action":"create","text":"자료 검토","changeId":Uuid::new_v4()});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/threads"), Some(&post))
            .await
            .0,
        200
    );
    let zip = archive().await.to_string();
    for private in [
        "reminder",
        "Asia/Seoul",
        notice.as_str().unwrap(),
        &guest.member.to_string(),
    ] {
        assert!(!zip.contains(private));
    }
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&guest).await.0, 404);
    grant().await;
    assert_eq!(mark(&guest, notice).await.0, 404);
    assert_eq!(save(&guest, &cmd).await.0, 409);
    let renewed = read(&guest).await.1;
    assert!(renewed["at"].is_null());
    let new = schedule(&renewed);
    assert_eq!(save(&guest, &new).await.0, 200);
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&guest).await.0, 404);
    sqlx::query("UPDATE member_file_shares SET download_allowed=true WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(save(&guest, &new).await.0, 409);
    assert!(read(&guest).await.1["at"].is_null());
    std::fs::remove_dir_all(root).unwrap();
}

fn page(snapshot: &Value, id: Uuid) -> &Value {
    snapshot["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
}

#[tokio::test]
async fn docs_page_reminder_visibility() {
    isolated(visibility).await;
}

async fn visibility(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        doc,
        file,
        key,
        owner,
        guest,
        ..
    } = fixture;
    let app = router(pool, &key);
    let [folder, db, row, _, leaf, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");

    let base = |id: Uuid| format!("{path}/reminder?pageId={id}");
    let state = async |id: Uuid| guest.request(&app, &base(id), None).await;
    let create = async |id: Uuid| {
        let current = state(id).await;
        assert_eq!(current.0, 200);
        let r = guest
            .send(&app, "PUT", &base(id), Some(&schedule(&current.1)))
            .await;
        assert_eq!(r.0, 200);
        r.1["version"].clone()
    };
    let inbox = format!("{path}/notifications");
    let list = async || {
        let (status, items) = guest.request(&app, &inbox, None).await;
        assert_eq!(status, 200);
        items
    };
    let mark = async |id: &Value| {
        guest
            .send(
                &app,
                "PUT",
                &format!("{inbox}/{}/read", id.as_str().unwrap()),
                Some(&json!({})),
            )
            .await
            .0
    };
    let snap = async |id: Uuid| {
        owner
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await
            .1
    };
    let initial = snap(db).await;
    let source = &page(&initial, db)["sourceId"];
    let row_id = &page(&initial, row)["rowId"];
    let op = async |operation: Value| {
        let current = snap(db).await;
        let cmd = json!({"baseSeq":current["headSeq"],"pageId":db,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"operation":operation});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200
        );
    };
    let change =
        async |c: Value| op(json!({"action":"database","sourceId":source,"change":c})).await;
    let limit = async |mode: &str| {
        change(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
            .await
    };

    assert_eq!(state(Uuid::new_v4()).await.0, 404);
    let one = create(row).await;
    let two = create(leaf).await;
    assert_eq!(list().await["unread"], 0);
    limit("hidden").await;
    assert_eq!(state(row).await.0, 404);
    assert_eq!(state(leaf).await.0, 404);
    arrive(pool, guest.member).await;
    assert_eq!(list().await["unread"], 0);
    assert_eq!(mark(&one).await, 404);
    assert_eq!(mark(&two).await, 404);
    limit("readOnly").await;
    assert!(state(leaf).await.1["at"].is_null());
    assert_eq!(list().await["unread"], 0);
    let row_alert = create(row).await;
    let leaf_alert = create(leaf).await;
    limit("hidden").await;
    limit("inherit").await;
    assert_eq!(state(leaf).await.1["version"], leaf_alert);
    arrive(pool, guest.member).await;
    assert_eq!(list().await["unread"], 2);
    assert_eq!(mark(&leaf_alert).await, 200);
    assert_eq!(list().await["unread"], 1);
    let copy = Uuid::new_v4();
    op(json!({"action":"duplicatePage","id":copy,"title":"사본","includeData":true})).await;
    let copied = snap(copy).await;
    let copied_row = serde_json::from_value(
        copied["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy))
            .unwrap()["id"]
            .clone(),
    )
    .unwrap();

    assert!(state(copied_row).await.1["at"].is_null());
    let update = async |value: &str| {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(value)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap()
    };
    for value in ["archived", "trashed"] {
        update(value).await;
        assert_eq!(state(leaf).await.0, 404);
        assert_eq!(list().await["unread"], 0);
        assert_eq!(mark(&row_alert).await, 404);
        update("locked").await;
        assert_eq!(list().await["unread"], 1);
        create(leaf).await;
        update(value).await;
        arrive(pool, guest.member).await;
        update("active").await;
        assert!(state(leaf).await.1["at"].is_null());
        assert_eq!(list().await["unread"], 1);
    }
}
#[tokio::test]
async fn docs_page_reminder_access() {
    isolated(access).await;
}
async fn access(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        file,
        key,
        doc,
        ..
    } = fixture;
    let app = router(pool, &key);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let base = format!("{path}/reminder");
    let inbox = format!("{path}/notifications");
    let read = async |who: &Client| who.request(&app, &base, None).await;
    let save = async |who: &Client| {
        let cmd = schedule(&read(who).await.1);
        let res = who.send(&app, "PUT", &base, Some(&cmd)).await;
        assert_eq!(res.0, 200);
        res.1["version"].clone()
    };
    let share = async |client: &Client| {
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'edit',true)").bind(file).bind(client.member).execute(pool).await.unwrap();
    };
    share(&guest).await;
    for (id, hide, restore) in [
        (
            guest.member,
            "UPDATE members SET suspended=true WHERE id=$1",
            "UPDATE members SET suspended=false WHERE id=$1",
        ),
        (
            owner.member,
            "UPDATE members SET withdrawn_at=now() WHERE id=$1",
            "UPDATE members SET withdrawn_at=NULL WHERE id=$1",
        ),
        (
            file,
            "UPDATE drive_items SET trashed_at=now() WHERE id=$1",
            "UPDATE drive_items SET trashed_at=NULL WHERE id=$1",
        ),
        (
            doc,
            "UPDATE services SET visible=false WHERE slug='naru-docs' AND $1::uuid IS NOT NULL",
            "UPDATE services SET visible=true WHERE slug='naru-docs' AND $1::uuid IS NOT NULL",
        ),
    ] {
        let id_before = save(&guest).await;
        sqlx::query(hide).bind(id).execute(pool).await.unwrap();
        arrive(pool, guest.member).await;
        assert_ne!(read(&guest).await.0, 200);
        assert_ne!(guest.request(&app, &inbox, None).await.0, 200);
        sqlx::query(restore).bind(id).execute(pool).await.unwrap();
        let after = read(&guest).await;
        assert_eq!(after.0, 200);
        assert!(after.1["at"].is_null());
        assert_ne!(after.1["version"], id_before);
        assert_eq!(guest.request(&app, &inbox, None).await.1["unread"], 0);
    }
    for retained in [false, true] {
        let client = Client::new(pool, &key, Uuid::new_v4()).await;
        share(&client).await;
        if retained {
            sqlx::query("INSERT INTO admin_audit_logs(actor_id,action,target_type,target_id,request_id) VALUES($1,'member_suspend','member',$2,'정리 시험')").bind(client.member).bind(guest.member).execute(pool).await.unwrap();
        }
        save(&client).await;
        arrive(pool, client.member).await;
        assert_eq!(client.request(&app, &inbox, None).await.1["unread"], 1);
        sqlx::query("UPDATE members SET withdrawn_at=now()-interval '40 days' WHERE id=$1")
            .bind(client.member)
            .execute(pool)
            .await
            .unwrap();
        naru_adapters::persistence::expiry::sweep(pool, chrono::Utc::now())
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, bool>("SELECT purged_at IS NOT NULL FROM members WHERE id=$1")
                .bind(client.member)
                .fetch_optional(pool)
                .await
                .unwrap(),
            retained.then_some(true)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM docs_page_reminders WHERE member_id=$1"
            )
            .bind(client.member)
            .fetch_one(pool)
            .await
            .unwrap(),
            0
        );
    }
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&guest).await.0, 401);
}
