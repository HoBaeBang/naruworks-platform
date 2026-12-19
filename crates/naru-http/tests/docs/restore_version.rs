use super::*;

struct Scenario {
    root: std::path::PathBuf,
    store: LocalObjectStore,
    app: Router,
    base: String,
    restore: String,
    page: Uuid,
}

async fn seed(pool: &PgPool, f: &Fixture) -> Scenario {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let page = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE drive_items SET name='겨울 전시 기획안' WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO docs_pages(document_id,id,position,title) VALUES ($1,$2,0,'전시 일정')",
    )
    .bind(f.doc)
    .bind(page)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,page_id,position,body,kind,checked) VALUES ($1,gen_random_uuid(),$2,0,'전시장 예약','checklist',true)")
        .bind(f.doc).bind(page).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_blocks SET body=CASE WHEN id=$1 THEN '첫눈이 내리는 날 개막합니다.' ELSE '참여 작가 소개' END,
        kind=CASE WHEN id=$1 THEN 'paragraph' ELSE 'heading2' END WHERE page_id IS NULL")
        .bind(f.a).execute(pool).await.unwrap();
    tick(pool, &store).await.unwrap();
    let history = f
        .owner
        .request(&app, &format!("{base}/versions"), None)
        .await
        .1;
    let restore = format!(
        "{base}/versions/{}/restore",
        history["current"].as_str().unwrap()
    );
    let change = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":0,"text":"금요일 오후에 개막합니다."});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/changes"), Some(&change))
            .await
            .0,
        200
    );
    sqlx::query("UPDATE drive_items SET name='겨울 전시 기획안 최종' WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_pages SET title='전시 준비' WHERE id=$1")
        .bind(page)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_blocks SET checked=false,body='전시 공간 답사' WHERE page_id=$1")
        .bind(page)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM docs_blocks WHERE id=$1")
        .bind(f.b)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body) VALUES ($1,gen_random_uuid(),1,'추가한 안내 문구')").bind(f.doc).execute(pool).await.unwrap();
    let comment = json!({"action":"create","changeId":Uuid::new_v4(),"text":"새 댓글 보존"});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/threads"), Some(&comment))
            .await
            .0,
        200
    );
    tick(pool, &store).await.unwrap();
    Scenario {
        root,
        store,
        app,
        base,
        restore,
        page,
    }
}

#[tokio::test]
async fn docs_restore_version_atomic_and_reopen() {
    isolated(atomic).await;
}

