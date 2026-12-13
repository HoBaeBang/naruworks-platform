use super::*;
use naru_adapters::persistence::docs_packages::{capture, cleanup};
use naru_core::application::ports::ObjectStore;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

async fn upload(app: &Router, client: &Client, path: &str, name: &str, data: &str) -> (u16, Value) {
    let body = format!(
        "--naru\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: text/plain\r\n\r\n{data}\r\n--naru--\r\n"
    );
    let req = Request::post(path)
        .header(header::COOKIE, &client.cookie)
        .header("x-csrf-token", &client.csrf)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=naru")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    (
        status,
        serde_json::from_slice(&to_bytes(res.into_body(), 16384).await.unwrap()).unwrap(),
    )
}
pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        doc,
        file,
        a,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let url = format!(
        "{path}/attachments?blockId={a}&baseSeq=0&changeId={}",
        Uuid::new_v4()
    );
    let name = "회의 자료.txt";
    let data = "일정 확인";
    assert_eq!(upload(&app, &guest, &url, name, data).await.0, 403);
    assert_eq!(upload(&app, &owner, &url, name, "").await.0, 422);
    assert_eq!(upload(&app, &owner, &url, "../bad", data).await.0, 422);
    let oversized = "a".repeat(naru_core::application::docs::MAX_ATTACHMENT_BYTES + 1);
    assert_eq!(upload(&app, &owner, &url, name, &oversized).await.0, 422);
    let result = upload(&app, &owner, &url, name, data).await;
    assert_eq!(result.0, 200);
    assert_eq!(upload(&app, &owner, &url, name, data).await, result);
    assert_eq!(upload(&app, &owner, &url, name, "변경").await.0, 409);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_package_cleanup")
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
    let block = &result.1["createdBlockId"];
    let snapshot = owner.request(&app, &path, None).await.1;
    let b = &snapshot["blocks"][1];
    assert_eq!(&b["blockId"], block);
    assert_eq!(b["kind"], "attachment");
    let info = &b["attachment"];
    assert_eq!(info["name"], name);
    assert_eq!(info["size"], data.len());
    assert_eq!(info["sha256"], format!("{:x}", Sha256::digest(data)));
    let id = info["id"].as_str().unwrap();
    let get = async |client: &Client| {
        let req = Request::get(format!("{path}/attachments/{id}"))
            .header(header::COOKIE, &client.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    let res = get(&guest).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert!(
        res.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(to_bytes(res.into_body(), 1024).await.unwrap(), data);
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get(&guest).await.status(), 404);
    let op = async |seq: i64, operation: Value| {
        owner.request(&app,&format!("{path}/blocks"),Some(&json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"blockId":block,"operation":operation}))).await
    };
    assert_eq!(
        op(1, json!({"action":"convert","kind":"paragraph"}))
            .await
            .0,
        422
    );
    assert_eq!(op(1, json!({"action":"delete"})).await.0, 200);
    cleanup(pool, &store).await.unwrap();
    assert_eq!(get(&owner).await.status(), 404);
    assert_eq!(op(2, json!({"action":"undo","targetSeq":2})).await.0, 200);
    assert_eq!(get(&owner).await.status(), 200);
    assert_eq!(op(3, json!({"action":"duplicate"})).await.0, 200);
    let candidate = async || capture(pool, doc).await.unwrap().unwrap();
    assert!(candidate().await.publish(pool, &store).await.unwrap());
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    assert_eq!(zip.len(), 5);
    let mut read = |path: &str| {
        let mut buf = String::new();
        zip.by_name(path).unwrap().read_to_string(&mut buf).unwrap();
        buf
    };
    let entry = format!("attachments/{id}");
    assert_eq!(read(&entry), data);
    let manifest: Value = serde_json::from_str(&read("manifest.json")).unwrap();
    assert_eq!(manifest["files"][&entry]["sha256"], info["sha256"]);
    let json: Value = serde_json::from_str(&read("document.json")).unwrap();
    assert_eq!(json["attachments"], json!([info]));
    assert_eq!(json["blocks"][2]["attachmentId"], id);
    assert_eq!(op(4, json!({"action":"add"})).await.0, 200);
    let key: String =
        sqlx::query_scalar("SELECT object_key FROM docs_attachments WHERE document_id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap();
    store.delete_if_exists(&key).await.unwrap();
    assert!(candidate().await.publish(pool, &store).await.is_err());
    assert_eq!(sqlx::query_scalar::<_,String>("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap(),object);
    std::fs::remove_dir_all(root).unwrap();
}

// 복제된 블록은 파일을 한 번만 계산한다. 문서 한도에 도달해도 지금까지의 승인 기록은 유지한다.
pub(super) async fn limits(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key, owner, doc, a, ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let url = |seq: i64| {
        format!(
            "{path}/attachments?blockId={a}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        )
    };
    let data = "a".repeat(10 * 1024 * 1024);
    let result = upload(&app, &owner, &url(0), "원본.txt", &data).await;
    assert_eq!(result.0, 200);
    let block = &result.1["createdBlockId"];
    let duplicate = json!({"baseSeq":1,"changeId":Uuid::new_v4(),"blockId":block,"operation":{"action":"duplicate"}});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/blocks"), Some(&duplicate))
            .await
            .0,
        200
    );
    for seq in 2..4 {
        assert_eq!(
            upload(&app, &owner, &url(seq), "첨부.txt", &data).await.0,
            200
        );
    }
    assert_eq!(
        upload(
            &app,
            &owner,
            &url(4),
            "마지막.txt",
            &data[..2 * 1024 * 1024]
        )
        .await
        .0,
        200
    );
    assert_eq!(upload(&app, &owner, &url(5), "초과.txt", "1").await.0, 422);
    assert_eq!(owner.request(&app, &path, None).await.1["headSeq"], 5);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_attachments")
            .fetch_one(pool)
            .await
            .unwrap(),
        4
    );
    std::fs::remove_dir_all(root).unwrap();
}
