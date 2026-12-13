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
    let set = |cells: Value| json!({"action":"setTable","cells":cells});
    let cells = json!([["구분", "내용"], ["확인 🚤", "A|B"], ["메모", "=1+2"]]);
    let req = request(0, a, set(cells.clone()));
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for bad in [
        json!([]),
        json!([[]]),
        json!([["a"], ["b", "c"]]),
        json!([["x".repeat(2049)]]),
        json!([["a\nb"]]),
        json!(vec![vec![""]; 101]),
        json!([vec![""; 21]]),
        json!(vec![vec!["a".repeat(1024)]; 65]),
    ] {
        apply(0, a, set(bad), 422).await;
    }
    let (first, second) = tokio::join!(
        owner.request(&app, &ops, Some(&req)),
        owner.request(&app, &ops, Some(&req))
    );
    assert_eq!(first, second);
    assert_eq!(first.1["seq"], 1);
    let remote = guest
        .request(&app, &format!("{path}?afterSeq=0"), None)
        .await
        .1;
    assert_eq!(remote["blocks"][0]["cells"], cells);
    assert_eq!(remote["blocks"][0]["kind"], "table");
    apply(0, a, set(json!([["충돌"]])), 409).await;
    apply(1, b, json!({"action":"indent"}), 422).await;
    apply(1, a, json!({"action":"split","offset":0}), 422).await;
    apply(1, a, json!({"action":"convert","kind":"paragraph"}), 422).await;
    apply(1,a,json!({"action":"mention","kind":"date","start":0,"end":0,"label":"2028-01-01","value":"2028-01-01"}),422).await;
    let write =
        |id: Uuid| json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":1,"text":"본문"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&write(a)))
            .await
            .0,
        422
    );
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&write(b)))
            .await
            .0,
        200
    );
    apply(2, b, set(cells.clone()), 422).await;
    apply(2, a, set(json!([["수정"]])), 200).await;
    apply(3, a, json!({"action":"undo","targetSeq":3}), 200).await;
    assert_eq!(read().await["blocks"][0]["cells"], cells);
    apply(4, a, json!({"action":"redo","targetSeq":3}), 200).await;
    assert_eq!(read().await["blocks"][0]["cells"], json!([["수정"]]));
    apply(5, a, json!({"action":"undo","targetSeq":3}), 200).await;
    apply(6, a, json!({"action":"duplicate"}), 200).await;
    assert_eq!(read().await["blocks"][1]["cells"], cells);
    apply(7, a, json!({"action":"delete"}), 200).await;
    apply(8, a, json!({"action":"undo","targetSeq":8}), 200).await;
    assert_eq!(read().await["blocks"][0]["cells"], cells);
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
    assert_eq!(
        serde_json::from_str::<Value>(&read_zip("document.json")).unwrap()["blocks"][0]["cells"],
        cells
    );
    let md = read_zip("document.md");
    assert!(md.contains("| 구분 | 내용 |\n| --- | --- |"));
    assert!(md.contains("A\\|B"));
    assert!(read_zip("blocks.csv").contains(r#"[[""구분"",""내용""]"#));
    std::fs::remove_dir_all(root).unwrap();

    apply(9, a, json!({"action":"move","position":2}), 200).await;
    let copied_cells:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM docs_edit_history h, jsonb_array_elements(h.before_blocks) row_data
        WHERE h.document_id=$1 AND h.seq=10 AND row_data ? 'cells')").bind(doc).fetch_one(pool).await.unwrap();
    assert!(!copied_cells);
    apply(10, a, json!({"action":"undo","targetSeq":10}), 200).await;
    let restored = read().await;
    assert_eq!(restored["blocks"][0]["blockId"], a.to_string());
    assert_eq!(restored["blocks"][0]["cells"], cells);
    assert_eq!(restored["blocks"][1]["cells"], cells);
    apply(11, a, set(json!([["", ""]])), 200).await;
    apply(12, a, json!({"action":"convert","kind":"paragraph"}), 200).await;
    assert!(read().await["blocks"][0].get("cells").is_none());
    apply(13, a, json!({"action":"undo","targetSeq":13}), 200).await;
    assert_eq!(read().await["blocks"][0]["cells"], json!([["", ""]]));
}
