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

    let convert = |kind: &str| json!({"action":"convert","kind":kind});
    let toc = request(0, a, convert("toc"));
    assert_eq!(guest.request(&app, &ops, Some(&toc)).await.0, 403);
    for _ in 0..2 {
        let (status, response) = owner.request(&app, &ops, Some(&toc)).await;
        assert_eq!(status, 200);
        assert_eq!(response["seq"], 1);
    }
    apply(0, b, convert("toc"), 409).await;
    apply(1, b, json!({"action":"indent"}), 422).await;
    for op in [
        json!({"action":"split","offset":0}),
        json!({"action":"paste","start":0,"end":0,"text":"복사","marks":[]}),
        json!({"action":"mention","start":0,"end":0,"kind":"date","value":"2026-12-14","label":"날짜"}),
        json!({"action":"setTable","cells":[["값"]]}),
        json!({"action":"format","kind":"bold","start":0,"end":1,"remove":false}),
    ] {
        apply(1, a, op, 422).await;
    }
    let write = async |seq: i64, id: Uuid, text: &str| {
        let change = json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":seq,"text":text});
        owner
            .request(&app, &format!("{path}/changes"), Some(&change))
            .await
            .0
    };
    assert_eq!(write(0, a, "충돌").await, 409);
    assert_eq!(write(1, a, "직접 입력").await, 422);
    apply(1, a, json!({"action":"undo","targetSeq":1}), 200).await;
    assert_eq!(read().await["blocks"][0]["kind"], "paragraph");
    apply(2, a, json!({"action":"redo","targetSeq":1}), 200).await;
    assert_eq!(read().await["blocks"][0]["kind"], "toc");
    apply(3, a, convert("paragraph"), 200).await;
    apply(4, b, json!({"action":"indent"}), 200).await;
    apply(5, a, convert("toc"), 422).await;
    apply(5, b, json!({"action":"outdent"}), 200).await;
    apply(6, a, convert("toc"), 200).await;
    assert_eq!(write(7, b, "일정").await, 200);
    apply(8, b, convert("toc"), 422).await;
    apply(8, b, convert("heading2"), 200).await;
    apply(
        9,
        a,
        json!({"action":"batch","command":"duplicate","ids":[a,b]}),
        200,
    )
    .await;
    let snapshot = guest.request(&app, &path, None).await.1;
    let blocks = snapshot["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 4);
    for [toc, heading] in blocks.as_chunks::<2>().0 {
        assert_eq!(toc["kind"], "toc");
        assert_eq!(toc["text"], "");
        assert_eq!(toc["marks"], json!([]));
        assert_eq!(heading["text"], "일정");
    }
    assert_ne!(blocks[0]["blockId"], blocks[2]["blockId"]);
    assert_ne!(blocks[1]["blockId"], blocks[3]["blockId"]);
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
    assert_eq!(blocks[0]["kind"], "toc");
    assert_eq!(blocks[2]["kind"], "toc");
    assert_eq!(blocks[2]["text"], "");
    assert_eq!(
        read_zip("document.md").matches("[TOC]\n\n## 일정").count(),
        2
    );
    assert_eq!(read_zip("blocks.csv").matches(",toc,").count(), 2);
    std::fs::remove_dir_all(root).unwrap();
}
