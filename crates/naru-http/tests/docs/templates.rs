use super::*;
use naru_adapters::persistence::docs_packages;
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

// 미리보기와 사본은 ID가 달라도 같은 순서와 부모 관계, 서식을 가져야 한다.
fn shape(blocks: &Value) -> Vec<Value> {
    let list = blocks.as_array().unwrap();
    list.iter()
        .map(|b| {
            let parent = b["parentId"]
                .as_str()
                .map(|p| list.iter().position(|item| item["blockId"] == p).unwrap());
            json!([
                b["kind"],
                b["text"],
                b["checked"],
                b["marks"],
                parent,
                b["lastSeq"]
            ])
        })
        .collect()
}

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner, guest, key, ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let catalog = "/api/v1/docs/templates";
    let documents = "/api/v1/docs/documents";
    let storage = "/api/v1/docs/storage-folder";
    let request = |id: &str| json!({"title":"개발 회의","templateId":id});
    let meeting = request("meeting-ko-v1");
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_documents")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let initial = count().await;
    assert_eq!(owner.request(&app, catalog, None).await.0, 404);
    assert_eq!(owner.request(&app, documents, Some(&meeting)).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let (status, items) = owner.request(&app, catalog, None).await;
    assert_eq!(status, 200);
    let items = items.as_array().unwrap();
    assert_eq!(items.len(), 6);
    for language in ["ko", "en"] {
        assert_eq!(
            items.iter().filter(|t| t["language"] == language).count(),
            3
        );
    }
    for id in ["", "meeting-ko-v0", "unknown"] {
        assert_eq!(
            owner.request(&app, documents, Some(&request(id))).await.0,
            422
        );
    }
    for payload in [
        json!({"title":"개발 회의","templateId":null}),
        json!({"title":"개발 회의","templateId":"meeting-ko-v1","blocks":[]}),
    ] {
        let req = Request::post(documents)
            .header(header::COOKIE, &owner.cookie)
            .header("x-csrf-token", &owner.csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 422);
    }
    // 중간에 블록 저장이 실패해도 첫 폴더와 문서가 남지 않는다.
    sqlx::query("ALTER TABLE docs_blocks ADD CONSTRAINT template_rollback CHECK (kind <> 'checklist') NOT VALID")
        .execute(pool).await.unwrap();
    assert_eq!(owner.request(&app, documents, Some(&meeting)).await.0, 500);
    sqlx::query("ALTER TABLE docs_blocks DROP CONSTRAINT template_rollback")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(count().await, initial);
    assert_eq!(
        owner.request(&app, storage, None).await.1["folderId"],
        Value::Null
    );
    let leftovers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM drive_items WHERE owner_id=$1 AND name IN ('개발 회의','naru-docs')",
    )
    .bind(owner.member)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(leftovers, 0);

    let mut ids = HashSet::new();
    let mut copies = Vec::new();
    let first = items.iter().find(|t| t["id"] == "meeting-ko-v1").unwrap();
    for template in items.iter().chain(std::iter::once(first)) {
        let id = template["id"].as_str().unwrap();
        let (status, created) = owner.request(&app, documents, Some(&request(id))).await;
        assert_eq!(status, 201);
        let path = format!("{documents}/{}", created["documentId"].as_str().unwrap());
        let saved = owner.request(&app, &path, None).await.1;
        assert_eq!(saved["isOwner"], true);
        assert_eq!(saved["canEdit"], true);
        assert_eq!(saved["headSeq"], 0);
        assert_eq!(shape(&template["blocks"]), shape(&saved["blocks"]));
        assert!(ids.insert(saved["documentId"].as_str().unwrap().to_owned()));
        assert!(ids.insert(saved["driveFileId"].as_str().unwrap().to_owned()));
        for (b, preview) in saved["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .zip(template["blocks"].as_array().unwrap())
        {
            assert!(ids.insert(b["blockId"].as_str().unwrap().to_owned()));
            assert_ne!(b["blockId"], preview["blockId"]);
        }
        assert_eq!(guest.request(&app, &path, None).await.0, 404);
        if id == "meeting-ko-v1" {
            copies.push((path, saved));
        }
    }
    let folder = owner.request(&app, storage, None).await.1["folderId"].clone();
    assert!(folder.is_string());
    let foreign = json!({"title":"다른 폴더","folderId":folder,"templateId":"weekly-en-v1"});
    assert_eq!(guest.request(&app, documents, Some(&foreign)).await.0, 404);
    assert_eq!(
        guest.request(&app, storage, None).await.1["folderId"],
        Value::Null
    );
    assert_eq!(count().await, initial + 7);
    let (path, original) = &copies[0];
    let change = json!({"changeId":Uuid::new_v4(),"baseSeq":0,"blockId":original["blocks"][0]["blockId"],"text":"새 회의 일정"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&change))
            .await
            .0,
        200
    );
    assert_eq!(
        owner.request(&app, path, None).await.1["blocks"][0]["text"],
        "새 회의 일정"
    );
    let (path, copy) = &copies[1];
    assert_eq!(
        owner.request(&app, path, None).await.1["blocks"],
        copy["blocks"]
    );

    let doc = Uuid::parse_str(copy["documentId"].as_str().unwrap()).unwrap();
    docs_packages::capture(pool, doc)
        .await
        .unwrap()
        .unwrap()
        .publish(pool, &store)
        .await
        .unwrap();
    let file = Uuid::parse_str(copy["driveFileId"].as_str().unwrap()).unwrap();
    let object: String = sqlx::query_scalar(
        "SELECT r.object_key FROM file_revisions r
         JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1",
    )
    .bind(file)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut archive =
        zip::ZipArchive::new(Cursor::new(std::fs::read(root.join(object)).unwrap())).unwrap();
    let mut read = |name: &str| {
        let mut s = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    };
    let zip = serde_json::from_str::<Value>(&read("document.json")).unwrap();
    assert_eq!(zip["blocks"][0]["marks"][0]["kind"], "bold");
    assert_eq!(zip["blocks"][4]["parentId"], copy["blocks"][3]["blockId"]);
    assert!(read("document.md").contains("- [ ] 담당자와 기한 정하기"));
    assert!(read("blocks.csv").contains(",checklist,"));
    std::fs::remove_dir_all(root).unwrap();
}
