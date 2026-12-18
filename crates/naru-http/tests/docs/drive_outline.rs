use super::*;

#[tokio::test]
async fn docs_drive_outline_scope_and_order() {
    isolated(verify).await;
}

async fn verify(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    let visits = async || {
        sqlx::query_as::<_, (Uuid, chrono::DateTime<chrono::Utc>)>(
            "SELECT member_id,opened_at FROM docs_visits ORDER BY member_id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let initial = visits().await;
    let path = format!("/api/v1/docs/documents/{}/outline", f.doc);
    let check = format!("{path}?check=true");
    let owner = async || f.owner.request(&app, &path, None).await;
    let guest = async || f.guest.request(&app, &path, None).await;
    let verify = async || f.guest.request(&app, &check, None).await;
    assert_eq!(owner().await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(owner().await.1["pages"], json!([]));
    assert_eq!(guest().await.0, 404);
    let [folder, db, row, _, _, second, note, sibling] = database_copy::seed(pool, f.doc).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',false)")
        .bind(f.file).bind(f.guest.member).execute(pool).await.unwrap();
    assert_eq!(guest().await.0, 404);
    assert_eq!(verify().await.0, 404);
    sqlx::query("UPDATE member_file_shares SET download_allowed=true")
        .execute(pool)
        .await
        .unwrap();
    let idle = async || {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "SELECT last_activity_at FROM sessions WHERE member_id=$1",
        )
        .bind(f.guest.member)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let before = idle().await;
    let (status, full) = guest().await;
    assert_eq!(status, 200);
    assert_eq!(full["fileId"], json!(f.file));
    assert_eq!(full["folderId"], Value::Null);
    let list = full["pages"].as_array().unwrap();
    assert_eq!(
        list.iter()
            .map(|v| v["title"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "전시",
            "행사",
            "개막",
            "촬영",
            "녹음",
            "폐막",
            "메모",
            "다음 전시"
        ]
    );
    assert_eq!(
        list[2],
        json!({"id":row,"parentId":db,"kind":"row","title":"개막"})
    );
    let (_, confirmation) = verify().await;
    assert_eq!(confirmation["pages"], json!([]));
    assert_eq!(confirmation["revision"], full["revision"]);
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,CASE WHEN page_id=$2 THEN 'hidden' ELSE 'readOnly' END,1
        FROM docs_rows WHERE page_id IN ($2,$3)",
    )
    .bind(f.guest.member)
    .bind(row)
    .bind(second)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,kind,$1,'hidden',2 FROM docs_properties WHERE kind='text'")
        .bind(f.guest.member).execute(pool).await.unwrap();
    let (_, limited) = guest().await;
    assert_ne!(limited["revision"], full["revision"]);
    assert_eq!(limited["revision"], verify().await.1["revision"]);
    assert_eq!(
        limited["pages"],
        json!([
            {"id":folder,"parentId":null,"kind":"page","title":"전시"},
            {"id":db,"parentId":folder,"kind":"database","title":"행사"},
            {"id":second,"parentId":db,"kind":"row","title":"폐막"},
            {"id":note,"parentId":folder,"kind":"page","title":"메모"},
            {"id":sibling,"parentId":null,"kind":"page","title":"다음 전시"}
        ])
    );
    assert_eq!(owner().await.1["pages"], full["pages"]);
    assert_eq!(idle().await, before);
    assert_eq!(visits().await, initial);
    for (state, count) in [("locked", 5), ("archived", 1), ("trashed", 1)] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE id=$2")
            .bind(state)
            .bind(folder)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(guest().await.1["pages"].as_array().unwrap().len(), count);
    }
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest().await.0, 404);
    assert_eq!(verify().await.0, 404);
    let parent = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES($1,$2,'folder','자료')")
        .bind(parent)
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1 WHERE id=$2")
        .bind(parent)
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(owner().await.1["folderId"], json!(parent));
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(parent)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(owner().await.0, 404);
    sqlx::query("DELETE FROM sessions")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(owner().await.0, 401);
}
