use super::*;

struct Case {
    app: Router,
    f: Fixture,
    row: Uuid,
    db: Uuid,
    child: Uuid,
    block: Uuid,
    root: String,
}

impl Case {
    async fn new(pool: &PgPool, f: Fixture) -> Self {
        let app = setup(pool, &f).await;
        let [_, db, row, _, _, _, _, _] = database_copy::seed(pool, f.doc).await;
        let (child, block) = (Uuid::new_v4(), Uuid::new_v4());
        sqlx::query("INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES($1,$2,$3,1,'인사말')")
            .bind(f.doc).bind(child).bind(row).execute(pool).await.unwrap();
        sqlx::query(
            "INSERT INTO docs_blocks(document_id,page_id,id,position,body) VALUES($1,$2,$3,0,'')",
        )
        .bind(f.doc)
        .bind(child)
        .bind(block)
        .execute(pool)
        .await
        .unwrap();
        let root = format!("/api/v1/docs/documents/{}", f.doc);
        let case = Self {
            app,
            f,
            row,
            db,
            child,
            block,
            root,
        };
        for (seq, end, text) in [(0, 0, "기준"), (1, 2, "원본")] {
            let op = case.edit(seq, end, text);
            assert_eq!(
                case.f
                    .owner
                    .request(&case.app, &format!("{}/changes", case.root), Some(&op))
                    .await
                    .0,
                200
            );
        }
        case
    }
    fn edit(&self, seq: i64, end: i32, text: &str) -> Value {
        let mut op = edit(self.block, seq, 0, end, text);
        op["pageId"] = json!(self.child);
        op
    }
    async fn reject(&self) -> Value {
        let op = self.edit(1, 2, "초안");
        let (status, body) = self
            .f
            .guest
            .request(&self.app, &format!("{}/changes", self.root), Some(&op))
            .await;
        assert_eq!(status, 409);
        assert_eq!(body["code"], "DOC_RESYNC_REQUIRED");
        json!({"change":op,"baseText":"기준","draft":"초안 추가 🎨"})
    }
    async fn save(&self, req: &Value) -> (StatusCode, Value) {
        self.f
            .guest
            .request(
                &self.app,
                &format!("{}/conflict-copies", self.root),
                Some(req),
            )
            .await
    }
    async fn create(&self, req: &Value) -> String {
        let (status, data) = self.save(req).await;
        assert_eq!(status, 200);
        format!(
            "/api/v1/docs/documents/{}",
            data["documentId"].as_str().unwrap()
        )
    }
    async fn revoked(&self, link: &str) {
        assert_eq!(self.f.guest.request(&self.app, link, None).await.0, 404);
        let (status, data) = self.f.owner.request(&self.app, link, None).await;
        assert_eq!(status, 200);
        assert_eq!(data["blocks"][0]["text"], "초안 추가 🎨");
    }
    async fn limit(&self, mode: &str) -> StatusCode {
        let get = format!("{}?pageId={}", self.root, self.db);
        let data = self.f.owner.request(&self.app, &get, None).await.1;
        let page = |id: Uuid| {
            data["pages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == json!(id))
                .unwrap()
        };
        let op = json!({"changeId":Uuid::new_v4(),"pageId":self.db,"baseSeq":data["headSeq"],"blockId":data["blocks"][0]["blockId"],
            "operation":{"action":"database","sourceId":page(self.db)["sourceId"],"change":{"action":"setRowAccess","memberId":self.f.guest.member,"rowId":page(self.row)["rowId"],"mode":mode}}});
        self.f
            .owner
            .request(&self.app, &format!("{}/blocks", self.root), Some(&op))
            .await
            .0
    }
}

#[tokio::test]
async fn docs_row_conflict_copy_parallel() {
    isolated(parallel).await;
}
async fn parallel(pool: &PgPool, f: Fixture) {
    let c = Case::new(pool, f).await;
    let other = Client::new(pool, &c.f.key, Uuid::new_v4()).await;
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')",
    )
    .bind(c.f.file)
    .bind(other.member)
    .execute(pool)
    .await
    .unwrap();
    let get = format!("{}?pageId={}", c.root, c.child);
    let before = c.f.owner.request(&c.app, &get, None).await.1;
    let request = c.reject().await;
    let (a, b) = tokio::join!(c.create(&request), c.create(&request));
    assert_eq!(a, b);
    assert_eq!(before, c.f.owner.request(&c.app, &get, None).await.1);
    assert_eq!(other.request(&c.app, &a, None).await.0, 404);
    let data = c.f.guest.request(&c.app, &a, None).await.1;
    assert_eq!(data["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(data["blocks"][0]["text"], "초안 추가 🎨");
    assert_eq!(data["pages"], json!([]));
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM docs_documents),
        (SELECT count(*) FROM docs_changes),(SELECT count(*) FROM docs_edit_history),
        (SELECT count(*) FROM docs_rows WHERE document_id<>$1)",
    )
    .bind(c.f.doc)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2, 2, 0));
    assert_eq!(c.limit("readOnly").await, 200);
    c.revoked(&a).await;
    assert_eq!(c.save(&request).await.0, 403);
    assert_eq!(c.limit("inherit").await, 200);
    assert_eq!(c.save(&request).await.0, 409);
    c.revoked(&a).await;
    // 숨김 커밋과 경합할 때 사본이 먼저 승인되더라도 공유가 남아 있으면 안 된다.
    let race = c.reject().await;
    let ((status, reply), limit) = tokio::join!(c.save(&race), c.limit("hidden"));
    assert_eq!(limit, 200);
    assert!(matches!(status.as_u16(), 200 | 404));
    if status == 200 {
        c.revoked(&format!(
            "/api/v1/docs/documents/{}",
            reply["documentId"].as_str().unwrap()
        ))
        .await;
    }
    assert_eq!(c.save(&race).await.0, 404);
    assert_eq!(c.limit("inherit").await, 200);
    assert_eq!(c.save(&race).await.0, 409);
}

