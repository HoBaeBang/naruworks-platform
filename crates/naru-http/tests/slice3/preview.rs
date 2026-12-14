use super::{build_single_file_multipart, read_json};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbImage};
use naru_adapters::{persistence::thumbnails, storage::local::LocalObjectStore};
use naru_core::domain::sharing::MAX_SCREEN_TEXT_PREVIEW_BYTES;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

#[path = "../fixtures/pdf.rs"]
mod pdf;

pub async fn verify(
    pool: &PgPool,
    store: &LocalObjectStore,
    app: &Router,
    owner: &str,
    csrf: &str,
    guest: &str,
    guest_id: &str,
) {
    let mut png = std::io::Cursor::new(Vec::new());
    RgbImage::new(1600, 80)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let text = "x".repeat(MAX_SCREEN_TEXT_PREVIEW_BYTES - 1) + "가나다";
    let movie = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x240:r=1:d=1",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x240:r=1:d=1",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0",
            "-c:v",
            "mpeg4",
            "-movflags",
            "frag_keyframe+empty_moov",
            "-f",
            "mp4",
            "pipe:1",
        ])
        .output()
        .expect("FFmpeg 필요");
    assert!(movie.status.success());
    for (mime, original) in [
        ("video/mp4", movie.stdout),
        ("image/png", png.into_inner()),
        ("application/pdf", pdf::two_pages()),
        ("text/plain", text.into_bytes()),
        ("image/png", b"invalid".to_vec()),
    ] {
        let upload = Request::post("/api/v1/drive/uploads/file")
            .header(header::COOKIE, format!("naru_session={owner}"))
            .header("x-csrf-token", csrf)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=naru")
            .body(Body::from(build_single_file_multipart(
                "naru", "sample", mime, &original,
            )))
            .unwrap();
        let resp = app.clone().oneshot(upload).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let id = read_json(resp).await["id"].as_str().unwrap().to_string();
        let member = format!("/api/v1/drive/files/{id}");
        let put = |path: String, body: serde_json::Value| {
            Request::put(path)
                .header(header::COOKIE, format!("naru_session={owner}"))
                .header("x-csrf-token", csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap()
        };
        let share = put(
            format!("{member}/shares/{guest_id}"),
            json!({"role":"view","downloadAllowed":false}),
        );
        assert_eq!(
            app.clone().oneshot(share).await.unwrap().status(),
            StatusCode::OK
        );
        // 고정 시계보다 과거로 이동해 썸네일 폴링이 세션을 연장하지 않는지 검사한다.
        let before = sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "UPDATE sessions SET login_started_at=login_started_at-interval '1 minute',
             last_activity_at=last_activity_at-interval '1 minute' WHERE member_id::text=$1
             RETURNING last_activity_at",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let get_thumbnail = |token: &str| {
            let mut req = Request::get(format!("{member}/thumbnail"));
            if !token.is_empty() {
                req = req.header(header::COOKIE, format!("naru_session={token}"));
            }
            app.clone().oneshot(req.body(Body::empty()).unwrap())
        };
        assert_eq!(
            get_thumbnail("").await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            get_thumbnail(guest).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        // 고정 시험 시각과 DB 서버 시각의 차이를 제거한다.
        sqlx::query(
            "UPDATE background_jobs SET run_after=now() WHERE job_type='generate_thumbnail'",
        )
        .execute(pool)
        .await
        .unwrap();
        while thumbnails::tick(pool, store).await.unwrap() {}
        let status = || {
            sqlx::query_scalar::<_, String>(
                "SELECT thumbnail_status FROM drive_files WHERE item_id::text=$1",
            )
            .bind(&id)
            .fetch_one(pool)
        };
        if original == b"invalid" {
            for _ in 0..2 {
                assert_eq!(status().await.unwrap(), "pending");
                sqlx::query(
                    "UPDATE background_jobs SET run_after=now() WHERE payload->>'fileId'=$1",
                )
                .bind(&id)
                .execute(pool)
                .await
                .unwrap();
                assert!(thumbnails::tick(pool, store).await.unwrap());
            }
            assert_eq!(status().await.unwrap(), "failed");
            assert_eq!(
                get_thumbnail(guest).await.unwrap().status(),
                StatusCode::NO_CONTENT
            );
        } else if mime == "text/plain" {
            assert_eq!(status().await.unwrap(), "unsupported");
            assert_eq!(
                get_thumbnail(guest).await.unwrap().status(),
                StatusCode::NO_CONTENT
            );
        } else {
            assert_eq!(status().await.unwrap(), "ready");
            for token in [owner, guest] {
                let thumb = get_thumbnail(token).await.unwrap();
                assert_eq!(thumb.status(), StatusCode::OK);
                assert_eq!(thumb.headers()[header::CACHE_CONTROL], "private, no-store");
                assert_eq!(thumb.headers()[header::CONTENT_TYPE], "image/webp");
                assert_eq!(thumb.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
                let bytes = axum::body::to_bytes(thumb.into_body(), 512 * 1024)
                    .await
                    .unwrap();
                assert!(bytes != original);
                let raster = image::load_from_memory(&bytes).unwrap().into_rgb8();
                assert_eq!(raster.width(), 256);
                match mime {
                    "video/mp4" => assert!(raster.get_pixel(100, 100)[0] > 240),
                    "application/pdf" => assert_eq!(raster.get_pixel(100, 100).0, [255; 3]),
                    _ => assert_eq!(raster.height(), 13),
                }
            }
        }
        let after = sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "SELECT last_activity_at FROM sessions WHERE member_id::text=$1",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, before);
        if mime == "video/mp4" {
            let remove = |path: String| {
                app.clone().oneshot(
                    Request::delete(path)
                        .header(header::COOKIE, format!("naru_session={owner}"))
                        .header("x-csrf-token", csrf)
                        .body(Body::empty())
                        .unwrap(),
                )
            };
            assert_eq!(
                remove(format!("{member}/shares/{guest_id}"))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                get_thumbnail(guest).await.unwrap().status(),
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                remove(format!("/api/v1/drive/items/{id}"))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                get_thumbnail(owner).await.unwrap().status(),
                StatusCode::NOT_FOUND
            );
            continue;
        }

        let link = put(
            format!("{member}/link"),
            json!({"enabled":true,"downloadAllowed":false}),
        );
        let info = read_json(app.clone().oneshot(link).await.unwrap()).await;
        let public = format!("/api/v1/public/links/{}", info["linkKey"].as_str().unwrap());

        for (root, login) in [(&member, true), (&public, false)] {
            let get = |suffix: &str| {
                let mut req = Request::get(format!("{root}/{suffix}"));
                if login {
                    req = req.header(header::COOKIE, format!("naru_session={guest}"));
                }
                app.clone().oneshot(req.body(Body::empty()).unwrap())
            };
            assert_eq!(
                get("download").await.unwrap().status(),
                StatusCode::FORBIDDEN
            );
            let response = get("view").await.unwrap();
            if original == b"invalid" {
                assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
                continue;
            }
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            let view = read_json(response).await;
            assert_eq!(view["downloadAllowed"], false);
            assert!(view.get("objectKey").is_none());
            if mime == "text/plain" {
                assert_eq!(view["truncated"], true);
                assert_eq!(
                    view["previewText"].as_str().unwrap().len(),
                    MAX_SCREEN_TEXT_PREVIEW_BYTES - 1
                );
                continue;
            }
            let decode = |v: &serde_json::Value, kind: &str| {
                let url = v["previewDataUrl"].as_str().unwrap();
                let bytes = STANDARD
                    .decode(
                        url.strip_prefix(&format!("data:image/{kind};base64,"))
                            .unwrap(),
                    )
                    .unwrap();
                assert!(bytes != original);
                image::load_from_memory(&bytes).unwrap().to_rgb8()
            };
            if mime == "image/png" {
                assert_eq!(decode(&view, "webp").dimensions(), (1280, 64));
            } else {
                assert_eq!(view["page"], 1);
                assert_eq!(decode(&view, "png").get_pixel(100, 100).0, [255; 3]);
                let second = read_json(get("view?page=2").await.unwrap()).await;
                assert_eq!(second["page"], 2);
                assert_eq!(decode(&second, "png").get_pixel(100, 100).0, [0; 3]);
                assert_eq!(
                    get("view?page=0").await.unwrap().status(),
                    StatusCode::BAD_REQUEST
                );
                assert_eq!(
                    get("view?page=3").await.unwrap().status(),
                    StatusCode::UNPROCESSABLE_ENTITY
                );
            }
        }
    }
}

