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
    assert!(schema["LiveCursors"]["properties"]["cursors"].is_object());
    assert_eq!(
        schema["RemoteCursor"]["properties"]
            .as_object()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        schema["LiveSpan"]["properties"].as_object().unwrap().len(),
        4
    );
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

impl Live {
    async fn watch(&self, client: &Client, page: Option<Uuid>) -> Socket {
        let mut ws = self.open(client).await;
        send(
            &mut ws,
            json!({"type":"presence","pageId":page,"cursors":true}),
        )
        .await;
        ws
    }
}

fn position(block: Uuid, start: u32, end: u32) -> Value {
    json!({"blockId":block,"blockSeq":0,"start":start,"end":end})
}

fn location(spans: Value) -> Value {
    json!({"type":"cursor","baseSeq":0,"spans":spans,"backward":false})
}

async fn cursors(ws: &mut Socket, base: i64, expected: Value) {
    timeout(Duration::from_secs(8), async {
        while let Some(Ok(m)) = ws.next().await {
            match m {
                Message::Text(t) => {
                    let frame: Value = serde_json::from_str(&t).unwrap();
                    if frame.get("cursors").is_some() {
                        assert!(
                            frame == json!({"baseSeq":base,"cursors":expected}),
                            "현재 문단의 허용된 표시 이름과 위치만 전달해야 한다."
                        );
                        return;
                    }
                    assert!(frame.get("presence").is_some() || frame.get("headSeq").is_some());
                }
                Message::Ping(_) => ws.flush().await.unwrap(),
                _ => panic!("위치 확인 전 연결이 종료됐다."),
            }
        }
        panic!("위치 프레임이 누락됐다.");
    })
    .await
    .expect("현재 페이지 커서 갱신");
}

#[tokio::test]
async fn docs_live_cursors_validation() {
    isolated(cursor_validation).await;
}

