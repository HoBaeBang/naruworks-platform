use super::{Fixture, LocalObjectStore, Uuid, router_with_store};
use serde_json::json;
use sqlx::PgPool;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpListener, process::Command, time::timeout};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Live).await;
}

pub(super) async fn verify_editor(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Editor).await;
}

pub(super) async fn verify_ime(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::KoreanIme).await;
}

pub(super) async fn verify_member_sharing(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::MemberSharing).await;
}

pub(super) async fn verify_public_links(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PublicLinks).await;
}

enum Suite {
    PublicLinks,
    MemberSharing,
    Live,
    Editor,
    KoreanIme,
}

async fn run(pool: &PgPool, fixture: Fixture, suite: Suite) {
    let editor_suite = matches!(suite, Suite::Editor);
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        ..
    } = fixture;
    let public_links = matches!(suite, Suite::PublicLinks);
    let recipient = if public_links {
        None
    } else if matches!(suite, Suite::MemberSharing) {
        // 실제 회원 검색이 가능한 합성 주소만 만들고 공유 권한은 화면에서 부여한다.
        let address = format!("{}@example.invalid", guest.member);
        sqlx::query("UPDATE members SET google_email=$1 WHERE id=$2")
            .bind(&address)
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        Some(address)
    } else {
        sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs' ")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,$3)",
        )
        .bind(file)
        .bind(guest.member)
        .bind(if editor_suite { "view" } else { "edit" })
        .execute(pool)
        .await
        .unwrap();

        None
    };

    if matches!(suite, Suite::KoreanIme) {
        sqlx::query("UPDATE docs_blocks SET body='🌊' WHERE document_id=$1 AND position=1")
            .bind(doc)
            .execute(pool)
            .await
            .unwrap();
    }
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let worker_pool = pool.clone();
    let worker = tokio::spawn(async move {
        loop {
            naru_adapters::persistence::docs_packages::tick(&worker_pool, &store)
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // 합성 세션과 시험용 주소는 표준 입력으로만 전달한다.
    let mut child = Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"))
        .arg(match suite {
            Suite::KoreanIme => "tests/docs/ime/run.mjs",
            _ => "tests/docs/browser-live.mjs",
        })
        .env_remove("DATABASE_URL")
        .env_remove("POSTGRES_PASSWORD")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Node.js 실행 실패");
    let config = if public_links {
        json!({"origin": format!("http://{addr}"), "owner":owner.cookie, "publicLinks":true})
    } else {
        json!({
            "origin": format!("http://{addr}"), "doc":doc, "file":file, "member":guest.member,
            "owner":owner.cookie, "guest":guest.cookie, "editorSuite":editor_suite, "recipient":recipient
        })
    };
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
    worker.abort();
    let _ = worker.await;
    if root.exists() {
        std::fs::remove_dir_all(root).unwrap();
    }
    assert!(status.success(), "브라우저 통합 검사 실패");
    if public_links || matches!(suite, Suite::MemberSharing) {
        return;
    }
    if matches!(suite, Suite::KoreanIme) {
        let bodies: Vec<String> = sqlx::query_scalar(
            "SELECT body FROM docs_blocks WHERE document_id=$1 ORDER BY position",
        )
        .bind(doc)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(bodies, ["한 줄의 글", "나루", "🌊"]);
        return;
    }
    if editor_suite {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM docs_blocks WHERE kind='checklist' AND checked)",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(found, "완료된 체크 항목이 저장되어야 한다.");
        return;
    }
    let head: i64 = sqlx::query_scalar("SELECT head_seq FROM docs_documents WHERE id=$1")
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(head, 5, "중복 재전송은 순번을 늘리지 않는다.");
}
