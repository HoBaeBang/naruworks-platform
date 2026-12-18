use super::*;

async fn seed(pool: &PgPool, f: &Fixture) {
    public_reading::seed(pool, f.doc, f.a, f.b).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)")
        .bind(f.file).bind(f.guest.member).execute(pool).await.unwrap();
    sqlx::query("UPDATE members SET withdrawn_at=now() WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn docs_retained_view_original_blocked() {
    isolated(original).await;
}
async fn original(pool: &PgPool, f: Fixture) {
    seed(pool, &f).await;
    let app = router(pool, &f.key);
    let get = async |path: &str| f.guest.request(&app, path, None).await;
    let list = get("/api/v1/drive/shared-with-me").await;
    assert_eq!(list.0, 200);
    let item = &list.1["items"][0];
    assert_eq!(item["documentId"], f.doc.to_string());
    assert_eq!(item["retainedView"], true);
    assert_eq!(item["effectiveRole"], "view");
    assert_eq!(item["canEdit"], false);
    assert_eq!(item["downloadAllowed"], false);
    let doc = format!("/api/v1/docs/documents/{}", f.doc);
    assert_eq!(get(&doc).await.0, 404);
    assert_eq!(get(&format!("{doc}/outline")).await.0, 404);
    assert_eq!(
        get(&format!("/api/v1/drive/files/{}/edit-content", f.file))
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn docs_retained_view_scope() {
    isolated(async |pool, f| scope(pool, f, true).await).await;
}

async fn screen_seed(pool: &PgPool, f: &Fixture) {
    public_reading::seed(pool, f.doc, f.a, f.b).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',false)")
        .bind(f.file).bind(f.guest.member).execute(pool).await.unwrap();
}

#[tokio::test]
async fn docs_screen_view_scope() {
    isolated(async |pool, f| scope(pool, f, false).await).await;
}

async fn scope(pool: &PgPool, f: Fixture, retained: bool) {
    if retained {
        seed(pool, &f).await;
    } else {
        screen_seed(pool, &f).await;
    }
    database_copy::seed(pool, f.doc).await;
    let app = router(pool, &f.key);
    let doc = format!("/api/v1/docs/documents/{}", f.doc);
    let (mode, other_mode) = if retained {
        ("retained-view", "screen-view")
    } else {
        ("screen-view", "retained-view")
    };
    let path = format!("{doc}/{mode}");
    let get = async |path: &str| f.guest.request(&app, path, None).await;
    let untouched =
        async || {
            sqlx::query_as::<_,(i64,i64,i64,i64,chrono::DateTime<chrono::Utc>)>(
        "SELECT (SELECT COUNT(*) FROM docs_public_reading),(SELECT COUNT(*) FROM docs_visits),
          (SELECT COUNT(*) FROM docs_changes),(SELECT COUNT(*) FROM docs_threads),last_activity_at
          FROM sessions WHERE member_id=$1")
        .bind(f.guest.member).fetch_one(pool).await.unwrap()
        };
    assert_eq!(get(&doc).await.0, 404);
    // 원본을 여는 일반 요청과 달리 아래의 화면용 보기는 유휴 기한을 바꾸지 않는다.
    let before = untouched().await;
    assert_eq!(get(&format!("{doc}/outline")).await.0, 404);
    assert_eq!(get(&format!("{doc}/{other_mode}")).await.0, 404);
    let item = get("/api/v1/drive/shared-with-me?poll=true").await.1;
    assert_eq!(item["items"][0]["retainedView"], retained);
    assert_eq!(item["items"][0]["downloadAllowed"], false);
    let (status, body) = get(&path).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["text"],
        json!({"title":"겨울 전시 안내","lines":["첫눈이 내리는 날 전시를 엽니다.","오전 열 시부터 오후 여섯 시까지 관람하실 수 있습니다."]})
    );
    assert_eq!(body.as_object().unwrap().len(), 4);
    assert_eq!(body["remainingMs"].is_null(), !retained);
    let check = get(&format!("{path}?check=true")).await.1;
    assert!(check["text"].is_null());
    assert!(check["revision"] == body["revision"] && check["sessionId"] == body["sessionId"]);
    assert_eq!(before, untouched().await);
    assert_eq!(get("/api/v1/drive/shared-with-me?poll=true").await.1, item);
    let other = Client::new(pool, &f.key, Uuid::new_v4()).await;
    assert_eq!(other.request(&app, &path, None).await.0, 404);
    let second = Client::new(pool, &f.key, f.guest.member).await;
    let next = second.request(&app, &path, None).await.1;
    assert!(next["revision"] != body["revision"] && next["sessionId"] != body["sessionId"]);
    for sub in [
        "versions",
        "suggestions",
        "threads",
        "reading-link",
        "readership",
    ] {
        assert_eq!(get(&format!("{doc}/{sub}")).await.0, 404, "{sub}");
    }
    let change = json!({"blockId":f.a,"changeId":Uuid::new_v4(),"baseSeq":0,"text":"미승인"});
    assert_eq!(
        f.guest
            .request(&app, &format!("{doc}/changes"), Some(&change))
            .await
            .0,
        404
    );
    assert_eq!(
        get(&format!("{doc}/attachments/{}", Uuid::new_v4()))
            .await
            .0,
        404
    );
    for sub in ["download", "view"] {
        let code = get(&format!("/api/v1/drive/files/{}/{sub}", f.file))
            .await
            .0
            .as_u16();
        assert!([403, 404].contains(&code));
    }
    sqlx::query(
        "UPDATE member_file_shares SET role='view',download_allowed=false,updated_at=now()",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(get(&path).await.1["text"], body["text"]);
    sqlx::query("UPDATE docs_blocks SET body='' WHERE kind='paragraph'")
        .execute(pool)
        .await
        .unwrap();
    let (status, body) = get(&path).await;
    assert_eq!(status, 200);
    assert!(body["text"].is_null());
}

#[tokio::test]
async fn docs_retained_view_permissions() {
    isolated(permissions).await;
}
async fn permissions(pool: &PgPool, f: Fixture) {
    seed(pool, &f).await;
    let app = router(pool, &f.key);
    let path = format!("/api/v1/docs/documents/{}/retained-view", f.doc);
    let get = async || f.guest.request(&app, &path, None).await;
    let active = get().await.1;
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'folder','겨울')")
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
    for item in [folder, f.file] {
        sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(get().await.0, 404);
        sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(get().await.0, 200);
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get().await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    for member in [f.owner.member, f.guest.member] {
        sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
        assert!([401, 403, 404].contains(&get().await.0.as_u16()));
        sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE members SET withdrawn_at=NULL WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get().await.0, 404);
    let list = f
        .guest
        .request(&app, "/api/v1/drive/shared-with-me", None)
        .await
        .1;
    assert_eq!(list["items"][0]["retainedView"], false);
    assert_eq!(list["items"][0]["canEdit"], true);
    sqlx::query("UPDATE members SET withdrawn_at=now() WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    let fresh = get().await;
    assert_eq!(fresh.0, 200);
    assert!(fresh.1["revision"] != active["revision"]);
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get().await.0, 404);
    assert_eq!(
        f.guest
            .request(&app, &format!("{path}?check=true"), None)
            .await
            .0,
        404
    );
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(f.guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(get().await.0, 401);
}

#[tokio::test]
async fn docs_retained_view_seoul_midnight() {
    isolated(midnight).await;
}
async fn midnight(pool: &PgPool, f: Fixture) {
    use chrono::{DateTime, TimeDelta, Utc};
    struct Fixed(DateTime<Utc>);
    impl naru_core::application::ports::Clock for Fixed {
        fn now(&self) -> DateTime<Utc> {
            self.0
        }
    }
    seed(pool, &f).await;
    // 한국 12월 1일 23:59 탈퇴. 12월 31일 0시 만료.
    let end = "2026-12-30T15:00:00Z".parse::<DateTime<Utc>>().unwrap();
    sqlx::query("UPDATE members SET withdrawn_at='2026-12-01 23:59:00+09' WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET login_started_at=$1,last_activity_at=$1")
        .bind(end - TimeDelta::minutes(5))
        .execute(pool)
        .await
        .unwrap();
    for (now, allowed) in [(end - TimeDelta::milliseconds(1), true), (end, false)] {
        let app = router_with_clock(
            pool,
            &f.key,
            LocalObjectStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string())),
            None,
            Arc::new(Fixed(now)),
        );
        let list = f
            .guest
            .request(&app, "/api/v1/drive/shared-with-me", None)
            .await
            .1;
        assert_eq!(list["items"].as_array().unwrap().is_empty(), !allowed);
        let path = format!("/api/v1/docs/documents/{}/retained-view", f.doc);
        let (status, body) = f.guest.request(&app, &path, None).await;
        if allowed {
            assert_eq!(status, 200);
            assert_eq!(body["remainingMs"], 1);
        } else {
            assert_eq!(status, 404);
            assert!(body.get("text").is_none());
        }
    }
}

#[tokio::test]
async fn docs_screen_view_permissions() {
    isolated(screen_permissions).await;
}

async fn screen_permissions(pool: &PgPool, f: Fixture) {
    screen_seed(pool, &f).await;
    let app = router(pool, &f.key);
    let doc = format!("/api/v1/docs/documents/{}", f.doc);
    let path = format!("{doc}/screen-view");
    let view = async || f.guest.request(&app, &path, None).await;
    let check = async || {
        f.guest
            .request(&app, &format!("{path}?check=true"), None)
            .await
    };
    assert_eq!(f.owner.request(&app, &path, None).await.0, 404);
    let first = view().await.1;
    for (role, download) in [("view", true), ("edit", true)] {
        sqlx::query("UPDATE member_file_shares SET role=$1,download_allowed=$2,updated_at=now()")
            .bind(role)
            .bind(download)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(view().await.0, 404);
        assert_eq!(check().await.0, 404);
        for url in [&doc, &format!("{doc}/outline")] {
            assert_eq!(f.guest.request(&app, url, None).await.0, 200);
        }
    }
    sqlx::query(
        "UPDATE member_file_shares SET role='view',download_allowed=false,updated_at=now()",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(view().await.0, 200);
    assert!(check().await.1["revision"] != first["revision"]);
    for member in [f.owner.member, f.guest.member] {
        sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
        assert!([401, 403, 404].contains(&view().await.0.as_u16()));
        sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(check().await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'folder','겨울')")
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
    for item in [folder, f.file] {
        sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(view().await.0, 404);
        sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
            .bind(item)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(view().await.0, 200);
    }
    sqlx::query("UPDATE members SET withdrawn_at=now() WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(view().await.0, 404);
    assert_eq!(check().await.0, 404);
    assert_eq!(
        f.guest
            .request(&app, &format!("{doc}/retained-view"), None)
            .await
            .0,
        200
    );
    sqlx::query("UPDATE members SET withdrawn_at=NULL WHERE id=$1")
        .bind(f.owner.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(view().await.0, 200);
    sqlx::query("DELETE FROM member_file_shares")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(view().await.0, 404);
    assert_eq!(check().await.0, 404);
}
