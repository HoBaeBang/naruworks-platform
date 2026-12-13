use super::*;
use naru_adapters::persistence::docs_packages;
use std::io::{Cursor, Read};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        key,
        a,
        b,
        doc,
        file,
        ..
    } = fixture;
    let c = Uuid::new_v4();
    let d = Uuid::new_v4();
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body,kind) VALUES ($1,$2,2,'주간 정리','bullet'),($1,$3,3,'검토','quote')")
        .bind(doc).bind(c).bind(d).execute(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let edit = async |id: Uuid, base: i64, operation: Value, status: u16| {
        let req =
            json!({"blockId":id,"changeId":Uuid::new_v4(),"baseSeq":base,"operation":operation});
        let (code, reply) = owner.request(&app, &ops, Some(&req)).await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(reply["seq"], base + 1);
        }
        reply
    };
    let order = async || {
        sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
            "SELECT id,parent_id FROM docs_blocks WHERE document_id=$1 ORDER BY position",
        )
        .bind(doc)
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let indent = || json!({"action":"indent"});
    let outdent = || json!({"action":"outdent"});
    edit(a, 0, indent(), 422).await;
    edit(b, 0, outdent(), 422).await;
    edit(b, 0, indent(), 200).await;
    edit(c, 0, indent(), 409).await;
    edit(c, 1, indent(), 200).await;
    edit(c, 2, indent(), 200).await;
    edit(a, 3, json!({"action":"move","position":2}), 422).await;
    edit(c, 3, indent(), 422).await;
    assert_eq!(
        order().await,
        vec![(a, None), (b, Some(a)), (c, Some(b)), (d, None)]
    );
    let snapshot = owner
        .request(&app, &format!("{path}?afterSeq=2"), None)
        .await
        .1;
    assert_eq!(snapshot["fullSnapshot"], true);
    assert_eq!(snapshot["blocks"][2]["parentId"], b.to_string());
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
    assert_eq!(
        serde_json::from_str::<Value>(&read("document.json")).unwrap()["blocks"][2]["parentId"],
        b.to_string()
    );
    assert!(read("blocks.csv").contains(&format!(",bullet,{b},")));
    assert!(read("document.md").contains("    - 주간 정리"));
    edit(
        a,
        3,
        json!({"action":"batch","command":"down","ids":[a,b]}),
        200,
    )
    .await;
    assert_eq!(
        order().await,
        vec![(d, None), (a, None), (b, Some(a)), (c, Some(b))]
    );
    edit(
        a,
        4,
        json!({"action":"batch","command":"duplicate","ids":[a,c]}),
        200,
    )
    .await;
    let copied = order().await;
    assert_eq!(copied.len(), 7);
    assert_eq!(copied[4].1, None);
    assert_eq!(copied[5].1, Some(copied[4].0));
    assert_eq!(copied[6].1, Some(copied[5].0));
    edit(
        a,
        5,
        json!({"action":"batch","command":"delete","ids":[a,b]}),
        200,
    )
    .await;
    assert_eq!(order().await[1], (c, None));
    let parent = copied[4].0;
    let child = copied[5].0;
    let leaf = copied[6].0;
    let added = edit(parent, 6, json!({"action":"add"}), 200).await;
    let line = Uuid::parse_str(added["createdBlockId"].as_str().unwrap()).unwrap();
    assert_eq!(order().await[3], (line, Some(parent)));
    edit(line, 7, outdent(), 200).await;
    assert_eq!(
        order().await,
        vec![
            (d, None),
            (c, None),
            (parent, None),
            (child, Some(parent)),
            (leaf, Some(child)),
            (line, None)
        ]
    );
    edit(child, 8, json!({"action":"delete"}), 200).await;
    assert_eq!(order().await[3], (leaf, Some(parent)));
    let split = edit(leaf, 9, json!({"action":"split","offset":2}), 200).await;
    let second = Uuid::parse_str(split["createdBlockId"].as_str().unwrap()).unwrap();
    assert_eq!(order().await[4], (second, Some(parent)));
    let split_doc = owner.request(&app, &path, None).await.1;
    assert_eq!(split_doc["blocks"][3]["text"], "주간");
    assert_eq!(split_doc["blocks"][4]["text"], " 정리");
    let indent_req =
        json!({"changeId":Uuid::new_v4(),"blockId":second,"operation":indent(),"baseSeq":10});
    let first = owner.request(&app, &ops, Some(&indent_req)).await;
    assert_eq!(first.0, 200);
    assert_eq!(first, owner.request(&app, &ops, Some(&indent_req)).await);
    assert_eq!(order().await[4], (second, Some(leaf)));
    std::fs::remove_dir_all(root).unwrap();
}
