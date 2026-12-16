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
    sqlx::query("UPDATE docs_blocks SET body='기존 문단' WHERE document_id=$1 AND id=$2")
        .bind(doc)
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    run_migrations(pool).await.unwrap();
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
      .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&folder);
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

    let id = |v: &Value| Uuid::parse_str(v["blockId"].as_str().unwrap()).unwrap();
    let wrap = request(0, a, json!({"action":"wrapTabs"}));
    assert_eq!(guest.request(&app, &ops, Some(&wrap)).await.0, 403);
    for _ in 0..2 {
        let (status, result) = owner.request(&app, &ops, Some(&wrap)).await;
        assert_eq!(status, 200);
        assert_eq!(result["seq"], 1);
    }
    let snap = read().await;
    let blocks = &snap["blocks"];
    let root = id(&blocks[0]);
    let panel = id(&blocks[1]);
    let other = id(&blocks[3]);
    assert_eq!(id(&blocks[2]), a);
    assert_eq!(blocks[2]["text"], "기존 문단");
    assert_eq!(blocks[2]["parentId"], json!(panel));
    apply(0, b, json!({"action":"wrapColumns"}), 409).await;
    for (target, op) in [
        (root, json!({"action":"convert","kind":"paragraph"})),
        (panel, json!({"action":"renamePanel","name":"   "})),
        (panel, json!({"action":"split","offset":0})),
        (a, json!({"action":"outdent"})),
        (a, json!({"action":"wrapTabs"})),
        (a, json!({"action":"delete"})),
        (a, json!({"action":"moveIntoPanel","panel":other})),
        (b, json!({"action":"moveIntoPanel","panel":Uuid::new_v4()})),
        (
            root,
            json!({"action":"batch","command":"delete","ids":[root,panel]}),
        ),
        (
            root,
            json!({"action":"formatRanges","ranges":[{"blockId":root,"start":0,"end":1},{"blockId":panel,"start":0,"end":1}],"kind":"bold","remove":false}),
        ),
    ] {
        apply(1, target, op, 422).await;
    }
    let write = async |seq: i64, block: Uuid, s: &str| {
        owner
            .request(
                &app,
                &format!("{path}/changes"),
                Some(&json!({"changeId":Uuid::new_v4(),"blockId":block,"baseSeq":seq,"text":s})),
            )
            .await
            .0
    };
    assert_eq!(write(1, panel, "직접 입력").await, 422);
    apply(1, panel, json!({"action":"renamePanel","name":"초안"}), 200).await;
    apply(2, root, json!({"action":"addPanel","name":"검토"}), 200).await;
    apply(3, b, json!({"action":"moveIntoPanel","panel":other}), 200).await;
    assert_eq!(write(4, b, "확인").await, 200);
    apply(5, panel, json!({"action":"move","position":3}), 200).await;
    apply(6, panel, json!({"action":"removePanel"}), 200).await;
    assert_eq!(read().await["blocks"][4]["blockId"], json!(a));
    apply(7, root, json!({"action":"unwrapLayout"}), 200).await;
    assert_eq!(read().await["blocks"][2]["blockId"], json!(a));
    apply(8, root, json!({"action":"undo","targetSeq":8}), 200).await;
    assert_eq!(read().await["blocks"][0]["kind"], "tabs");
    apply(9, panel, json!({"action":"undo","targetSeq":7}), 200).await;
    assert_eq!(read().await["blocks"][4]["text"], "초안");
    apply(10, panel, json!({"action":"redo","targetSeq":7}), 200).await;
    apply(11, root, json!({"action":"duplicate"}), 200).await;
    let snap = read().await;
    let blocks = snap["blocks"].as_array().unwrap();
    let (left, right) = blocks.split_at(blocks.len() / 2);
    assert_eq!(left.len(), right.len());
    for (x, y) in left.iter().zip(right) {
        assert_ne!(id(x), id(y));
        assert_eq!(x["text"], y["text"]);
        assert_eq!(x["kind"], y["kind"]);
        if !y["parentId"].is_null() {
            assert!(right.iter().any(|p| p["blockId"] == y["parentId"]));
        }
    }
    apply(12, root, json!({"action":"afterLayout"}), 200).await;
    let p = id(&read().await["blocks"][left.len()]);
    apply(13, p, json!({"action":"wrapColumns"}), 200).await;
    let snap = read().await;
    let columns = id(&snap["blocks"][left.len()]);
    let column = id(&snap["blocks"][left.len() + 1]);
    apply(14, column, json!({"action":"removePanel"}), 422).await;
    apply(
        14,
        columns,
        json!({"action":"addPanel","name":"세 번째"}),
        200,
    )
    .await;
    apply(15, column, json!({"action":"removePanel"}), 200).await;
    assert_eq!(read().await["blocks"][left.len() + 2]["blockId"], json!(p));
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
        zip::ZipArchive::new(Cursor::new(std::fs::read(folder.join(object)).unwrap())).unwrap();
    let mut read_zip = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };

    let blocks =
        serde_json::from_str::<Value>(&read_zip("document.json")).unwrap()["blocks"].clone();
    assert_eq!(blocks[0]["kind"], "tabs");
    assert_eq!(blocks[1]["parentId"], json!(root));
    assert_eq!(blocks[left.len()]["kind"], "columns");
    assert_eq!(read_zip("document.md").matches("기존 문단").count(), 2);
    assert_eq!(read_zip("blocks.csv").matches(",tab,").count(), 4);
    drop(zip);
    // 같은 문서에서도 다른 페이지의 단·탭으로 본문을 옮길 수 없다.
    let page = Uuid::new_v4();
    apply(
        16,
        root,
        json!({"action":"createPage","id":page,"title":"전시"}),
        200,
    )
    .await;
    let sub = async |page: Uuid| {
        owner
            .request(&app, &format!("{path}?pageId={page}"), None)
            .await
            .1
    };
    let block = id(&sub(page).await["blocks"][0]);
    let on_page = |seq: i64, op: Value| {
        let mut req = request(seq, block, op);
        req["pageId"] = json!(page);
        req
    };
    let submit = async |req: &Value| owner.request(&app, &ops, Some(req)).await.0;
    assert_eq!(
        submit(&on_page(
            17,
            json!({"action":"moveIntoPanel","panel":other})
        ))
        .await,
        422
    );
    let setup = on_page(17, json!({"action":"wrapTabs"}));
    assert_eq!(submit(&setup).await, 200);
    let copy = Uuid::new_v4();
    assert_eq!(
        submit(&on_page(
            18,
            json!({"action":"duplicatePage","id":copy,"title":"전시 사본"})
        ))
        .await,
        200
    );
    let original = sub(page).await;
    let cloned = sub(copy).await;
    for i in 0..5 {
        assert_ne!(
            original["blocks"][i]["blockId"],
            cloned["blocks"][i]["blockId"]
        );
        assert_eq!(original["blocks"][i]["kind"], cloned["blocks"][i]["kind"]);
    }
    assert_eq!(
        cloned["blocks"][2]["parentId"],
        cloned["blocks"][1]["blockId"]
    );
    assert_eq!(
        submit(&on_page(
            19,
            json!({"action":"setPageState","id":page,"state":"locked"})
        ))
        .await,
        200
    );
    assert_eq!(submit(&setup).await, 409);
    let mut add = on_page(20, json!({"action":"addPanel","name":"추가"}));
    add["blockId"] = original["blocks"][0]["blockId"].clone();
    assert_eq!(submit(&add).await, 409);
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let guest_cmd = request(20, root, json!({"action":"addPanel","name":"편집자"}));
    assert_eq!(guest.request(&app, &ops, Some(&guest_cmd)).await.0, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &ops, Some(&guest_cmd)).await.0, 404);
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    assert_eq!(read().await["headSeq"], 21);
    std::fs::remove_dir_all(folder).unwrap();
}
