use super::*;
use naru_adapters::persistence::docs_packages::tick;
use naru_core::application::ports::ObjectStore;

async fn enable(pool: &PgPool) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
}

fn confirm(review: &Value) -> Value {
    json!({"confirm":true,"changeId":Uuid::new_v4(),"review":review["review"],"current":review["current"],"baseSeq":review["baseSeq"]})
}

#[tokio::test]
async fn docs_restore_paragraph_once() {
    isolated(once).await;
}

async fn once(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    versions::seed(pool, &app, &f.owner, f.doc, [f.a, f.b], &store).await;
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let list = format!("{base}/versions");
    let read = async |p: &str| f.owner.request(&app, p, None).await;
    let history = read(&list).await.1;
    let old = history["versions"][3]["id"].as_str().unwrap();
    let published = history["current"].as_str().unwrap();
    let path = format!("{list}/{old}/paragraphs/{}", f.a);
    let post = async |v: &Value| f.owner.request(&app, &path, Some(v)).await;
    assert_eq!(
        read(&format!("{list}/{old}/paragraphs/{}", f.b)).await.0,
        422
    );
    assert_eq!(
        read(&format!("{list}/{published}/paragraphs/{}", f.a))
            .await
            .0,
        409
    );
    let (status, review) = read(&path).await;
    assert_eq!(status, 200);
    assert_eq!(review["previousText"], "목요일에 회의를 시작합니다.");
    assert_eq!(
        review["currentText"],
        "금요일 오후 두 시에 회의를 시작합니다."
    );
    assert_eq!(review["baseSeq"], 2);
    let proposal = confirm(&review);
    let mut invalid = Client::new(pool, &f.key, f.owner.member).await;
    assert_eq!(invalid.request(&app, &path, Some(&proposal)).await.0, 409);
    invalid.csrf.clear();
    assert_eq!(invalid.request(&app, &path, Some(&proposal)).await.0, 403);
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    for body in [None, Some(&proposal)] {
        assert_eq!(f.guest.request(&app, &path, body).await.0, 404);
    }
    for (field, value, expected) in [
        ("confirm", json!(false), 422),
        ("baseSeq", json!(1), 409),
        ("current", json!(old), 409),
        ("review", json!("0".repeat(64)), 409),
    ] {
        let mut wrong = proposal.clone();
        wrong[field] = value;
        assert_eq!(post(&wrong).await.0, expected);
    }
    for id in [published, old] {
        let revision = Uuid::parse_str(id).unwrap();
        sqlx::query("UPDATE file_revisions SET size_bytes=size_bytes-1 WHERE id=$1")
            .bind(revision)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(post(&proposal).await.0, 422);
        sqlx::query("UPDATE file_revisions SET size_bytes=size_bytes+1 WHERE id=$1")
            .bind(revision)
            .execute(pool)
            .await
            .unwrap();
        let key = format!("docs-packages/{}/{id}.naru-meta.zip", f.doc);
        let bytes = store.get_bytes(&key).await.unwrap();
        let mut damaged = bytes.to_vec();
        damaged[38] ^= 1;
        store.delete_if_exists(&key).await.unwrap();
        assert_eq!(post(&proposal).await.0, 422);
        store.put_bytes(&key, damaged.into()).await.unwrap();
        assert_eq!(post(&proposal).await.0, 422);
        store.delete_if_exists(&key).await.unwrap();
        store.put_bytes(&key, bytes).await.unwrap();
    }
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post(&proposal).await.0, 404);
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let unchanged = async || {
        sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_array(
        (SELECT name FROM drive_items WHERE id=$1),
        (SELECT jsonb_agg(to_jsonb(t) ORDER BY id) FROM docs_threads t),
        (SELECT jsonb_agg(to_jsonb(r) ORDER BY id) FROM docs_rows r),
        (SELECT jsonb_agg(to_jsonb(b) ORDER BY id) FROM docs_blocks b WHERE id<>$2),
        (SELECT count(*) FROM member_file_shares))",
        )
        .bind(f.file)
        .bind(f.a)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let before = unchanged().await;
    let (first, second) = tokio::join!(post(&proposal), post(&proposal));
    assert_eq!(first.0, 200);
    assert_eq!(second.0, 200);
    assert_eq!(first.1["seq"], 3);
    assert_eq!(second.1["seq"], 3);
    assert_eq!(unchanged().await, before);
    assert_eq!(post(&confirm(&review)).await.0, 409);
    assert_eq!(f.owner.request(&app,&format!("{base}/changes"),Some(&json!({
        "blockId":f.a,"baseSeq":2,"changeId":proposal["changeId"],"text":review["previousText"]
    }))).await.0,409);
    let mut reused = proposal.clone();
    reused["baseSeq"] = json!(1);
    assert_eq!(post(&reused).await.0, 409);
    // 발행기 저장 실패 후에는 이전 발행본이 유지되며 다음 시도에만 새 버전이 생긴다.
    let blocked = root.join("blocked");
    std::fs::write(&blocked, b"").unwrap();
    tick(pool, &LocalObjectStore::new(blocked)).await.unwrap();
    let pending = read(&list).await.1;
    assert_eq!(pending["current"], published);
    assert_eq!(pending["headSeq"], 3);
    assert_eq!(read(&path).await.0, 409);
    tick(pool, &store).await.unwrap();
    tick(pool, &store).await.unwrap();
    let after = read(&list).await.1;
    assert_eq!(after["versions"].as_array().unwrap().len(), 5);
    assert_eq!(after["threadSeq"], 1);
    assert_eq!(after["title"], "겨울 전시 준비 회의록");
    for (revision, body) in [
        (old, &review["previousText"]),
        (published, &review["currentText"]),
        (after["current"].as_str().unwrap(), &review["previousText"]),
    ] {
        assert_eq!(
            read(&format!("{list}/{revision}")).await.1["lines"][0]["text"],
            *body
        );
    }
    assert_eq!(post(&proposal).await.1["seq"], 3);
    assert_eq!(read(&path).await.0, 422);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_changes")
            .fetch_one(pool)
            .await
            .unwrap(),
        3
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_paragraph_only_same_page() {
    isolated(same_page).await;
}
async fn same_page(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let [page, _, row, inner, _, _, _, _] = database_copy::seed(pool, f.doc).await;
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let list = format!("{base}/versions");
    let read = async |p: &str| f.owner.request(&app, p, None).await;
    let find = async |id: Uuid| {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM docs_blocks WHERE page_id=$1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let block = find(page).await;
    sqlx::query("UPDATE docs_blocks SET body='이전 본문'")
        .execute(pool)
        .await
        .unwrap();
    tick(pool, &store).await.unwrap();
    let version = read(&list).await.1;
    let old = version["current"].as_str().unwrap();
    let endpoint = |id: Uuid| format!("{list}/{old}/paragraphs/{id}");
    let path = endpoint(block);
    let edit = async |seq: i64| {
        f.owner.request(&app,&format!("{base}/changes"),Some(&json!({
        "pageId":page,"blockId":block,"baseSeq":seq,"changeId":Uuid::new_v4(),"text":format!("현재 {seq}")}))).await
    };
    assert_eq!(edit(0).await.0, 200);
    tick(pool, &store).await.unwrap();
    for id in [row, inner] {
        assert_eq!(read(&endpoint(find(id).await)).await.0, 422);
    }
    let (status, review) = read(&path).await;
    assert_eq!(status, 200);
    assert_eq!(review["pageId"], json!(page));
    let proposal = confirm(&review);
    let post = async || f.owner.request(&app, &path, Some(&proposal)).await;
    for state in ["locked", "archived", "trashed"] {
        sqlx::query("UPDATE docs_pages SET state=$2 WHERE id=$1")
            .bind(page)
            .bind(state)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(post().await.0, 422);
    }
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(page)
        .execute(pool)
        .await
        .unwrap();
    for (set, reset) in [
        ("position=50", "position=0"),
        ("kind='quote'", "kind='paragraph'"),
        ("body='수정'", "body='현재 0'"),
    ] {
        sqlx::query(&format!("UPDATE docs_blocks SET {set} WHERE id=$1"))
            .bind(block)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(post().await.0, 422);
        sqlx::query(&format!("UPDATE docs_blocks SET {reset} WHERE id=$1"))
            .bind(block)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post().await.0, 404);
    enable(pool).await;
    assert_eq!(edit(1).await.0, 200);
    assert_eq!(post().await.0, 409);
    tick(pool, &store).await.unwrap();
    assert_eq!(post().await.0, 409);
    let fresh = confirm(&read(&path).await.1);
    assert_eq!(f.owner.request(&app, &path, Some(&fresh)).await.0, 200);
    assert_eq!(
        read(&format!("{base}?pageId={page}")).await.1["blocks"][0]["text"],
        "이전 본문"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_paragraph_rejected_late_edits() {
    isolated(late_edits).await;
}
async fn late_edits(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    versions::seed(pool, &app, &f.owner, f.doc, [f.a, f.b], &store).await;
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let list = format!("{base}/versions");
    let history = f.owner.request(&app, &list, None).await.1;
    let old = history["versions"][3]["id"].as_str().unwrap();
    let path = format!("{list}/{old}/paragraphs/{}", f.a);
    let review = f.owner.request(&app, &path, None).await.1;
    assert_eq!(
        f.owner
            .request(&app, &path, Some(&confirm(&review)))
            .await
            .0,
        200
    );
    let text = review["currentText"].as_str().unwrap();
    let length = text.encode_utf16().count();
    let send =
        async |p: &str, v: &Value| f.guest.request(&app, &format!("{base}/{p}"), Some(v)).await;
    for (start, end) in [(0, 3), (0, 0), (length, length)] {
        let change = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":2,"range":{"start":start,"end":end},"text":"수정"});
        let copy = json!({"change":change,"baseText":text});
        assert_eq!(send("conflict-copies", &copy).await.0, 409);
        assert_eq!(send("changes", &change).await.0, 409);
        let mut wrong = copy.clone();
        wrong["change"]["changeId"] = json!(Uuid::new_v4());
        assert_eq!(send("conflict-copies", &wrong).await.0, 409);
        let (status, result) = send("conflict-copies", &copy).await;
        assert_eq!(status, 200);
        assert_eq!(send("conflict-copies", &copy).await.1, result);
        let id = result["documentId"].as_str().unwrap();
        let saved = f
            .guest
            .request(&app, &format!("/api/v1/docs/documents/{id}"), None)
            .await
            .1;
        let expected = format!(
            "{}수정{}",
            text.chars().take(start).collect::<String>(),
            text.chars().skip(end).collect::<String>()
        );
        assert_eq!(saved["blocks"][0]["text"], expected);
    }
    let doc = f.owner.request(&app, &base, None).await.1;
    assert_eq!(doc["headSeq"], 3);
    assert_eq!(doc["blocks"][0]["text"], review["previousText"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_restore_paragraph_guards() {
    isolated(guards).await;
}

async fn guards(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let list = format!("{base}/versions");
    let read = async |path: &str| f.owner.request(&app, path, None).await;
    sqlx::query("UPDATE docs_blocks SET body='이전 🌊'")
        .execute(pool)
        .await
        .unwrap();
    tick(pool, &store).await.unwrap();
    let before = read(&list).await.1;
    let old = before["current"].as_str().unwrap();
    let path = |id| format!("{list}/{old}/paragraphs/{id}");
    for (seq, id) in [f.a, f.b].into_iter().enumerate() {
        let change = json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":seq,"text":"현재 🌊"});
        assert_eq!(
            f.owner
                .request(&app, &format!("{base}/changes"), Some(&change))
                .await
                .0,
            200
        );
    }
    tick(pool, &store).await.unwrap();
    let (status, review) = read(&path(f.a)).await;
    assert_eq!(status, 200);
    let proposal = confirm(&review);
    let post = async || f.owner.request(&app, &path(f.a), Some(&proposal)).await;
    // 검토 이후 대상 또는 참조에 변동이 생기면 승인 순번이 같아도 거절한다.
    sqlx::query("UPDATE docs_blocks SET kind='synced',body=$2 WHERE id=$1")
        .bind(f.b)
        .bind(f.a.to_string())
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post().await.0, 422);
    sqlx::query("UPDATE docs_blocks SET kind='paragraph',body='현재 🌊' WHERE id=$1")
        .bind(f.b)
        .execute(pool)
        .await
        .unwrap();
    let marks = json!([{"kind":"bold","start":0,"end":1,"value":null}]);
    sqlx::query("UPDATE docs_blocks SET marks=$2 WHERE id=$1")
        .bind(f.a)
        .bind(marks)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post().await.0, 422);
    sqlx::query("UPDATE docs_blocks SET marks='[]' WHERE id=$1")
        .bind(f.a)
        .execute(pool)
        .await
        .unwrap();

    let thread = json!({"action":"create","changeId":Uuid::new_v4(),"text":"참고",
       "anchor":{"blockId":f.a,"baseSeq":2,"start":0,"end":2,"quote":"현재"}});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/threads"), Some(&thread))
            .await
            .0,
        200
    );
    assert_eq!(post().await.0, 409);
    let suggestion = json!({"action":"insert","changeId":Uuid::new_v4(),"text":"참고",
       "anchor":{"blockId":f.b,"baseSeq":2,"start":0,"end":0,"quote":""}});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/suggestions"), Some(&suggestion))
            .await
            .0,
        204
    );
    tick(pool, &store).await.unwrap();
    for id in [f.a, f.b] {
        let (status, result) = read(&path(id)).await;
        assert_eq!(status, 422);
        assert_eq!(result["code"], "PARAGRAPH_UNAVAILABLE");
    }
    let latest = read(&list).await.1;
    assert_eq!(latest["headSeq"], 2);
    let preview = read(&format!("{list}/{}", latest["current"].as_str().unwrap()))
        .await
        .1;
    assert!(
        preview["lines"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("blockId").is_none())
    );
    sqlx::query("UPDATE file_revisions SET created_at=now()-interval '31 days' WHERE id=$1")
        .bind(Uuid::parse_str(old).unwrap())
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&path(f.a)).await.0, 404);
    sqlx::query("DELETE FROM sessions")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(post().await.0, 401);
    std::fs::remove_dir_all(root).unwrap();
}

#[path = "restore_version.rs"]
mod restore_version;
