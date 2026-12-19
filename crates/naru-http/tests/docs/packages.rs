use super::*;
use naru_adapters::persistence::docs_packages::{capture, cleanup, pending, tick};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

async fn download(client: &Client, app: &Router, file: Uuid) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .uri(format!("/api/v1/drive/files/{file}/download"))
        .header(header::COOKIE, &client.cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    if res.status() == 200 {
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/zip")
    }
    (
        res.status(),
        to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
}

async fn current(pool: &PgPool, file: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT current_revision_id FROM drive_files WHERE item_id=$1")
        .bind(file)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn check_zip(data: &[u8], title: &str, seq: i64, body: &str) {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    assert_eq!(zip.len(), 4);
    let mut read = |name: &str| {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let manifest: Value = serde_json::from_str(&read("manifest.json")).unwrap();
    assert_eq!(manifest["snapshotSeq"], seq);
    for name in ["document.json", "document.md", "blocks.csv"] {
        let text = read(name);
        assert_eq!(
            manifest["files"][name]["sha256"],
            format!("{:x}", Sha256::digest(text.as_bytes()))
        );
        assert_eq!(manifest["files"][name]["size"], text.len());
    }
    let doc: Value = serde_json::from_str(&read("document.json")).unwrap();
    assert_eq!(doc["documentId"], manifest["documentId"]);
    assert_eq!(doc["title"], title);
    assert_eq!(doc["snapshotSeq"], seq);
    assert_eq!(doc["blocks"][0]["text"], body);
    assert_eq!(doc["blocks"][0]["lastSeq"], seq);
    assert!(read("document.md").contains(&body.replace('\n', "\n    ")));
    assert!(read("blocks.csv").contains(&body.replace('"', "\"\"")));
    if body.starts_with('=') {
        assert!(read("blocks.csv").contains("\"'="));
    }
}

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        doc,
        file,
        a,
        rev,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let write = async |base: i64, text: &str| {
        let (status, ack) = owner
            .request(
                &app,
                &format!("{path}/changes"),
                Some(&json!({
                    "changeId":Uuid::new_v4(),"blockId":a,"baseSeq":base,"text":text
                })),
            )
            .await;
        assert_eq!(status, 200);
        assert_eq!(ack["seq"], base + 1);
    };
    write(0, "첫 승인").await;
    // 저장소가 디렉터리가 아닌 경우에도 기존 버전은 유지한다.
    std::fs::write(&root, b"x").unwrap();
    assert!(
        capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .is_err()
    );
    assert_eq!(current(pool, file).await, rev);
    std::fs::remove_file(&root).unwrap();
    assert!(pending(pool).await.unwrap().contains(&doc));
    tick(pool, &store).await.unwrap();
    let first = current(pool, file).await;
    assert_ne!(first, rev);
    let first_zip = download(&owner, &app, file).await;
    assert_eq!(first_zip.0, 200);
    check_zip(&first_zip.1, "문서", 1, "첫 승인");

    write(1, "두 번째 승인").await;
    let late = capture(pool, doc).await.unwrap().unwrap();
    let text = "=1+1, \"한글\"\n다음 줄 🌊";
    write(2, text).await;
    assert_eq!(download(&owner, &app, file).await.0, 404);
    // 서버와 워커가 재시작해도 마지막으로 승인한 본문과 순번을 읽는다.
    let reopened = router_with_store(pool, &key, LocalObjectStore::new(&root));
    let snapshot = owner.request(&reopened, &path, None).await.1;
    assert_eq!(snapshot["headSeq"], 3);
    assert_eq!(snapshot["blocks"][0]["text"], text);
    let duplicate = capture(pool, doc).await.unwrap().unwrap();
    tick(pool, &LocalObjectStore::new(&root)).await.unwrap();
    let newest = current(pool, file).await;
    assert!(!late.publish(pool, &store).await.unwrap());
    assert!(!duplicate.publish(pool, &store).await.unwrap());
    assert_eq!(current(pool, file).await, newest);
    assert!(pending(pool).await.unwrap().is_empty());
    check_zip(&download(&owner, &reopened, file).await.1, "문서", 3, text);

    let rename = json!({"expectedTitle":"문서","title":"결정 사항"});
    assert_eq!(owner.send(&app, "PATCH", &path, Some(&rename)).await.0, 200);
    assert_eq!(download(&owner, &app, file).await.0, 404);
    tick(pool, &store).await.unwrap();
    check_zip(&download(&owner, &app, file).await.1, "결정 사항", 3, text);
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(download(&guest, &app, file).await.0, 404);
    assert_eq!(
        owner
            .request(&app, &format!("/api/v1/drive/files/{file}/view"), None)
            .await
            .0,
        404
    );
    for base in 3..14 {
        write(base, "버전 보관").await;
        tick(pool, &store).await.unwrap();
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_packages WHERE document_id=$1")
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 10);
    sqlx::query("UPDATE docs_package_cleanup SET due_at=now()")
        .execute(pool)
        .await
        .unwrap();
    cleanup(pool, &store).await.unwrap();
    assert_eq!(
        std::fs::read_dir(root.join("docs-packages").join(doc.to_string()))
            .unwrap()
            .count(),
        10
    );
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(download(&owner, &app, file).await.0, 404);
    std::fs::remove_dir_all(root).unwrap();
}

#[path = "package_integrity.rs"]
mod integrity;