async fn cursor_validation(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        a,
        b,
        ..
    } = f;
    sqlx::query("UPDATE docs_blocks SET body='가🎨나' WHERE document_id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    let live = Live::start(router(pool, &key), doc).await;
    let mut source = live.watch(&owner, None).await;
    let mut reader = live.watch(&guest, None).await;
    let mut old = live.join(&guest, None).await;
    wait(&mut old, Some(json!([me("서윤", 2), peer("지민", 1)]))).await;
    let spans = json!([position(a, 1, 3), position(b, 0, 1)]);
    for invalid in [
        location(json!([position(a, 1, 2)])),
        location(json!([position(a, 3, 1)])),
        location(json!([position(a, 4, 5)])),
        location(json!([position(b, 0, 1), position(a, 0, 1)])),
        location(json!([position(Uuid::new_v4(), 0, 0)])),
        location(json!([{"blockId":a,"blockSeq":1,"start":1,"end":1}])),
        json!({"type":"cursor","baseSeq":1,"spans":spans,"backward":false}),
    ] {
        send(&mut source, location(spans.clone())).await;
        cursors(
            &mut reader,
            0,
            json!([{"name":"지민","spans":spans,"backward":false}]),
        )
        .await;
        send(&mut source, invalid).await;
        cursors(&mut reader, 0, json!([])).await;
    }
    // 이전 클라이언트 및 본인에게는 커서나 임의 순번을 전송하지 않는다.
    send(&mut old, json!({"type":"presence"})).await;
    wait(&mut old, None).await;
    sqlx::query("UPDATE docs_documents SET head_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    wait(&mut source, None).await;
    wait(&mut reader, None).await;
}

#[tokio::test]
async fn docs_live_cursors_scope() {
    isolated(cursor_scope).await;
}

async fn cursor_scope(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        a,
        ..
    } = f;
    let [_, _, row, _, leaf, ..] = database_copy::seed(pool, doc).await;
    let block: Uuid = sqlx::query_scalar("SELECT id FROM docs_blocks WHERE page_id=$1")
        .bind(leaf)
        .fetch_one(pool)
        .await
        .unwrap();
    let live = Live::start(router(pool, &key), doc).await;
    let mut source = live.watch(&guest, Some(leaf)).await;
    let mut viewer = live.watch(&owner, Some(leaf)).await;
    let mut root = live.watch(&owner, None).await;
    let mut tab = live.watch(&guest, Some(leaf)).await;
    let spans = json!([position(block, 0, 0)]);
    let valid = json!({"name":"서윤","spans":spans,"backward":false});
    send(&mut source, location(spans.clone())).await;
    cursors(&mut viewer, 0, json!([valid])).await;
    send(&mut tab, location(spans.clone())).await;
    cursors(&mut viewer, 0, json!([valid, valid])).await;
    send(&mut tab, location(json!([position(a, 0, 0)]))).await;
    cursors(&mut viewer, 0, json!([valid])).await;
    sqlx::query("INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$3,'hidden',1 FROM docs_rows WHERE page_id=$1 AND document_id=$2")
        .bind(row).bind(doc).bind(guest.member).execute(pool).await.unwrap();
    cursors(&mut viewer, 0, json!([])).await;
    wait(&mut source, Some(json!([]))).await;
    wait(&mut tab, Some(json!([]))).await;
    send(
        &mut root,
        json!({"type":"cursor","baseSeq":0,"spans":[],"backward":false,"text":"금지"}),
    )
    .await;
    wait(&mut root, None).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT head_seq FROM docs_documents WHERE id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn docs_live_cursors_expiry() {
    isolated(cursor_expiry).await;
}

async fn cursor_expiry(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        a,
        ..
    } = f;
    sqlx::query("UPDATE members SET google_name='123456789' WHERE id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    let live = Live::start(router(pool, &key), doc).await;
    let mut source = live.watch(&owner, None).await;
    let mut reader = live.watch(&guest, None).await;
    let spans = json!([position(a, 0, 0)]);
    let expected = json!([{"name":null,"spans":spans,"backward":false}]);
    send(&mut source, location(spans.clone())).await;
    cursors(&mut reader, 0, expected.clone()).await;
    // 원본 연결이 살아 있어도 위치를 갱신하지 않으면 만료한다.
    timeout(Duration::from_secs(9), async {
        while let Some(Ok(m)) = reader.next().await {
            match m {
                Message::Text(t) => {
                    let frame: Value = serde_json::from_str(&t).unwrap();
                    if frame["cursors"] == json!([]) {
                        return;
                    }
                    assert!(frame["cursors"].is_null() || frame["cursors"] == expected);
                }
                Message::Ping(_) => reader.flush().await.unwrap(),
                _ => panic!("만료 전 종료"),
            }
        }
        panic!("위치가 만료되지 않았다.");
    })
    .await
    .unwrap();
    send(&mut source, location(spans.clone())).await;
    cursors(&mut reader, 0, expected).await;
    sqlx::query("UPDATE docs_documents SET head_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    cursors(&mut reader, 1, json!([])).await;
    for _ in 0..10 {
        send(&mut source, location(spans.clone())).await;
    }
    wait(&mut source, None).await;
}

#[tokio::test]
async fn docs_live_cursors_body_only() {
    isolated(cursor_body_only).await;
}

async fn cursor_body_only(pool: &PgPool, f: Fixture) {
    setup(pool, &f).await;
    let Fixture {
        owner,
        guest,
        key,
        doc,
        a,
        ..
    } = f;
    let [_, database, ..] = database_copy::seed(pool, doc).await;
    let placeholder: Uuid = sqlx::query_scalar("SELECT id FROM docs_blocks WHERE page_id=$1")
        .bind(database)
        .fetch_one(pool)
        .await
        .unwrap();
    let live = Live::start(router(pool, &key), doc).await;
    let mut sender = live.watch(&owner, None).await;
    let mut viewer = live.watch(&guest, None).await;
    let mut db = live.watch(&owner, Some(database)).await;
    let mut db_viewer = live.watch(&guest, Some(database)).await;
    // 표의 저장용 빈 블록은 본문이 아니다. 속성·셀 위치도 이 경로에 넣을 수 없다.
    send(&mut db, location(json!([position(placeholder, 0, 0)]))).await;
    let spans = json!([position(a, 0, 0)]);
    send(&mut sender, location(spans.clone())).await;
    cursors(
        &mut viewer,
        0,
        json!([{"name":"지민","spans":spans,"backward":false}]),
    )
    .await;
    sqlx::query("UPDATE docs_blocks SET kind='divider' WHERE document_id=$1 AND id=$2")
        .bind(doc)
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    cursors(&mut viewer, 0, json!([])).await;
    send(
        &mut db_viewer,
        json!({"type":"cursor","baseSeq":0,"spans":[],"backward":false,"propertyId":a}),
    )
    .await;
    wait(&mut db_viewer, None).await;
}
