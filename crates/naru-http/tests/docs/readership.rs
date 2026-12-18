use super::*;
use chrono::{DateTime, TimeDelta, Utc};

struct Fixed(DateTime<Utc>);
impl naru_core::application::ports::Clock for Fixed {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

fn counts(eligible: i64, day: i64, week: i64, month: i64) -> Value {
    json!({"eligible":eligible,"last24Hours":day,"last7Days":week,"last30Days":month})
}

async fn enable(pool: &PgPool) {
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn docs_readership_boundaries() {
    isolated(boundaries).await
}

async fn boundaries(pool: &PgPool, f: Fixture) {
    enable(pool).await;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(pool)
        .await
        .unwrap();
    let app = router_with_clock(
        pool,
        &f.key,
        LocalObjectStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string())),
        None,
        Arc::new(Fixed(now)),
    );
    let path = format!("/api/v1/docs/documents/{}/readership", f.doc);
    let stats = async || f.owner.request(&app, &path, None).await;
    let (status, empty) = stats().await;
    assert_eq!(status, 200);
    assert_eq!(empty, counts(0, 0, 0, 0));
    // 각 기간의 시작은 포함하고 1마이크로초 이전 및 미래는 제외한다.
    let epsilon = TimeDelta::microseconds(1);
    let day = TimeDelta::hours(24);
    for elapsed in [
        TimeDelta::zero(),
        day,
        day + epsilon,
        day * 7,
        day * 7 + epsilon,
        day * 30,
        day * 30 + epsilon,
        -epsilon,
    ] {
        let member = Client::new(pool, &f.key, Uuid::new_v4()).await.member;
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role,created_at,updated_at)
            VALUES ($1,$2,'view',$3,$3)",
        )
        .bind(f.file)
        .bind(member)
        .bind(now - day * 45)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO docs_visits(member_id,document_id,opened_at) VALUES($1,$2,$3)")
            .bind(member)
            .bind(f.doc)
            .bind(now - elapsed)
            .execute(pool)
            .await
            .unwrap();
    }
    assert_eq!(stats().await.1, counts(8, 2, 4, 6));
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(f.file)
    .bind(f.guest.member)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(stats().await.1, counts(9, 2, 4, 6));
    let response = app
        .oneshot(
            Request::builder()
                .uri(path)
                .header(header::COOKIE, &f.owner.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn docs_readership_permissions_and_regrant() {
    isolated(permissions).await
}
async fn permissions(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let path = format!("{base}/readership");
    let stats = async || f.owner.request(&app, &path, None).await;
    assert_eq!(stats().await.0, 404);
    enable(pool).await;
    let grant = async || {
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',true)")
        .bind(f.file).bind(f.guest.member).execute(pool).await.unwrap()
    };
    grant().await;
    let open = async |who: &Client| who.request(&app, &base, None).await.0;
    let again = Client::new(pool, &f.key, f.guest.member).await;
    for who in [&f.guest, &again, &f.owner] {
        assert_eq!(open(who).await, 200);
    }
    assert_eq!(stats().await.1, counts(1, 1, 1, 1));
    assert_eq!(f.guest.request(&app, &path, None).await.0, 404);
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stats().await.1, counts(0, 0, 0, 0));
    grant().await;
    assert_eq!(stats().await.1, counts(1, 0, 0, 0));
    sqlx::query("UPDATE member_file_shares SET download_allowed=false")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stats().await.1, counts(0, 0, 0, 0));
    assert_eq!(open(&f.guest).await, 404);
    sqlx::query("UPDATE member_file_shares SET role='edit',download_allowed=true")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stats().await.1, counts(1, 0, 0, 0));
    assert_eq!(open(&again).await, 200);
    assert_eq!(again.request(&app, &path, None).await.0, 404);
    assert_eq!(stats().await.1, counts(1, 1, 1, 1));
    for (deny, allow) in [
        ("suspended=true", "suspended=false"),
        ("withdrawn_at=now()", "withdrawn_at=NULL"),
    ] {
        sqlx::query(&format!("UPDATE members SET {deny} WHERE id=$1"))
            .bind(f.guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(stats().await.1, counts(0, 0, 0, 0));
        sqlx::query(&format!("UPDATE members SET {allow} WHERE id=$1"))
            .bind(f.guest.member)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(stats().await.1, counts(1, 1, 1, 1));
    }
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES($1,$2,'folder','전시')")
        .bind(folder)
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE drive_items SET parent_id=$1 WHERE id=$2")
        .bind(folder)
        .bind(f.file)
        .execute(pool)
        .await
        .unwrap();
    for item in [f.file, folder] {
        sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(stats().await.0, 404);
        sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(stats().await.1, counts(1, 1, 1, 1));
    }
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stats().await.0, 401);
}

