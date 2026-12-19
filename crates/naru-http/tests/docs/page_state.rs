use super::*;
#[path = "page_style.rs"]
mod page_style;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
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
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
                 VALUES($1,$2,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [
        parent,
        child,
        b,
        c,
        d,
        anchor,
        nested,
        block_b,
        block_c,
        block_d,
    ] = std::array::from_fn(|_| Uuid::new_v4());
    sqlx::query("INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES
        ($1,$2,NULL,0,'보관대상'), ($1,$3,$2,0,'세부안내'), ($1,$4,NULL,1,'나'), ($1,$5,NULL,2,'삭제대상'), ($1,$6,NULL,3,'다')")
        .bind(doc).bind(parent).bind(child).bind(b).bind(d).bind(c).execute(pool).await.unwrap();
    for (page, id, text) in [
        (parent, anchor, "첫번째"),
        (child, nested, "자손의원문"),
        (b, block_b, "둘째"),
        (c, block_c, "셋째"),
        (d, block_d, "휴지통원문"),
    ] {
        sqlx::query("INSERT INTO docs_blocks(document_id,page_id,id,position,body,last_seq) VALUES ($1,$2,$3,0,$4,0)")
            .bind(doc).bind(page).bind(id).bind(text).execute(pool).await.unwrap();
    }
    let read = async |page: Option<Uuid>| {
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, body) = owner.request(&app, &url, None).await;
        assert_eq!(status, 200);
        body
    };
    let op = |seq: i64, page: Option<Uuid>, block: Uuid, action: Value| json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"pageId":page,"blockId":block,"operation":action});
    let state = |seq, page, block, id: Uuid, status: &str| {
        op(
            seq,
            page,
            block,
            json!({"action":"setPageState","id":id,"state":status}),
        )
    };
    let check = async |req: &Value, status: u16| {
        let (code, data) = owner.request(&app, &ops, Some(req)).await;
        assert_eq!(code, status, "{}", req["operation"]);
        if status == 200 {
            assert_eq!(data["seq"], req["baseSeq"].as_i64().unwrap() + 1);
        }
    };
    let attach = async |seq: i64| {
        let url = format!(
            "{path}/attachments?pageId={child}&blockId={nested}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        );
        attachments::upload(&app, &owner, &url, "원본.txt", "자료")
            .await
            .0
    };
    assert_eq!(attach(0).await, 200);
    let original = read(Some(child)).await;
    let attachment = original["blocks"][1]["attachment"]["id"].as_str().unwrap();
    let download = async || {
        owner
            .request(&app, &format!("{path}/attachments/{attachment}"), None)
            .await
            .0
    };
    check(&state(1, None, a, doc, "locked"), 422).await;
    check(
        &state(1, Some(parent), anchor, Uuid::new_v4(), "locked"),
        422,
    )
    .await;
    check(&state(1, Some(parent), block_c, parent, "locked"), 409).await;
    let lock = state(1, Some(parent), anchor, parent, "locked");
    assert_eq!(guest.request(&app, &ops, Some(&lock)).await.0, 403);
    check(&lock, 200).await;
    check(&lock, 200).await;
    check(&state(1, Some(parent), anchor, parent, "active"), 409).await;
    check(&state(2, Some(parent), anchor, parent, "trashed"), 422).await;
    let locked = read(Some(child)).await;
    assert_eq!(locked["blocks"], original["blocks"]);
    assert_eq!(locked["pageState"], "locked");
    assert_eq!(locked["canEdit"], false);
    assert!(locked["undo"].is_null());
    let blocked = async |seq: i64| {
        assert_eq!(attach(seq).await, 409);
        let change = json!({"pageId":child,"blockId":nested,"baseSeq":seq,"changeId":Uuid::new_v4(),"text":"금지"});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&change))
                .await
                .0,
            409
        );
        for action in [
            json!({"action":"add"}),
            json!({"action":"duplicatePage","id":Uuid::new_v4(),"title":"제한된 사본"}),
            json!({"action":"undo","targetSeq":1}),
            json!({"action":"renamePage","title":"변경"}),
            json!({"action":"movePage","parentId":null,"position":0}),
        ] {
            check(&op(seq, Some(child), nested, action), 409).await;
        }
        check(
            &op(
                seq,
                Some(b),
                block_b,
                json!({"action":"movePage","parentId":child,"position":0}),
            ),
            409,
        )
        .await;
        check(&state(seq, Some(child), nested, child, "locked"), 409).await;
    };
    blocked(2).await;
    let root_edit = json!({"blockId":a,"baseSeq":2,"changeId":Uuid::new_v4(),"text":"첫페이지"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&root_edit))
            .await
            .0,
        200
    );
    check(&state(3, Some(parent), anchor, parent, "active"), 200).await;
    assert_eq!(read(Some(child)).await["undo"], original["undo"]);
    check(&state(4, Some(parent), anchor, parent, "archived"), 200).await;
    check(&state(5, Some(d), block_d, d, "trashed"), 200).await;
    blocked(6).await;
    assert_eq!(download().await, 404);
    let home = read(None).await;
    assert_eq!(home["inactivePages"].as_array().unwrap().len(), 2);
    let view = guest.request(&app, &path, None).await.1;
    assert_eq!(view["inactivePages"], json!([]));
    assert_eq!(view["pages"].as_array().unwrap().len(), 2);
    let hidden = read(Some(child)).await;
    assert_eq!(hidden["pageState"], "archived");
    assert_eq!(hidden["blocks"], json!([]));
    assert!(hidden["undo"].is_null());
    assert!(!hidden.to_string().contains("세부안내"));
    assert!(
        docs_packages::capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(saved["pages"][0]["state"], "archived");
    assert_eq!(saved["pages"][3]["state"], "trashed");
    assert!(saved["blocks"].to_string().contains("자손의원문"));
    assert!(zip.by_name(&format!("attachments/{attachment}")).is_ok());
    for name in ["document.md", "blocks.csv"] {
        let mut data = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        assert!(data.contains("첫페이지") && data.contains("둘째"));
        for hidden in [
            "자손의원문",
            "원본.txt",
            "휴지통원문",
            "보관대상",
            "세부안내",
            "삭제대상",
        ] {
            assert!(!data.contains(hidden));
        }
    }

    let relocate = |seq, position: i32| {
        op(
            seq,
            Some(c),
            block_c,
            json!({"action":"movePage","parentId":null,"position":position}),
        )
    };
    check(&relocate(6, 1), 200).await;
    assert_eq!(read(None).await["pages"][0]["id"], json!(b));
    check(&relocate(7, 0), 200).await;
    assert_eq!(read(None).await["pages"][0]["id"], json!(c));
    check(&state(8, None, a, parent, "active"), 200).await;
    check(&state(9, None, a, d, "active"), 200).await;
    let restored = read(Some(child)).await;
    assert_eq!(restored["blocks"], original["blocks"]);
    assert_eq!(restored["undo"], original["undo"]);
    for (i, id) in [parent, child, c, d, b].iter().enumerate() {
        assert_eq!(restored["pages"][i]["id"], json!(id));
    }
    check(&state(10, Some(child), nested, child, "locked"), 200).await;
    check(&state(11, Some(parent), anchor, parent, "trashed"), 200).await;
    check(&state(12, None, a, parent, "active"), 200).await;
    assert_eq!(read(Some(child)).await["pageState"], "locked");
    // 활성 부모를 복제해도 자손의 상태를 우회할 수 없다. 복원한 뒤에는 복제가 가능하다.
    let copy = Uuid::new_v4();
    let duplicate = |seq| {
        op(
            seq,
            Some(parent),
            anchor,
            json!({"action":"duplicatePage","id":copy,"title":"상위 사본"}),
        )
    };
    let mut seq = 13;
    for status in ["locked", "archived", "trashed"] {
        if status != "locked" {
            check(&state(seq, Some(child), nested, child, status), 200).await;
            seq += 1;
        }
        let before = read(None).await;
        check(&duplicate(seq), 409).await;
        assert_eq!(read(None).await, before);
        let restore = if status == "locked" {
            state(seq, Some(child), nested, child, "active")
        } else {
            state(seq, None, a, child, "active")
        };
        check(&restore, 200).await;
        seq += 1;
    }
    let request = duplicate(seq);
    check(&request, 200).await;
    check(&request, 200).await;
    let copied = read(Some(copy)).await;
    assert_eq!(copied["pages"].as_array().unwrap().len(), 7);
    assert_eq!(copied["headSeq"], seq + 1);
    assert_eq!(copied["pages"][2]["id"], json!(copy));
    assert_eq!(copied["pages"][3]["parentId"], json!(copy));
    std::fs::remove_dir_all(root).unwrap();
}
