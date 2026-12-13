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
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let request = |seq: i64, operation: Value| json!({"baseSeq":seq,"blockId":a,"changeId":Uuid::new_v4(),"operation":operation});
    let apply = async |seq: i64, op: Value, expected: u16| {
        let (code, reply) = owner.request(&app, &ops, Some(&request(seq, op))).await;
        assert_eq!(code.as_u16(), expected);
        if expected == 200 {
            assert_eq!(reply["seq"], seq + 1);
        }
    };
    let read = async || owner.request(&app, &path, None).await.1;
    let write = async |seq: i64, text: &str| {
        let req = json!({"baseSeq":seq,"blockId":a,"changeId":Uuid::new_v4(),"range":{"start":0,"end":0},"text":text});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&req))
                .await
                .0
                .as_u16(),
            200
        );
    };
    write(0, "한🚤글").await;
    let format = |kind: &str, end: i32, value: Value| json!({"action":"format","start":1,"end":end,"kind":kind,"value":value,"remove":false});
    let bold = format("bold", 4, Value::Null);
    for op in [
        format("bold", 2, Value::Null),
        format("link", 4, json!("data:text/plain,invalid")),
        format("link", 4, json!("/relative")),
        format("color", 4, json!("other")),
        format("unknown", 4, Value::Null),
    ] {
        apply(1, op, 422).await;
    }
    apply(0, bold.clone(), 409).await;
    let req = request(1, bold);
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0.as_u16(), 403);
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 2);
    }
    apply(2, format("link", 3, json!("https://example.org/")), 200).await;
    let remote = guest
        .request(&app, &format!("{path}?afterSeq=1"), None)
        .await
        .1;
    assert_eq!(remote["blocks"][0]["marks"].as_array().unwrap().len(), 2);
    write(3, "앞").await;
    let before = read().await["blocks"][0]["marks"].clone();
    assert_eq!(before[0]["start"], 2);
    assert_eq!(before[1]["end"], 4);
    apply(4, json!({"action":"split","offset":4}), 200).await;
    let split = read().await;
    assert_eq!(split["blocks"][0]["marks"][0]["end"], 4);
    assert_eq!(
        split["blocks"][1]["marks"],
        json!([{"kind":"bold","start":0,"end":1,"value":null}])
    );
    apply(5, json!({"action":"undo","targetSeq":5}), 200).await;
    assert_eq!(read().await["blocks"][0]["marks"], before);
    apply(6, json!({"action":"duplicate"}), 200).await;
    assert_eq!(read().await["blocks"][1]["marks"], before);
    apply(
        7,
        json!({"action":"format","kind":"link","start":2,"end":4,"remove":true}),
        200,
    )
    .await;
    assert_eq!(
        read().await["blocks"][0]["marks"].as_array().unwrap().len(),
        1
    );
    apply(8, json!({"action":"undo","targetSeq":8}), 200).await;
    assert_eq!(read().await["blocks"][0]["marks"], before);
    apply(9, json!({"action":"redo","targetSeq":8}), 200).await;
    assert_eq!(
        read().await["blocks"][0]["marks"].as_array().unwrap().len(),
        1
    );
    docs_packages::tick(pool, &store).await.unwrap();
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut json = String::new();
    zip.by_name("document.json")
        .unwrap()
        .read_to_string(&mut json)
        .unwrap();
    let archived = serde_json::from_str::<Value>(&json).unwrap();
    assert_eq!(
        archived["blocks"][1]["marks"][1]["value"],
        "https://example.org/"
    );
    std::fs::remove_dir_all(root).unwrap();
}
