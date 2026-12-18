use super::*;

#[tokio::test]
async fn docs_conflict_copy_atomic() {
    isolated(atomic).await;
}

#[tokio::test]
async fn docs_conflict_copy_access() {
    isolated(restrictions).await;
}

async fn setup(pool: &PgPool, f: &Fixture) -> Router {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    router(pool, &f.key)
}

fn edit(block: Uuid, base: i64, start: i32, end: i32, text: &str) -> Value {
    json!({"changeId":Uuid::new_v4(),"blockId":block,"baseSeq":base,"range":{"start":start,"end":end},"text":text})
}

async fn atomic(pool: &PgPool, f: Fixture) {
    let app = setup(pool, &f).await;
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES($1,$2,'folder','회의')")
        .bind(folder)
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1,name='안건.md' WHERE id=$2")
        .bind(folder)
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let root = format!("/api/v1/docs/documents/{}", f.doc);
    let changes = format!("{root}/changes");
    let copies = format!("{root}/conflict-copies");
    let other = Client::new(pool, &f.key, Uuid::new_v4()).await;
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(other.member)
    .execute(pool)
    .await
    .unwrap();
    let send = async |user: &Client, path: &str, body: &Value, code: u16| {
        let (status, result) = user.request(&app, path, Some(body)).await;
        assert_eq!(status, code);
        result
    };
    let seed = edit(f.a, 0, 0, 0, "가🌊나");
    send(&f.owner, &changes, &seed, 200).await;
    let first = edit(f.a, 1, 1, 3, "바다");
    send(&f.owner, &changes, &first, 200).await;
    let pending = edit(f.a, 1, 1, 3, "물결");
    let conflict = json!({"change":pending,"baseText":"가🌊나"});
    send(&f.guest, &copies, &conflict, 409).await;
    let rejected = send(&f.guest, &changes, &pending, 409).await;
    assert_eq!(rejected["code"], "DOC_RESYNC_REQUIRED");
    send(&f.guest, &changes, &pending, 409).await;
    let tab = Client::new(pool, &f.key, f.guest.member).await;
    send(&tab, &copies, &conflict, 409).await;
    send(&other, &copies, &conflict, 409).await;
    for (key, value) in [
        ("blockId", json!(f.b)),
        ("baseSeq", json!(0)),
        ("range", json!({"start":0,"end":3})),
        ("text", json!("다른 요청")),
    ] {
        let mut wrong = conflict.clone();
        wrong["change"][key] = value;
        send(&f.guest, &copies, &wrong, 409).await;
    }
    for change in [
        first,
        edit(f.a, 1, 0, 1, "앞"),
        edit(f.a, 1, 1, 3, "바다"),
        edit(f.a, 4, 1, 3, "먼 미래"),
        edit(f.b, 1, 1, 3, "다른 문단"),
    ] {
        send(
            &f.owner,
            &copies,
            &json!({"change":change,"baseText":"가🌊나"}),
            409,
        )
        .await;
    }
    send(
        &f.guest,
        &copies,
        &json!({"change":pending,"baseText":"변조"}),
        409,
    )
    .await;
    let separated = edit(f.a, 1, 4, 4, "!");
    send(&f.guest, &changes, &separated, 200).await;
    send(&f.guest, &changes, &separated, 200).await;
    let existing = async || send(&f.guest, &copies, &conflict, 200).await;
    let (x, y) = tokio::join!(existing(), existing());
    assert_eq!(x, y);
    assert_eq!(x["title"], "안건 (충돌 사본).md");
    let id: Uuid = serde_json::from_value(x["documentId"].clone()).unwrap();
    let path = format!("/api/v1/docs/documents/{id}");
    let mut altered = conflict.clone();
    altered["draft"] = json!("변경");
    send(&f.guest, &copies, &altered, 409).await;
    for user in [&f.owner, &f.guest] {
        let (status, doc) = user.request(&app, &path, None).await;
        assert_eq!(status, 200);
        assert_eq!(doc["canEdit"], true);
        assert_eq!(doc["blocks"].as_array().unwrap().len(), 1);
        assert_eq!(doc["blocks"][0]["text"], "가물결나");
        assert_eq!(doc["headSeq"], 0);
    }
    assert_eq!(other.request(&app, &path, None).await.0, 404);
    let (owner,parent,file):(Uuid,Uuid,Uuid)=sqlx::query_as("SELECT i.owner_id,i.parent_id,i.id FROM drive_items i JOIN docs_documents d ON i.id=d.file_id WHERE d.id=$1").bind(id).fetch_one(pool).await.unwrap();
    assert_eq!((owner, parent), (f.owner.member, folder));
    let mut reused = edit(f.a, 3, 0, 0, "재사용");
    reused["changeId"] = pending["changeId"].clone();
    assert_eq!(
        send(&f.guest, &changes, &reused, 409).await["code"],
        "CHANGE_ID_REUSED"
    );
    let before = f.owner.request(&app, &root, None).await.1;
    assert_eq!(before["headSeq"], 3);
    assert_eq!(before["blocks"][0]["text"], "가바다나!");
    let second = edit(f.a, 1, 1, 3, "해변");
    send(&f.owner, &changes, &second, 409).await;
    let mine = send(
        &f.owner,
        &copies,
        &json!({"change":second,"baseText":"가🌊나"}),
        200,
    )
    .await;
    assert_eq!(mine["title"], "안건 (충돌 사본 2).md");
    assert_eq!(before, f.owner.request(&app, &root, None).await.1);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    send(&f.guest, &copies, &conflict, 404).await;
    sqlx::query("DELETE FROM drive_items WHERE id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    send(&f.guest, &copies, &conflict, 404).await;
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_documents")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(remaining, 2);
}

async fn restrictions(pool: &PgPool, f: Fixture) {
    let app = setup(pool, &f).await;
    let [_, _, row, _, leaf, _, note, _] = database_copy::seed(pool, f.doc).await;
    let root = format!("/api/v1/docs/documents/{}", f.doc);
    let changes = format!("{root}/changes");
    let copies = format!("{root}/conflict-copies");
    let check = async |body: &Value, status: u16| {
        assert_eq!(f.guest.request(&app, &copies, Some(body)).await.0, status);
    };
    let block: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_blocks WHERE document_id=$1 AND page_id=$2")
            .bind(f.doc)
            .bind(leaf)
            .fetch_one(pool)
            .await
            .unwrap();
    let leaf_edit = |seq: i64, end: i32, text: &str| {
        let mut change = edit(block, seq, 0, end, text);
        change["pageId"] = json!(leaf);
        change
    };
    for op in [leaf_edit(0, 0, "행"), leaf_edit(1, 1, "수정")] {
        assert_eq!(f.owner.request(&app, &changes, Some(&op)).await.0, 200);
    }
    let nested = json!({"change":leaf_edit(1,1,"초안"),"baseText":"행"});
    check(&nested, 409).await;
    assert_eq!(
        f.guest
            .request(&app, &changes, Some(&nested["change"]))
            .await
            .0,
        409
    );
    sqlx::query("INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$3,'readOnly',2 FROM docs_rows WHERE document_id=$1 AND page_id=$2")
        .bind(f.doc).bind(row).bind(f.guest.member).execute(pool).await.unwrap();
    check(&nested, 403).await;
    sqlx::query("UPDATE docs_row_limits SET mode='hidden'")
        .execute(pool)
        .await
        .unwrap();
    check(&nested, 404).await;
    sqlx::query("DELETE FROM docs_row_limits WHERE document_id=$1")
        .bind(f.doc)
        .execute(pool)
        .await
        .unwrap();
    check(&nested, 409).await;
    let plain: Uuid =
        sqlx::query_scalar("SELECT id FROM docs_blocks WHERE document_id=$1 AND page_id=$2")
            .bind(f.doc)
            .bind(note)
            .fetch_one(pool)
            .await
            .unwrap();
    let op = |text: &str| {
        let mut c = edit(plain, 2, 0, 2, text);
        c["pageId"] = json!(note);
        c
    };
    assert_eq!(
        f.owner.request(&app, &changes, Some(&op("수정"))).await.0,
        200
    );
    let request = json!({"change":op("초안"),"baseText":"안내"});
    assert_eq!(
        f.guest
            .request(&app, &changes, Some(&request["change"]))
            .await
            .0,
        409
    );
    sqlx::query("UPDATE docs_pages SET state='locked' WHERE id=$1")
        .bind(note)
        .execute(pool)
        .await
        .unwrap();
    check(&request, 409).await;
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(note)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE member_file_shares SET role='view',download_allowed=true,updated_at=now()")
        .execute(pool)
        .await
        .unwrap();
    check(&request, 403).await;
    sqlx::query("UPDATE member_file_shares SET role='edit',updated_at=now()")
        .execute(pool)
        .await
        .unwrap();
    check(&request, 409).await;
    let request = json!({"change":op("재공유 전 초안"),"baseText":"안내"});
    assert_eq!(
        f.guest
            .request(&app, &changes, Some(&request["change"]))
            .await
            .0,
        409
    );
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    check(&request, 404).await;
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    check(&request, 404).await;
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        f.guest
            .request(&app, &changes, Some(&request["change"]))
            .await
            .0,
        409
    );
    check(&request, 409).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_documents")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let fresh = json!({"change":op("재공유 후 초안"),"baseText":"안내"});
    assert_eq!(
        f.guest
            .request(&app, &changes, Some(&fresh["change"]))
            .await
            .0,
        409
    );
    check(&fresh, 200).await;
    let isolated: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT FROM docs_pages WHERE document_id<>$1)
        AND NOT EXISTS(SELECT FROM docs_rows WHERE document_id<>$1)
        AND NOT EXISTS(SELECT FROM docs_properties WHERE document_id<>$1)",
    )
    .bind(f.doc)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(isolated);
}

