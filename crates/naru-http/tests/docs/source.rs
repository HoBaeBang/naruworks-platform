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
        b,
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
    let read = async || owner.request(&app, &path, None).await.1;
    let request = |seq: i64, id: Uuid, operation: Value| json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":seq,"operation":operation});
    let apply = async |seq: i64, id: Uuid, operation: Value, status: u16| {
        let (code, res) = owner
            .request(&app, &ops, Some(&request(seq, id, operation)))
            .await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(res["seq"], seq + 1);
        }
    };

    let raw = "let n = 3;\n// ``` 한글";
    let code = json!({"action":"setSource","kind":"code","language":"rust","text":raw});
    let req = request(0, a, code.clone());
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for bad in [
        json!({"kind":"math","language":"rust","text":"a"}),
        json!({"kind":"code","text":"a"}),
        json!({"kind":"code","language":"html","text":"a"}),
        json!({"kind":"paragraph","text":""}),
        json!({"kind":"mermaid","text":"한".repeat(21846)}),
        json!({"kind":"math","text":"\0"}),
    ] {
        let mut op = bad;
        op["action"] = json!("setSource");
        apply(0, a, op, 422).await;
    }
    for _ in 0..2 {
        let (status, response) = owner.request(&app, &ops, Some(&req)).await;
        assert_eq!(status, 200);
        assert_eq!(response["seq"], 1);
    }
    let delta = guest
        .request(&app, &format!("{path}?afterSeq=0"), None)
        .await
        .1;
    assert_eq!(delta["blocks"][0]["text"], raw);
    assert_eq!(delta["blocks"][0]["language"], "rust");
    apply(0, a, code, 409).await;
    apply(1, b, json!({"action":"indent"}), 422).await;
    apply(
        1,
        a,
        json!({"action":"format","kind":"bold","start":0,"end":1,"remove":false}),
        422,
    )
    .await;
    apply(1, a, json!({"action":"split","offset":1}), 422).await;
    let write = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":1,"text":"본문"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&write))
            .await
            .0,
        422
    );
    let math = json!({"action":"setSource","kind":"math","text":"x^2"});
    apply(1, a, math.clone(), 422).await;
    apply(1, b, math, 200).await;
    apply(2, a, json!({"action":"duplicate"}), 200).await;
    let duplicate = read().await["blocks"][1].clone();
    assert_eq!(duplicate["language"], "rust");
    assert_eq!(duplicate["text"], raw);
    apply(3, a, json!({"action":"convert","kind":"paragraph"}), 200).await;
    assert_eq!(read().await["blocks"][0]["text"], raw);
    apply(4, a, json!({"action":"undo","targetSeq":4}), 200).await;
    assert_eq!(read().await["blocks"][0]["language"], "rust");
    apply(5, a, json!({"action":"add"}), 200).await;
    let c = Uuid::parse_str(read().await["blocks"][1]["blockId"].as_str().unwrap()).unwrap();
    let diagram = |text: &str| json!({"action":"setSource","kind":"mermaid","text":text});
    apply(6, c, diagram("graph ?"), 200).await;
    apply(7, c, diagram("graph LR\nA-->B"), 200).await;
    apply(8, c, json!({"action":"undo","targetSeq":8}), 200).await;
    assert_eq!(read().await["blocks"][1]["text"], "graph ?");
    apply(9, c, json!({"action":"redo","targetSeq":8}), 200).await;
    assert_eq!(read().await["blocks"][1]["text"], "graph LR\nA-->B");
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
    let mut read_zip = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };

    let blocks =
        serde_json::from_str::<Value>(&read_zip("document.json")).unwrap()["blocks"].clone();
    assert_eq!(blocks[0]["language"], "rust");
    assert_eq!(blocks[1]["text"], "graph LR\nA-->B");
    let md = read_zip("document.md");
    assert!(md.contains(&format!("````rust\n{raw}\n````")));
    assert!(md.contains("```mermaid\ngraph LR\nA-->B"));
    assert!(md.contains("```math\nx^2"));
    assert!(read_zip("blocks.csv").contains(raw));
    std::fs::remove_dir_all(root).unwrap();
}
