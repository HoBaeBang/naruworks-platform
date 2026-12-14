use super::*;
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
    let read = async |page: Uuid| {
        let (status, body) = owner
            .request(&app, &format!("{path}?pageId={page}"), None)
            .await;
        assert_eq!(status, 200);
        body
    };

    // 두 단계 자손과 원본의 다음 형제를 준비한다.
    let [source, child, leaf, sibling, block, media_anchor, copy] =
        std::array::from_fn(|_| Uuid::new_v4());
    sqlx::query("INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES
        ($1,$2,NULL,0,'행사'), ($1,$3,$2,0,'일정'), ($1,$4,$3,0,'녹음'), ($1,$5,NULL,1,'다음 행사')")
        .bind(doc).bind(source).bind(child).bind(leaf).bind(sibling).execute(pool).await.unwrap();
    sqlx::query(r#"INSERT INTO docs_blocks(document_id,page_id,id,parent_id,position,body,kind,checked,marks,cells,last_seq) VALUES
        ($1,$2,$6,NULL,0,'계획','toggle',false,'[]',NULL,0),
        ($1,$2,gen_random_uuid(),$6,1,'준비','checklist',true,'[{"start":0,"end":2,"kind":"bold"}]',NULL,0),
        ($1,$3,gen_random_uuid(),NULL,0,'','table',false,'[]','[["구분","시간"],["발표","오전"]]',0),
        ($1,$4,$7,NULL,0,'자료','paragraph',false,'[]',NULL,0),
        ($1,$5,gen_random_uuid(),NULL,0,'다음','paragraph',false,'[]',NULL,0)"#)
        .bind(doc).bind(source).bind(child).bind(leaf).bind(sibling).bind(block).bind(media_anchor)
        .execute(pool).await.unwrap();
    let audio = include_bytes!("../fixtures/notes.mp3");
    let upload = format!(
        "{path}/attachments?pageId={leaf}&blockId={media_anchor}&baseSeq=0&changeId={}",
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(&app, &owner, &upload, "녹음.mp3", audio)
            .await
            .0,
        200
    );
    let original = read(source).await;
    let recording = read(leaf).await;
    assert_eq!(recording["undo"]["seq"], 1);
    let request = |id: Uuid, title: &str| {
        json!({"pageId":source,"blockId":block,"changeId":Uuid::new_v4(),
        "baseSeq":1,"operation":{"action":"duplicatePage","id":id,"title":title}})
    };
    let valid = request(copy, &"가".repeat(200));
    let submit = async |body: &Value| owner.request(&app, &ops, Some(body)).await.0;
    for bad in [
        request(doc, "사본"),
        request(Uuid::nil(), "사본"),
        request(copy, " "),
        request(copy, "한\n줄"),
        request(copy, &"가".repeat(201)),
    ] {
        assert_eq!(submit(&bad).await, 422);
    }
    let mut bad = valid.clone();
    bad["pageId"] = Value::Null;
    bad["blockId"] = json!(a);
    assert_eq!(submit(&bad).await, 422);
    bad["pageId"] = json!(source);
    assert_eq!(submit(&bad).await, 409);
    bad = valid.clone();
    bad["baseSeq"] = json!(0);
    assert_eq!(submit(&bad).await, 409);
    let other = owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"별도 문서","folderId":null})),
        )
        .await
        .1;
    let foreign = format!(
        "/api/v1/docs/documents/{}/blocks",
        other["documentId"].as_str().unwrap()
    );
    assert_eq!(owner.request(&app, &foreign, Some(&valid)).await.0, 404);
    assert_eq!(guest.request(&app, &ops, Some(&valid)).await.0, 403);
    // 형제 순서 갱신 뒤 중복 ID로 삽입에 실패해도 트리와 순번은 그대로다.
    assert_eq!(submit(&request(sibling, "중복")).await, 409);
    assert_eq!(read(source).await, original);

    let (first, retry) = tokio::join!(
        owner.request(&app, &ops, Some(&valid)),
        owner.request(&app, &ops, Some(&valid))
    );
    assert_eq!(first.0, 200);
    assert_eq!(first.1["seq"], 2);
    assert_eq!(retry, first);
    let mut changed = valid.clone();
    changed["operation"]["title"] = json!("같은 변경 ID");
    assert_eq!(submit(&changed).await, 409);
    let copied = read(copy).await;
    let pages = copied["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 7);
    assert_eq!(pages[3]["id"], json!(copy));
    assert_eq!(pages[3]["title"], "가".repeat(200));
    assert_eq!(pages[3]["position"], 1);
    assert_eq!(pages[4]["parentId"], json!(copy));
    assert_eq!(pages[4]["title"], "일정");
    assert_eq!(pages[5]["parentId"], pages[4]["id"]);
    assert_eq!(pages[5]["title"], "녹음");
    assert_eq!(pages[6]["id"], json!(sibling));
    assert_eq!(pages[6]["position"], 2);
    let copied_child = serde_json::from_value(pages[4]["id"].clone()).unwrap();
    let copied_leaf = serde_json::from_value(pages[5]["id"].clone()).unwrap();
    for (src, dst) in [(source, copy), (child, copied_child), (leaf, copied_leaf)] {
        let before = read(src).await;
        let after = read(dst).await;
        assert_eq!(after["headSeq"], 2);
        assert!(after["undo"].is_null() && after["redo"].is_null());
        let mut expected = before["blocks"].clone();
        for (i, b) in expected.as_array_mut().unwrap().iter_mut().enumerate() {
            let new_id = &after["blocks"][i]["blockId"];
            assert_ne!(b["blockId"], *new_id);
            b["blockId"] = new_id.clone();
            b["lastSeq"] = json!(2);
            if !b["parentId"].is_null() {
                b["parentId"] = after["blocks"][0]["blockId"].clone();
            }
        }
        assert_eq!(after["blocks"], expected);
    }
    assert_eq!(read(leaf).await["undo"], recording["undo"]);
    let viewer = guest
        .request(&app, &format!("{path}?pageId={copied_leaf}"), None)
        .await
        .1;
    assert_eq!(viewer["canEdit"], false);
    assert_eq!(viewer["blocks"][1]["media"]["mime"], "audio/mpeg");
    let edit = json!({"pageId":copy,"blockId":copied["blocks"][0]["blockId"],"baseSeq":2,
        "changeId":Uuid::new_v4(),"text":"사본 편집"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&edit))
            .await
            .0,
        200
    );
    assert_eq!(read(copy).await["blocks"][0]["text"], "사본 편집");
    assert_eq!(read(source).await["blocks"], original["blocks"]);
    assert_eq!(owner.request(&app, &ops, Some(&valid)).await, first);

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
    assert_eq!(saved["pages"], copied["pages"]);
    assert_eq!(saved["snapshotSeq"], 3);
    assert_eq!(saved["attachments"].as_array().unwrap().len(), 1);
    let attachment = saved["attachments"][0]["id"].as_str().unwrap();
    let mut bytes = Vec::new();
    zip.by_name(&format!("attachments/{attachment}"))
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, audio);
    for name in ["document.md", "blocks.csv"] {
        let mut data = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        assert!(data.find("계획").unwrap() < data.find("사본 편집").unwrap());
        let reference = if name == "document.md" {
            format!("attachments/{attachment}")
        } else {
            "녹음.mp3".to_owned()
        };
        assert_eq!(data.matches(&reference).count(), 2);
    }
    // 승인 기록의 기준 블록은 원본의 문자 좌표에 영향을 주지 않는다.
    for text in ["가", "나"] {
        let insert = json!({"pageId":source,"blockId":block,"baseSeq":1,"changeId":Uuid::new_v4(),
            "range":{"start":2,"end":2},"text":text});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&insert))
                .await
                .0,
            200
        );
    }
    assert_eq!(read(source).await["blocks"][0]["text"], "계획가나");
    assert_eq!(read(copy).await["blocks"][0]["text"], "사본 편집");

    // 편집자도 복제할 수 있지만 공유 회수 뒤에는 같은 승인 요청도 재전송할 수 없다.
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let mut single = request(Uuid::new_v4(), "녹음 사본");
    single["pageId"] = json!(copied_leaf);
    single["blockId"] = viewer["blocks"][0]["blockId"].clone();
    single["baseSeq"] = json!(5);
    assert_eq!(guest.request(&app, &ops, Some(&single)).await.0, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &ops, Some(&single)).await.0, 404);
    assert_eq!(read(copy).await["headSeq"], 6);
    std::fs::remove_dir_all(root).unwrap();
}
