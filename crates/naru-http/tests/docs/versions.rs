use super::*;
use naru_adapters::persistence::docs_packages::tick;
use naru_core::application::ports::ObjectStore;

#[tokio::test]
async fn docs_versions_owner_and_readonly() {
    isolated(readonly).await;
}

async fn readonly(pool: &PgPool, f: Fixture) {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let list = format!("{base}/versions");
    let read = async |p: &str| f.owner.request(&app, p, None).await;
    assert_eq!(read(&list).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let initial = read(&list).await.1;
    assert!(initial["current"].is_null());
    assert_eq!(initial["versions"], json!([]));
    assert_eq!(read(&format!("{list}/{}", f.rev)).await.0, 404);
    let [_, _, row, _, _, _, _, _] = database_copy::seed(pool, f.doc).await;
    sqlx::query("UPDATE docs_blocks SET body='본문 <b>그대로</b>' WHERE id=$1")
        .bind(f.a)
        .execute(pool)
        .await
        .unwrap();
    tick(pool, &store).await.unwrap();
    let first = read(&list).await.1;
    let id = first["current"].as_str().unwrap();
    let preview = format!("{list}/{id}");
    assert_eq!(first["versions"][0]["id"], first["current"]);
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,'hidden',1 FROM docs_rows WHERE page_id=$2",
    )
    .bind(f.guest.member)
    .bind(row)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,kind,$1,'hidden',2 FROM docs_properties WHERE kind='text'")
        .bind(f.guest.member).execute(pool).await.unwrap();
    for p in [&list, &preview] {
        assert_eq!(f.guest.request(&app, p, None).await.0, 404);
    }
    let idle = async || {
        sqlx::query_as::<_, (i64, i64, chrono::DateTime<chrono::Utc>, Option<Uuid>, i64)>(
            "SELECT d.head_seq,d.thread_seq,s.last_activity_at,f.current_revision_id,
            (SELECT count(*) FROM docs_changes WHERE document_id=d.id)
        FROM docs_documents d JOIN drive_files f ON f.item_id=d.file_id
        JOIN sessions s ON s.member_id=$1 WHERE d.id=$2",
        )
        .bind(f.owner.member)
        .bind(f.doc)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let before = idle().await;
    let (status, body) = read(&preview).await;
    assert_eq!(status, 200);
    let text = body.to_string();
    assert!(text.contains("본문 <b>그대로</b>") && text.contains("녹음") && text.contains("발표"));
    for value in [
        "장소",
        "비고",
        "확정",
        "objectKey",
        "sha256",
        "memberId",
        "sourceId",
        "rowId",
        "properties",
        "authorKey",
    ] {
        assert!(!text.contains(value));
    }
    assert_eq!(idle().await, before);
    let rename = json!({"expectedTitle":"문서","title":"검토 기록"});
    assert_eq!(
        f.owner.send(&app, "PATCH", &base, Some(&rename)).await.0,
        200
    );
    let pending = read(&list).await.1;
    assert_eq!(pending["title"], "검토 기록");
    assert_eq!(pending["versions"][0]["title"], "문서");
    tick(pool, &store).await.unwrap();
    let comment = json!({"action":"create","changeId":Uuid::new_v4(),"text":"비공개 댓글"});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/threads"), Some(&comment))
            .await
            .0,
        200
    );
    tick(pool, &store).await.unwrap();
    let latest = read(&list).await.1;
    let versions = &latest["versions"];
    assert_eq!(versions.as_array().unwrap().len(), 3);
    assert_eq!(versions[0]["snapshotSeq"], versions[2]["snapshotSeq"]);
    assert_ne!(versions[0]["threadSeq"], versions[1]["threadSeq"]);
    assert_eq!(versions[1]["title"], "검토 기록");
    let new = read(&format!("{list}/{}", latest["current"].as_str().unwrap()))
        .await
        .1;
    assert_eq!(new["changes"]["edited"], 0);
    assert!(!new.to_string().contains("비공개 댓글"));
    let other = f
        .owner
        .request(
            &app,
            "/api/v1/docs/documents",
            Some(&json!({"title":"다른 문서","folderId":null})),
        )
        .await
        .1;
    let elsewhere = format!(
        "/api/v1/docs/documents/{}/versions/{id}",
        other["documentId"].as_str().unwrap()
    );
    assert_eq!(read(&elsewhere).await.0, 404);
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&preview).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&preview).await.0, 404);
    assert_eq!(read(&list).await.0, 404);
    sqlx::query("DELETE FROM sessions")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&preview).await.0, 401);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_versions_retention_and_integrity() {
    isolated(integrity).await;
}

