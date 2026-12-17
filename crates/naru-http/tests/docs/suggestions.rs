use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

#[tokio::test]
async fn docs_text_suggestions() {
    isolated_at(Some(20261218000004), verify).await;
}
fn insert(block: Uuid, seq: i64, at: i32, text: &str) -> Value {
    json!({"action":"insert","changeId":Uuid::new_v4(),"text":text,
           "anchor":{"blockId":block,"baseSeq":seq,"start":at,"end":at,"quote":""}})
}
fn delete(block: Uuid, seq: i64, start: i32, end: i32, quote: &str) -> Value {
    json!({"action":"delete","changeId":Uuid::new_v4(),
           "anchor":{"blockId":block,"baseSeq":seq,"start":start,"end":end,"quote":quote}})
}
fn decide(id: &Value, seq: i64, accept: bool) -> Value {
    json!({"action":"decide","changeId":Uuid::new_v4(),"suggestionId":id,"baseSeq":seq,"accept":accept})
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
    let download = async |who: &Client| {
        let request = Request::get(format!("/api/v1/drive/files/{file}/download"))
            .header(header::COOKIE, &who.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request).await.unwrap().status()
    };
    let capture = async || docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let archive = async || {
        assert!(capture().await.publish(pool, &store).await.unwrap());
        let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
        let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
        saved
    };
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,comment_allowed)
         VALUES ($1,$2,'view',true,true),($1,$3,'edit',true,false)").bind(file).bind(guest.member).bind(editor.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    assert!(archive().await.get("suggestions").is_none());
    run_migrations(pool).await.unwrap();
    let endpoint = format!("{path}/suggestions");
    let read = async |who: &Client| who.request(&app, &endpoint, None).await.1;
    let post =
        async |who: &Client, cmd: &Value| who.request(&app, &endpoint, Some(cmd)).await.0.as_u16();
    let body = async || owner.request(&app, &path, None).await.1;
    let edit = async |base: i64, start: i32, end: i32, text: &str| {
        let cmd = json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":base,"range":{"start":start,"end":end},"text":text});
        assert_eq!(owner.request(&app, &changes, Some(&cmd)).await.0, 200);
    };
    let grant = async |enabled: bool| {
        sqlx::query("UPDATE member_file_shares SET comment_allowed=false,suggestion_allowed=$2 WHERE grantee_member_id=$1").bind(guest.member).bind(enabled).execute(pool).await.unwrap();
    };
    let first = insert(a, 0, 0, "봄🌱 봄🌱");
    assert_eq!(read(&guest).await["canPropose"], false);
    assert_eq!(post(&guest, &first).await, 403);
    grant(true).await;
    assert_eq!(read(&guest).await["canPropose"], true);
    assert_eq!(read(&guest).await["canDecide"], false);
    assert_eq!(read(&editor).await["canDecide"], true);
    let comment = json!({"changeId":Uuid::new_v4(),"action":"create","text":"문단 확인"});
    assert_eq!(guest.request(&app, &threads, Some(&comment)).await.0, 403);
    assert_eq!(
        guest
            .request(
                &app,
                &changes,
                Some(
                    &json!({"changeId":Uuid::new_v4(),"blockId":a,"baseSeq":0,"text":"직접 수정"})
                )
            )
            .await
            .0,
        403
    );
    for invalid in [
        insert(a, 0, 0, " "),
        insert(a, 0, -1, "가"),
        insert(a, 0, 0, &"나".repeat(2001)),
        insert(a, 0, 0, "\0"),
        delete(a, 0, 0, 0, ""),
    ] {
        assert_eq!(post(&guest, &invalid).await, 422);
    }
    let (x, y) = tokio::join!(post(&guest, &first), post(&guest, &first));
    assert_eq!((x, y), (204, 204));
    assert_eq!(body().await["headSeq"], 0);
    assert_eq!(download(&owner).await, 404);
    let pending = capture().await;
    let entries = read(&owner).await;
    assert_eq!(entries["suggestions"].as_array().unwrap().len(), 1);
    let id = &entries["suggestions"][0]["id"];
    let accept = decide(id, 0, true);
    assert_eq!(post(&guest, &accept).await, 403);
    assert_eq!(post(&guest, &decide(id, 0, false)).await, 403);
    let mut changed = first.clone();
    changed["text"] = json!("다른 내용");
    let collision = guest.request(&app, &endpoint, Some(&changed)).await;
    assert_eq!(collision.0, 409);
    assert_eq!(collision.1["code"], "SUGGESTION_CHANGED");
    grant(false).await;
    assert_eq!(post(&guest, &first).await, 403);
    grant(true).await;
    sqlx::query("INSERT INTO docs_wikis(document_id) VALUES ($1)")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_wiki_pages(document_id,member_id,expires_on) VALUES ($1,$2,current_date+10)").bind(doc).bind(owner.member).execute(pool).await.unwrap();
    let (x, y) = tokio::join!(post(&editor, &accept), post(&editor, &accept));
    assert_eq!((x, y), (204, 204));
    assert_eq!(post(&owner, &decide(id, 1, false)).await, 409);
    assert_eq!(body().await["headSeq"], 1);
    assert_eq!(body().await["blocks"][0]["text"], "봄🌱 봄🌱");
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT expires_on IS NULL FROM docs_wiki_pages WHERE document_id=$1"
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap()
    );
    assert!(!pending.publish(pool, &store).await.unwrap());
    let accepted = &read(&owner).await["suggestions"][0];
    assert_eq!(accepted["state"], "accepted");
    assert!(accepted["anchor"].is_null() && accepted["text"].is_null());
    let saved = archive().await;
    assert_eq!(saved["suggestions"][0]["acceptedSeq"], 1);
    assert!(
        !saved["suggestions"]
            .to_string()
            .contains(&guest.member.to_string())
    );
    assert_eq!(download(&owner).await, 200);
    assert_eq!(download(&guest).await, 404);
    assert_eq!(download(&editor).await, 404);
    assert_eq!(post(&guest, &insert(a, 1, 2, "가")).await, 422);
    assert_eq!(post(&guest, &delete(a, 1, 4, 7, "여름날")).await, 409);
    assert_eq!(post(&editor, &delete(a, 0, 4, 7, "봄🌱")).await, 409);
    let mut anchored = comment;
    let remove = delete(a, 1, 4, 7, "봄🌱");
    anchored["anchor"] = remove["anchor"].clone();
    assert_eq!(owner.request(&app, &threads, Some(&anchored)).await.0, 200);
    assert_eq!(post(&guest, &remove).await, 204);
    let removal = read(&editor).await["suggestions"][0]["id"].clone();
    // 앞뒤에 동시 입력해도 두 번째 구절만 삭제하며 앞쪽 서식과 댓글 위치를 보존한다.
    sqlx::query("UPDATE docs_blocks SET marks=$1 WHERE id=$2")
        .bind(json!([{"kind":"bold","start":0,"end":3}]))
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    tokio::join!(edit(1, 0, 0, "✨ "), edit(1, 7, 7, "!"));
    assert_eq!(post(&owner, &decide(&removal, 1, true)).await, 409);
    let moved = &read(&guest).await["suggestions"][0]["anchor"];
    assert_eq!(moved["start"], 6);
    assert_eq!(moved["end"], 9);
    assert_eq!(moved["quote"], "봄🌱");
    let before = body().await;
    assert_eq!(post(&owner, &decide(&removal, 3, true)).await, 204);
    let after = body().await;
    assert_eq!(after["blocks"][0]["text"], "✨ 봄🌱 !");
    assert_eq!(after["blocks"][0]["marks"][0]["kind"], "bold");
    assert_eq!(after["blocks"][0]["marks"], before["blocks"][0]["marks"]);
    assert_eq!(
        owner.request(&app, &threads, None).await.1["threads"][0]["anchor"]["state"],
        "deleted"
    );
    let undo = json!({"baseSeq":4,"blockId":a,"changeId":Uuid::new_v4(),"operation":{"action":"undo","targetSeq":4}});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/blocks"), Some(&undo))
            .await
            .0,
        200
    );
    assert_eq!(
        body().await["blocks"][0]["text"],
        before["blocks"][0]["text"]
    );
    assert_eq!(post(&owner, &decide(&removal, 5, true)).await, 409);
    for cmd in [delete(a, 5, 6, 9, "봄🌱"), insert(a, 5, 7, "바람")] {
        assert_eq!(post(&editor, &cmd).await, 204);
    }
    edit(5, 7, 7, "벚꽃").await;
    edit(6, 7, 9, "").await;
    for s in &read(&guest).await["suggestions"].as_array().unwrap()[..2] {
        assert_eq!(s["state"], "changed");
        assert!(s["anchor"].is_null() && s["text"].is_null());
        assert_eq!(post(&editor, &decide(&s["id"], 7, true)).await, 409);
    }
    let offered = insert(b, 7, 0, "뒤 문단");
    assert_eq!(post(&editor, &offered).await, 204);
    let last = read(&owner).await["suggestions"][0]["id"].clone();
    let reject = decide(&last, 7, false);
    let waiting = capture().await;
    assert_eq!(post(&owner, &reject).await, 204);
    assert_eq!(post(&owner, &reject).await, 204);
    assert_eq!(post(&editor, &decide(&last, 7, true)).await, 409);
    assert_eq!(body().await["headSeq"], 7);
    assert!(!waiting.publish(pool, &store).await.unwrap());
    assert_eq!(read(&guest).await["suggestions"][0]["state"], "rejected");
    assert_eq!(post(&guest, &insert(b, 7, 0, "경합")).await, 204);
    let pending = read(&owner).await["suggestions"][0]["id"].clone();
    let (take, skip) = (decide(&pending, 7, true), decide(&pending, 7, false));
    let (x, y) = tokio::join!(post(&editor, &take), post(&owner, &skip));
    assert!(matches!((x, y), (204, 409) | (409, 204)));
    let accepted = x == 204;
    assert_eq!(body().await["headSeq"], if accepted { 8 } else { 7 });
    assert_eq!(
        body().await["blocks"][1]["text"],
        if accepted { "경합" } else { "" }
    );
    let old = archive().await;
    assert!(old["suggestions"][0]["authorKey"].is_string());
    sqlx::query("UPDATE members SET withdrawn_at=now(),purged_at=now() WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(download(&owner).await, 404);
    assert!(archive().await["suggestions"][0].get("authorKey").is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn docs_text_suggestions_openapi() {
    use utoipa::OpenApi;
    let api = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let path = &api["paths"]["/api/v1/docs/documents/{id}/suggestions"];
    for code in ["204", "401", "403", "404", "409", "422"] {
        assert!(path["post"]["responses"][code].is_object());
    }
    assert!(path["get"]["responses"]["200"].is_object());
    let schemas = &api["components"]["schemas"];
    for key in [
        "insert",
        "delete",
        "decide",
        "anchor",
        "changeId",
        "baseSeq",
        "suggestionId",
        "accept",
    ] {
        assert!(
            schemas["SuggestionCommand"].to_string().contains(key),
            "{key}"
        );
    }
    for key in ["canPropose", "canDecide", "headSeq", "suggestions"] {
        assert!(schemas["Suggestions"]["properties"][key].is_object());
    }
}

#[tokio::test]
async fn docs_text_suggestions_access() {
    isolated(scope).await;
}
async fn scope(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        file,
        doc,
        key,
        b,
        ..
    } = fixture;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let [folder, db, row, _, leaf, ..] = database_copy::seed(pool, doc).await;
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,suggestion_allowed)
         VALUES ($1,$2,'view',true,true),($1,$3,'edit',true,false)").bind(file).bind(guest.member).bind(editor.member).execute(pool).await.unwrap();
    let read = async |who: &Client, page: Uuid| {
        who.request(&app, &format!("{path}/suggestions?pageId={page}"), None)
            .await
    };
    let send = async |who: &Client, page: Uuid, cmd: &Value| {
        who.request(
            &app,
            &format!("{path}/suggestions?pageId={page}"),
            Some(cmd),
        )
        .await
        .0
    };
    let snap = async |page: Uuid| {
        owner
            .request(&app, &format!("{path}?pageId={page}"), None)
            .await
            .1
    };
    let op = async |page: Option<Uuid>, block: &Value, seq: i64, operation: Value| {
        let cmd = json!({"changeId":Uuid::new_v4(),"baseSeq":seq,"pageId":page,"blockId":block,"operation":operation});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200
        );
    };
    let snapshot = snap(row).await;
    let source = &snapshot["blocks"][1]["blockId"];
    let block = serde_json::from_value(source.clone()).unwrap();
    let cmd = delete(block, 0, 0, 2, "발표");
    assert_eq!(send(&guest, row, &cmd).await, 204);
    assert_eq!(
        send(&guest, leaf, &delete(block, 0, 0, 2, "발표")).await,
        404
    );
    assert_eq!(read(&owner, db).await.0, 404);
    let target = read(&editor, row).await.1["suggestions"][0]["id"].clone();
    assert_eq!(send(&editor, leaf, &decide(&target, 0, true)).await, 404);
    let leaf_snapshot = snap(leaf).await;
    let nested = insert(
        serde_json::from_value(leaf_snapshot["blocks"][0]["blockId"].clone()).unwrap(),
        0,
        0,
        "아래 행",
    );
    assert_eq!(send(&guest, leaf, &nested).await, 204);
    let nested_id = read(&editor, leaf).await.1["suggestions"][0]["id"].clone();
    let parent = async |state: &str| {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap();
    };
    parent("locked").await;
    assert_eq!(read(&guest, leaf).await.1["canPropose"], false);
    assert_eq!(send(&guest, row, &cmd).await, 403);
    assert_eq!(send(&owner, leaf, &decide(&nested_id, 0, true)).await, 403);
    for state in ["archived", "trashed"] {
        parent(state).await;
        assert_eq!(read(&guest, row).await.0, 404);
        assert_eq!(send(&owner, leaf, &decide(&nested_id, 0, true)).await, 404);
    }
    parent("active").await;
    op(
        None,
        &json!(b),
        0,
        json!({"action":"linkSynced","source":source}),
    )
    .await;
    assert_eq!(
        guest
            .request(
                &app,
                &format!("{path}/suggestions"),
                Some(&delete(b, 1, 0, 2, "발표"))
            )
            .await
            .0,
        404
    );
    for who in [&guest, &editor] {
        sqlx::query(
            "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
           SELECT document_id,source_id,id,$1,'readOnly',1 FROM docs_rows WHERE page_id=$2",
        )
        .bind(who.member)
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(read(who, leaf).await.1["canPropose"], false);
        assert_eq!(read(who, row).await.1["canDecide"], false);
        assert_eq!(send(who, leaf, &nested).await, 403);
        assert_eq!(send(who, row, &decide(&target, 1, false)).await, 403);
        sqlx::query("UPDATE docs_row_limits SET mode='hidden' WHERE member_id=$1")
            .bind(who.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(read(who, row).await.0, 404);
        assert_eq!(read(who, leaf).await.0, 404);
        assert_eq!(send(who, leaf, &nested).await, 404);
        assert_eq!(send(who, row, &decide(&target, 1, true)).await, 404);
        let root = who
            .request(&app, &format!("{path}/suggestions"), None)
            .await;
        assert_eq!(root.1["suggestions"], json!([]));
        assert!(!root.1.to_string().contains("발표"));
    }
    let copy = Uuid::new_v4();
    op(
        Some(db),
        &snap(db).await["blocks"][0]["blockId"],
        1,
        json!({"action":"duplicatePage","id":copy,"title":"복제","includeData":true}),
    )
    .await;
    let copy_snapshot = snap(copy).await;
    let child = copy_snapshot["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["parentId"] == json!(copy))
        .unwrap();
    assert_eq!(
        read(&owner, serde_json::from_value(child["id"].clone()).unwrap())
            .await
            .1["suggestions"],
        json!([])
    );
    sqlx::query("DELETE FROM docs_row_limits WHERE document_id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert!(read(&owner, row).await.1["suggestions"][0]["author"].is_null());
    sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE member_file_shares SET suggestion_allowed=false,download_allowed=false WHERE grantee_member_id=$1").bind(guest.member).execute(pool).await.unwrap();
    assert_eq!(read(&guest, row).await.0, 404);
    assert_eq!(send(&guest, row, &cmd).await, 404);
    let accept = decide(&target, 2, true);
    assert_eq!(send(&editor, row, &accept).await, 204);
    assert_eq!(snap(row).await["blocks"][1]["text"], "");
    sqlx::query("UPDATE member_file_shares SET role='view',download_allowed=true WHERE grantee_member_id=$1").bind(editor.member).execute(pool).await.unwrap();
    assert_eq!(send(&editor, row, &accept).await, 403);
    sqlx::query("DELETE FROM member_file_shares WHERE grantee_member_id=$1")
        .bind(editor.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&editor, row, &accept).await, 404);
    op(
        Some(leaf),
        &leaf_snapshot["blocks"][0]["blockId"],
        3,
        json!({"action":"add"}),
    )
    .await;
    op(
        Some(leaf),
        &leaf_snapshot["blocks"][0]["blockId"],
        4,
        json!({"action":"delete"}),
    )
    .await;
    let deleted = &read(&owner, leaf).await.1["suggestions"][0];
    assert_eq!(deleted["state"], "deleted");
    assert!(deleted["text"].is_null() && deleted["anchor"].is_null());
    assert_eq!(send(&owner, leaf, &decide(&nested_id, 5, true)).await, 409);
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&owner, row).await.0, 404);
    assert_eq!(send(&owner, row, &cmd).await, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(&owner, row).await.0, 401);
}