#[tokio::test]
async fn docs_conflict_copy_long_name() {
    isolated(long_name).await;
}

async fn long_name(pool: &PgPool, f: Fixture) {
    let app = setup(pool, &f).await;
    let title = format!("{}.md", "가".repeat(84));
    sqlx::query("UPDATE drive_items SET name=$1 WHERE id=$2")
        .bind(title)
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let root = format!("/api/v1/docs/documents/{}", f.doc);
    let changes = format!("{root}/changes");
    let copies = format!("{root}/conflict-copies");
    for c in [edit(f.a, 0, 0, 0, "한글"), edit(f.a, 1, 0, 2, "확정")] {
        assert_eq!(f.owner.request(&app, &changes, Some(&c)).await.0, 200);
    }
    let c = edit(f.a, 1, 0, 2, "입력");
    assert_eq!(f.guest.request(&app, &changes, Some(&c)).await.0, 409);
    let request = json!({"change":c,"baseText":"한글","draft":"입력 대기 중 추가한 글"});
    let (status, data) = f.guest.request(&app, &copies, Some(&request)).await;
    assert_eq!(status, 200);
    let name = data["title"].as_str().unwrap();
    assert!(name.len() <= 255 && name.ends_with(" (충돌 사본).md"));
    let copy = format!(
        "/api/v1/docs/documents/{}",
        data["documentId"].as_str().unwrap()
    );
    let snapshot = f.owner.request(&app, &copy, None).await.1;
    assert_eq!(snapshot["blocks"][0]["text"], request["draft"]);
}

#[path = "row_conflicts.rs"]
mod row_conflicts;
