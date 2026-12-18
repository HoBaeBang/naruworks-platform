use super::*;
use futures_util::SinkExt;

#[test]
fn docs_live_presence_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let get = &api["paths"]["/api/v1/docs/documents/{id}/live"]["get"];
    for code in ["101", "401", "403", "404"] {
        assert!(get["responses"][code].is_object());
    }
    let schema = &api["components"]["schemas"];
    assert!(schema["LiveJoin"].is_object());
    assert!(schema["LivePresence"]["properties"]["presence"].is_object());
    assert_eq!(
        schema["LivePerson"]["properties"]
            .as_object()
            .unwrap()
            .len(),
        3
    );
}

struct Live {
    addr: String,
    path: String,
    server: tokio::task::JoinHandle<()>,
}
impl Drop for Live {
    fn drop(&mut self) {
        self.server.abort();
    }
}
impl Live {
    async fn start(app: Router, doc: Uuid) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        Self {
            addr,
            path: format!("/api/v1/docs/documents/{doc}"),
            server: tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
        }
    }
    async fn open(&self, c: &Client) -> Socket {
        let mut ws = c
            .socket(&self.addr, &self.path, &format!("http://{}", self.addr))
            .await
            .unwrap();
        let first = event(&mut ws).await.unwrap();
        assert!(first["headSeq"].is_number() && first.get("presence").is_none());
        ws
    }
    async fn join(&self, c: &Client, page: Option<Uuid>) -> Socket {
        let mut ws = self.open(c).await;
        send(&mut ws, json!({"type":"presence","pageId":page})).await;
        ws
    }
}
async fn send(ws: &mut Socket, value: Value) {
    ws.send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn wait(ws: &mut Socket, wanted: Option<Value>) {
    timeout(Duration::from_secs(7), async {
        while let Some(Ok(message)) = ws.next().await {
            match message {
                Message::Text(data) => {
                    let frame: Value = serde_json::from_str(&data).unwrap();
                    if let Some(people) = frame.get("presence") {
                        assert_eq!(frame.as_object().unwrap().len(), 1);
                        for person in people.as_array().unwrap() {
                            assert_eq!(person.as_object().unwrap().len(), 3);
                            assert!(
                                person["mine"].is_boolean()
                                    && person["connections"].as_u64().is_some_and(|n| n > 0)
                            );
                            assert!(person["name"].is_null() || person["name"].is_string());
                        }
                        if Some(people) == wanted.as_ref() {
                            return;
                        }
                    } else {
                        assert!(frame.as_object().unwrap().iter().all(|(k, v)| matches!(
                            k.as_str(),
                            "headSeq" | "rowSeq" | "columnSeq"
                        ) && v.is_i64()));
                    }
                }
                Message::Ping(_) => ws.flush().await.unwrap(),
                Message::Close(_) => {
                    assert!(wanted.is_none());
                    return;
                }
                _ => panic!("예상 밖 프레임"),
            }
        }
        panic!("예상 밖 연결 종료");
    })
    .await
    .expect("현재 페이지 참여 상태 반영");
}
fn me(name: &str, n: u32) -> Value {
    json!({"name":name,"mine":true,"connections":n})
}
fn peer(name: &str, n: u32) -> Value {
    json!({"name":name,"mine":false,"connections":n})
}

async fn setup(pool: &PgPool, f: &Fixture) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    for (member, name) in [(f.owner.member, "지민"), (f.guest.member, "서윤")] {
        sqlx::query("UPDATE members SET google_name=$2 WHERE id=$1")
            .bind(member)
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)").bind(f.file).bind(f.guest.member).execute(pool).await.unwrap();
}

#[tokio::test]
async fn docs_live_presence_connections() {
    isolated(connections).await;
}

