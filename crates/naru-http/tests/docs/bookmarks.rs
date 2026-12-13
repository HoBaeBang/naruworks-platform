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

    let bookmark = |title: &str, url: &str| json!({"action":"setBookmark","title":title,"url":url});
    let title = "분기 [계획] 🌱";
    let url = "https://example.org/roadmap(v2)?a=1&b=2";
    let req = request(0, a, bookmark(title, url));
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for bad in [
        "javascript:alert(1)",
        "data:text/plain,abc",
        "/relative",
        "http://",
        "https://user@example.org",
        "https://example.org/\nabc",
        &format!("https://example.org/{}", "x".repeat(2048)),
    ] {
        apply(0, a, bookmark(title, bad), 422).await;
    }
    for bad in ["   ", "두\n줄", &"가".repeat(301)] {
        apply(0, a, bookmark(bad, url), 422).await;
    }
    for _ in 0..2 {
        let (status, response) = owner.request(&app, &ops, Some(&req)).await;
        assert_eq!(status, 200);
        assert_eq!(response["seq"], 1);
    }
    let snapshot = guest.request(&app, &path, None).await.1;
    let first = &snapshot["blocks"][0];
    assert_eq!(first["kind"], "bookmark");
    assert_eq!(first["text"], title);
    assert_eq!(
        first["marks"],
        json!([{"kind":"link","start":0,"end":title.encode_utf16().count(),"value":url}])
    );
    apply(0, a, bookmark("다른 제목", url), 409).await;
    apply(1, b, json!({"action":"indent"}), 422).await;
    for op in [
        json!({"action":"split","offset":1}),
        json!({"action":"convert","kind":"paragraph"}),
        json!({"action":"format","kind":"bold","start":0,"end":1,"remove":false}),
        json!({"action":"replace","query":"분기","replacement":"월간","all":true,"sources":true}),
    ] {
        apply(1, a, op, 422).await;
    }
    let write = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":1,"text":"본문"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&write))
            .await
            .0,
        422
    );
    apply(1, a, json!({"action":"duplicate"}), 200).await;
    apply(2, a, bookmark(title, "https://EXAMPLE.org"), 200).await;
    assert_eq!(
        read().await["blocks"][0]["marks"][0]["value"],
        "https://example.org/"
    );
    apply(3, a, json!({"action":"undo","targetSeq":3}), 200).await;
    assert_eq!(read().await["blocks"][0]["marks"], first["marks"]);
    apply(4, a, json!({"action":"redo","targetSeq":3}), 200).await;
    apply(5, a, bookmark("새 계획", "https://example.org/"), 200).await;
    let latest = read().await;
    assert_eq!(latest["blocks"][0]["text"], "새 계획");
    assert_eq!(latest["blocks"][1]["marks"], first["marks"]);
    assert_eq!(latest["blocks"][1]["text"], title);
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
    assert_eq!(blocks[1]["kind"], "bookmark");
    assert_eq!(blocks[1]["marks"], first["marks"]);
    assert!(
        read_zip("document.md")
            .contains(r"[분기 \[계획\] 🌱](<https://example.org/roadmap(v2)?a=1&amp;b=2>)")
    );
    let csv = read_zip("blocks.csv");
    assert!(csv.contains(title) && csv.contains(url));
    std::fs::remove_dir_all(root).unwrap();
}
