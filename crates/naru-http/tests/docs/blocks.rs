use super::*;
use naru_adapters::persistence::docs_packages;
use std::io::{Cursor, Read};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        a,
        b,
        file,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let changes = format!("{path}/changes");
    let cmd = |block: Uuid, base: i64, op: Value| json!({"changeId":Uuid::new_v4(),"baseSeq":base,"blockId":block,"operation":op});
    let edit = async |block: Uuid, base: i64, op: Value, expected: u16| {
        let (status, body) = owner.request(&app, &ops, Some(&cmd(block, base, op))).await;
        assert_eq!(status.as_u16(), expected);
        if expected == 200 {
            assert_eq!(body["seq"], base + 1);
        }
        body
    };
    let remove = json!({"action":"delete"});
    edit(b, 0, remove.clone(), 404).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
      .bind(file).bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(
        guest
            .request(&app, &ops, Some(&cmd(b, 0, remove.clone())))
            .await
            .0,
        403
    );
    edit(b, 0, remove.clone(), 200).await;
    edit(a, 1, remove.clone(), 422).await;
    edit(a, 1, json!({"action":"convert","kind":"unsupported"}), 422).await;
    let save = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":1,"text":"첫🚤문단"});
    assert_eq!(owner.request(&app, &changes, Some(&save)).await.0, 200);
    edit(a, 2, json!({"action":"split","offset":2}), 422).await;
    let split = cmd(a, 2, json!({"action":"split","offset":3}));
    let (one, two) = tokio::join!(
        owner.request(&app, &ops, Some(&split)),
        owner.request(&app, &ops, Some(&split))
    );
    assert_eq!(one, two);
    assert_eq!(one.0, 200);
    let next = Uuid::parse_str(one.1["createdBlockId"].as_str().unwrap()).unwrap();
    let reuse = json!({"changeId":split["changeId"],"blockId":a,"baseSeq":2,"text":"중복"});
    assert_eq!(owner.request(&app, &changes, Some(&reuse)).await.0, 409);
    edit(a, 2, remove.clone(), 409).await;
    edit(a, 3, json!({"action":"convert","kind":"heading2"}), 200).await;
    let copy = edit(a, 4, json!({"action":"duplicate"}), 200).await;
    let copy_id = Uuid::parse_str(copy["createdBlockId"].as_str().unwrap()).unwrap();
    edit(copy_id, 5, json!({"action":"move","position":9}), 422).await;
    edit(copy_id, 5, json!({"action":"move","position":2}), 200).await;
    let snapshot = guest
        .request(&app, &format!("{path}?afterSeq=5"), None)
        .await
        .1;
    assert_eq!(snapshot["fullSnapshot"], true);
    let blocks = snapshot["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["text"], "첫🚤");
    assert_eq!(blocks[1]["blockId"], next.to_string());
    assert_eq!(blocks[1]["text"], "문단");
    assert_eq!(blocks[2]["kind"], "heading2");
    assert_eq!(blocks[2]["blockId"], copy["createdBlockId"]);
    docs_packages::tick(pool, &store).await.unwrap();
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut read = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    assert!(read("document.md").contains("## 첫🚤"));
    assert!(read("blocks.csv").contains("heading2"));
    assert_eq!(
        serde_json::from_str::<Value>(&read("document.json")).unwrap()["blocks"][2]["id"],
        copy["createdBlockId"]
    );
    edit(copy_id, 6, remove, 200).await;
    let stale = json!({"changeId":Uuid::new_v4(),"blockId":copy_id,"baseSeq":6,"text":"삭제 중"});
    assert_eq!(owner.request(&app, &changes, Some(&stale)).await.0, 409);
    let delta = owner
        .request(&app, &format!("{path}?afterSeq=7"), None)
        .await
        .1;
    assert_eq!(delta["fullSnapshot"], false);
    assert_eq!(delta["blocks"], json!([]));
    std::fs::remove_dir_all(root).unwrap();
}