async fn connections(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        ..
    } = f;
    let other = Client::new(pool, &key, guest.member).await;
    let app = router(pool, &key);
    let live = Live::start(app.clone(), doc).await;
    let idle = async || {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "SELECT last_activity_at FROM sessions WHERE member_id=$1",
        )
        .bind(owner.member)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    // 같은 서버, 같은 회원, 다른 문서의 루트 탭은 어느 쪽에도 더해지지 않는다.
    let (created, another) = owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"다른 문서","folderId":null})),
        )
        .await;
    assert!(created.is_success());
    let path = format!(
        "/api/v1/docs/documents/{}",
        another["documentId"].as_str().unwrap()
    );
    let mut separate = owner
        .socket(&live.addr, &path, &format!("http://{}", live.addr))
        .await
        .unwrap();
    assert!(event(&mut separate).await.unwrap()["headSeq"].is_number());
    send(&mut separate, json!({"type":"presence","pageId":null})).await;
    wait(&mut separate, Some(json!([me("지민", 1)]))).await;
    let before = idle().await;
    let mut observer = live.open(&owner).await;
    let mut a = live.join(&owner, None).await;
    let mut b = live.join(&guest, None).await;
    let mut tab = live.join(&guest, None).await;
    let mut device = live.join(&other, None).await;
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 3)]))).await;
    wait(&mut b, Some(json!([me("서윤", 3), peer("지민", 1)]))).await;
    assert!(
        timeout(Duration::from_millis(100), observer.next())
            .await
            .is_err()
    );
    assert_eq!(before, idle().await);
    assert_eq!(
        guest
            .request(&app, "/api/v1/auth/logout", Some(&json!({})))
            .await
            .0,
        204
    );
    wait(&mut b, None).await;
    wait(&mut tab, None).await;
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 1)]))).await;
    wait(&mut device, Some(json!([me("서윤", 1), peer("지민", 1)]))).await;
    device.close(None).await.unwrap();
    wait(&mut a, Some(json!([me("지민", 1)]))).await;
    let mut renewed = live.join(&other, None).await;
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 1)]))).await;
    sqlx::query("UPDATE member_file_shares SET download_allowed=false WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    wait(&mut renewed, None).await;
    wait(&mut a, Some(json!([me("지민", 1)]))).await;
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    wait(&mut a, None).await;
}

#[tokio::test]
async fn docs_live_presence_scope() {
    isolated(scope).await;
}

async fn scope(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        ..
    } = f;
    let [folder, _, row, _, leaf, _, other, ..] = database_copy::seed(pool, doc).await;
    let live = Live::start(router(pool, &key), doc).await;
    let mut a = live.join(&owner, Some(leaf)).await;
    let mut root = live.join(&guest, None).await;
    let mut isolated = live.join(&guest, Some(other)).await;
    let mut unknown = live.join(&guest, Some(Uuid::new_v4())).await;
    wait(&mut root, Some(json!([me("서윤", 1)]))).await;
    wait(&mut isolated, Some(json!([me("서윤", 1)]))).await;
    wait(&mut unknown, Some(json!([]))).await;
    wait(&mut a, Some(json!([me("지민", 1)]))).await;
    let mut b = live.join(&guest, Some(leaf)).await;
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 1)]))).await;
    wait(&mut b, Some(json!([me("서윤", 1), peer("지민", 1)]))).await;
    sqlx::query("INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$3,'hidden',1 FROM docs_rows WHERE page_id=$1 AND document_id=$2")
        .bind(row).bind(doc).bind(guest.member).execute(pool).await.unwrap();
    wait(&mut b, Some(json!([]))).await;
    wait(&mut a, Some(json!([me("지민", 1)]))).await;
    let mut hidden = live.join(&guest, Some(leaf)).await;
    wait(&mut hidden, Some(json!([]))).await;
    sqlx::query("UPDATE docs_row_limits SET mode='readOnly' WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 2)]))).await;
    for state in ["archived", "locked", "trashed"] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap();
        let expected = if state == "locked" {
            json!([me("지민", 1), peer("서윤", 2)])
        } else {
            json!([])
        };
        wait(&mut a, Some(expected)).await;
    }
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    wait(&mut root, None).await;
}

#[tokio::test]
async fn docs_live_presence_privacy() {
    isolated(privacy).await;
}

async fn privacy(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        ..
    } = f;
    let live = Live::start(router(pool, &key), doc).await;
    let mut bad = live.open(&guest).await;
    send(
        &mut bad,
        json!({"type":"presence","name":"지민","memberId":owner.member}),
    )
    .await;
    wait(&mut bad, None).await;
    let mut a = live.join(&owner, None).await;
    let mut b = live.join(&guest, None).await;
    wait(&mut a, Some(json!([me("지민", 1), peer("서윤", 1)]))).await;
    for label in [
        guest.member.to_string(),
        "12345678".into(),
        format!("가{}나", char::from(64)),
    ] {
        sqlx::query("UPDATE members SET google_name=$2 WHERE id=$1")
            .bind(guest.member)
            .bind(label)
            .execute(pool)
            .await
            .unwrap();
        wait(
            &mut a,
            Some(json!([me("지민",1),{"name":null,"mine":false,"connections":1}])),
        )
        .await;
        sqlx::query("UPDATE members SET google_name='지민' WHERE id=$1")
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        wait(&mut a, Some(json!([me("지민", 1), peer("지민", 1)]))).await;
    }
    send(&mut b, json!({"type":"presence","pageId":null})).await;
    wait(&mut b, None).await;
    wait(&mut a, Some(json!([me("지민", 1)]))).await;
}
