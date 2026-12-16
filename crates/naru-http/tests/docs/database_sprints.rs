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
    let [_, db, row, inner, leaf, second, ..] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (status, data) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let before = read(&owner, db).await;
    run_migrations(pool).await.unwrap();
    assert_eq!(before["pages"], read(&owner, db).await["pages"]);
    let source = &page(&before, db)["sourceId"];
    let a = &page(&before, row)["rowId"];
    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"pageId":id,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let execute = async |user: &Client, op: Value| send(user, &request(db, op).await).await;
    let b = &page(&before, second)["rowId"];
    let save = |id: &Value, name: &str, from: &str, to: &str| {
        change(json!({"action":"saveSprint","sprintId":id,"name":name,"startsOn":from,"endsOn":to}))
    };
    let create = |name: &str| save(&Value::Null, name, "2028-02-29", "2028-03-12");
    let transition = |id: &Value, action: &str| {
        change(json!({"action":"changeSprint","sprintId":id,"transition":action}))
    };
    let assign = |row: &Value, id: &Value| {
        change(json!({"action":"assignSprint","rowId":row,"sprintId":id}))
    };
    let lock = |locked: bool| change(json!({"action":"setStructureLock","locked":locked}));
    assert_eq!(execute(&owner, create("봄")).await, 409);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    assert_eq!(execute(&reader, create("봄")).await, 403);
    assert_eq!(send(&owner, &request(inner, create("봄")).await).await, 403);
    for (name, start, end) in [
        ("봄", "2027-02-29", "2027-03-06"),
        ("봄", "2028-03-02", "2028-03-01"),
        ("  ", "2028-01-01", "2028-01-07"),
    ] {
        assert_eq!(
            execute(&owner, save(&Value::Null, name, start, end)).await,
            422
        );
    }
    let first = request(db, create("봄")).await;
    assert_eq!(send(&owner, &first).await, 200);
    assert_eq!(send(&owner, &first).await, 200);
    assert_eq!(execute(&owner, create("봄")).await, 409);
    assert_eq!(
        execute(
            &owner,
            save(&Value::Null, "여름", "2028-04-02", "2028-04-12")
        )
        .await,
        200
    );
    let initial = read(&guest, db).await;
    let list = page(&initial, db)["sprints"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    let spring = &list[0]["id"];
    let summer = &list[1]["id"];
    assert_eq!(list[0]["startsOn"], "2028-02-29");
    assert_eq!(execute(&owner, transition(spring, "finish")).await, 422);
    let start = request(db, transition(spring, "start")).await;
    let race = request(db, transition(summer, "start")).await;
    assert_eq!(send(&owner, &start).await, 200);
    assert_eq!(send(&owner, &race).await, 409);
    assert_eq!(execute(&owner, transition(summer, "start")).await, 422);
    assert_eq!(execute(&owner, transition(spring, "delete")).await, 422);
    assert_eq!(
        execute(&owner, save(spring, "봄 전시", "2028-02-27", "2028-03-15")).await,
        200
    );
    assert_eq!(
        execute(&guest, assign(&page(&before, leaf)["rowId"], spring)).await,
        403
    );
    assert_eq!(
        execute(&guest, assign(a, &json!(Uuid::new_v4()))).await,
        422
    );
    let structure =
        |editable: bool| change(json!({"action":"setSharedStructure","editable":editable}));
    assert_eq!(execute(&owner, structure(false)).await, 200);
    assert_eq!(execute(&guest, create("구조 변경")).await, 403);
    assert_eq!(execute(&guest, transition(spring, "finish")).await, 403);
    assert_eq!(execute(&guest, assign(b, summer)).await, 200);
    assert_eq!(execute(&guest, assign(b, &Value::Null)).await, 200);
    assert_eq!(execute(&owner, structure(true)).await, 200);
    let enter = request(db, assign(a, spring)).await;
    assert_eq!(send(&guest, &enter).await, 200);
    assert_eq!(send(&guest, &enter).await, 200);
    assert_eq!(execute(&owner, lock(true)).await, 200);
    assert_eq!(send(&guest, &enter).await, 409);
    assert_eq!(execute(&owner, assign(a, summer)).await, 409);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    for state in ["locked", "active"] {
        assert_eq!(
            send(
                &owner,
                &request(row, json!({"action":"setPageState","id":row,"state":state})).await
            )
            .await,
            200
        );
        if state == "locked" {
            assert_eq!(execute(&owner, assign(a, summer)).await, 409);
            assert_eq!(send(&guest, &enter).await, 409);
        }
    }

    // 동명이인 두 명 중 실제 회원에게만 표시한다. 다른 표와 문서 첫 페이지에서도 같은 행을 찾는다.
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"createProperty","name":"담당","kind":"assignee"}))
        )
        .await,
        200
    );
    let current = read(&owner, db).await;
    let property = &page(&current, db)["properties"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"];
    let (_, choices) = guest
        .request(
            &app,
            &format!("{path}/pages/{db}/assignees"),
            Some(&json!({"rowId":a,"propertyId":property})),
        )
        .await;
    let choice = &choices[0]["choice"];
    assert!(choice.is_string());
    assert_eq!(
        execute(
            &guest,
            change(json!({"action":"setValue","propertyId":property,"rowId":a,"value":choice}))
        )
        .await,
        200
    );
    let mine = async |user: &Client| {
        let (_, data) = user.request(&app, &path, None).await;
        assert!(!data.to_string().contains(&guest.member.to_string()));
        assert!(!data.to_string().contains(choice.as_str().unwrap()));
        data["pages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["myTask"] == true)
            .count()
    };
    assert_eq!(mine(&guest).await, 1);
    assert_eq!(mine(&owner).await, 0);
    assert_eq!(page(&read(&guest, inner).await, row)["myTask"], true);
    assert_eq!(page(&read(&reader, db).await, row)["sprintId"], *spring);
    for mode in ["hidden", "readOnly", "inherit"] {
        assert_eq!(execute(&owner,change(json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":property,"mode":mode}))).await,200);
        assert_eq!(mine(&guest).await, usize::from(mode != "hidden"));
    }
    assert_eq!(execute(&owner, transition(spring, "finish")).await, 200);
    assert_eq!(send(&owner, &start).await, 200);
    assert_eq!(
        page(&read(&guest, db).await, db)["sprints"][0]["state"],
        "closed"
    );
    assert_eq!(execute(&guest, assign(b, spring)).await, 422);
    assert_eq!(execute(&owner, create("가을")).await, 200);
    assert_eq!(execute(&owner, transition(spring, "delete")).await, 422);
    assert_eq!(
        execute(
            &owner,
            save(spring, "종료 수정", "2028-02-01", "2028-02-28")
        )
        .await,
        422
    );
    for mode in ["hidden", "readOnly", "inherit"] {
        assert_eq!(
            execute(
                &owner,
                change(
                    json!({"action":"setRowAccess","memberId":guest.member,"rowId":a,"mode":mode})
                )
            )
            .await,
            200
        );
        if mode == "inherit" {
            continue;
        }
        if mode == "hidden" {
            let data = read(&guest, db).await;
            assert!(!data.to_string().contains("sprintId"));
            assert!(!data.to_string().contains(a.as_str().unwrap()));
            assert_eq!(mine(&guest).await, 0);
        }
        assert_eq!(execute(&guest, transition(spring, "delete")).await, 403);
        assert_eq!(execute(&guest, assign(a, summer)).await, 403);
        assert_eq!(send(&guest, &enter).await, 403);
    }
    // 화면에서 보이지 않는 배정도 삭제를 막아야 한다.
    for state in ["archived", "trashed"] {
        let hide = request(row, json!({"action":"setPageState","id":row,"state":state})).await;
        assert_eq!(send(&owner, &hide).await, 200);
        assert_eq!(mine(&guest).await, 0);
        assert!(!read(&owner, db).await.to_string().contains("sprintId"));
        assert_eq!(execute(&owner, transition(spring, "delete")).await, 422);
        let (_, root) = owner.request(&app, &path, None).await;
        let restore = json!({"changeId":Uuid::new_v4(),"baseSeq":root["headSeq"],"blockId":root["blocks"][0]["blockId"],
            "operation":{"action":"setPageState","id":row,"state":"active"}});
        assert_eq!(send(&owner, &restore).await, 200);
        assert_eq!(page(&read(&guest, db).await, row)["sprintId"], *spring);
    }
    assert_eq!(execute(&guest, assign(a, summer)).await, 200);
    assert_eq!(send(&guest, &enter).await, 200);
    assert_eq!(page(&read(&guest, db).await, row)["sprintId"], *summer);
    let deleted = request(db, transition(spring, "delete")).await;
    assert_eq!(send(&owner, &deleted).await, 200);
    assert_eq!(send(&owner, &deleted).await, 200);
    assert_eq!(execute(&guest, assign(a, &Value::Null)).await, 200);
    assert!(page(&read(&guest, db).await, row)["sprintId"].is_null());
    assert_eq!(execute(&guest, assign(a, summer)).await, 200);
    assert_eq!(execute(&owner, transition(summer, "start")).await, 200);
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
        let now = read(&guest, copy).await;
        let sprints = &page(&now, copy)["sprints"];
        if !data {
            assert!(sprints.is_null());
            continue;
        }
        let copy_id = &sprints
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["state"] == "active")
            .unwrap()["id"];
        assert_ne!(copy_id, summer);
        let assigned = now["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy) && p["sprintId"] == *copy_id)
            .unwrap();
        assert_eq!(assigned["myTask"], true);
        assert_eq!(execute(&guest, assign(b, copy_id)).await, 422);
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
    assert_eq!(page(&saved, row)["sprintId"], *summer);
    assert_eq!(
        page(&saved, db)["sprints"],
        page(&read(&owner, db).await, db)["sprints"]
    );
    for private in [
        "myTask",
        &guest.member.to_string(),
        choice.as_str().unwrap(),
    ] {
        assert!(!saved.to_string().contains(private));
    }
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"deleteProperty","propertyId":property,"confirm":true}))
        )
        .await,
        200
    );
    assert_eq!(mine(&guest).await, 1); // 사본만 남는다.
    assert_eq!(page(&read(&guest, db).await, row)["sprintId"], *summer);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &enter).await, 200);
    sqlx::query("DELETE FROM docs_rows WHERE document_id=$1 AND page_id=$2")
        .bind(doc)
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(execute(&owner, transition(summer, "finish")).await, 200);
    assert_eq!(execute(&owner, transition(summer, "delete")).await, 200);
    std::fs::remove_dir_all(root).unwrap();
}
