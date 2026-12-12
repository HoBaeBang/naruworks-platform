use super::{build_single_file_multipart, read_json};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbImage};
use naru_core::domain::sharing::MAX_SCREEN_TEXT_PREVIEW_BYTES;
use serde_json::json;
use tower::ServiceExt;

// 첫 쪽은 흰색, 둘째 쪽은 검은색인 PDF를 만든다.
fn two_pages() -> Vec<u8> {
    let mut data = String::from("%PDF-1.4\n");
    let commands = "0 g 0 0 100 50 re f\n";
    let stream = format!(
        "<< /Length {} >>\nstream\n{commands}endstream",
        commands.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 100 50] /Resources << >> >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>",
        &stream,
    ];
    let mut xref = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (i, obj) in objects.iter().enumerate() {
        xref.push_str(&format!("{:010} 00000 n \n", data.len()));
        data.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
    }
    let offset = data.len();
    data.push_str(&format!(
        "{xref}trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{offset}\n%%EOF\n"
    ));
    data.into_bytes()
}

pub async fn verify(app: &Router, owner: &str, csrf: &str, guest: &str, guest_id: &str) {
    let mut png = std::io::Cursor::new(Vec::new());
    RgbImage::new(1600, 80)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let text = "x".repeat(MAX_SCREEN_TEXT_PREVIEW_BYTES - 1) + "가나다";
    for (mime, original) in [
        ("image/png", png.into_inner()),
        ("application/pdf", two_pages()),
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
