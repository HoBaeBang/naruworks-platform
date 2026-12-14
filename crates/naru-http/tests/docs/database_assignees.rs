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
    let [_, db, row, nested, leaf, second, _, _] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (code, result) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(code, 200);
        result
    };
    sqlx::query(
        "INSERT INTO member_settings(member_id,display_name) VALUES ($1,'제작팀'),($2,'진행팀')",
    )
    .bind(owner.member)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let outsider = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("UPDATE members SET google_name='진행팀' WHERE id=$1")
        .bind(other.member)
        .execute(pool)
        .await
        .unwrap();
    let original = read(&owner, db).await;
    let src = page(&original, db);
    let source = &src["sourceId"];

    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"baseSeq":current["headSeq"],"pageId":id,"blockId":current["blocks"][0]["blockId"],
            "changeId":Uuid::new_v4(),"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let check = async |user: &Client, id: Uuid, op: Value, code: u16| {
        let input = request(id, op).await;
        assert_eq!(send(user, &input).await, code);
    };
    let op = |change: Value| json!({"action":"database","sourceId":source,"change":change});
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let create = |kind: &str| op(json!({"action":"createProperty","kind":kind,"name":kind}));
    check(&owner, db, create("assignee"), 409).await;
    check(&owner, db, lock(false), 200).await;
    check(&owner, db, create("assignee"), 200).await;
    check(&owner, db, create("editedBy"), 200).await;
    let current = read(&owner, db).await;
    let property = &page(&current, db)["properties"][4]["id"];
    let editor = page(&current, db)["properties"][5]["id"].as_str().unwrap();
    let row_id = &page(&current, row)["rowId"];
    let other_row = &page(&current, second)["rowId"];
    let value = |data: &Value| page(data, row)["values"][property.as_str().unwrap()].clone();
    let search = async |who: &Client, id: Uuid, input: Value, status: u16| {
        let (code, items) = who
            .request(&app, &format!("{path}/pages/{id}/assignees"), Some(&input))
            .await;
        assert_eq!(code, status);
        let raw = items.to_string();
        for person in [&owner, &guest, &other, &outsider] {
            assert!(!raw.contains(&person.member.to_string()));
        }
        assert!(!raw.contains("role") && !raw.contains("limits") && !raw.contains('@'));
        items
    };
    let query = |name: Option<&str>| json!({"rowId":row_id,"propertyId":property,"name":name});
    let team = || query(Some("진행팀"));
    let clear = || op(json!({"action":"clearValue","propertyId":property,"rowId":row_id}));
    let set = |choice: &Value| {
        op(json!({"action":"setValue","propertyId":property,"rowId":row_id,"value":choice}))
    };
    let remove = || op(json!({"action":"deleteProperty","propertyId":property,"confirm":true}));
    let column = |mode: &str| {
        op(
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":property,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        op(json!({"action":"setRowAccess","memberId":guest.member,"rowId":row_id,"mode":mode}))
    };
    search(&other, db, team(), 403).await;
    search(&outsider, db, team(), 404).await;
    search(&owner, db, query(Some(" ")), 422).await;
    search(&owner, second, team(), 422).await;
    search(&owner, db, json!({"rowId":row_id,"propertyId":editor}), 422).await;
    assert!(
        search(&guest, db, query(Some("진행")), 200)
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
    let names = search(&owner, row, team(), 200).await;
    assert_eq!(names.as_array().unwrap().len(), 2);
    assert!(names[0]["label"] != names[1]["label"]);
    let myself = search(&guest, row, query(None), 200).await;
    let mine = &myself[0]["choice"];
    let manager = search(&guest, db, query(Some("제작팀")), 200).await;
    let assign_owner = &manager[0]["choice"];
    let alternate = names
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["choice"] != *mine)
        .unwrap();
    for bad in [
        json!(guest.member),
        json!("진행팀"),
        myself[0]["label"].clone(),
        json!(true),
    ] {
        check(&owner, db, set(&bad), 422).await;
    }
    let mut cross = set(mine);
    cross["change"]["rowId"] = other_row.clone();
    check(&owner, db, cross, 422).await;
    check(&owner, db, lock(true), 200).await;
    check(
        &owner,
        db,
        op(json!({"action":"setSharedStructure","editable":false})),
        200,
    )
    .await;
    let input = request(row, set(assign_owner)).await;
    assert_eq!(
        tokio::join!(send(&guest, &input), send(&guest, &input)),
        (200, 200)
    );
    let data = read(&owner, db).await;
    assert!(value(&data) == manager[0]["label"]);
    assert_eq!(page(&data, row)["values"][editor], "진행팀");
    let first = request(db, set(mine)).await;
    let next = request(row, set(&alternate["choice"])).await;
    assert!(matches!(
        tokio::join!(send(&owner, &first), send(&guest, &next)),
        (200, 409) | (409, 200)
    ));
    check(&owner, db, set(mine), 200).await;
    let assigned = read(&owner, row).await;
    assert!(value(&assigned) == myself[0]["label"]);
    let raw = assigned.to_string();
    assert!(!raw.contains(mine.as_str().unwrap()) && !raw.contains(&guest.member.to_string()));
    check(&owner, db, column("readOnly"), 200).await;
    search(&guest, db, team(), 403).await;
    assert_eq!(send(&guest, &input).await, 403);
    assert_eq!(
        search(&owner, db, team(), 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    check(&owner, db, restrict("hidden"), 200).await;
    assert_eq!(
        search(&owner, db, team(), 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    check(&owner, db, set(mine), 422).await;
    assert_eq!(value(&read(&owner, row).await), "지정 불가");
    let mut nested_add = create("assignee");
    nested_add["sourceId"] = page(&original, nested)["sourceId"].clone();
    check(&owner, nested, nested_add, 200).await;
    let branch = read(&owner, nested).await;
    let child = json!({"rowId":page(&branch,leaf)["rowId"],"propertyId":page(&branch,nested)["properties"][1]["id"],"name":"진행팀"});
    assert_eq!(
        search(&owner, nested, child.clone(), 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    check(&owner, db, restrict("readOnly"), 200).await;
    assert_eq!(
        search(&owner, nested, child, 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    check(&owner, db, column("hidden"), 200).await;
    for id in [db, row] {
        let raw = read(&guest, id).await.to_string();
        assert!(
            !raw.contains(property.as_str().unwrap())
                && !raw.contains(myself[0]["label"].as_str().unwrap())
        );
    }
    check(&owner, db, restrict("inherit"), 200).await;
    check(&owner, db, set(mine), 422).await;
    check(&owner, db, column("inherit"), 200).await;
    let release = request(db, set(mine)).await;
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&owner, &release).await, 422);
    assert_eq!(value(&read(&owner, db).await), "지정 불가");
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',false)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(send(&owner, &release).await, 422);
    sqlx::query("UPDATE member_file_shares SET download_allowed=true WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(send(&owner, &release).await, 422);
    let fresh = search(&owner, row, team(), 200).await;
    let person = fresh
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["label"] == myself[0]["label"])
        .unwrap();
    check(&owner, row, set(&person["choice"]), 200).await;
    for data in [true, false] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"사본"}),
            200,
        )
        .await;
        let snapshot = read(&owner, copy).await;
        let prop = &page(&snapshot, copy)["properties"][4];
        assert_eq!(prop["kind"], "assignee");
        let child = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy));
        assert_eq!(child.is_some(), data);
        if let Some(child) = child {
            let copied = &child["values"][prop["id"].as_str().unwrap()];
            assert!(
                copied.as_str().unwrap().starts_with("진행팀 · ") && *copied != person["label"]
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
    assert!(value(&saved) == person["label"]);
    let raw = saved.to_string();
    for sensitive in [
        guest.member.to_string(),
        other.member.to_string(),
        person["choice"].as_str().unwrap().to_owned(),
        "downloadAllowed".to_string(),
    ] {
        assert!(!raw.contains(&sensitive));
    }
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(value(&read(&owner, row).await), "지정 불가");
    check(&owner, row, set(&person["choice"]), 422).await;
    sqlx::query("UPDATE members SET suspended=false,withdrawn_at=now() WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(value(&read(&owner, row).await), "지정 불가");
    check(&owner, row, set(&person["choice"]), 422).await;
    check(&owner, db, lock(false), 200).await;
    check(
        &owner,
        row,
        json!({"action":"setPageState","id":row,"state":"locked"}),
        200,
    )
    .await;
    search(&owner, db, team(), 409).await;
    check(&owner, db, remove(), 409).await;
    check(
        &owner,
        row,
        json!({"action":"setPageState","id":row,"state":"active"}),
        200,
    )
    .await;
    check(&owner, row, clear(), 200).await;
    assert!(value(&read(&owner, db).await).is_null());
    check(&owner, db, remove(), 200).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    std::fs::remove_dir_all(root).unwrap();
}
