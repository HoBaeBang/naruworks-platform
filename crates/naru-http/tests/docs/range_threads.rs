use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[tokio::test]
async fn docs_range_threads() {
    isolated_at(Some(20261218000002), verify).await;
}

fn comment(block: Uuid, base: i64, start: i32, end: i32, quote: &str) -> Value {
    json!({"action":"create","changeId":Uuid::new_v4(),"text":"두 번째 문구",
    "anchor":{"blockId":block,"baseSeq":base,"start":start,"end":end,"quote":quote}})
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        file,
        doc,
        key,
        a,
        b,
        ..
    } = fixture;
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let threads = format!("{path}/threads");
    let changes = format!("{path}/changes");
    let capture = async || docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let archive = async || {
        assert!(capture().await.publish(pool, &store).await.unwrap());
        let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
        let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
        saved["threads"].clone()
    };
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,comment_allowed)
         VALUES ($1,$2,'view',true,true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
    // 구 스키마의 페이지 댓글은 이전 ZIP과 이행 이후 모두 위치 없이 유지한다.
    sqlx::query("WITH t AS (INSERT INTO docs_threads(document_id,id) VALUES ($1,gen_random_uuid()) RETURNING id)
        INSERT INTO docs_thread_comments(document_id,thread_id,id,body) SELECT $1,id,id,'기존 댓글' FROM t").bind(doc).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    assert!(archive().await[0].get("anchor").is_none());
    run_migrations(pool).await.unwrap();
    let send = async |cmd: &Value| guest.request(&app, &threads, Some(cmd)).await;
    let read = async || guest.request(&app, &threads, None).await.1["threads"].clone();
    let edit = async |base: i64, start: i32, end: i32, text: &str| {
        let cmd = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":base,"range":{"start":start,"end":end},"text":text});
        assert_eq!(owner.request(&app, &changes, Some(&cmd)).await.0, 200);
    };
    let op = async |base: i64, id: Uuid, operation: Value| {
        let cmd =
            json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":base,"operation":operation});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200,
            "연산 순번 {base}"
        );
    };
    assert_eq!(read().await[0]["comments"][0]["text"], "기존 댓글");
    edit(0, 0, 0, "봄🌱 봄🌱").await;
    for (start, end, quote) in [
        (3, 4, " "),
        (2, 3, "가"),
        (0, 0, ""),
        (-1, 1, "가나"),
        (6, 9, "봄🌱"),
        (0, 3, "봄"),
    ] {
        assert_eq!(send(&comment(a, 1, start, end, quote)).await.0, 422);
    }
    assert_eq!(send(&comment(a, 1, 4, 7, "여름날")).await.0, 409);
    let create = comment(a, 1, 4, 7, "봄🌱");
    let (left, right) = tokio::join!(send(&create), send(&create));
    assert_eq!((left.0.as_u16(), right.0.as_u16()), (200, 200));
    assert_eq!(left.1["threads"][0]["anchor"]["range"], create["anchor"]);
    let pending = capture().await;
    // 두 기기가 같은 버전의 양 끝을 수정하면 실제 승인 위치를 따라간다.
    tokio::join!(edit(1, 0, 0, "✨ "), edit(1, 7, 7, "!"));
    assert!(!pending.publish(pool, &store).await.unwrap());
    assert_eq!(send(&comment(a, 1, 4, 7, "봄🌱")).await.0, 409);
    let mut collision = create.clone();
    collision["anchor"]["start"] = json!(0);
    collision["anchor"]["end"] = json!(3);
    assert_eq!(send(&collision).await.0, 409);
    let retry = send(&create).await;
    assert_eq!(retry.0, 200);
    assert_eq!(retry.1["threads"].as_array().unwrap().len(), 2);
    assert_eq!(
        retry.1["threads"][0]["anchor"]["range"],
        comment(a, 3, 6, 9, "봄🌱")["anchor"]
    );
    op(3, a, json!({"action":"move","position":1})).await;
    assert_eq!(
        read().await[0]["anchor"]["range"],
        comment(a, 4, 6, 9, "봄🌱")["anchor"]
    );
    let entries = archive().await;
    assert_eq!(
        entries[1]["anchor"],
        json!({"state":"active","blockId":a,"baseSeq":1,"start":6,"end":9})
    );
    edit(4, 6, 6, "🎨").await;
    assert_eq!(
        read().await[0]["anchor"]["range"],
        comment(a, 5, 8, 11, "봄🌱")["anchor"]
    );
    edit(5, 9, 9, "날").await;
    assert_eq!(read().await[0]["anchor"], json!({"state":"changed"}));
    // 같은 글을 다시 붙여도 과거 위치가 살아나지 않는다.
    edit(6, 9, 10, "").await;
    assert_eq!(
        send(&create).await.1["threads"][0]["anchor"],
        json!({"state":"changed"})
    );
    assert_eq!(send(&comment(a, 7, 8, 11, "봄🌱")).await.0, 200);
    edit(7, 8, 11, "").await;
    assert_eq!(read().await[0]["anchor"], json!({"state":"deleted"}));
    assert_eq!(send(&comment(a, 8, 2, 5, "봄🌱")).await.0, 200);
    op(8, a, json!({"action":"delete"})).await;
    let entries = archive().await;
    assert_eq!(
        entries[1]["anchor"],
        json!({"blockId":a,"baseSeq":1,"state":"changed"})
    );
    assert_eq!(entries[2]["anchor"]["state"], "deleted");
    assert_eq!(entries[3]["anchor"]["state"], "deleted");
    assert!(!entries.to_string().contains("봄🌱"));
    let [_, _, row, _, _, _, _, _] = database_copy::seed(pool, doc).await;
    let source: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_blocks WHERE page_id=$1 AND position=1")
            .bind(row)
            .fetch_one(pool)
            .await
            .unwrap();
    let row_path = format!("{threads}?pageId={row}");
    let row_post = async |seq| {
        guest
            .request(&app, &row_path, Some(&comment(source, seq, 0, 2, "발표")))
            .await
    };
    assert_eq!(row_post(9).await.0, 200);
    assert_eq!(send(&comment(source, 9, 0, 2, "발표")).await.0, 404);
    op(9, b, json!({"action":"linkSynced","source":source})).await;
    assert_eq!(send(&comment(b, 10, 0, 2, "발표")).await.0, 404);
    sqlx::query("UPDATE docs_pages SET state='locked' WHERE id=$1")
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(row_post(10).await.0, 403);
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,'hidden',10 FROM docs_rows WHERE page_id=$2",
    )
    .bind(guest.member)
    .bind(row)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(row_post(10).await.0, 404);
    assert_eq!(guest.request(&app, &row_path, None).await.0, 404);
    assert!(!read().await.to_string().contains("발표"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn docs_range_threads_openapi() {
    use utoipa::OpenApi;
    let spec = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let schemas = &spec["components"]["schemas"];
    for key in ["blockId", "baseSeq", "start", "end", "quote"] {
        assert!(schemas["ThreadSelection"]["properties"][key].is_object());
    }
    assert!(schemas["ThreadCommand"].to_string().contains("anchor"));
    for state in ["active", "changed", "deleted"] {
        assert!(schemas["ThreadAnchor"].to_string().contains(state));
    }
}