#[tokio::test]
async fn docs_row_conflict_copy_branch() {
    isolated(branch).await;
}
async fn branch(pool: &PgPool, f: Fixture) {
    let c = Case::new(pool, f).await;
    for state in ["locked", "archived", "trashed"] {
        let req = c.reject().await;
        let link = c.create(&req).await;
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(c.row)
            .execute(pool)
            .await
            .unwrap();
        c.revoked(&link).await;
        assert_eq!(c.save(&req).await.0, 409);
        sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
            .bind(c.row)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(c.save(&req).await.0, 409);
        c.revoked(&link).await;
    }
    let req = c.reject().await;
    let link = c.create(&req).await;
    sqlx::query("UPDATE docs_pages SET parent_id=NULL,position=2 WHERE id=$1")
        .bind(c.child)
        .execute(pool)
        .await
        .unwrap();
    c.revoked(&link).await;
    assert_eq!(c.save(&req).await.0, 409);
}

#[tokio::test]
async fn docs_row_conflict_copy_drive() {
    isolated(drive).await;
}
async fn drive(pool: &PgPool, f: Fixture) {
    let c = Case::new(pool, f).await;
    for query in [
        "UPDATE member_file_shares SET role='view' WHERE file_id=$1",
        "DELETE FROM member_file_shares WHERE file_id=$1",
    ] {
        let req = c.reject().await;
        let link = c.create(&req).await;
        sqlx::query(query)
            .bind(c.f.file)
            .execute(pool)
            .await
            .unwrap();
        c.revoked(&link).await;
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')
            ON CONFLICT(file_id,grantee_member_id) DO UPDATE SET role='edit'",
        )
        .bind(c.f.file)
        .bind(c.f.guest.member)
        .execute(pool)
        .await
        .unwrap();
        c.revoked(&link).await;
        assert_eq!(c.save(&req).await.0, 409);
    }
    let folder = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO drive_items(id,owner_id,name,kind) VALUES($1,$2,'원본 폴더','folder')",
    )
    .bind(folder)
    .bind(c.f.owner.member)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1 WHERE id=$2")
        .bind(folder)
        .bind(c.f.file)
        .execute(pool)
        .await
        .unwrap();
    let req = c.reject().await;
    let link = c.create(&req).await;
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(c.save(&req).await.0, 404);
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    c.revoked(&link).await;
    assert_eq!(c.save(&req).await.0, 409);
}

#[tokio::test]
async fn docs_row_conflict_copy_migration() {
    isolated_at(Some(20261218000011), migration).await;
}

