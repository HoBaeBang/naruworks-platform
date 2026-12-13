use super::{Fixture, router};
use serde_json::json;
use sqlx::PgPool;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpListener, process::Command, time::timeout};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        ..
    } = fixture;
    sqlx::query("INSERT INTO services(id,slug,name,category_id,kind)
        SELECT gen_random_uuid(),'naru-docs','나루닥스',category_id,'native' FROM services WHERE slug='drive'")
        .execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();

    let app = router(pool, &key);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // 브라우저에는 테스트 세션만 표준 입력으로 전달한다.
    let mut child = Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"))
        .arg("tests/docs/browser-live.mjs")
        .env_remove("DATABASE_URL")
        .env_remove("POSTGRES_PASSWORD")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Node.js 실행 실패");
    let config = json!({
        "origin": format!("http://{addr}"),"doc":doc,"file":file,"member":guest.member,
        "owner":owner.cookie,"guest":guest.cookie
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(config.to_string().as_bytes())
        .await
        .unwrap();
    let status = timeout(Duration::from_secs(90), child.wait())
        .await
        .expect("브라우저 검사 시간 초과")
        .unwrap();
    server.abort();
    assert!(status.success(), "나루닥스 브라우저 통합 검사 실패");
    let head: i64 = sqlx::query_scalar("SELECT head_seq FROM docs_documents WHERE id=$1")
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(head, 5, "중복 재전송은 순번을 늘리지 않는다.");
}
