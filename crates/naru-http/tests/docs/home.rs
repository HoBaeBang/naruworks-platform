use super::*;

#[path = "search.rs"]
mod search;

async fn checked_home(pool: &PgPool, app: &Router, client: &Client) -> Value {
    let (status, mut result) = client.request(app, HOME, None).await;
    assert_eq!(status, 200);
    let id: Uuid = sqlx::query_scalar("SELECT id FROM sessions WHERE member_id=$1")
        .bind(client.member)
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(result.as_object_mut().unwrap().remove("sessionId") == Some(json!(id)));
    result
}

const HOME: &str = "/api/v1/docs/home";
const START: &str = "/api/v1/docs/getting-started";
pub(super) async fn verify(
    pool: &PgPool,
    Fixture {
        owner,
        guest,
        key,
        file,
        doc,
        ..
    }: Fixture,
) {
    let app = router(pool, &key);
    let initial = json!({"folderId":null});
    assert_eq!(guest.request(&app, HOME, None).await.0, 404);
    assert_eq!(guest.request(&app, START, Some(&initial)).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let home = async |client: &Client| checked_home(pool, &app, client).await;
    assert_eq!(
        home(&guest).await,
        json!({"firstVisit":true,"documents":[]})
    );
    assert_eq!(home(&owner).await["firstVisit"], false);
    assert_eq!(owner.request(&app, START, Some(&initial)).await.0, 409);
    assert_eq!(
        guest
            .request(&app, START, Some(&json!({"folderId":file})))
            .await
            .0,
        404
    );
    sqlx::query(
        "ALTER TABLE docs_views ADD CONSTRAINT test_failure CHECK(kind<>'dashboard') NOT VALID",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(guest.request(&app, START, Some(&initial)).await.0, 500);
    assert_eq!(home(&guest).await["firstVisit"], true);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM drive_items WHERE owner_id=$1")
            .bind(guest.member)
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("ALTER TABLE docs_views DROP CONSTRAINT test_failure")
        .execute(pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        guest.request(&app, START, Some(&initial)),
        guest.request(&app, START, Some(&initial))
    );
    assert_eq!(a.0, 200, "{:?}", a.1);
    assert_eq!(a, b);
    let id = a.1["documentId"].as_str().unwrap();
    let path = format!("/api/v1/docs/documents/{id}");
    let (status, guide) = guest.request(&app, &path, None).await;
    assert_eq!(status, 200);
    assert_eq!(guide["title"], "나루닥스 시작하기");
    assert_eq!(guide["pages"].as_array().unwrap().len(), 9);
    assert_eq!(home(&guest).await["documents"].as_array().unwrap().len(), 1);
    let favorite = format!("{path}/favorite");
    let mark = json!({"favorite":true});
    assert_eq!(owner.send(&app, "PUT", &favorite, Some(&mark)).await.0, 404);
    assert_eq!(guest.send(&app, "PUT", &favorite, Some(&mark)).await.0, 200);
    assert_eq!(home(&guest).await["documents"][0]["favorite"], true);
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let shared = format!("/api/v1/docs/documents/{doc}");
    assert_eq!(guest.request(&app, &shared, None).await.0, 200);
    assert_eq!(home(&guest).await["documents"][0]["id"], doc.to_string());
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(home(&guest).await["documents"].as_array().unwrap().len(), 1);
    assert_eq!(
        guest
            .send(&app, "PUT", &format!("{shared}/favorite"), Some(&mark))
            .await
            .0,
        404
    );

    let copy = json!({"copyId":Uuid::new_v4()});
    let (a, b) = tokio::join!(
        guest.request(&app, START, Some(&copy)),
        guest.request(&app, START, Some(&copy))
    );
    assert_eq!(a.0, 200);
    assert_eq!(a, b);
    assert_ne!(a.1["documentId"], id);
    assert_eq!(home(&guest).await["documents"].as_array().unwrap().len(), 2);
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE owner_id=$1 AND kind='folder'")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        home(&guest).await,
        json!({"firstVisit":false,"documents":[]})
    );
    assert_eq!(guest.request(&app, START, Some(&initial)).await.0, 404);
    sqlx::query("DELETE FROM drive_items WHERE owner_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    for req in [&initial, &copy] {
        assert_eq!(guest.request(&app, START, Some(req)).await.0, 409);
    }
    assert_eq!(
        home(&guest).await,
        json!({"firstVisit":false,"documents":[]})
    );
    let other = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("INSERT INTO member_settings(member_id,language) VALUES($1,'en')")
        .bind(other.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(other.request(&app, START, Some(&initial)).await.0, 200);
    assert_eq!(
        home(&other).await["documents"][0]["title"],
        "Getting started with Naru Docs"
    );
    let blank = Client::new(pool, &key, Uuid::new_v4()).await;
    assert_eq!(
        blank
            .request(
                &app,
                "/api/v1/docs/documents",
                Some(&json!({"title":"빈 문서"}))
            )
            .await
            .0,
        201
    );
    assert_eq!(blank.request(&app, START, Some(&initial)).await.0, 409);
}

pub(super) async fn upgrade(
    pool: &PgPool,
    Fixture {
        owner,
        guest,
        key,
        file,
        doc,
        ..
    }: Fixture,
) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    run_migrations(pool).await.unwrap();
    let app = router(pool, &key);
    assert_eq!(
        checked_home(pool, &app, &owner).await,
        json!({"firstVisit":false,"documents":[{"id":doc,"title":"문서","favorite":false}]})
    );
    assert_eq!(owner.request(&app, START, Some(&json!({}))).await.0, 409);
    assert_eq!(
        checked_home(pool, &app, &guest).await,
        json!({"firstVisit":true,"documents":[]})
    );
    let before = guest
        .request(&app, &format!("/api/v1/docs/documents/{doc}"), None)
        .await
        .1;
    assert_eq!(before["title"], "문서");
    assert_eq!(guest.request(&app, HOME, None).await.1["firstVisit"], false);
    assert_eq!(guest.request(&app, START, Some(&json!({}))).await.0, 409);
}
