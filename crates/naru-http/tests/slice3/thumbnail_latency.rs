use super::{
    GoogleOidcIdentity, SharingFixture, build_single_file_multipart, isolated_sharing,
    login_and_get_session, read_json,
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use image::{ImageFormat, Rgb, RgbImage};
use naru_adapters::persistence::thumbnails;
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::Barrier, task::JoinSet, time::timeout};
use tower::ServiceExt;
use uuid::Uuid;

const MEMBERS: usize = 20;
const CALLS: usize = 50;
const LIMIT: Duration = Duration::from_secs(10);

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "로컬 전용 PostgreSQL에서 준비된 썸네일 응답 시간 측정"]
async fn prepared_thumbnail_latency() {
    let url = std::env::var("DATABASE_URL").expect("로컬 시험 DB가 필요합니다");
    assert!(
        url.parse::<sqlx::postgres::PgConnectOptions>()
            .is_ok_and(|options| matches!(options.get_host(), "127.0.0.1" | "::1" | "localhost"))
    );
    isolated_sharing(&url, measure).await;
}

async fn measure(fixture: SharingFixture) {
    let SharingFixture {
        pool,
        object_store,
        app,
        fake_google,
        ..
    } = fixture;
    let mut users = Vec::new();
    for n in 0..MEMBERS {
        let subject = Uuid::new_v4().to_string();
        users.push(
            login_and_get_session(
                &app,
                &fake_google,
                GoogleOidcIdentity {
                    email: format!("{subject}@example.invalid"),
                    subject,
                    email_verified: true,
                    name: format!("시험 회원 {n}"),
                    photo_url: None,
                },
            )
            .await,
        );
    }
    let (owner, csrf, _) = &users[0];
    let mut png = std::io::Cursor::new(Vec::new());
    RgbImage::from_fn(640, 480, |x, y| Rgb([x as u8, y as u8, (x ^ y) as u8]))
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let upload = Request::post("/api/v1/drive/uploads/file")
        .header(header::COOKIE, format!("naru_session={owner}"))
        .header("x-csrf-token", csrf)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=naru")
        .body(Body::from(build_single_file_multipart(
            "naru",
            "image.png",
            "image/png",
            png.get_ref(),
        )))
        .unwrap();
    let response = app.clone().oneshot(upload).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let id = read_json(response).await;
    let path = format!("/api/v1/drive/files/{}", id["id"].as_str().unwrap());
    for (_, _, member) in &users[1..] {
        let grant = Request::put(format!("{path}/shares/{member}"))
            .header(header::COOKIE, format!("naru_session={owner}"))
            .header("x-csrf-token", csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"role":"view","downloadAllowed":false}).to_string(),
            ))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(grant).await.unwrap().status(),
            StatusCode::OK
        );
    }
    // 최초 생성과 비교용 본문 조회는 표본에서 제외한다.
    sqlx::query("UPDATE background_jobs SET run_after=now() WHERE job_type='generate_thumbnail'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(thumbnails::tick(&pool, &object_store).await.unwrap());
    let request = |session: &str| {
        Request::get(format!("{path}/thumbnail"))
            .header(header::COOKIE, format!("naru_session={session}"))
            .body(Body::empty())
            .unwrap()
    };
    let first = app.clone().oneshot(request(owner)).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let expected = to_bytes(first.into_body(), 1024 * 1024).await.unwrap();
    image::load_from_memory_with_format(&expected, ImageFormat::WebP).unwrap();

    let start = Arc::new(Barrier::new(MEMBERS));
    let mut tasks = JoinSet::new();
    for (session, _, _) in users {
        let app = app.clone();
        let expected = expected.clone();
        let start = start.clone();
        let template = request(&session).into_parts().0;
        tasks.spawn(async move {
            let mut samples = Vec::new();
            let (mut server_errors, mut timeouts, mut other) = (0, 0, 0);
            for _ in 0..CALLS {
                let req = Request::from_parts(template.clone(), Body::empty());
                let router = app.clone();
                // 매 회차마다 회원 20명이 준비된 후 요청을 시작한다. 대기 시간은 제외한다.
                start.wait().await;
                let now = Instant::now();
                let result = timeout(LIMIT, async {
                    let res = router.oneshot(req).await.unwrap();
                    let (parts, body) = res.into_parts();
                    let webp = parts
                        .headers
                        .get(header::CONTENT_TYPE)
                        .is_some_and(|v| v == "image/webp");
                    (parts.status, webp, to_bytes(body, 1024 * 1024).await)
                })
                .await;
                let elapsed = now.elapsed();
                match result {
                    Err(_) => timeouts += 1,
                    Ok((status, _, _)) if status.is_server_error() => server_errors += 1,
                    Ok((StatusCode::OK, true, Ok(bytes))) if bytes == expected => {
                        samples.push(elapsed)
                    }
                    _ => other += 1,
                }
            }
            (samples, server_errors, timeouts, other)
        });
    }
    let mut samples = Vec::new();
    let (mut errors, mut timeouts, mut other) = (0, 0, 0);
    while let Some(result) = tasks.join_next().await {
        let (times, e, t, o) = result.unwrap();
        samples.extend(times);
        errors += e;
        timeouts += t;
        other += o;
    }
    samples.sort_unstable();
    let total = MEMBERS * CALLS;
    let rank = (samples.len() * 95).div_ceil(100);
    let p95 = samples.get(rank.saturating_sub(1)).map_or_else(
        || "표본 없음".to_string(),
        |elapsed| format!("{:.3}ms", elapsed.as_secs_f64() * 1000.0),
    );
    println!(
        "준비된 썸네일 {}B, {MEMBERS}명 × {CALLS}회, 전체 {total}건, 성공 {}건, 성공 p95 {p95}, 5xx {errors}건, 시간초과 {timeouts}건, 기타 오류 {other}건",
        expected.len(),
        samples.len()
    );
    assert_eq!(samples.len(), total);
}