pub async fn verify_cleanup(
    pool: &PgPool,
    root: &std::path::Path,
    file: &str,
    old: &str,
    current: &str,
) {
    let store = LocalObjectStore::new(root);
    let previous = root.join(format!("thumbnails/{file}/{old}.webp"));
    let latest = root.join(format!("thumbnails/{file}/{current}.webp"));
    // 디렉터리로 삭제 실패를 재현한다. 재시도 시점에는 파일로 복구한다.
    tokio::fs::create_dir_all(&previous).await.unwrap();
    tokio::fs::write(&latest, b"current").await.unwrap();
    sqlx::query("UPDATE background_jobs SET run_after=now() WHERE job_type='delete_thumbnail'")
        .execute(pool)
        .await
        .unwrap();
    while thumbnails::tick(pool, &store).await.unwrap() {}
    let attempts: i32 = sqlx::query_scalar(
        "SELECT attempts FROM background_jobs
        WHERE job_type='delete_thumbnail' AND status='pending' AND payload->>'revisionId'=$1",
    )
    .bind(old)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(attempts, 1);
    tokio::fs::remove_dir(&previous).await.unwrap();
    tokio::fs::write(&previous, b"old").await.unwrap();
    // 삭제 중복, 현 버전 삭제 요청, 늦게 도착한 이전 버전 생성 요청을 함께 처리한다.
    for (kind, rev) in [
        ("delete_thumbnail", old),
        ("delete_thumbnail", current),
        ("generate_thumbnail", old),
    ] {
        sqlx::query("INSERT INTO background_jobs(id,job_type,payload) VALUES($1,$2,$3)")
            .bind(uuid::Uuid::new_v4())
            .bind(kind)
            .bind(json!({"fileId":file,"revisionId":rev}))
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE background_jobs SET run_after=now() WHERE job_type='delete_thumbnail'")
        .execute(pool)
        .await
        .unwrap();
    while thumbnails::tick(pool, &store).await.unwrap() {}
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM background_jobs WHERE status != 'done'
        AND (job_type='delete_thumbnail' OR payload->>'revisionId'=$1)",
    )
    .bind(old)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(pending, 0);
    assert!(!previous.exists());
    assert_eq!(tokio::fs::read(&latest).await.unwrap(), b"current");
}
