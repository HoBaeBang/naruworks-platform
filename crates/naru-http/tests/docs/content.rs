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
    let request = |base: i64, id: Uuid, operation: Value| json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":base,"operation":operation});
    let edit = async |base: i64, id: Uuid, operation: Value, status: u16| {
        let (code, reply) = owner
            .request(&app, &ops, Some(&request(base, id, operation)))
            .await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(reply["seq"], base + 1);
        }
        reply
    };
    let write = async |base: i64, id: Uuid, text: &str, status: u16| {
        let req = json!({"baseSeq":base,"blockId":id,"text":text,"changeId":Uuid::new_v4()});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&req))
                .await
                .0
                .as_u16(),
            status
        );
    };
    let read = async || owner.request(&app, &path, None).await.1;
    let convert = |kind: &str| json!({"action":"convert","kind":kind});
    let check = || json!({"action":"setChecked","checked":true});
    let created =
        |reply: Value| Uuid::parse_str(reply["createdBlockId"].as_str().unwrap()).unwrap();

    edit(0, a, check(), 422).await;
    edit(0, a, convert("divider"), 200).await;
    write(1, a, "구분선 입력", 422).await;
    edit(1, b, json!({"action":"indent"}), 422).await;
    edit(1, a, json!({"action":"split","offset":0}), 422).await;
    edit(1, a, convert("checklist"), 200).await;
    write(2, a, "리뷰 완료", 200).await;
    edit(3, a, convert("divider"), 422).await;
    let req = request(3, a, check());
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    let (first, second) = tokio::join!(
        owner.request(&app, &ops, Some(&req)),
        owner.request(&app, &ops, Some(&req))
    );
    assert_eq!(first, second);
    assert_eq!(first.1["seq"], 4);
    let remote = guest
        .request(&app, &format!("{path}?afterSeq=3"), None)
        .await
        .1;
    assert_eq!(remote["fullSnapshot"], true);
    assert_eq!(remote["blocks"][0]["checked"], true);
    edit(4, a, json!({"action":"undo","targetSeq":4}), 200).await;
    assert_eq!(read().await["blocks"][0]["checked"], false);
    edit(5, a, json!({"action":"redo","targetSeq":4}), 200).await;
    let copy = created(edit(6, a, json!({"action":"duplicate"}), 200).await);
    assert_eq!(read().await["blocks"][1]["checked"], true);
    edit(7, copy, convert("callout"), 200).await;
    assert_eq!(read().await["blocks"][1]["checked"], false);
    let next = created(edit(8, a, json!({"action":"split","offset":5}), 200).await);
    let split = read().await;
    assert_eq!(split["blocks"][1]["kind"], "checklist");
    assert_eq!(split["blocks"][1]["checked"], false);
    edit(9, next, convert("divider"), 200).await;
    edit(10, b, convert("toggle"), 200).await;
    let child = created(edit(11, b, json!({"action":"add"}), 200).await);
    edit(12, b, convert("divider"), 422).await;
    edit(12, child, convert("numbered"), 200).await;
    write(13, child, "먼저 확인", 200).await;
    edit(14, child, json!({"action":"split","offset":5}), 200).await;
    let saved = read().await;
    assert_eq!(saved["blocks"][4]["parentId"], b.to_string());
    assert_eq!(saved["blocks"][5]["kind"], "numbered");
    assert_eq!(saved["blocks"][5]["parentId"], b.to_string());

    docs_packages::tick(pool, &store).await.unwrap();
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut read_file = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    assert_eq!(
        serde_json::from_str::<Value>(&read_file("document.json")).unwrap()["blocks"][0]["checked"],
        true
    );
    assert!(read_file("blocks.csv").contains(",checklist,,true,"));
    let md = read_file("document.md");
    for marker in [
        "- [x] 리뷰 완료",
        "---",
        "> [!NOTE]",
        "▾ ",
        "1. 먼저 확인",
        "2. ",
    ] {
        assert!(md.contains(marker), "{marker}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