#[tokio::test]
async fn docs_readership_polling_and_limits() {
    isolated(polling).await;
}
async fn polling(pool: &PgPool, f: Fixture) {
    let app = router(pool, &f.key);
    enable(pool).await;
    let [_, _, row, _, _, visible, _, _] = database_copy::seed(pool, f.doc).await;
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
        SELECT document_id,source_id,id,$1,CASE WHEN page_id=$2 THEN 'hidden' ELSE 'readOnly' END,1
        FROM docs_rows WHERE page_id IN ($2,$3)",
    )
    .bind(f.guest.member)
    .bind(row)
    .bind(visible)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,kind,$1,'hidden',2 FROM docs_properties WHERE kind='text'")
        .bind(f.guest.member).execute(pool).await.unwrap();
    let base = format!("/api/v1/docs/documents/{}", f.doc);
    let get = async |who: &Client, suffix: &str| {
        who.request(&app, &format!("{base}{suffix}"), None).await
    };
    assert_eq!(get(&f.guest, &format!("?pageId={row}")).await.0, 404);
    let snapshot = async || {
        sqlx::query_as::<_,(Uuid,DateTime<Utc>,Option<DateTime<Utc>>)>
        ("SELECT s.member_id,s.last_activity_at,v.opened_at FROM sessions s LEFT JOIN docs_visits v
            ON v.member_id=s.member_id AND v.document_id=$1 ORDER BY s.member_id").bind(f.doc).fetch_all(pool).await.unwrap()
    };
    for expected in [counts(1, 0, 0, 0), counts(1, 1, 1, 1)] {
        let before = snapshot().await;
        for who in [&f.owner, &f.guest] {
            for suffix in ["/outline", "/outline?check=true", "?afterSeq=0"] {
                assert_eq!(get(who, suffix).await.0, 200);
            }
        }
        assert_eq!(get(&f.owner, "/versions").await.0, 200);
        assert_eq!(get(&f.guest, "/readership").await.0, 404);
        for _ in 0..2 {
            assert_eq!(get(&f.owner, "/readership").await.1, expected);
        }
        assert_eq!(snapshot().await, before);
        assert_eq!(get(&f.guest, &format!("?pageId={visible}")).await.0, 200);
    }
}

pub(super) async fn seed(pool: &PgPool, key: &str, doc: Uuid, file: Uuid) {
    sqlx::query("UPDATE drive_items SET name='전시 운영 안내' WHERE id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    for days in [Some(4), Some(19), None] {
        let member = Client::new(pool, key, Uuid::new_v4()).await.member;
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role,created_at,updated_at)
            VALUES ($1,$2,'view',now()-interval '40 days',now()-interval '40 days')",
        )
        .bind(file)
        .bind(member)
        .execute(pool)
        .await
        .unwrap();
        if let Some(days) = days {
            sqlx::query("INSERT INTO docs_visits(member_id,document_id,opened_at) VALUES ($1,$2,now()-make_interval(days=>$3))")
               .bind(member).bind(doc).bind(days).execute(pool).await.unwrap();
        }
    }
}
