use super::*;

fn format(anchor: &Value, kind: &str, remove: bool, value: Option<&str>) -> Value {
    json!({"action":"format","changeId":Uuid::new_v4(),"anchor":anchor,
        "format":{"kind":kind,"remove":remove,"value":value}})
}

#[test]
fn docs_format_suggestions_openapi() {
    use utoipa::OpenApi;
    let spec = serde_json::to_value(naru_http::openapi::ApiDoc::openapi()).unwrap();
    let api = &spec["paths"]["/api/v1/docs/documents/{id}/suggestions"];
    assert!(
        api["get"]["parameters"]
            .to_string()
            .contains("includeFormatting")
    );
    let schemas = &spec["components"]["schemas"];
    assert!(
        schemas["SuggestionCommand"]
            .to_string()
            .contains("SuggestedFormat")
    );
    assert!(schemas["Suggestion"]["properties"]["format"].is_object());
    for field in ["kind", "remove", "value"] {
        assert!(schemas["SuggestedFormat"]["properties"][field].is_object());
    }
}

#[tokio::test]
async fn docs_format_suggestions() {
    isolated_at(Some(20261218000005), verify_format).await;
}

async fn verify_format(pool: &PgPool, fixture: Fixture) {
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
    let endpoint = format!("{path}/suggestions");
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    let read = async || {
        owner
            .request(&app, &format!("{endpoint}?includeFormatting=true"), None)
            .await
            .1["suggestions"]
            .clone()
    };
    let body = async || owner.request(&app, &path, None).await.1;
    let post =
        async |who: &Client, cmd: &Value| who.request(&app, &endpoint, Some(cmd)).await.0.as_u16();
    let op = async |who: &Client, seq: i64, operation: Value| {
        let cmd =
            json!({"blockId":a,"baseSeq":seq,"changeId":Uuid::new_v4(),"operation":operation});
        who.request(&app, &format!("{path}/blocks"), Some(&cmd))
            .await
            .0
            .as_u16()
    };
    let archive = async || {
        assert!(
            docs_packages::capture(pool, doc)
                .await
                .unwrap()
                .unwrap()
                .publish(pool, &store)
                .await
                .unwrap()
        );
        let key:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
        let mut zip =
            zip::ZipArchive::new(Cursor::new(store.get_bytes(&key).await.unwrap())).unwrap();
        serde_json::from_reader::<_, Value>(zip.by_name("document.json").unwrap()).unwrap()
    };
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,suggestion_allowed)
        VALUES ($1,$2,'view',true,true),($1,$3,'edit',true,false)").bind(file).bind(guest.member).bind(editor.member).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_suggestions(document_id,id,block_id,base_seq,anchor_start,anchor_end,insertion)
        VALUES ($1,gen_random_uuid(),$2,0,0,0,'기존 삽입')").bind(doc).bind(b).execute(pool).await.unwrap();
    sqlx::query("UPDATE docs_documents SET thread_seq=1 WHERE id=$1")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    let before = archive().await;
    assert!(before["suggestions"][0].get("format").is_none());
    run_migrations(pool).await.unwrap();
    assert_eq!(read().await[0]["text"], "기존 삽입");
    let edit = async |seq: i64, at: i32, text: &str| {
        let cmd = insert(a, seq, at, text);
        let req = json!({"blockId":a,"changeId":cmd["changeId"],"baseSeq":seq,"range":{"start":at,"end":at},"text":text});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&req))
                .await
                .0,
            200
        );
    };
    edit(0, 0, "봄🌱 봄🌱").await;
    let anchor = delete(a, 1, 4, 7, "봄🌱")["anchor"].clone();
    let bold = format(&anchor, "bold", false, None);
    for cmd in [
        format(&anchor, "bold", false, Some("red")),
        format(&anchor, "link", true, None),
        format(&anchor, "page", true, None),
        format(&anchor, "color", false, Some("black")),
        format(&anchor, "highlight", false, None),
        format(&anchor, "highlight", true, Some("amber")),
        format(&delete(a, 1, 5, 6, "봄")["anchor"], "bold", false, None),
        format(&insert(a, 1, 1, "신규")["anchor"], "bold", false, None),
    ] {
        assert_eq!(post(&guest, &cmd).await, 422);
    }
    assert_eq!(
        post(&guest, &format(&anchor, "bold", true, None)).await,
        409
    );
    assert_eq!(
        op(
            &guest,
            1,
            json!({"action":"format","start":4,"end":7,"kind":"bold","remove":false})
        )
        .await,
        403
    );
    let (x, y) = tokio::join!(post(&guest, &bold), post(&guest, &bold));
    assert_eq!((x, y), (204, 204));
    let mut clash = bold.clone();
    clash["format"]["kind"] = json!("italic");
    assert_eq!(post(&guest, &clash).await, 409);
    let items = read().await;
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0]["format"]["kind"], "bold");
    assert_eq!(items[0]["anchor"], anchor);
    let old = owner.request(&app, &endpoint, None).await.1;
    assert_eq!(old["suggestions"].as_array().unwrap().len(), 1);
    assert_eq!(old["suggestions"][0]["text"], "기존 삽입");
    let id = &items[0]["id"];
    assert_eq!(post(&guest, &decide(id, 1, true)).await, 403);
    assert_eq!(post(&guest, &decide(id, 1, false)).await, 403);
    sqlx::query(
        "UPDATE member_file_shares SET suggestion_allowed=false WHERE grantee_member_id=$1",
    )
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(post(&guest, &bold).await, 403);
    sqlx::query("UPDATE member_file_shares SET suggestion_allowed=true WHERE grantee_member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    let current = body().await;
    assert_eq!(current["headSeq"], 1);
    assert_eq!(current["blocks"][0]["marks"], json!([]));
    assert_eq!(archive().await["suggestions"][0], before["suggestions"][0]);
    // 같은 선택 댓글과 다른 서식은 유지하고 중복 구절 중 두 번째만 이동시킨다.
    let comment =
        json!({"action":"create","changeId":Uuid::new_v4(),"anchor":anchor,"text":"선택 확인"});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/threads"), Some(&comment))
            .await
            .0,
        200
    );
    edit(1, 0, "⭐ ").await;
    assert_eq!(post(&editor, &decide(id, 1, true)).await, 409);
    assert_eq!(
        op(
            &owner,
            2,
            json!({"action":"format","start":6,"end":9,"kind":"underline","remove":false})
        )
        .await,
        200
    );
    let moved = read().await[0]["anchor"].clone();
    assert_eq!(moved["start"], 6);
    assert_eq!(moved["baseSeq"], 3);
    assert_eq!(moved["quote"], "봄🌱");
    let competing = format(&moved, "bold", false, None);
    assert_eq!(post(&editor, &competing).await, 204);
    let other = read().await[0]["id"].clone();
    sqlx::query("INSERT INTO docs_wikis(document_id) VALUES ($1)")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_wiki_pages(document_id,member_id,expires_on) VALUES ($1,$2,current_date+10)").bind(doc).bind(owner.member).execute(pool).await.unwrap();
    let stale = docs_packages::capture(pool, doc).await.unwrap().unwrap();
    let accept = decide(id, 3, true);
    let (x, y) = tokio::join!(post(&editor, &accept), post(&editor, &accept));
    assert_eq!((x, y), (204, 204));
    assert_eq!(post(&owner, &decide(id, 4, false)).await, 409);
    assert_eq!(post(&owner, &decide(&other, 4, true)).await, 409);
    assert!(!stale.publish(pool, &store).await.unwrap());
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT expires_on IS NULL FROM docs_wiki_pages WHERE document_id=$1"
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap()
    );
    let selected = owner
        .request(&app, &format!("{path}/threads"), None)
        .await
        .1;
    assert_eq!(selected["threads"][0]["anchor"]["range"]["quote"], "봄🌱");
    let accepted = body().await;
    assert_eq!(accepted["headSeq"], 4);
    assert_eq!(accepted["blocks"][0]["text"], "⭐ 봄🌱 봄🌱");
    assert_eq!(
        accepted["blocks"][0]["marks"],
        json!([
            {"start":6,"end":9,"kind":"bold","value":null},{"start":6,"end":9,"kind":"underline","value":null}
        ])
    );
    let saved = archive().await;
    assert_eq!(saved["suggestions"][1]["state"], "accepted");
    assert_eq!(saved["suggestions"][1]["format"]["kind"], "bold");
    assert_eq!(saved["suggestions"][1]["acceptedSeq"], 4);
    assert_eq!(saved["suggestions"][2]["state"], "changed");
    assert!(
        !saved["suggestions"]
            .to_string()
            .contains(&guest.member.to_string())
    );
    assert!(!saved["suggestions"].to_string().contains("봄🌱"));
    assert_eq!(
        op(&editor, 4, json!({"action":"undo","targetSeq":4})).await,
        200
    );
    assert_eq!(
        body().await["blocks"][0]["marks"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        op(&editor, 5, json!({"action":"redo","targetSeq":4})).await,
        200
    );
    assert_eq!(
        body().await["blocks"][0]["marks"],
        accepted["blocks"][0]["marks"]
    );
    assert_eq!(post(&editor, &decide(&other, 6, true)).await, 409);
    let target = delete(a, 6, 6, 9, "봄🌱")["anchor"].clone();
    assert_eq!(
        post(&guest, &format(&target, "bold", false, None)).await,
        409
    );
    assert_eq!(
        post(&guest, &format(&target, "bold", true, None)).await,
        204
    );
    let removal = read().await[0]["id"].clone();
    let reject = decide(&removal, 6, false);
    let prior = body().await;
    assert_eq!(post(&owner, &reject).await, 204);
    assert_eq!(post(&owner, &reject).await, 204);
    assert_eq!(body().await["headSeq"], prior["headSeq"]);
    assert_eq!(body().await["blocks"], prior["blocks"]);
    assert_eq!(read().await[0]["state"], "rejected");
    assert_eq!(
        post(&guest, &format(&target, "bold", true, None)).await,
        204
    );
    assert_eq!(
        post(&owner, &decide(&read().await[0]["id"], 6, true)).await,
        204
    );
    assert_eq!(
        body().await["blocks"][0]["marks"],
        json!([{"start":6,"end":9,"kind":"underline","value":null}])
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_format_suggestions_overlap() {
    isolated(verify_overlap).await;
}

async fn verify_overlap(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner, doc, key, a, ..
    } = fixture;
    let app = router(pool, &key);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let endpoint = format!("{path}/suggestions");
    let read = async || {
        owner
            .request(&app, &format!("{endpoint}?includeFormatting=true"), None)
            .await
            .1
    };
    let body = async || owner.request(&app, &path, None).await.1;
    let send = async |cmd: &Value| owner.request(&app, &endpoint, Some(cmd)).await.0.as_u16();
    let proposal = async |kind: &str, remove: bool, value: Option<&str>| {
        let seq = body().await["headSeq"].as_i64().unwrap();
        let anchor = delete(a, seq, 1, 4, "나🎨")["anchor"].clone();
        assert_eq!(send(&format(&anchor, kind, remove, value)).await, 204);
        read().await["suggestions"][0]["id"].clone()
    };
    let accept = async |id: &Value| {
        let seq = body().await["headSeq"].as_i64().unwrap();
        send(&decide(id, seq, true)).await
    };
    let apply = async |start: i32, end: i32, kind: &str, value: &str| {
        let op = json!({"action":"format","kind":kind,"value":value,"remove":false,"start":start,"end":end});
        let cmd = json!({"baseSeq":body().await["headSeq"],"blockId":a,"changeId":Uuid::new_v4(),"operation":op});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&cmd))
                .await
                .0,
            200
        );
    };
    let text = "가나🎨다";
    let cmd = json!({"baseSeq":0,"blockId":a,"changeId":Uuid::new_v4(),"text":text});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&cmd))
            .await
            .0,
        200
    );
    apply(0, 5, "link", "https://example.org/").await;
    let original = body().await["blocks"][0].clone();
    for (kind, value) in [
        ("bold", None),
        ("italic", None),
        ("underline", None),
        ("strike", None),
        ("code", None),
        ("color", Some("red")),
        ("highlight", Some("amber")),
    ] {
        let id = proposal(kind, false, value).await;
        assert_eq!(accept(&id).await, 204);
        let selected = body().await;
        let marks = selected["blocks"][0]["marks"].as_array().unwrap();
        assert!(marks.contains(&json!({"start":1,"end":4,"kind":kind,"value":value})));
        assert!(marks.contains(&original["marks"][0]));
        let clear = proposal(kind, true, None).await;
        assert_eq!(accept(&clear).await, 204);
        let cleared = body().await;
        assert_eq!(cleared["blocks"][0]["text"], text);
        assert_eq!(cleared["blocks"][0]["marks"], original["marks"]);
    }
    // 같은 색의 인접 서식이 합쳐져도 선택 내부가 같으면 안전하다.
    apply(1, 4, "color", "green").await;
    let clear = proposal("color", true, None).await;
    apply(0, 1, "color", "green").await;
    apply(4, 5, "color", "green").await;
    assert_eq!(accept(&clear).await, 204);
    let snapshot = body().await;
    let marks = snapshot["blocks"][0]["marks"].as_array().unwrap();
    for (start, end) in [(0, 1), (4, 5)] {
        assert!(marks.contains(&json!({"kind":"color","start":start,"end":end,"value":"green"})));
    }
    // 선택 일부의 같은 서식이 바뀌면 과거 값으로 돌아가도 자동 수락을 막는다.
    let paint = proposal("color", false, Some("blue")).await;
    let separate = proposal("italic", false, None).await;
    apply(0, 2, "color", "red").await;
    let changed = read().await;
    assert_eq!(changed["suggestions"][1]["state"], "changed");
    assert!(changed["suggestions"][1]["anchor"].is_null());
    assert_eq!(accept(&paint).await, 409);
    assert_eq!(accept(&separate).await, 204);
    // 기존 삭제 제안이 수락되어 선택문이 사라지면 서식 제안에도 위치를 남기지 않는다.
    let last = proposal("highlight", false, Some("blue")).await;
    let seq = body().await["headSeq"].as_i64().unwrap();
    assert_eq!(send(&delete(a, seq, 1, 4, "나🎨")).await, 204);
    let deletion = read().await["suggestions"][0]["id"].clone();
    assert_eq!(accept(&deletion).await, 204);
    assert_eq!(body().await["blocks"][0]["text"], "가다");
    let history = read().await;
    assert_eq!(history["suggestions"][1]["state"], "deleted");
    assert!(history["suggestions"][1]["anchor"].is_null());
    assert_eq!(accept(&last).await, 409);
}

