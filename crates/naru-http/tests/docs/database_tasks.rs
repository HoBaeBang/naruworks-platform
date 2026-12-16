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
    let link = |from: &Value, to: &Value, kind: &str, date: &Value, active: bool| {
        change(
            json!({"action":"setTaskLink","rowId":from,"relatedId":to,"kind":kind,"dateBy":date,"active":active}),
        )
    };
    let parent =
        |from: &Value, to: &Value, active: bool| link(from, to, "parent", &Value::Null, active);
    assert_eq!(execute(&owner, parent(b, a, true)).await, 403);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"setStructureLock","locked":false}))
        )
        .await,
        200
    );
    assert_eq!(execute(&reader, parent(b, a, true)).await, 403);
    assert_eq!(execute(&owner, parent(b, b, true)).await, 422);
    assert_eq!(
        execute(&owner, parent(b, &page(&before, leaf)["rowId"], true)).await,
        403
    );
    assert_eq!(
        send(&guest, &request(inner, parent(b, a, true)).await).await,
        403
    );
    let entered = request(second, parent(b, a, true)).await;
    let stale = request(db, parent(a, b, true)).await;
    assert_eq!(send(&guest, &entered).await, 200);
    assert_eq!(send(&owner, &stale).await, 409);
    assert_eq!(execute(&owner, parent(b, a, true)).await, 422);
    assert_eq!(execute(&owner, parent(a, b, true)).await, 422);
    assert_eq!(execute(&owner, parent(b, a, false)).await, 200);
    assert_eq!(send(&guest, &entered).await, 200);
    assert!(page(&read(&guest, db).await, second)["taskLinks"].is_null());
    assert_eq!(execute(&owner, parent(b, a, true)).await, 200);
    let third = Uuid::new_v4();
    let fourth = Uuid::new_v4();
    for (id, title) in [(third, "인쇄"), (fourth, "설치")] {
        assert_eq!(
            execute(
                &owner,
                json!({"action":"createRow","id":id,"sourceId":source,"title":title})
            )
            .await,
            200
        );
    }
    for (kind, name) in [("date", "마감"), ("dateRange", "작업 기간")] {
        assert_eq!(
            execute(
                &owner,
                change(json!({"action":"createProperty","kind":kind,"name":name}))
            )
            .await,
            200
        );
    }
    let snapshot = read(&owner, db).await;
    let c = &page(&snapshot, third)["rowId"];
    let d = &page(&snapshot, fourth)["rowId"];
    let props = page(&snapshot, db)["properties"].as_array().unwrap();
    let field = |kind: &str| &props.iter().find(|p| p["kind"] == kind).unwrap()["id"];
    let range = field("dateRange");
    let day = field("date");
    let set = |row: &Value, prop: &Value, text: &str| {
        change(json!({"action":"setValue","rowId":row,"propertyId":prop,"value":text}))
    };
    let precedes =
        |from: &Value, to: &Value, active: bool| link(to, from, "predecessor", range, active);
    let dates = async || {
        let now = read(&owner, db).await;
        [row, second, third, fourth]
            .map(|id| page(&now, id)["values"][range.as_str().unwrap()].clone())
    };
    assert_eq!(execute(&owner, parent(b, c, true)).await, 422);
    assert_eq!(execute(&owner, parent(c, b, true)).await, 200);
    assert_eq!(execute(&owner, parent(a, c, true)).await, 422);
    assert_eq!(
        execute(&owner, link(b, a, "predecessor", field("text"), true)).await,
        422
    );
    assert_eq!(
        execute(&owner, link(b, a, "parent", range, true)).await,
        422
    );
    assert_eq!(
        execute(&guest, link(d, a, "predecessor", day, true)).await,
        200
    );
    assert_eq!(execute(&owner, set(d, day, "2027-12-31")).await, 200);
    assert_eq!(execute(&owner, set(a, day, "2027-12-31")).await, 200);
    assert_eq!(
        page(&read(&guest, fourth).await, fourth)["values"][day.as_str().unwrap()],
        "2028-01-01"
    );
    for (id, value) in [
        (a, "2028-02-26/2028-02-27"),
        (b, "2028-02-26/2028-02-28"),
        (c, "2028-02-29/2028-03-03"),
        (d, "2028-02-01/2028-02-01"),
    ] {
        assert_eq!(execute(&owner, set(id, range, value)).await, 200);
    }
    // 연결 생성 직후 일정 전파가 실패해도 연결과 승인 순번을 남기지 않는다.
    assert_eq!(
        execute(&owner, set(a, range, "9999-12-31/9999-12-31")).await,
        200
    );
    let denied = read(&owner, db).await;
    assert_eq!(execute(&guest, precedes(a, b, true)).await, 422);
    let latest = read(&owner, db).await;
    assert_eq!(latest["headSeq"], denied["headSeq"]);
    assert_eq!(latest["pages"], denied["pages"]);
    assert_eq!(
        execute(&owner, set(a, range, "2028-02-26/2028-02-27")).await,
        200
    );
    for active in [true, false] {
        assert_eq!(
            execute(&guest, link(b, a, "predecessor", &Value::Null, active)).await,
            200
        );
        assert_eq!(dates().await[1], "2028-02-26/2028-02-28");
    }
    // 두 갈래가 다시 합쳐지고, 선행 하나는 처음부터 여유가 있다.
    for (from, to) in [(a, b), (a, c), (b, d), (c, d)] {
        assert_eq!(execute(&guest, precedes(from, to, true)).await, 200);
    }
    assert_eq!(
        dates().await,
        [
            "2028-02-26/2028-02-27",
            "2028-02-28/2028-03-01",
            "2028-02-29/2028-03-03",
            "2028-03-04/2028-03-04"
        ]
    );
    assert_eq!(execute(&guest, precedes(d, a, true)).await, 422);
    assert_eq!(
        execute(&guest, link(a, d, "predecessor", &Value::Null, true)).await,
        422
    );
    assert_eq!(execute(&guest, precedes(b, d, true)).await, 422);
    assert_eq!(
        execute(&guest, set(d, range, "2028-02-27/2028-02-29")).await,
        422
    );
    let shift = request(db, set(a, range, "2028-03-01/2028-03-02")).await;
    assert_eq!(send(&guest, &shift).await, 200);
    assert_eq!(send(&guest, &shift).await, 200);
    let expected = dates().await;
    assert_eq!(
        expected,
        [
            "2028-03-01/2028-03-02",
            "2028-03-03/2028-03-05",
            "2028-03-03/2028-03-06",
            "2028-03-07/2028-03-07"
        ]
    );
    assert_eq!(
        execute(&owner, set(a, range, "9999-12-28/9999-12-28")).await,
        422
    );
    assert_eq!(dates().await, expected);
    let later = set(a, range, "2028-03-09/2028-03-09");
    for state in ["locked", "active"] {
        assert_eq!(
            send(
                &owner,
                &request(
                    fourth,
                    json!({"action":"setPageState","id":fourth,"state":state})
                )
                .await
            )
            .await,
            200
        );
        if state == "locked" {
            assert_eq!(execute(&owner, later.clone()).await, 403);
            assert_eq!(send(&guest, &shift).await, 403);
        }
    }
    // 비활성 행의 연결을 가리고 복원 전에는 원본 일정도 부분 변경하지 않는다.
    for state in ["archived", "trashed"] {
        let hide = request(
            fourth,
            json!({"action":"setPageState","id":fourth,"state":state}),
        )
        .await;
        assert_eq!(send(&owner, &hide).await, 200);
        assert!(
            !read(&owner, db)
                .await
                .to_string()
                .contains(d.as_str().unwrap())
        );
        assert_eq!(execute(&owner, later.clone()).await, 403);
        let (_, root) = owner.request(&app, &path, None).await;
        let restore = json!({"changeId":Uuid::new_v4(),"baseSeq":root["headSeq"],"blockId":root["blocks"][0]["blockId"],
            "operation":{"action":"setPageState","id":fourth,"state":"active"}});
        assert_eq!(send(&owner, &restore).await, 200);
        assert_eq!(dates().await, expected);
        assert_eq!(
            page(&read(&owner, db).await, fourth)["taskLinks"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }
    for row_limit in [true, false] {
        for mode in ["hidden", "readOnly", "inherit"] {
            let op = if row_limit {
                json!({"action":"setRowAccess","memberId":guest.member,"rowId":d,"mode":mode})
            } else {
                json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":range,"mode":mode})
            };
            assert_eq!(execute(&owner, change(op)).await, 200);
            if mode == "inherit" {
                continue;
            }
            let now = read(&guest, db).await;
            if mode == "hidden" {
                let secret = if row_limit { d } else { range };
                assert!(!now.to_string().contains(secret.as_str().unwrap()));
            }
            assert_eq!(execute(&guest, later.clone()).await, 403);
            assert_eq!(send(&guest, &shift).await, 403);
            assert_eq!(execute(&guest, precedes(c, d, false)).await, 403);
            assert_eq!(dates().await, expected);
        }
    }
    for data in [false, true] {
        let copy = Uuid::new_v4();
        assert_eq!(
            execute(
                &owner,
                json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"작업 사본"})
            )
            .await,
            200
        );
        let now = read(&owner, copy).await;
        let copy_page = page(&now, copy);
        let copied: Vec<_> = now["pages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["parentId"] == json!(copy))
            .collect();
        if !data {
            assert!(copied.is_empty());
            continue;
        }
        let links: Vec<_> = copied
            .iter()
            .filter_map(|p| p["taskLinks"].as_array())
            .flatten()
            .collect();
        assert_eq!(links.len(), 7);
        for edge in links {
            assert!(copied.iter().any(|p| p["rowId"] == edge["relatedId"]));
            if !edge["dateBy"].is_null() {
                assert!(
                    copy_page["properties"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p["id"] == edge["dateBy"])
                )
            }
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
    assert_eq!(
        page(&saved, fourth)["taskLinks"],
        page(&read(&owner, db).await, fourth)["taskLinks"]
    );
    assert_eq!(execute(&owner, precedes(c, d, false)).await, 200);
    assert_eq!(dates().await, expected);
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"renameProperty","propertyId":range,"name":"기간"}))
        )
        .await,
        200
    );
    assert_eq!(execute(&owner, later).await, 200);
    assert_eq!(dates().await[3], "2028-03-13/2028-03-13");
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"deleteProperty","propertyId":range,"confirm":true}))
        )
        .await,
        200
    );
    assert!(
        !read(&owner, db)
            .await
            .to_string()
            .contains(range.as_str().unwrap())
    );
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &entered).await, 200);
    sqlx::query("DELETE FROM docs_rows WHERE document_id=$1 AND page_id=$2")
        .bind(doc)
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
    assert!(page(&read(&owner, db).await, second)["taskLinks"].is_null());
    std::fs::remove_dir_all(root).unwrap();
}
