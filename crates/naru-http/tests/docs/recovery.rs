use super::{Client, Fixture, event, router};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

struct Server {
    addr: String,
    task: tokio::task::JoinHandle<()>,
    http: reqwest::Client,
}

impl Server {
    async fn start(pool: &PgPool, key: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let app = router(pool, key);
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            addr,
            task,
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
        }
    }

    async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }

    async fn request(&self, user: &Client, path: &str, body: Option<&Value>, status: u16) -> Value {
        let url = format!("http://{}{path}", self.addr);
        let req = match body {
            Some(v) => self
                .http
                .post(url)
                .header("x-csrf-token", &user.csrf)
                .json(v),
            None => self.http.get(url),
        };
        let response = req.header("cookie", &user.cookie).send().await.unwrap();
        assert_eq!(response.status().as_u16(), status);
        if status == 200 {
            response.json().await.unwrap()
        } else {
            Value::Null
        }
    }
}

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        a,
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
    let server = Server::start(pool, &key).await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let changes = format!("{path}/changes");
    let input = |base: i64, start: i32, end: i32, text: &str| {
        json!({
            "changeId":Uuid::new_v4(),"blockId":a,"baseSeq":base,"range":{"start":start,"end":end},"text":text
        })
    };
    let seed = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":0,"text":"가🚤나"});
    server.request(&owner, &changes, Some(&seed), 200).await;
    // 전체 문단을 교체한 변경을 건너뛰거나 서로게이트 쌍을 분리할 수 없다.
    server
        .request(&owner, &changes, Some(&input(0, 0, 0, "이전")), 409)
        .await;
    server
        .request(&owner, &changes, Some(&input(1, 2, 2, "분리")), 422)
        .await;
    let mut malformed = input(1, 1, 1, "전체 덮어쓰기 방지");
    malformed["range"] = Value::Null;
    server
        .request(&owner, &changes, Some(&malformed), 422)
        .await;
    let left = input(1, 1, 1, "한");
    let right = input(1, 1, 1, "글");
    let (l, r) = tokio::join!(
        server.request(&owner, &changes, Some(&left), 200),
        server.request(&guest, &changes, Some(&right), 200)
    );
    let middle = match (l["seq"].as_i64(), r["seq"].as_i64()) {
        (Some(2), Some(3)) => "한글",
        (Some(3), Some(2)) => "글한",
        _ => panic!("승인 순번 중복"),
    };
    // 승인 응답을 받지 못한 클라이언트가 재시작 뒤 동일 요청을 재전송한다.
    server.stop().await;
    let server = Server::start(pool, &key).await;
    let mut ws = guest
        .socket(&server.addr, &path, &format!("http://{}", server.addr))
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":3})));
    assert_eq!(server.request(&guest, &changes, Some(&right), 200).await, r);
    let mut reused = right.clone();
    reused["range"]["start"] = json!(0);
    server.request(&guest, &changes, Some(&reused), 409).await;
    let delta = server
        .request(&guest, &format!("{path}?afterSeq=1"), None, 200)
        .await;
    assert_eq!(
        delta["blocks"],
        json!([{"blockId":a,"lastSeq":3,"text":format!("가{middle}🚤나")}])
    );
    assert_eq!(
        server
            .request(&guest, &format!("{path}?afterSeq=3"), None, 200)
            .await["blocks"],
        json!([])
    );
    server
        .request(&owner, &format!("{path}?afterSeq=4"), None, 409)
        .await;
    // 두 삽입 뒤에도 초기 좌표의 이모지 부분만 정확히 교체한다.
    server
        .request(&owner, &changes, Some(&input(1, 1, 3, "다")), 200)
        .await;
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":4})));
    server
        .request(&guest, &changes, Some(&input(1, 1, 3, "")), 409)
        .await;
    let saved = server.request(&owner, &path, None, 200).await;
    assert_eq!(saved["blocks"][0]["text"], format!("가{middle}다나"));
    assert_eq!(saved["headSeq"], 4);
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    server
        .request(&guest, &format!("{path}?afterSeq=0"), None, 404)
        .await;
    server.request(&guest, &changes, Some(&right), 404).await;
    assert_eq!(event(&mut ws).await, None);
    // 중간 승인 기록이 빠졌을 때는 현재 좌표를 추측해서 저장하지 않는다.
    sqlx::query("DELETE FROM docs_changes WHERE document_id=$1 AND seq=3")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    server
        .request(&owner, &changes, Some(&input(1, 0, 0, "누락")), 409)
        .await;
    let restored = server.request(&owner, &path, None, 200).await;
    assert_eq!(restored, saved);
    server.stop().await;
}
