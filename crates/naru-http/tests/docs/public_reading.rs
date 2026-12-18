use super::*;

const ROUTE: &str = "/api/v1/public/reading";

pub(super) async fn seed(pool: &PgPool, doc: Uuid, a: Uuid, b: Uuid) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET name='겨울 전시 안내' WHERE id=(SELECT file_id FROM docs_documents WHERE id=$1)").bind(doc).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_blocks SET body='첫눈이 내리는 날 전시를 엽니다.' WHERE id=$1")
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_blocks SET body='전시 일정' WHERE id=$1")
        .bind(b)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body,kind) VALUES
        ($1,gen_random_uuid(),2,'오전 열 시부터 오후 여섯 시까지 관람하실 수 있습니다.','paragraph'),
        ($1,gen_random_uuid(),3,'https://example.invalid/private','paragraph'),
        ($1,gen_random_uuid(),4,'<script>비공개</script>','paragraph'),
        ($1,gen_random_uuid(),5,'내부 체크 항목','checklist'),
        ($1,gen_random_uuid(),6,'내부 참조 원본','paragraph')").bind(doc).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body,kind)
        SELECT $1,gen_random_uuid(),7,id::text,'synced' FROM docs_blocks WHERE document_id=$1 AND position=6")
        .bind(doc).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_blocks SET marks=$2 WHERE id=$1")
        .bind(b)
        .bind(json!([{"kind":"bold","start":0,"end":2,"value":null}]))
        .execute(pool)
        .await
        .unwrap();
}