async fn migration(pool: &PgPool, f: Fixture) {
    let app = setup(pool, &f).await;
    let root = format!("/api/v1/docs/documents/{}", f.doc);
    let changes = format!("{root}/changes");
    for op in [edit(f.a, 0, 0, 0, "기준"), edit(f.a, 1, 0, 2, "원본")] {
        assert_eq!(f.owner.request(&app, &changes, Some(&op)).await.0, 200);
    }
    let pending = edit(f.a, 1, 0, 2, "기존 사본");
    let change: Uuid = serde_json::from_value(pending["changeId"].clone()).unwrap();
    let (file, copy) = (Uuid::new_v4(), Uuid::new_v4());
    // #227의 원본·사본, 요청 지문과 편집자 권한을 이전 스키마에 준비한다.
    sqlx::query(
        "INSERT INTO drive_items(id,owner_id,kind,name) VALUES($1,$2,'file','문서 (충돌 사본)')",
    )
    .bind(file)
    .bind(f.owner.member)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO drive_files(item_id,mime_type,thumbnail_status) VALUES($1,'application/vnd.naruworks.document','unsupported')")
        .bind(file).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_documents(id,file_id) VALUES($1,$2)")
        .bind(copy)
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body) VALUES($1,gen_random_uuid(),0,'기존 사본')")
        .bind(copy).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'edit')",
    )
    .bind(file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_conflict_copies(document_id,actor_id,session_id,change_id,share_created_at,
        share_updated_at,rejection_hash,request_hash,copy_id)
        SELECT $1,$2,s.id,$3,a.created_at,a.updated_at,$4,$5,$6 FROM sessions s JOIN member_file_shares a
        ON a.grantee_member_id=s.member_id WHERE a.file_id=$7 AND s.member_id=$2")
        .bind(f.doc).bind(f.guest.member).bind(change)
        .bind(sha256_bytes(&json!([null,f.a,1,0,2,"기존 사본"]).to_string()).as_slice())
        .bind(sha256_bytes(&json!(["기준",null]).to_string()).as_slice()).bind(copy).bind(f.file)
        .execute(pool).await.unwrap();
    run_migrations(pool).await.unwrap();
    run_migrations(pool).await.unwrap();
    let req = json!({"change":pending,"baseText":"기준"});
    let (status, saved) = f
        .guest
        .request(&app, &format!("{root}/conflict-copies"), Some(&req))
        .await;
    assert_eq!(status, 200);
    assert_eq!(saved["documentId"], json!(copy));
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    let (status, doc) = f
        .guest
        .request(&app, &format!("/api/v1/docs/documents/{copy}"), None)
        .await;
    assert_eq!(status, 200);
    assert_eq!(doc["canEdit"], true);
    assert_eq!(doc["blocks"][0]["text"], "기존 사본");
}

#[tokio::test]
async fn docs_row_conflict_copy_permanent_delete() {
    isolated(permanent_delete).await;
}

async fn permanent_delete(pool: &PgPool, f: Fixture) {
    let c = Case::new(pool, f).await;
    let automatic = c.create(&c.reject().await).await;
    let manual = c.create(&c.reject().await).await;
    let data = c.f.owner.request(&c.app, &manual, None).await.1;
    let grant = format!(
        "/api/v1/drive/files/{}/shares/{}",
        data["driveFileId"].as_str().unwrap(),
        c.f.guest.member
    );
    let owner = &c.f.owner;
    assert_eq!(
        owner
            .send(&c.app, "DELETE", &grant, Some(&json!({})))
            .await
            .0,
        204
    );
    c.revoked(&manual).await;
    assert_eq!(
        owner
            .send(
                &c.app,
                "PUT",
                &grant,
                Some(&json!({"role":"view","downloadAllowed":true}))
            )
            .await
            .0,
        200
    );
    sqlx::query("DELETE FROM drive_items WHERE id=$1")
        .bind(c.f.file)
        .execute(pool)
        .await
        .unwrap();
    c.revoked(&automatic).await;
    let (status, doc) = c.f.guest.request(&c.app, &manual, None).await;
    assert_eq!(status, 200);
    assert_eq!(doc["canEdit"], false);
    assert_eq!(doc["blocks"][0]["text"], "초안 추가 🎨");
    let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM docs_conflict_copies), (SELECT count(*) FROM member_file_shares)")
        .fetch_one(pool).await.unwrap();
    assert_eq!(counts, (0, 1));
}

#[tokio::test]
async fn docs_row_conflict_copy_scope() {
    isolated(scope).await;
}

async fn scope(pool: &PgPool, f: Fixture) {
    let c = Case::new(pool, f).await;
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,kind,$2,'hidden',2 FROM docs_properties WHERE document_id=$1 AND name='장소'")
        .bind(c.f.doc).bind(c.f.guest.member).execute(pool).await.unwrap();
    let link = c.create(&c.reject().await).await;
    let snapshot = c.f.guest.request(&c.app, &link, None).await.1;
    for secret in ["장소", "별관", "본관", "인사말", "전시"] {
        assert!(!snapshot.to_string().contains(secret));
    }
    // 행에서 만든 사본을 통해 자동 공유를 한 번 더 만들지 않는다.
    let block: Uuid = serde_json::from_value(snapshot["blocks"][0]["blockId"].clone()).unwrap();
    let changes = format!("{link}/changes");
    let first = edit(block, 0, 0, 2, "승인");
    let late = edit(block, 0, 0, 2, "보류");
    assert_eq!(
        c.f.owner.request(&c.app, &changes, Some(&first)).await.0,
        200
    );
    assert_eq!(
        c.f.guest.request(&c.app, &changes, Some(&late)).await.0,
        409
    );
    let request = json!({"change":late,"baseText":snapshot["blocks"][0]["text"]});
    assert_eq!(
        c.f.guest
            .request(&c.app, &format!("{link}/conflict-copies"), Some(&request))
            .await
            .0,
        409
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_documents")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
}
