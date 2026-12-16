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
    let [_, db, row, inner, leaf, ..] = database_copy::seed(pool, doc).await;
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
    let first = &page(&before, row)["rowId"];
    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"pageId":id,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let execute = async |user: &Client, op: Value| send(user, &request(db, op).await).await;
    let react = |kind: &str, active: bool| {
        change(json!({"action":"setReaction","rowId":first,"kind":kind,"active":active}))
    };
    let reactions = async |user: &Client| page(&read(user, db).await, row)["reactions"].clone();
    let like = react("like", true);
    // 구조가 잠겨 있어도 행을 편집할 수 있는 회원은 반응할 수 있다.
    assert_eq!(execute(&reader, like.clone()).await, 403);
    assert_eq!(execute(&owner, react("unknown", true)).await, 422);
    let entered = request(db, like.clone()).await;
    assert_eq!(send(&guest, &entered).await, 200);
    assert_eq!(send(&guest, &entered).await, 200);
    assert_eq!(
        reactions(&guest).await,
        json!([{"kind":"like","count":1,"mine":true}])
    );
    assert_eq!(
        reactions(&reader).await,
        json!([{"kind":"like","count":1,"mine":false}])
    );
    let mut reused = entered.clone();
    reused["operation"] = react("like", false);
    assert_eq!(send(&guest, &reused).await, 409);
    let remove = request(db, react("like", false)).await;
    assert_eq!(send(&guest, &remove).await, 200);
    assert_eq!(send(&guest, &entered).await, 200);
    assert!(reactions(&guest).await.is_null());
    let a = request(db, like.clone()).await;
    let b = request(db, like.clone()).await;
    assert_eq!(a["baseSeq"], b["baseSeq"]);
    let race = tokio::join!(send(&guest, &a), send(&owner, &b));
    let retry = match race {
        (200, 409) => &owner,
        (409, 200) => &guest,
        _ => panic!("같은 순번의 반응 경합 실패 {race:?}"),
    };
    assert_eq!(execute(retry, like.clone()).await, 200);
    assert_eq!(send(&guest, &remove).await, 200);
    assert_eq!(execute(&guest, like.clone()).await, 200);
    assert_eq!(execute(&guest, react("heart", true)).await, 200);
    assert_eq!(
        reactions(&owner).await,
        json!([{"kind":"heart","count":1,"mine":false},{"kind":"like","count":2,"mine":true}])
    );
    let mut wrong = like.clone();
    wrong["change"]["rowId"] = page(&before, leaf)["rowId"].clone();
    assert_eq!(execute(&owner, wrong).await, 403);
    assert_eq!(send(&owner, &request(inner, like.clone()).await).await, 403);
    for id in [row, db] {
        for state in ["locked", "active"] {
            let set = request(id, json!({"action":"setPageState","id":id,"state":state})).await;
            assert_eq!(send(&owner, &set).await, 200);
            if state == "locked" {
                assert_eq!(execute(&guest, react("heart", false)).await, 409);
                assert_eq!(send(&guest, &entered).await, 409);
            }
        }
    }
    for mode in ["readOnly", "hidden", "inherit"] {
        let limit = change(
            json!({"action":"setRowAccess","memberId":guest.member,"rowId":first,"mode":mode}),
        );
        assert_eq!(execute(&owner, limit).await, 200);
        if mode != "inherit" {
            assert_eq!(execute(&guest, react("heart", false)).await, 403);
            assert_eq!(send(&guest, &entered).await, 403);
        }
        if mode == "hidden" {
            assert!(!read(&guest, db).await.to_string().contains("reactions"));
        }
    }
    assert_eq!(
        execute(
            &owner,
            change(json!({"action":"setStructureLock","locked":false}))
        )
        .await,
        200
    );
    let save = |shared: bool, name: &str| {
        change(json!({"action":"saveView","shared":shared,"settings":{
        "kind":"feed","name":name,"matchAny":false,"search":"","filters":[],"sorts":[]}}))
    };
    assert_eq!(execute(&owner, save(true, "전시 소식")).await, 200);
    assert_eq!(execute(&guest, save(false, "내 피드")).await, 200);
    for data in [false, true] {
        let copy = Uuid::new_v4();
        assert_eq!(
            execute(
                &owner,
                json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"피드 사본"})
            )
            .await,
            200
        );
        let snapshot = read(&guest, copy).await;
        let views = &page(&snapshot, copy)["views"];
        assert_eq!(views.as_array().unwrap().len(), 1);
        assert_eq!(views[0]["settings"]["kind"], "feed");
        assert!(!snapshot.to_string().contains("reactions"));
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
    assert_eq!(page(&saved, db)["views"][0]["settings"]["kind"], "feed");
    assert!(!saved.to_string().contains("내 피드"));
    assert!(!saved.to_string().contains("reactions"));
    let logged:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM docs_changes WHERE document_id=$1 AND block_operation LIKE '%setReaction%')").bind(doc).fetch_one(pool).await.unwrap();
    assert!(!logged);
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
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM docs_row_reactions WHERE document_id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    std::fs::remove_dir_all(root).unwrap();
}
