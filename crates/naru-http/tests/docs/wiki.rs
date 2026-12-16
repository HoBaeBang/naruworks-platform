use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        file,
        doc,
        ..
    } = fixture;
    let reader = Client::new(pool, &key, Uuid::new_v4()).await;
    let outsider = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit'),($1,$3,'view')")
        .bind(file).bind(guest.member).bind(reader.member).execute(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [parent, db, row, _, _, _, note, _] = database_copy::seed(pool, doc).await;
    let read = async |client: &Client, page: Option<Uuid>| {
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, body) = client.request(&app, &url, None).await;
        assert_eq!(status, 200);
        body
    };
    let request = async |page: Option<Uuid>, op: Value| {
        let current = read(&owner, page).await;
        json!({"pageId":page,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),"baseSeq":current["headSeq"],"operation":op})
    };
    let send = async |client: &Client, input: &Value| {
        client.request(&app, &ops, Some(input)).await.0.as_u16()
    };
    let check = async |client: &Client, page: Option<Uuid>, op: Value, status: u16| {
        assert_eq!(send(client, &request(page, op).await).await, status);
    };
    let switch = |enabled: bool| json!({"action":"setWiki","enabled":enabled});
    let assign = async |page: Option<Uuid>, index: usize| {
        let data = read(&owner, page).await;
        let option = &data["wiki"]["choices"][index]["choice"];
        assert!(option.is_string());
        json!({"action":"assignWiki","choice":option})
    };
    let verify = |day: &str| json!({"action":"verifyWiki","expiresOn":day});
    let cancel = json!({"action":"cancelWikiVerification"});
    let today: String =
        sqlx::query_scalar("SELECT (statement_timestamp() AT TIME ZONE 'Asia/Seoul')::date::text")
            .fetch_one(pool)
            .await
            .unwrap();
    let state = |id: Uuid, name: &str| json!({"action":"setPageState","id":id,"state":name});
    let before = read(&owner, Some(note)).await;
    run_migrations(pool).await.unwrap();
    assert_eq!(before, read(&owner, Some(note)).await);
    check(&guest, None, switch(true), 403).await;
    check(&owner, Some(note), switch(true), 422).await;
    let turn = request(None, switch(true)).await;
    assert_eq!(send(&owner, &turn).await, 200);
    assert_eq!(send(&owner, &turn).await, 200);
    assert_eq!(outsider.request(&app, &path, None).await.0, 404);
    assert_eq!(read(&reader, None).await["wiki"]["choices"], json!([]));
    let opened = read(&owner, Some(note)).await;
    assert_eq!(before["pages"], opened["pages"]);
    assert_eq!(before["blocks"], opened["blocks"]);
    assert_eq!(opened["wiki"]["choices"].as_array().unwrap().len(), 2);
    let guest_choice = assign(Some(note), 1).await;
    check(&guest, Some(note), guest_choice.clone(), 403).await;
    check(&reader, Some(note), guest_choice.clone(), 403).await;
    check(&owner, None, guest_choice.clone(), 422).await;
    check(&owner, Some(db), guest_choice.clone(), 422).await;
    check(&owner, Some(note), guest_choice.clone(), 200).await;
    check(&owner, Some(note), verify(&today), 422).await;
    check(&guest, Some(note), verify("2000-01-01"), 422).await;
    check(&guest, Some(note), verify("2099-02-29"), 422).await;
    let approval = request(Some(note), verify(&today)).await;
    let other = request(Some(note), verify("2099-01-01")).await;
    assert_eq!(send(&guest, &approval).await, 200);
    assert_eq!(send(&guest, &other).await, 409);
    let status = async || read(&guest, None).await["wiki"]["assignments"].clone();
    assert_eq!(status().await[0]["mine"], true);
    assert!(status().await[0]["remainingMs"].as_i64().unwrap() > 0);
    sqlx::query("UPDATE docs_wiki_pages SET expires_on=expires_on-1")
        .execute(pool)
        .await
        .unwrap();
    assert!(status().await[0]["remainingMs"].is_null());
    assert!(status().await[0]["expiresOn"].is_string());
    check(&guest, Some(note), verify(&today), 200).await;
    check(&guest, Some(note), cancel.clone(), 200).await;
    assert_eq!(send(&guest, &approval).await, 200);
    assert!(status().await[0]["expiresOn"].is_null());
    check(&guest, Some(note), verify(&today), 200).await;
    for mode in ["locked", "archived", "trashed"] {
        check(&owner, Some(parent), state(parent, mode), 200).await;
        if mode == "locked" {
            check(&guest, Some(note), cancel.clone(), 409).await;
            assert_eq!(send(&guest, &approval).await, 409);
            check(&owner, Some(parent), state(parent, "active"), 200).await;
        } else {
            assert_eq!(status().await, json!([]));
            check(&owner, None, state(parent, "active"), 200).await;
        }
        assert_eq!(status().await[0]["expiresOn"], today);
    }
    let copy = Uuid::new_v4();
    check(
        &owner,
        Some(note),
        json!({"action":"duplicatePage","id":copy,"title":"새 메모"}),
        200,
    )
    .await;
    assert_eq!(status().await.as_array().unwrap().len(), 1);
    assert_eq!(read(&owner, Some(copy)).await["blocks"][0]["text"], "안내");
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
    assert!(!saved.to_string().contains("wiki"));
    assert!(
        !saved
            .to_string()
            .contains(status().await[0]["assignee"].as_str().unwrap())
    );
    let current = read(&guest, Some(note)).await;
    let edit = json!({"changeId":Uuid::new_v4(),"pageId":note,"blockId":current["blocks"][0]["blockId"],"baseSeq":current["headSeq"],"text":"수정한 안내"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&edit))
            .await
            .0,
        200
    );
    assert!(status().await[0]["expiresOn"].is_null());
    check(&guest, Some(note), verify(&today), 200).await;
    check(&owner, Some(note), assign(Some(note), 0).await, 200).await;
    assert!(status().await[0]["expiresOn"].is_null());
    check(&owner, Some(note), guest_choice.clone(), 200).await;
    check(&guest, Some(note), verify(&today), 200).await;
    for role in ["view", "edit"] {
        sqlx::query("UPDATE member_file_shares SET role=$1 WHERE grantee_member_id=$2")
            .bind(role)
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(status().await, json!([]));
    }
    check(&owner, Some(note), guest_choice.clone(), 200).await;
    check(&guest, Some(note), verify(&today), 200).await;
    for suspended in [true, false] {
        sqlx::query("UPDATE members SET suspended=$1 WHERE id=$2")
            .bind(suspended)
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(read(&owner, None).await["wiki"]["assignments"], json!([]));
    }
    let nested = Uuid::new_v4();
    check(
        &owner,
        Some(row),
        json!({"action":"createPage","id":nested,"title":"행 속 문서"}),
        200,
    )
    .await;
    check(&owner, Some(nested), assign(Some(nested), 1).await, 200).await;
    check(&guest, Some(nested), verify(&today), 200).await;
    let pages = opened["pages"].as_array().unwrap();
    let get = |id| pages.iter().find(|p| p["id"] == json!(id)).unwrap();
    for mode in ["hidden", "inherit"] {
        check(&owner,Some(db),json!({"action":"database","sourceId":get(db)["sourceId"],"change":{"action":"setRowAccess","memberId":guest.member,"rowId":get(row)["rowId"],"mode":mode}}),200).await;
        assert_eq!(status().await, json!([]));
        if mode == "hidden" {
            assert!(
                !read(&guest, None)
                    .await
                    .to_string()
                    .contains(&nested.to_string())
            );
            assert_eq!(
                read(&owner, Some(nested)).await["wiki"]["choices"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
    }
    check(&owner, None, assign(None, 0).await, 200).await;
    check(&owner, None, verify(&today), 200).await;
    check(&owner, None, switch(false), 200).await;
    let ordinary = read(&owner, Some(note)).await;
    assert!(ordinary.get("wiki").is_none());
    assert_eq!(ordinary["blocks"][0]["text"], "수정한 안내");
    check(&owner, None, switch(true), 200).await;
    assert_eq!(status().await, json!([]));
    check(&owner, Some(note), guest_choice, 422).await;
    std::fs::remove_dir_all(root).unwrap();
}
