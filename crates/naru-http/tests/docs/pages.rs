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
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let changes = format!("{path}/changes");
    let read = async |page: Option<Uuid>| {
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, body) = owner.request(&app, &url, None).await;
        assert_eq!(status, 200);
        body
    };
    let request = |seq: i64, page: Option<Uuid>, block: Uuid, operation: Value| json!({"pageId":page,"blockId":block,"changeId":Uuid::new_v4(),"baseSeq":seq,"operation":operation});
    let edit =
        async |seq: i64, page: Option<Uuid>, block: Uuid, operation: Value, expected: u16| {
            let req = request(seq, page, block, operation);
            let (status, body) = owner.request(&app, &ops, Some(&req)).await;
            assert_eq!(
                status,
                expected,
                "{operation}",
                operation = req["operation"]
            );
            if status == 200 {
                assert_eq!(body["seq"], seq + 1);
            }
        };
    let create = |id: Uuid, title: &str| json!({"action":"createPage","id":id,"title":title});
    let rename = |title: &str| json!({"action":"renamePage","title":title});
    let relocate = |parent: Option<Uuid>, position: i32| json!({"action":"movePage","parentId":parent,"position":position});
    let (x, y, z) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(read(None).await["blocks"].as_array().unwrap().len(), 2);
    for op in [
        rename("루트"),
        relocate(None, 0),
        create(x, "  "),
        create(doc, "중복"),
    ] {
        edit(0, None, a, op, 422).await;
    }
    let mut first = request(0, None, a, create(x, "기획"));
    assert_eq!(guest.request(&app, &ops, Some(&first)).await.0, 403);
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&first)).await.1["seq"], 1);
    }
    first["pageId"] = json!(x);
    assert_eq!(owner.request(&app, &ops, Some(&first)).await.0, 409);
    let px = Some(x);
    let page = read(px).await;
    assert_eq!(page["blocks"].as_array().unwrap().len(), 1);
    let block: Uuid = serde_json::from_value(page["blocks"][0]["blockId"].clone()).unwrap();
    edit(0, px, block, rename("오래된 제목"), 409).await;
    edit(1, px, block, create(y, "일정"), 200).await;
    edit(2, None, a, create(z, "자료실"), 200).await;
    for op in [
        rename(" "),
        relocate(Some(x), 0),
        relocate(Some(y), 0),
        relocate(Some(Uuid::new_v4()), 0),
        relocate(None, 2),
        relocate(None, -1),
        json!({"action":"delete"}),
    ] {
        edit(3, px, block, op, 422).await;
    }
    edit(3, px, block, relocate(None, 1), 200).await;
    assert_eq!(read(None).await["pages"][0]["id"], json!(z));
    edit(4, px, block, relocate(Some(z), 0), 200).await;
    edit(5, px, block, rename("=제품 기획"), 200).await;
    let tree = read(None).await;
    assert_eq!(
        tree["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(x))
            .unwrap()["parentId"],
        json!(z)
    );
    let child = format!("{path}?pageId={x}");
    assert_eq!(guest.request(&app, &child, None).await.1["canEdit"], false);
    let other = owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"다른 문서","folderId":null})),
        )
        .await
        .1;
    let other_path = format!(
        "/api/v1/docs/documents/{}?pageId={x}",
        other["documentId"].as_str().unwrap()
    );
    assert_eq!(owner.request(&app, &other_path, None).await.0, 404);
    let text = |id: Uuid, page: Option<Uuid>| json!({"pageId":page,"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":6,"text":"공통"});
    assert_eq!(
        owner.request(&app, &changes, Some(&text(a, px))).await.0,
        409
    );
    assert_eq!(
        owner.request(&app, &changes, Some(&text(a, None))).await.0,
        200
    );
    let mut update = text(block, px);
    assert_eq!(guest.request(&app, &changes, Some(&update)).await.0, 403);
    assert_eq!(
        owner.request(&app, &changes, Some(&update)).await.1["seq"],
        8
    );
    update["pageId"] = Value::Null;
    assert_eq!(owner.request(&app, &changes, Some(&update)).await.0, 409);
    let replace = json!({"action":"replace","query":"공통","replacement":"본문","all":true});
    edit(8, px, a, replace.clone(), 422).await;
    edit(
        8,
        px,
        block,
        json!({"action":"batch","command":"delete","ids":[block,a]}),
        422,
    )
    .await;
    edit(8,px,block,json!({"action":"formatRanges","kind":"bold","remove":false,"ranges":[{"blockId":block,"start":0,"end":1},{"blockId":a,"start":0,"end":1}]}),422).await;
    edit(8, px, block, replace, 200).await;
    edit(9, None, block, json!({"action":"undo","targetSeq":9}), 409).await;
    edit(9, px, block, json!({"action":"duplicate"}), 200).await;
    edit(10, px, block, json!({"action":"undo","targetSeq":10}), 200).await;
    edit(11, px, block, json!({"action":"redo","targetSeq":10}), 200).await;
    assert_eq!(read(px).await["blocks"][1]["text"], "본문");
    let original = read(None).await;
    assert_eq!(original["blocks"][0]["text"], "공통");
    assert_eq!(original["undo"]["seq"], 7);
    let url = format!(
        "{path}/attachments?pageId={x}&blockId={block}&baseSeq=12&changeId={}",
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(&app, &owner, &url, "도면.txt", "도면 원본")
            .await
            .0,
        200
    );
    let stale = docs_packages::capture(pool, doc).await.unwrap().unwrap();
    edit(13, px, block, rename("=최종 기획"), 200).await;
    let last = Uuid::new_v4();
    edit(14, None, a, create(last, "마무리"), 200).await;
    assert!(!stale.publish(pool, &store).await.unwrap());
    assert!(
        docs_packages::capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut unpack = |name: &str| {
        let mut body = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut body)
            .unwrap();
        body
    };
    let saved: Value = serde_json::from_str(&unpack("document.json")).unwrap();
    assert_eq!(saved["pages"], read(px).await["pages"]);
    assert_eq!(saved["snapshotSeq"], 15);
    assert_eq!(
        saved["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["pageId"] == json!(x))
            .count(),
        3
    );
    let attachment = saved["attachments"][0]["id"].as_str().unwrap();
    assert_eq!(unpack(&format!("attachments/{attachment}")), "도면 원본");
    let md = unpack("document.md");
    let csv = unpack("blocks.csv");
    for data in [md, csv.clone()] {
        let order = ["공통", "자료실", "최종 기획", "일정", "마무리"]
            .map(|title| data.find(title).unwrap());
        assert!(order.windows(2).all(|w| w[0] < w[1]));
        for text in ["공통", "본문", "최종 기획", "도면", "일정", "자료실"] {
            assert!(data.contains(text));
        }
    }
    assert!(csv.contains("'=최종 기획"));
    // 같은 문단의 두 입력 사이에 페이지 명령이 끼어도 삽입 위치를 보정한다.
    let insert = |value: &str| json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":15,"range":{"start":2,"end":2},"text":value});
    assert_eq!(
        owner.request(&app, &changes, Some(&insert(" 가"))).await.0,
        200
    );
    let extra = Uuid::new_v4();
    edit(16, None, a, create(extra, "추가"), 200).await;
    assert_eq!(
        owner.request(&app, &changes, Some(&insert(" 나"))).await.0,
        200
    );
    assert_eq!(read(None).await["blocks"][0]["text"], "공통 가 나");

    // 마지막 두 형제를 서로의 자식으로 옮기는 두 세션 중 하나만 승인해야 한다.
    let other = Client::new(pool, &key, owner.member).await;
    let before = read(None).await;
    let head = before["headSeq"].as_i64().unwrap();
    let move_under = async |id, parent| {
        let page = read(Some(id)).await;
        let anchor = serde_json::from_value(page["blocks"][0]["blockId"].clone()).unwrap();
        request(head, Some(id), anchor, relocate(Some(parent), 0))
    };
    let left = move_under(last, extra).await;
    let right = move_under(extra, last).await;
    let (one, two) = tokio::join!(
        owner.request(&app, &ops, Some(&left)),
        other.request(&app, &ops, Some(&right))
    );
    let mut expected = before["pages"].as_array().unwrap().clone();
    let (approved, moved, parent) = match (one.0.as_u16(), two.0.as_u16()) {
        (200, 409) => (one.1, last, extra),
        (409, 200) => (two.1, extra, last),
        status => panic!("상호 이동 승인과 충돌 응답 불일치 {status:?}"),
    };
    let index = expected
        .iter()
        .position(|p| p["id"] == json!(moved))
        .unwrap();
    let mut moved_page = expected.remove(index);
    let sibling = expected.last_mut().unwrap();
    assert_eq!(sibling["id"], json!(parent));
    sibling["position"] = json!(1);
    moved_page["parentId"] = json!(parent);
    moved_page["position"] = json!(0);
    expected.push(moved_page);
    let after = read(None).await;
    assert_eq!(approved["seq"], head + 1);
    assert_eq!(after["headSeq"], head + 1);
    assert_eq!(after["pages"], Value::Array(expected));

    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &child, None).await.0, 404);
    std::fs::remove_dir_all(root).unwrap();
}
