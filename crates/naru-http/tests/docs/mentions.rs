use super::*;
use naru_adapters::persistence::docs_packages;
use std::io::{Cursor, Read};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        a,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let docs = "/api/v1/docs/documents";
    let path = format!("{docs}/{doc}");
    let targets = format!("{path}/mention-targets");
    let ops = format!("{path}/blocks");
    let read = async || owner.request(&app, &path, None).await.1;
    let lookup = async || owner.request(&app, &targets, None).await.1;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let created = guest
        .request(
            &app,
            docs,
            Some(&json!({"title":"Demo 일정","folderId":null})),
        )
        .await
        .1;
    let other = created["documentId"].as_str().unwrap();
    let details = guest
        .request(&app, &format!("{docs}/{other}"), None)
        .await
        .1;
    let target = Uuid::parse_str(details["driveFileId"].as_str().unwrap()).unwrap();
    let share = async |id: Uuid, member: Uuid, download: bool| {
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',$3) ON CONFLICT(file_id,grantee_member_id) DO UPDATE SET download_allowed=$3")
    .bind(id).bind(member).bind(download).execute(pool).await.unwrap();
    };
    let request = |seq: i64, operation: Value| json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":seq,"operation":operation});
    let mention = |kind: &str, value: &str, label: &str, offset: i32| json!({"action":"mention","kind":kind,"value":value,"label":label,"start":offset,"end":offset});
    let page = mention("page", other, "Demo 일정", 10);
    let date = |s: &str| mention("date", s, s, 0);
    let apply = async |seq: i64, operation: Value, status: u16| {
        let (code, res) = owner
            .request(&app, &ops, Some(&request(seq, operation)))
            .await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(res["seq"], seq + 1);
        }
    };
    assert_eq!(guest.request(&app, &targets, None).await.0, 404);
    share(file, guest.member, true).await;
    assert_eq!(guest.request(&app, &targets, None).await.0, 403);
    assert_eq!(
        guest
            .request(&app, &ops, Some(&request(0, date("2028-02-29"))))
            .await
            .0,
        403
    );
    apply(0, date("2026-02-29"), 422).await;
    apply(0, date("2028-02-29"), 200).await;
    assert_eq!(lookup().await, json!([]));
    apply(1, page.clone(), 422).await;
    share(target, owner.member, false).await;
    assert_eq!(lookup().await, json!([]));
    share(target, owner.member, true).await;
    let results = owner
        .request(&app, &format!("{targets}?q=demo"), None)
        .await
        .1;
    assert_eq!(results, json!([{"documentId":other,"title":"Demo 일정"}]));
    assert_eq!(
        owner
            .request(&app, &format!("{targets}?q=missing"), None)
            .await
            .1,
        json!([])
    );
    apply(1, mention("page", other, "이전 제목", 10), 422).await;
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=(SELECT parent_id FROM drive_items WHERE id=$1)").bind(target).execute(pool).await.unwrap();
    assert_eq!(lookup().await, json!([]));
    apply(1, page.clone(), 422).await;
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=(SELECT parent_id FROM drive_items WHERE id=$1)").bind(target).execute(pool).await.unwrap();
    let req = request(1, page);
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 2);
    }
    let saved = read().await;
    assert_eq!(saved["blocks"][0]["text"], "2028-02-29Demo 일정");
    assert_eq!(saved["blocks"][0]["marks"][1]["value"], other);
    docs_packages::capture(pool, doc)
        .await
        .unwrap()
        .unwrap()
        .publish(pool, &store)
        .await
        .unwrap();
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut json = String::new();
    zip.by_name("document.json")
        .unwrap()
        .read_to_string(&mut json)
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap()["blocks"][0]["marks"],
        saved["blocks"][0]["marks"]
    );
    std::fs::remove_dir_all(root).unwrap();
    apply(2, json!({"action":"undo","targetSeq":2}), 200).await;
    assert_eq!(read().await["blocks"][0]["text"], "2028-02-29");
    apply(3, json!({"action":"redo","targetSeq":2}), 200).await;
    assert_eq!(
        read().await["blocks"][0]["marks"],
        saved["blocks"][0]["marks"]
    );
    share(target, owner.member, false).await;
    assert_eq!(
        owner
            .request(&app, &format!("{docs}/{other}"), None)
            .await
            .0,
        404
    );
    apply(4, json!({"action":"split","offset":2}), 200).await;
    let after = read().await;
    assert_eq!(after["blocks"][0]["marks"], json!([]));
    assert_eq!(after["blocks"][1]["marks"][0]["start"], 8);
}