async fn atomic(pool: &PgPool, f: Fixture) {
    let Scenario {
        root,
        store,
        app,
        base,
        restore,
        page,
    } = seed(pool, &f).await;
    let read = async |path: &str| f.owner.request(&app, path, None).await.1;
    let post = async |data: &Value| f.owner.request(&app, &restore, Some(data)).await;
    let review = read(&restore).await;
    assert_eq!(review["added"], 1);
    assert_eq!(review["removed"], 1);
    assert!(
        review["previousText"]
            .as_str()
            .unwrap()
            .contains("☑ 전시장 예약")
    );
    assert!(!review.to_string().contains("새 댓글 보존"));
    let request = confirm(&review);
    let before = read(&base).await;
    assert_eq!(before["headSeq"], 1);
    // 마지막 단계에서 드라이브 이름이 충돌해도 페이지·블록·이력을 부분 확정하지 않는다.
    let sibling:Uuid=sqlx::query_scalar("INSERT INTO drive_items(id,owner_id,kind,name) VALUES (gen_random_uuid(),$1,'folder','겨울 전시 기획안') RETURNING id")
        .bind(f.owner.member).fetch_one(pool).await.unwrap();
    assert_eq!(post(&request).await.0, 409);
    assert_eq!(read(&base).await, before);
    sqlx::query("DELETE FROM drive_items WHERE id=$1")
        .bind(sibling)
        .execute(pool)
        .await
        .unwrap();
    let (first, duplicate) = tokio::join!(post(&request), post(&request));
    for reply in [first, duplicate] {
        assert_eq!(reply.0, 200);
        assert_eq!(reply.1["seq"], 2);
    }
    assert_eq!(post(&confirm(&review)).await.0, 409);
    let after = read(&format!("{base}?afterSeq=1")).await;
    assert_eq!(after["fullSnapshot"], true);
    assert_eq!(after["title"], "겨울 전시 기획안");
    assert_eq!(after["blocks"][0]["text"], "첫눈이 내리는 날 개막합니다.");
    assert_eq!(after["blocks"][1]["blockId"], json!(f.b));
    assert_eq!(after["blocks"][1]["kind"], "heading2");
    let child = read(&format!("{base}?pageId={page}")).await;
    assert_eq!(child["pages"][0]["title"], "전시 일정");
    assert_eq!(child["blocks"][0]["checked"], true);
    assert_eq!(child["blocks"][0]["text"], "전시장 예약");
    assert!(
        read(&format!("{base}/threads"))
            .await
            .to_string()
            .contains("새 댓글 보존")
    );
    assert_eq!(f.owner.request(&app, &restore, None).await.0, 409);
    let count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_packages WHERE document_id=$1")
            .bind(f.doc)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    if std::env::var("DOCS_TEST_WORKER_BIN").is_ok() {
        database_scheduled::run_worker(pool, &root, count).await;
    } else {
        tick(pool, &store).await.unwrap();
    }
    assert_eq!(count().await, 3);
    let versions = read(&format!("{base}/versions")).await;
    for (i, expected) in [
        "첫눈이 내리는 날 개막합니다.",
        "금요일 오후에 개막합니다.",
        "첫눈이 내리는 날 개막합니다.",
    ]
    .iter()
    .enumerate()
    {
        let id = versions["versions"][i]["id"].as_str().unwrap();
        assert_eq!(
            read(&format!("{base}/versions/{id}")).await["lines"][0]["text"],
            *expected
        );
    }
    assert_eq!(post(&request).await.1["seq"], 2);
    assert_eq!(f.owner.request(&app, &restore, None).await.0, 422);
    // 다른 기기에서 보낸 복원 전 경계 삽입은 기존 충돌 사본 경로로 보존한다.
    let change = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":1,"range":{"start":0,"end":0},"text":"추가 "});
    let guest = async |path: &str, v: &Value| {
        f.guest
            .request(&app, &format!("{base}/{path}"), Some(v))
            .await
    };
    assert_eq!(guest("changes", &change).await.0, 409);
    let mut copy = json!({"change":change,"baseText":"틀린 원문"});
    assert_eq!(guest("conflict-copies", &copy).await.0, 409);
    copy["baseText"] = json!("금요일 오후에 개막합니다.");
    assert_eq!(guest("conflict-copies", &copy).await.0, 200);
    assert_eq!(read(&base).await["headSeq"], 2);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_version_permissions_and_stale_review() {
    isolated(guards).await;
}

async fn guards(pool: &PgPool, f: Fixture) {
    let Scenario {
        root,
        store,
        app,
        base,
        restore,
        page,
    } = seed(pool, &f).await;
    let review = f.owner.request(&app, &restore, None).await.1;
    let req = confirm(&review);
    let post = async |v: &Value| f.owner.request(&app, &restore, Some(v)).await.0;
    for req in [None, Some(&req)] {
        assert_eq!(f.guest.request(&app, &restore, req).await.0, 404);
    }
    let mut another = Client::new(pool, &f.key, f.owner.member).await;
    assert_eq!(another.request(&app, &restore, Some(&req)).await.0, 409);
    another.csrf.clear();
    assert_eq!(another.request(&app, &restore, Some(&req)).await.0, 403);
    for (field, value, expected) in [
        ("confirm", json!(false), 422),
        ("baseSeq", json!(0), 409),
        ("review", json!("a".repeat(64)), 409),
        ("current", json!(Uuid::new_v4()), 409),
    ] {
        let mut bad = req.clone();
        bad[field] = value;
        assert_eq!(post(&bad).await, expected);
    }
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post(&req).await, 404);
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_pages SET state='locked' WHERE id=$1")
        .bind(page)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post(&req).await, 422);
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(page)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE docs_blocks SET kind='synced',body=$1 WHERE page_id IS NULL AND position=1",
    )
    .bind(f.a.to_string())
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(post(&req).await, 422);
    sqlx::query("UPDATE docs_blocks SET kind='paragraph',body='추가한 안내 문구' WHERE page_id IS NULL AND position=1").execute(pool).await.unwrap();
    let comment = json!({"action":"create","changeId":Uuid::new_v4(),"text":"참고","anchor":{"blockId":f.a,"baseSeq":1,"start":0,"end":3,"quote":"금요일"}});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/threads"), Some(&comment))
            .await
            .0,
        200
    );
    assert_eq!(post(&req).await, 409);
    tick(pool, &store).await.unwrap();
    assert_eq!(f.owner.request(&app, &restore, None).await.0, 422);
    assert_eq!(f.owner.request(&app, &base, None).await.1["headSeq"], 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_version_racing_edit() {
    isolated(racing).await;
}
async fn racing(pool: &PgPool, f: Fixture) {
    let Scenario {
        root,
        app,
        base,
        restore,
        ..
    } = seed(pool, &f).await;
    let review = f.owner.request(&app, &restore, None).await.1;
    let req = confirm(&review);
    let change = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":1,"range":{"start":0,"end":0},"text":"먼저 "});
    let changes = format!("{base}/changes");
    let (restore, edit) = tokio::join!(
        f.owner.request(&app, &restore, Some(&req)),
        f.guest.request(&app, &changes, Some(&change))
    );
    assert!(matches!(
        (restore.0.as_u16(), edit.0.as_u16()),
        (409, 200) | (200, 409)
    ));
    let after = f.owner.request(&app, &base, None).await.1;
    assert_eq!(after["headSeq"], 2);
    assert_eq!(
        after["blocks"][0]["text"],
        if edit.0 == 200 {
            "먼저 금요일 오후에 개막합니다."
        } else {
            "첫눈이 내리는 날 개막합니다."
        }
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
#[ignore = "격리 PostgreSQL과 Chromium 필요"]
async fn browser_live_restore_version() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    isolated(browser).await;
}

async fn browser(pool: &PgPool, f: Fixture) {
    use std::{path::Path, process::Stdio};
    use tokio::io::AsyncWriteExt;
    let Scenario {
        root, app, store, ..
    } = seed(pool, &f).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let worker_pool = pool.clone();
    let worker = tokio::spawn(async move {
        loop {
            tick(&worker_pool, &store).await.unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    let mut child = tokio::process::Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"))
        .arg("tests/docs/restore-version.mjs")
        .env_remove("DATABASE_URL")
        .env_remove("POSTGRES_PASSWORD")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let data = json!({"origin":format!("http://{addr}"),"doc":f.doc,"owner":f.owner.cookie,"guest":f.guest.cookie});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.to_string().as_bytes())
        .await
        .unwrap();
    let result = timeout(Duration::from_secs(90), child.wait()).await;
    server.abort();
    worker.abort();
    let _ = worker.await;
    std::fs::remove_dir_all(root).unwrap();
    assert!(result.unwrap().unwrap().success());
    let state: (i64, i64, i64) = sqlx::query_as(
        "SELECT head_seq,thread_seq,(SELECT count(*) FROM docs_changes WHERE document_id=$1)
        FROM docs_documents WHERE id=$1",
    )
    .bind(f.doc)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(state, (3, 1, 3));
}

#[tokio::test]
async fn docs_restore_version_unsupported_or_missing() {
    isolated(unsupported).await;
}

async fn unsupported(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    versions::seed(pool, &app, &f.owner, f.doc, [f.a, f.b], &store).await;
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let read = async |path: &str| f.owner.request(&app, path, None).await;
    let history = read(&format!("{base}/versions")).await.1;
    let id = history["versions"][3]["id"].as_str().unwrap();
    let path = format!("{base}/versions/{id}/restore");
    let before = read(&base).await.1;
    // 일반 문단만 복원할 수 있는 DB 포함 문서를 전체 복원으로 잘못 승인하지 않는다.
    assert_eq!(read(&path).await.0, 422);
    assert_eq!(
        read(&format!("{base}/versions/{}/restore", Uuid::new_v4()))
            .await
            .0,
        404
    );
    store
        .delete_if_exists(&format!("docs-packages/{}/{id}.naru-meta.zip", f.doc))
        .await
        .unwrap();
    assert_eq!(read(&path).await.0, 422);
    assert_eq!(read(&base).await.1, before);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_version_reorder_and_empty() {
    isolated(reorder).await;
}

async fn reorder(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let read = async |path: &str| f.owner.request(&app, path, None).await.1;
    tick(pool, &store).await.unwrap();
    let first = read(&format!("{base}/versions")).await;
    let path = format!(
        "{base}/versions/{}/restore",
        first["current"].as_str().unwrap()
    );
    sqlx::query("UPDATE docs_blocks SET position=1-position,kind='bullet'")
        .execute(pool)
        .await
        .unwrap();
    let edit = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":0,"text":"교체 전"});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/changes"), Some(&edit))
            .await
            .0,
        200
    );
    tick(pool, &store).await.unwrap();
    let review = read(&path).await;
    let req = confirm(&review);
    let mut reused = req.clone();
    reused["changeId"] = edit["changeId"].clone();
    assert_eq!(f.owner.request(&app, &path, Some(&reused)).await.0, 409);
    let key = format!(
        "docs-packages/{}/{}.naru-meta.zip",
        f.doc,
        review["current"].as_str().unwrap()
    );
    let original = store.get_bytes(&key).await.unwrap();
    store.delete_if_exists(&key).await.unwrap();
    assert_eq!(f.owner.request(&app, &path, Some(&req)).await.0, 422);
    assert_eq!(read(&base).await["headSeq"], 1);
    store.put_bytes(&key, original).await.unwrap();
    assert_eq!(f.owner.request(&app, &path, Some(&req)).await.0, 200);
    let after = read(&base).await;
    for (i, id) in [f.a, f.b].iter().enumerate() {
        assert_eq!(after["blocks"][i]["blockId"], json!(id));
        assert_eq!(after["blocks"][i]["text"], "");
        assert_eq!(after["blocks"][i]["kind"], "paragraph");
    }
    std::fs::remove_dir_all(root).unwrap();
}