async fn integrity(pool: &PgPool, f: Fixture) {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let list = format!("/api/v1/docs/documents/{}/versions", f.doc);
    let read = async |p: &str| f.owner.request(&app, p, None).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    tick(pool, &store).await.unwrap();
    let first = read(&list).await.1;
    let first = format!("{list}/{}", first["current"].as_str().unwrap());
    for n in 0..10 {
        sqlx::query("UPDATE drive_items SET name=$1 WHERE id=$2")
            .bind(format!("문서 {n}"))
            .bind(f.file)
            .execute(pool)
            .await
            .unwrap();
        tick(pool, &store).await.unwrap();
    }
    let history = read(&list).await.1;
    assert_eq!(history["versions"].as_array().unwrap().len(), 10);
    assert_eq!(read(&first).await.0, 404);
    let id: Uuid = serde_json::from_value(history["current"].clone()).unwrap();
    let path = format!("{list}/{id}");
    let old = format!("{list}/{}", history["versions"][1]["id"].as_str().unwrap());
    sqlx::query("UPDATE file_revisions SET created_at=now()-interval '31 days'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&list).await.1["versions"].as_array().unwrap().len(), 1);
    assert_eq!(read(&old).await.0, 404);
    assert_eq!(read(&path).await.0, 200);
    let key = format!("docs-packages/{}/{id}.naru-meta.zip", f.doc);
    let bytes = store.get_bytes(&key).await.unwrap();
    sqlx::query("UPDATE file_revisions SET size_bytes=size_bytes-1 WHERE id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&path).await.0, 422);
    sqlx::query("UPDATE file_revisions SET size_bytes=size_bytes+1 WHERE id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_packages SET title='다른 이름' WHERE revision_id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&path).await.0, 422);
    sqlx::query("UPDATE docs_packages SET title='문서 9' WHERE revision_id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    store.delete_if_exists(&key).await.unwrap();
    assert_eq!(read(&path).await.0, 422);
    let mut damaged = bytes.to_vec();
    damaged[40] ^= 1;
    let digest = store.put_bytes(&key, damaged.into()).await.unwrap();
    assert_eq!(read(&path).await.0, 422);
    sqlx::query("UPDATE file_revisions SET sha256=$1 WHERE id=$2")
        .bind(digest)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&path).await.0, 422);
    std::fs::remove_dir_all(root).unwrap();
}

pub(super) async fn seed(
    pool: &PgPool,
    app: &Router,
    owner: &Client,
    doc: Uuid,
    [a, b]: [Uuid; 2],
    store: &LocalObjectStore,
) {
    database_copy::seed(pool, doc).await;
    let base = format!("/api/v1/docs/documents/{doc}");
    sqlx::query("UPDATE drive_items SET name='전시 준비 회의록' WHERE id=(SELECT file_id FROM docs_documents WHERE id=$1)")
        .bind(doc).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_blocks SET body=CASE WHEN id=$1 THEN '목요일에 회의를 시작합니다.' ELSE '<b>일정 확인</b>' END WHERE document_id=$2 AND page_id IS NULL")
        .bind(a).bind(doc).execute(pool).await.unwrap();
    tick(pool, store).await.unwrap();
    let text = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":0,"text":"금요일 오후 두 시에 회의를 시작합니다."});
    assert_eq!(
        owner
            .request(app, &format!("{base}/changes"), Some(&text))
            .await
            .0,
        200
    );
    let delete =
        json!({"changeId":Uuid::new_v4(),"blockId":b,"baseSeq":1,"operation":{"action":"delete"}});
    assert_eq!(
        owner
            .request(app, &format!("{base}/blocks"), Some(&delete))
            .await
            .0,
        200
    );
    tick(pool, store).await.unwrap();
    assert_eq!(
        owner
            .send(
                app,
                "PATCH",
                &base,
                Some(&json!({"expectedTitle":"전시 준비 회의록","title":"겨울 전시 준비 회의록"}))
            )
            .await
            .0,
        200
    );
    tick(pool, store).await.unwrap();
    let comment =
        json!({"action":"create","changeId":Uuid::new_v4(),"text":"일정을 확인했습니다."});
    assert_eq!(
        owner
            .request(app, &format!("{base}/threads"), Some(&comment))
            .await
            .0,
        200
    );
    tick(pool, store).await.unwrap();
}

#[tokio::test]
async fn docs_versions_excludes_files_and_links() {
    isolated(files).await;
}

async fn files(pool: &PgPool, f: Fixture) {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let url = format!(
        "{base}/attachments?blockId={}&baseSeq=0&changeId={}",
        f.a,
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(&app, &f.owner, &url, "자료.txt", "첨부 파일 원문")
            .await
            .0,
        200
    );
    let cmd = json!({"changeId":Uuid::new_v4(),"blockId":f.b,"baseSeq":1,"operation":
        {"action":"setBookmark","title":"관련 자료","url":"https://example.invalid/private"}});
    assert_eq!(
        f.owner
            .request(&app, &format!("{base}/blocks"), Some(&cmd))
            .await
            .0,
        200
    );
    tick(pool, &store).await.unwrap();
    let list = format!("{base}/versions");
    let history = f.owner.request(&app, &list, None).await.1;
    let id: Uuid = serde_json::from_value(history["current"].clone()).unwrap();
    let path = format!("{list}/{id}");
    let read = async || f.owner.request(&app, &path, None).await;
    let (status, body) = read().await;
    assert_eq!(status, 200);
    assert_eq!(body["lines"], json!([{"page":false,"text":"","depth":0}]));
    let key = format!("docs-packages/{}/{id}.naru-meta.zip", f.doc);
    let bytes = store.get_bytes(&key).await.unwrap();
    sqlx::query("UPDATE file_revisions SET size_bytes=67108865 WHERE id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read().await.0, 422);
    let mut compressed = bytes.to_vec();
    // 저장소 해시가 갱신돼도 압축 방식이 다른 엔트리는 허용하지 않는다.
    compressed[8] = 8;
    store.delete_if_exists(&key).await.unwrap();
    let hash = store.put_bytes(&key, compressed.into()).await.unwrap();
    sqlx::query("UPDATE file_revisions SET size_bytes=$1,sha256=$2 WHERE id=$3")
        .bind(bytes.len() as i64)
        .bind(hash)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read().await.0, 422);
    std::fs::remove_dir_all(root).unwrap();
}
