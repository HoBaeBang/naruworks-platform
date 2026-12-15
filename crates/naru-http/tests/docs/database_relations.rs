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
    run_migrations(pool).await.unwrap();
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
    check(&owner, db, create(target), 409).await;
    check(&owner, db, lock(source, false), 200).await;
    check(&owner, db, create(source), 422).await;
    check(&owner, db, create(&json!(Uuid::new_v4())), 422).await;
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"createProperty","kind":"editedAt","name":"수정 시각"}),
        ),
        200,
    )
    .await;
    let foreign = super::fixture(pool).await.doc;
    database_copy::seed(pool, foreign).await;
    let (foreign_source, foreign_row): (Uuid, Uuid) =
        sqlx::query_as("SELECT source_id,id FROM docs_rows WHERE document_id=$1 LIMIT 1")
            .bind(foreign)
            .fetch_one(pool)
            .await
            .unwrap();
    check(&owner, db, create(&json!(foreign_source)), 422).await;
    let mut conflict = create(target);
    conflict["change"]["inverseName"] = json!("장소");
    check(&owner, db, conflict, 409).await;
    let creation = request(db, create(target)).await;
    assert_eq!(send(&guest, &creation).await, 200);
    assert_eq!(send(&guest, &creation).await, 200);
    let data = read(&owner, db).await;
    let props = page(&data, db)["properties"].as_array().unwrap();
    let time = props[props.len() - 2]["id"].as_str().unwrap();
    let prop = props.last().unwrap();
    let p = prop["id"].as_str().unwrap();
    let q = prop["inverseId"].as_str().unwrap();
    assert_eq!(&prop["targetId"], target);
    let edit = change(
        target,
        json!({"action":"editRelation","targetId":source,"propertyId":q,"name":"참여 행사","inverseName":"촬영 기록"}),
    );
    let delete = change(
        source,
        json!({"action":"deleteRelation","targetId":target,"propertyId":p,"confirm":true}),
    );
    check(&owner, nested, edit.clone(), 200).await;
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"deleteProperty","propertyId":p,"confirm":true}),
        ),
        422,
    )
    .await;
    check(
        &owner,
        db,
        change(
            source,
            json!({"action":"clearValue","propertyId":p,"rowId":first}),
        ),
        422,
    )
    .await;
    let forward = |add: Value, remove: Value| {
        change(
            source,
            json!({"action":"changeRelations","propertyId":p,"rowId":first,"add":add,"remove":remove}),
        )
    };
    let reverse = |add: Value, remove: Value| {
        change(
            target,
            json!({"action":"changeRelations","propertyId":q,"rowId":recording,"add":add,"remove":remove}),
        )
    };
    let add = || forward(json!([recording]), json!([]));
    let remove = || forward(json!([]), json!([recording]));
    check(&owner, db, forward(json!([first]), json!([])), 422).await;
    check(&owner, db, forward(json!([foreign_row]), json!([])), 422).await;
    check(
        &owner,
        db,
        forward(json!([recording]), json!([recording])),
        422,
    )
    .await;
    check(
        &owner,
        db,
        forward(json!([recording, recording]), json!([])),
        422,
    )
    .await;
    check(&other, db, add(), 403).await;
    let left = request(row, add()).await;
    let right = request(nested, reverse(json!([first]), json!([]))).await;
    let (a, b) = tokio::join!(send(&guest, &left), send(&owner, &right));
    assert!(matches!((a, b), (200, 409) | (409, 200)), "{a} {b}");
    let data = read(&owner, db).await;
    assert_eq!(page(&data, row)["values"][p], json!([recording]));
    assert_ne!(page(&data, row)["values"][time], "미확인");
    check(&owner, db, add(), 422).await;
    check(&owner, db, remove(), 200).await;
    check(&owner, nested, lock(target, true), 200).await;
    assert_eq!(send(&guest, &creation).await, 409);
    check(&owner, db, delete.clone(), 409).await;
    let pair = request(leaf, reverse(json!([first, last]), json!([]))).await;
    assert_eq!(send(&guest, &pair).await, 200);
    assert_eq!(send(&guest, &pair).await, 200);
    let mut reused = pair.clone();
    reused["operation"] = reverse(json!([]), json!([last]));
    assert_eq!(send(&guest, &reused).await, 409);
    let clocks: i64=sqlx::query_scalar(
        "SELECT count(DISTINCT edited_seq) FROM docs_rows WHERE document_id=$1 AND edited_seq IS NOT NULL"
    ).bind(doc).fetch_one(pool).await.unwrap();
    assert_eq!(clocks, 1);
    check(&owner, nested, lock(target, false), 200).await;
    let share = |editable: bool| {
        change(
            target,
            json!({"action":"setSharedStructure","editable":editable}),
        )
    };
    check(&owner, nested, share(false), 200).await;
    check(&guest, nested, edit.clone(), 403).await;
    check(&guest, db, delete.clone(), 403).await;
    assert_eq!(send(&guest, &pair).await, 200);
    check(&owner, nested, share(true), 200).await;
    let column = |mode: &str| {
        change(
            target,
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":q,"mode":mode}),
        )
    };
    for mode in ["readOnly", "hidden"] {
        check(&owner, nested, column(mode), 200).await;
        check(&guest, db, remove(), 403).await;
        check(
            &guest,
            db,
            change(
                source,
                json!({"action":"moveProperty","propertyId":p,"position":0}),
            ),
            403,
        )
        .await;
        assert_eq!(send(&guest, &pair).await, 403);
        let data = read(&guest, db).await;
        if mode == "hidden" {
            for key in [q, p, "촬영 기록", "참여 행사"] {
                assert!(!data.to_string().contains(key));
            }
            assert_eq!(page(&data, row)["values"][time], "미확인");
        } else {
            assert_eq!(
                page(&data, db)["properties"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap()["readOnly"],
                true
            );
        }
    }
    check(&owner, nested, column("inherit"), 200).await;
    let limit = |mode: &str| {
        change(
            source,
            json!({"action":"setRowAccess","memberId":guest.member,"rowId":last,"mode":mode}),
        )
    };
    check(&owner, db, limit("readOnly"), 200).await;
    check(&guest, leaf, reverse(json!([]), json!([last])), 403).await;
    check(&owner, db, limit("hidden"), 200).await;
    let data = read(&guest, nested).await;
    assert_eq!(page(&data, leaf)["values"][q], json!([first]));
    for text in [last.as_str().unwrap(), "폐막", &second.to_string()] {
        assert!(!data.to_string().contains(text));
    }
    assert_ne!(send(&guest, &pair).await, 200);
    check(&guest, nested, reverse(json!([]), json!([first])), 200).await;
    assert_eq!(
        page(&read(&owner, nested).await, leaf)["values"][q],
        json!([last])
    );
    check(&owner, db, limit("inherit"), 200).await;
    let hide_first = |mode: &str| {
        change(
            source,
            json!({"action":"setRowAccess","memberId":guest.member,"rowId":first,"mode":mode}),
        )
    };
    check(&owner, db, hide_first("hidden"), 200).await;
    let data = read(&guest, nested).await;
    assert_eq!(page(&data, second)["position"], 0);
    check(&owner, db, hide_first("inherit"), 200).await;
    let put = request(db, add()).await;
    assert_eq!(send(&guest, &put).await, 200);
    for id in [note, nested, leaf, row] {
        check(&owner, id, state(id, "locked"), 200).await;
        assert_eq!(send(&guest, &put).await, 409);
        check(&owner, db, delete.clone(), 409).await;
        check(&owner, id, state(id, "active"), 200).await;
    }
    for next in ["archived", "trashed"] {
        check(&owner, leaf, state(leaf, next), 200).await;
        let data = read(&owner, db).await;
        assert!(page(&data, row)["values"][p].is_null());
        check(&owner, db, remove(), 409).await;
        check(&owner, db, delete.clone(), 409).await;
        check(&owner, doc, state(leaf, "active"), 200).await;
    }
    for (root_id, include) in [(folder, true), (folder, false), (db, true)] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            root_id,
            json!({"action":"duplicatePage","title":"사본","id":copy,"includeData":include}),
            200,
        )
        .await;
        let copy_db: Uuid = if root_id == db {
            copy
        } else {
            sqlx::query_scalar("SELECT id FROM docs_pages WHERE parent_id=$1 AND title='행사'")
                .bind(copy)
                .fetch_one(pool)
                .await
                .unwrap()
        };
        let data = read(&owner, copy_db).await;
        let relation = page(&data, copy_db)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["kind"] == "relation");
        assert_eq!(relation.is_some(), root_id == folder);
        if let Some(r) = relation {
            assert_ne!(r["id"], p);
            assert_ne!(r["inverseId"], q);
            assert_ne!(&r["targetId"], target);
            let rows: Vec<_> = data["pages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|a| a["parentId"] == json!(copy_db))
                .collect();
            assert_eq!(rows.len(), if include { 2 } else { 0 });
            for a in rows {
                let v = &a["values"][r["id"].as_str().unwrap()][0];
                assert_ne!(v, recording);
                assert!(
                    data["pages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|b| b["sourceId"] == r["targetId"]
                            && &b["rowId"] == v
                            && v.is_string())
                );
            }
        }
    }
    check(&owner, leaf, state(leaf, "archived"), 200).await;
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
    assert_eq!(page(&saved, row)["values"][p], json!([recording]));
    assert_eq!(page(&saved, leaf)["values"][q].as_array().unwrap().len(), 2);
    assert_eq!(
        page(&saved, nested)["properties"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["inverseId"],
        p
    );
    check(&owner, doc, state(leaf, "active"), 200).await;
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &put).await, 200);
    let remove_pair = request(db, delete).await;
    assert_eq!(send(&owner, &remove_pair).await, 200);
    assert_eq!(send(&owner, &remove_pair).await, 200);
    assert!(!read(&owner, nested).await.to_string().contains(q));
    assert!(!read(&owner, db).await.to_string().contains(p));
    std::fs::remove_dir_all(root).unwrap();
}