async fn read(app: &Router, key: &str) -> (u16, Value) {
    let req = Request::builder()
        .uri(ROUTE)
        .header("x-reading-link", key)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(resp.headers()[header::REFERRER_POLICY], "no-referrer");
    let status = resp.status().as_u16();
    let bytes = to_bytes(resp.into_body(), 256 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn command(action: &str, view: &Value) -> Value {
    json!({"action":action,"confirm":action=="issue","version":view["version"],"review":view["review"]})
}
fn endpoint(doc: Uuid) -> String {
    format!("/api/v1/docs/documents/{doc}/reading-link")
}
async fn copy(app: &Router, owner: &Client, doc: Uuid) -> String {
    let path = endpoint(doc);
    let current = owner.request(app, &path, None).await.1;
    let (status, result) = owner
        .request(app, &path, Some(&command("copy", &current)))
        .await;
    assert_eq!(status, 200);
    result["key"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn docs_public_reading_scope_and_consent() {
    isolated(scope).await;
}
async fn scope(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    seed(pool, f.doc, f.a, f.b).await;
    database_copy::seed(pool, f.doc).await;
    let path = endpoint(f.doc);
    let get = async || f.owner.request(&app, &path, None).await;
    let post = async |req: &Value| f.owner.request(&app, &path, Some(req)).await;
    let (status, view) = get().await;
    assert_eq!(status, 200);
    assert_eq!(view["issued"], false);
    assert_eq!(view["active"], false);
    let expected = json!({"title":"겨울 전시 안내","lines":["첫눈이 내리는 날 전시를 엽니다.","오전 열 시부터 오후 여섯 시까지 관람하실 수 있습니다."]});
    assert_eq!(view["text"], expected);
    let issue = command("issue", &view);
    let mut invalid = issue.clone();
    invalid["confirm"] = json!(false);
    assert_eq!(post(&invalid).await.0, 422);
    assert_eq!(post(&command("copy", &view)).await.0, 409);
    let mut other = Client::new(pool, &f.key, f.owner.member).await;
    assert_eq!(other.request(&app, &path, Some(&issue)).await.0, 409);
    other.csrf.clear();
    assert_eq!(other.request(&app, &path, Some(&issue)).await.0, 403);
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    for request in [None, Some(&issue)] {
        assert_eq!(f.guest.request(&app, &path, request).await.0, 404);
    }
    let (left, right) = tokio::join!(post(&issue), post(&issue));
    assert!([(200, 409), (409, 200)].contains(&(left.0.as_u16(), right.0.as_u16())));
    assert!(left.1.get("key").is_none() && right.1.get("key").is_none());
    let key = copy(&app, &f.owner, f.doc).await;
    assert!(copy(&app, &f.owner, f.doc).await == key);
    let unchanged = async || {
        sqlx::query_as::<_,(i64,i64,i64)>("SELECT
        (SELECT count(*) FROM docs_visits),(SELECT count(*) FROM docs_changes),(SELECT count(*) FROM docs_threads)").fetch_one(pool).await.unwrap()
    };
    let before = unchanged().await;
    assert_eq!(read(&app, &key).await, (200, expected.clone()));
    assert_eq!(unchanged().await, before);
    let denied = read(&app, "invalid").await;
    assert_eq!(denied, (404, json!({"available":false})));
    let active = get().await.1;
    assert_eq!(active["active"], true);
    assert_eq!(post(&command("issue", &active)).await.0, 200);
    assert_eq!(read(&app, &key).await, denied);
    assert_eq!(post(&command("revoke", &active)).await.0, 409);
    let replacement = copy(&app, &f.owner, f.doc).await;
    assert!(replacement != key);
    assert_eq!(read(&app, &replacement).await, (200, expected));
    assert_eq!(post(&command("revoke", &get().await.1)).await.0, 200);
    assert_eq!(read(&app, &replacement).await, denied);
    assert_eq!(post(&issue).await.0, 409);
    assert_eq!(get().await.1["issued"], false);
    let drive = format!("/api/v1/drive/files/{}/link", f.file);
    assert_eq!(
        f.owner
            .send(
                &app,
                "PUT",
                &drive,
                Some(&json!({"enabled":true,"downloadAllowed":true}))
            )
            .await
            .0,
        403
    );
    let sealed: bool = sqlx::query_scalar(
        "SELECT key_digest IS NULL AND key_sealed IS NULL FROM docs_public_reading",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(sealed);
}
#[tokio::test]
async fn docs_public_reading_changes() {
    isolated(changes).await;
}
async fn changes(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    seed(pool, f.doc, f.a, f.b).await;
    let path = endpoint(f.doc);
    let get = async || f.owner.request(&app, &path, None).await.1;
    let post = async |req: &Value| f.owner.request(&app, &path, Some(req)).await.0;
    let issue = command("issue", &get().await);
    assert_eq!(post(&issue).await, 200);
    let key = copy(&app, &f.owner, f.doc).await;
    let active = get().await;
    let root = format!("/api/v1/docs/documents/{}", f.doc);
    let change =
        json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":0,"text":"다른 기기의 새 문장"});
    assert_eq!(
        f.owner
            .request(&app, &format!("{root}/changes"), Some(&change))
            .await
            .0,
        200
    );
    assert_eq!(read(&app, &key).await.0, 404);
    assert_eq!(post(&command("issue", &active)).await, 409);
    let stale = get().await;
    assert_eq!(stale["active"], false);
    assert_eq!(post(&command("copy", &stale)).await, 409);
    assert_eq!(post(&command("issue", &stale)).await, 200);
    let new = copy(&app, &f.owner, f.doc).await;
    assert_eq!(read(&app, &key).await.0, 404);
    assert_eq!(read(&app, &new).await.1["lines"][0], "다른 기기의 새 문장");
    sqlx::query("UPDATE docs_blocks SET body='승인과 불일치' WHERE id=$1")
        .bind(f.a)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&app, &new).await.0, 404);
    sqlx::query("UPDATE docs_blocks SET body='다른 기기의 새 문장' WHERE id=$1")
        .bind(f.a)
        .execute(pool)
        .await
        .unwrap();
    for (before, after) in [
        ("겨울 전시 안내", "봄 전시 안내"),
        ("봄 전시 안내", "겨울 전시 안내"),
    ] {
        let rename = json!({"expectedTitle":before,"title":after});
        assert_eq!(
            f.owner.send(&app, "PATCH", &root, Some(&rename)).await.0,
            200
        );
        assert_eq!(read(&app, &new).await.0, 404);
    }
    sqlx::query("UPDATE drive_items SET name='내부 @참조' WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let unsafe_title = get().await;
    assert!(unsafe_title["text"].is_null());
    assert_eq!(post(&command("issue", &unsafe_title)).await, 409);
}

#[tokio::test]
async fn docs_public_reading_lifecycle() {
    isolated(lifecycle).await;
}
async fn lifecycle(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    seed(pool, f.doc, f.a, f.b).await;
    let path = endpoint(f.doc);
    let issue = command("issue", &f.owner.request(&app, &path, None).await.1);
    assert_eq!(f.owner.request(&app, &path, Some(&issue)).await.0, 200);
    let key = copy(&app, &f.owner, f.doc).await;
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'folder','전시')")
        .bind(folder)
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1 WHERE id=$2")
        .bind(folder)
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let denied = read(&app, "invalid").await;
    for item in [f.file, folder] {
        sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(read(&app, &key).await, denied);
        sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(read(&app, &key).await.0, 200);
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&app, &key).await, denied);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    for (state, status) in [
        ("suspended=true", 404),
        ("suspended=false,withdrawn_at=now()", 200),
        ("withdrawn_at=now()-interval '31 days'", 404),
    ] {
        sqlx::query(&format!("UPDATE members SET {state} WHERE id=$1"))
            .bind(f.owner.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(read(&app, &key).await.0, status);
    }
    sqlx::query("DELETE FROM docs_documents WHERE id=$1")
        .bind(f.doc)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&app, &key).await, denied);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_public_reading")
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn docs_public_reading_limits_and_drive_route() {
    isolated(limits).await;
}
async fn limits(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    seed(pool, f.doc, f.a, f.b).await;
    // 문서의 일반 공개 설정이 남아 있어도 원본·보기·내려받기를 허용하지 않는다.
    let fake = "x".repeat(43);
    sqlx::query("INSERT INTO public_file_links(file_id,link_key_digest,enabled,download_allowed) VALUES($1,$2,true,true)")
        .bind(f.file).bind(sha256_bytes(&fake).to_vec()).execute(pool).await.unwrap();
    for suffix in ["", "/view", "/download"] {
        let req = Request::get(format!("/api/v1/public/links/{fake}{suffix}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 404);
    }
    for _ in 0..240 {
        assert_eq!(read(&app, &fake).await.0, 404);
    }
    assert_eq!(read(&app, &fake).await.0, 429);
    assert_eq!(read(&app, &"z".repeat(43)).await.0, 404);
}

#[tokio::test]
async fn docs_public_reading_size_and_filters() {
    isolated(size_and_filters).await;
}
async fn size_and_filters(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let path = endpoint(f.doc);
    let get = async || f.owner.request(&app, &path, None).await.1;
    assert!(get().await["text"].is_null());
    for body in [
        "참조 @사용자",
        "자료/사진",
        "example.invalid",
        "<img src=x>",
        "본문 #비공개",
        &f.doc.to_string(),
    ] {
        sqlx::query("UPDATE docs_blocks SET body=$2 WHERE id=$1")
            .bind(f.a)
            .bind(body)
            .execute(pool)
            .await
            .unwrap();
        assert!(get().await["text"].is_null());
    }
    sqlx::query("UPDATE docs_blocks SET body=repeat('본문 ',9000)")
        .execute(pool)
        .await
        .unwrap();
    assert!(get().await["text"].is_object());
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,id,position,body)
        VALUES ($1,gen_random_uuid(),2,repeat('글 ',2000))",
    )
    .bind(f.doc)
    .execute(pool)
    .await
    .unwrap();
    assert!(get().await["text"].is_null());
    sqlx::query("UPDATE docs_blocks SET body='안전한 문장'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,id,position,body)
        SELECT $1,gen_random_uuid(),i,'문장' FROM generate_series(3,500) i",
    )
    .bind(f.doc)
    .execute(pool)
    .await
    .unwrap();
    assert!(get().await["text"].is_null());
}
