use super::*;
use naru_adapters::persistence::docs_packages::{capture, cleanup};
use naru_core::application::ports::ObjectStore;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

pub(super) async fn upload(
    app: &Router,
    client: &Client,
    path: &str,
    name: &str,
    data: impl AsRef<[u8]>,
) -> (u16, Value) {
    let mut body = format!(
        "--naru\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: text/plain\r\n\r\n"
    ).into_bytes();
    body.extend_from_slice(data.as_ref());
    body.extend_from_slice(b"\r\n--naru--\r\n");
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

pub(super) async fn images(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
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
    let url = |seq| {
        format!(
            "{path}/attachments?blockId={a}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        )
    };
    // 요청 MIME과 파일명은 실제 이미지 형식 판정에 사용하지 않는다.
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::new(1600, 200)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let (status, result) = upload(&app, &owner, &url(0), "도면.bin", png.get_ref()).await;
    assert_eq!(status, 200);
    let block = &result["createdBlockId"];
    let snapshot = async || owner.request(&app, &path, None).await.1;
    let first = snapshot().await;
    let b = &first["blocks"][1];
    let id = b["attachment"]["id"].as_str().unwrap();
    assert_eq!(b["image"], json!({"alt":"","caption":""}));
    let preview = async |user: &Client, attachment: &str| {
        let req = Request::get(format!("{path}/attachments/{attachment}/preview"))
            .header(header::COOKIE, &user.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    let response = preview(&guest, id).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/webp");
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert_eq!(
        image::guess_format(&bytes).unwrap(),
        image::ImageFormat::WebP
    );
    assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 1280);
    let edit = async |user: &Client, base: i64, op: Value| {
        user.request(
            &app,
            &format!("{path}/blocks"),
            Some(&json!({"baseSeq":base,"changeId":Uuid::new_v4(),"blockId":block,"operation":op})),
        )
        .await
        .0
    };
    let desc = json!({"action":"setImage","alt":"파란 [종이배]","caption":"첫 번째 시안"});
    assert_eq!(edit(&guest, 1, desc.clone()).await, 403);
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(preview(&guest, id).await.status(), 404);
    assert_eq!(edit(&owner, 0, desc.clone()).await, 409);
    assert_eq!(
        edit(
            &owner,
            1,
            json!({"action":"setImage","alt":"a".repeat(501),"caption":""})
        )
        .await,
        422
    );
    assert_eq!(
        edit(
            &owner,
            1,
            json!({"action":"setImage","alt":"","caption":"a\nb"})
        )
        .await,
        422
    );
    assert_eq!(edit(&owner, 1, desc).await, 200);
    assert_eq!(edit(&owner, 2, json!({"action":"duplicate"})).await, 200);
    assert_eq!(
        edit(
            &owner,
            3,
            json!({"action":"setImage","alt":"원본","caption":""})
        )
        .await,
        200
    );
    let current = snapshot().await;
    assert_eq!(current["blocks"][1]["image"]["alt"], "원본");
    assert_eq!(current["blocks"][2]["image"]["caption"], "첫 번째 시안");
    assert_eq!(
        edit(&owner, 4, json!({"action":"undo","targetSeq":4})).await,
        200
    );
    assert_eq!(
        snapshot().await["blocks"][1]["image"],
        current["blocks"][2]["image"]
    );
    assert_eq!(
        edit(&owner, 5, json!({"action":"redo","targetSeq":4})).await,
        200
    );
    assert_eq!(snapshot().await["blocks"][1]["image"]["alt"], "원본");
    let candidate = capture(pool, doc).await.unwrap().unwrap();
    assert!(candidate.publish(pool, &store).await.unwrap());
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let json: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(json["blocks"][2]["image"], current["blocks"][2]["image"]);
    assert_eq!(json["attachments"].as_array().unwrap().len(), 1);
    let mut md = String::new();
    zip.by_name("document.md")
        .unwrap()
        .read_to_string(&mut md)
        .unwrap();
    assert!(md.contains(&format!(r"![파란 \[종이배\]](attachments/{id})")));
    assert!(md.contains("첫 번째 시안"));
    assert_eq!(
        upload(&app, &owner, &url(6), "가짜.png", "문자열").await.0,
        200
    );
    let non_image = &snapshot().await["blocks"][1];
    assert!(non_image["image"].is_null());
    assert_eq!(
        preview(&owner, non_image["attachment"]["id"].as_str().unwrap())
            .await
            .status(),
        404
    );
    assert_eq!(
        upload(&app, &owner, &url(7), "손상.png", &png.get_ref()[..16])
            .await
            .0,
        200
    );
    let broken = &snapshot().await["blocks"][1];
    assert_eq!(
        preview(&owner, broken["attachment"]["id"].as_str().unwrap())
            .await
            .status(),
        422
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[path = "../fixtures/pdf.rs"]
mod pdf;

pub(super) async fn pdf(pool: &PgPool, fixture: Fixture) {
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
    let url = |seq| {
        format!(
            "{path}/attachments?blockId={a}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        )
    };
    let data = pdf::two_pages();
    let first = url(0);
    let result = upload(&app, &owner, &first, "자료.bin", &data).await;
    assert_eq!(result.0, 200);
    assert_eq!(
        upload(&app, &owner, &first, "자료.bin", &data).await,
        result
    );
    let block = &result.1["createdBlockId"];
    let snapshot = async || owner.request(&app, &path, None).await.1;
    let initial = snapshot().await;
    let info = &initial["blocks"][1]["attachment"];
    assert_eq!(info["pdf"], true);
    assert_eq!(info["mime"], "text/plain");
    let id = info["id"].as_str().unwrap();
    let get = async |client: &Client, attachment: &str, suffix: &str| {
        let req = Request::get(format!("{path}/attachments/{attachment}{suffix}"))
            .header(header::COOKIE, &client.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    for (suffix, color) in [("/preview/pdf", 255), ("/preview/pdf?page=2", 0)] {
        let res = get(&guest, id, suffix).await;
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(res.headers()["x-page-count"], "2");
        assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(res.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (1280, 640));
        assert_eq!(image.get_pixel(100, 100).0, [color; 3]);
    }
    assert_eq!(get(&owner, id, "/preview").await.status(), 404);
    for (page, status) in [("0", 400), ("-1", 400), ("abc", 400), ("3", 422)] {
        assert_eq!(
            get(&owner, id, &format!("/preview/pdf?page={page}"))
                .await
                .status(),
            status
        );
    }
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    for suffix in ["", "/preview/pdf?page=2"] {
        assert_eq!(get(&guest, id, suffix).await.status(), 404);
    }
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get(&guest, id, "/preview/pdf").await.status(), 404);
    let edit = async |seq: i64, operation: Value| {
        owner.request(&app,&format!("{path}/blocks"),Some(&json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"blockId":block,"operation":operation}))).await.0
    };
    assert_eq!(edit(1, json!({"action":"delete"})).await, 200);
    assert_eq!(get(&owner, id, "/preview/pdf").await.status(), 404);
    assert_eq!(edit(2, json!({"action":"undo","targetSeq":2})).await, 200);
    assert_eq!(get(&owner, id, "/preview/pdf").await.status(), 200);
    assert_eq!(edit(3, json!({"action":"duplicate"})).await, 200);
    assert!(
        capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let json: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(json["attachments"], json!([info]));
    assert_eq!(json["blocks"][2]["attachmentId"], id);
    let mut original = Vec::new();
    zip.by_name(&format!("attachments/{id}"))
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();
    assert_eq!(original, data);
    for (seq, body, status) in [(4, "일반 파일", 404), (5, "%PDF-broken", 422)] {
        assert_eq!(
            upload(&app, &owner, &url(seq), "자료.pdf", body).await.0,
            200
        );
        let current = snapshot().await;
        let other = &current["blocks"][1]["attachment"];
        assert_eq!(
            get(&owner, other["id"].as_str().unwrap(), "/preview/pdf")
                .await
                .status(),
            status
        );
    }
    let key = format!("docs-packages/{doc}/attachments/{id}");
    let mut tampered = data;
    tampered[10] ^= 1;
    for corrupt in [tampered, vec![1]] {
        store.put_bytes(&key, corrupt.into()).await.unwrap();
        assert_eq!(get(&owner, id, "/preview/pdf").await.status(), 500);
    }
    std::fs::remove_dir_all(root).unwrap();
}

// 같은 첨부를 참조해도 대체 설명은 블록마다 다를 수 있다.
pub(super) async fn media(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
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
    let url = |seq| {
        format!(
            "{path}/attachments?blockId={a}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        )
    };
    let snapshot = async || owner.request(&app, &path, None).await.1;
    let video = include_bytes!("../fixtures/sunrise.webm");
    let audio = include_bytes!("../fixtures/notes.mp3");
    let first = url(0);
    let uploaded = upload(&app, &owner, &first, "장면.bin", video).await;
    assert_eq!(uploaded.0, 200);
    assert_eq!(
        upload(&app, &owner, &first, "장면.bin", video).await,
        uploaded
    );
    let block = &uploaded.1["createdBlockId"];
    let initial = snapshot().await;
    let info = &initial["blocks"][1];
    assert_eq!(info["media"], json!({"mime":"video/webm","description":""}));
    assert_eq!(info["attachment"]["mime"], "text/plain");
    let id = info["attachment"]["id"].as_str().unwrap();
    let get = async |user: &Client| {
        let req = Request::get(format!("{path}/attachments/{id}"))
            .header(header::COOKIE, &user.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    let response = get(&guest).await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .as_ref(),
        video
    );
    let op = async |user: &Client, seq: i64, operation: Value| {
        user.request(
            &app,
            &format!("{path}/blocks"),
            Some(&json!({"baseSeq":seq,"blockId":block,
            "changeId":Uuid::new_v4(),"operation":operation})),
        )
        .await
        .0
    };
    let describe = |s: &str| json!({"action":"setMediaDescription","description":s});
    assert_eq!(op(&guest, 1, describe("열람자")).await, 403);
    assert_eq!(op(&owner, 0, describe("이전")).await, 409);
    assert_eq!(op(&owner, 1, describe(&"가".repeat(1001))).await, 422);
    assert_eq!(op(&owner, 1, describe("두\n줄")).await, 422);
    let text = "파도 위로 떠오르는 해";
    assert_eq!(op(&owner, 1, describe(text)).await, 200);
    assert_eq!(op(&owner, 2, json!({"action":"duplicate"})).await, 200);
    assert_eq!(op(&owner, 3, describe("새 설명")).await, 200);
    assert_eq!(
        op(&owner, 4, json!({"action":"undo","targetSeq":4})).await,
        200
    );
    assert_eq!(snapshot().await["blocks"][1]["media"]["description"], text);
    assert_eq!(
        op(&owner, 5, json!({"action":"redo","targetSeq":4})).await,
        200
    );
    assert_eq!(
        upload(&app, &owner, &url(6), "음원.mp3", audio).await.0,
        200
    );
    assert_eq!(
        upload(&app, &owner, &url(7), "위장.mp4", b"plain text")
            .await
            .0,
        200
    );
    let current = snapshot().await;
    let blocks = &current["blocks"];
    assert!(blocks[1].get("media").is_none());
    assert_eq!(blocks[2]["media"]["mime"], "audio/mpeg");
    assert_eq!(blocks[3]["media"]["description"], "새 설명");
    assert_eq!(blocks[4]["media"]["description"], text);
    assert!(
        capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
    let json: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(json["attachments"].as_array().unwrap().len(), 3);
    assert_eq!(json["blocks"][4]["media"], blocks[4]["media"]);
    let mut original = Vec::new();
    zip.by_name(&format!("attachments/{id}"))
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();
    assert_eq!(original, video);
    for name in ["document.md", "blocks.csv"] {
        let mut contents = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut contents)
            .unwrap();
        assert!(contents.contains(text));
    }
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get(&guest).await.status(), 404);
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    let mut corrupt = video.to_vec();
    corrupt[10] ^= 1;
    store
        .put_bytes(
            &format!("docs-packages/{doc}/attachments/{id}"),
            corrupt.into(),
        )
        .await
        .unwrap();
    assert_eq!(get(&owner).await.status(), 500);
    std::fs::remove_dir_all(root).unwrap();
}