#[tokio::test]
async fn docs_format_suggestions_access() {
    isolated(verify_scope).await;
}

async fn verify_scope(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    let app = router(pool, &key);
    let editor = Client::new(pool, &key, Uuid::new_v4()).await;
    let [folder, _, row, _, leaf, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,suggestion_allowed)
         VALUES ($1,$2,'view',true,true),($1,$3,'edit',true,false)").bind(file).bind(guest.member).bind(editor.member).execute(pool).await.unwrap();
    let block: Uuid = sqlx::query_scalar(
        "UPDATE docs_blocks SET body='아래 행' WHERE page_id=$1 AND position=0 RETURNING id",
    )
    .bind(leaf)
    .fetch_one(pool)
    .await
    .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}/suggestions");
    let endpoint = format!("{path}?pageId={leaf}");
    let read = async |who: &Client| {
        who.request(&app, &format!("{endpoint}&includeFormatting=true"), None)
            .await
    };
    let send = async |who: &Client, cmd: &Value| who.request(&app, &endpoint, Some(cmd)).await.0;
    let cmd = format(
        &delete(block, 0, 0, 2, "아래")["anchor"],
        "code",
        false,
        None,
    );
    assert_eq!(send(&guest, &cmd).await, 204);
    let id = read(&editor).await.1["suggestions"][0]["id"].clone();
    let accept = decide(&id, 0, true);
    assert_eq!(owner.request(&app, &path, Some(&accept)).await.0, 404);
    sqlx::query("UPDATE docs_pages SET state='locked' WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(&owner, &accept).await, 403);
    assert_eq!(send(&guest, &cmd).await, 403);
    assert_eq!(read(&editor).await.1["canDecide"], false);
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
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
        assert_eq!(send(who, &cmd).await, 403);
        assert_eq!(send(who, &accept).await, 403);
        assert_eq!(read(who).await.1["canPropose"], false);
        sqlx::query("UPDATE docs_row_limits SET mode='hidden' WHERE member_id=$1")
            .bind(who.member)
            .execute(pool)
            .await
            .unwrap();
        let result = read(who).await;
        assert_eq!(result.0, 404);
        assert!(!result.1.to_string().contains("아래"));
        assert_eq!(send(who, &cmd).await, 404);
        assert_eq!(send(who, &accept).await, 404);
    }
    let skip = decide(&id, 0, false);
    let (a, b) = tokio::join!(send(&owner, &accept), send(&owner, &skip));
    assert!(matches!((a.as_u16(), b.as_u16()), (204, 409) | (409, 204)));
    let snapshot = owner
        .request(
            &app,
            &format!("/api/v1/docs/documents/{doc}?pageId={leaf}"),
            None,
        )
        .await
        .1;
    assert_eq!(snapshot["blocks"][0]["text"], "아래 행");
    assert_eq!(snapshot["headSeq"], if a == 204 { 1 } else { 0 });
    assert_eq!(
        snapshot["blocks"][0]["marks"].as_array().unwrap().len(),
        if a == 204 { 1 } else { 0 }
    );
}