#[tokio::test]
async fn docs_text_suggestions_insertion_conflicts() {
    isolated(insertion_conflicts).await;
}

async fn insertion_conflicts(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner, doc, key, a, ..
    } = fixture;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let endpoint = format!("{path}/suggestions");
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let edit = async |base: i64, start: i32, end: i32, text: &str| {
        let input = json!({"baseSeq":base,"changeId":Uuid::new_v4(),"blockId":a,"range":{"start":start,"end":end},"text":text});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&input))
                .await
                .0,
            200
        );
    };
    let read = async || owner.request(&app, &endpoint, None).await.1;
    let post = async |cmd: &Value| owner.request(&app, &endpoint, Some(cmd)).await.0;
    edit(0, 0, 0, "가나").await;
    for text in ["하나", "둘"] {
        assert_eq!(post(&insert(a, 1, 1, text)).await, 204);
    }
    edit(1, 0, 0, "🌱").await;
    let waiting = read().await;
    let ids = &waiting["suggestions"];
    assert_eq!(ids[0]["anchor"]["start"], 3);
    assert_eq!(ids[1]["anchor"]["end"], 3);
    assert_eq!(post(&decide(&ids[0]["id"], 2, true)).await, 204);
    let applied = read().await;
    assert_eq!(applied["suggestions"][1]["state"], "changed");
    assert_eq!(post(&decide(&ids[1]["id"], 3, true)).await, 409);
    assert_eq!(
        owner.request(&app, &path, None).await.1["blocks"][0]["text"],
        "🌱가둘나"
    );
    // 검토 중 문단이 길어져 더는 삽입할 수 없어도 수락 기록이나 이력을 먼저 남기지 않는다.
    assert_eq!(post(&insert(a, 3, 0, "🌱")).await, 204);
    let id = read().await["suggestions"][0]["id"].clone();
    edit(3, 5, 5, &"x".repeat(65536 - "🌱가둘나".len())).await;
    let check =
        async || {
            sqlx::query_as::<_,(i64,i64,i64)>(
        "SELECT head_seq,thread_seq,(SELECT count(*) FROM docs_changes WHERE document_id=$1)
         FROM docs_documents WHERE id=$1"
    ).bind(doc).fetch_one(pool).await.unwrap()
        };
    let before = check().await;
    assert_eq!(post(&decide(&id, 4, true)).await, 422);
    assert_eq!(check().await, before);
    assert_eq!(read().await["suggestions"][0]["state"], "pending");
    assert_eq!(post(&decide(&id, 4, false)).await, 204);
}

#[path = "format_suggestions.rs"]
mod format_suggestions;
