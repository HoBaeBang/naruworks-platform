use super::*;

#[tokio::test]
async fn docs_access_requests() {
    isolated_at(Some(20261217000001), verify).await;
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        file,
        doc,
        key,
        ..
    } = fixture;
    run_migrations(pool).await.unwrap();
    let app = router(pool, &key);
    let root = format!("/api/v1/docs/documents/{doc}");
    let mine = format!("{root}/access-request");
    let inbox = format!("{mine}s");
    let grant = format!("/api/v1/drive/files/{file}/shares/{}", guest.member);
    let unavailable = format!("/api/v1/docs/documents/{}/access-request", Uuid::new_v4());
    let request = async |kind: &str, previous: Value| {
        guest
            .request(
                &app,
                &mine,
                Some(&json!({"kind":kind,"previousId":previous})),
            )
            .await
    };
    let decide = async |id: &str, kind: &str, approve: bool, download: bool| {
        owner
            .send(
                &app,
                "PUT",
                &format!("{inbox}/{id}"),
                Some(&json!({"kind":kind,"approve":approve,"downloadAllowed":download})),
            )
            .await
            .0
    };
    let status = async || guest.request(&app, &mine, None).await.1["request"].clone();
    let submit = async |kind: &str| {
        let prev = status().await["id"].clone();
        let (code, row) = request(kind, prev).await;
        assert_eq!(code, 200);
        assert_eq!(row["request"]["state"], "pending");
        row["request"]["id"].as_str().unwrap().to_string()
    };
    let cancel = async |id: &str| {
        guest
            .send(&app, "DELETE", &format!("{mine}/{id}"), Some(&json!({})))
            .await
            .0
    };
    let visible = async |enabled: bool| {
        sqlx::query("UPDATE services SET visible=$1 WHERE slug='naru-docs'")
            .bind(enabled)
            .execute(pool)
            .await
            .unwrap();
    };
    visible(true).await;
    assert_eq!(guest.request(&app, &root, None).await.0, 404);
    assert_eq!(guest.request(&app, &inbox, None).await.0, 404);
    assert_eq!(request("edit", Value::Null).await.0, 404);
    assert_eq!(request("other", Value::Null).await.0, 422);
    let anonymous = Request::get(&mine).body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(anonymous).await.unwrap().status(), 401);
    let unverified = Request::post(&mine)
        .header(header::COOKIE, &guest.cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"kind":"view"}).to_string()))
        .unwrap();
    assert_eq!(app.clone().oneshot(unverified).await.unwrap().status(), 403);
    let invalid = Request::post(&mine)
        .header(header::COOKIE, &guest.cookie)
        .header("x-csrf-token", &guest.csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"kind":"view","message":"자유 입력 불가"}).to_string(),
        ))
        .unwrap();
    assert_eq!(app.clone().oneshot(invalid).await.unwrap().status(), 422);
    let (one, two) = tokio::join!(request("view", Value::Null), request("view", Value::Null));
    assert_eq!(request("edit", Value::Null).await.0, 409);
    assert_eq!(one.0, 200);
    assert_eq!(two.0, 200);
    assert!(one.1 == two.1);
    let mut original = one.1;
    let first = original["request"]["id"].as_str().unwrap().to_string();
    original["request"]["id"] = Value::Null;
    assert!(original["request"]["expiresAt"].is_number());
    original["request"]
        .as_object_mut()
        .unwrap()
        .remove("expiresAt");
    let (code, mut opaque) = guest
        .request(&app, &unavailable, Some(&json!({"kind":"view"})))
        .await;
    assert_eq!(code, 200);
    opaque["request"]["id"] = Value::Null;
    opaque["request"]
        .as_object_mut()
        .unwrap()
        .remove("expiresAt");
    assert!(original == opaque);
    assert_eq!(original.as_object().unwrap().len(), 2);
    assert_eq!(
        original["request"],
        json!({"kind":"view","id":null,"state":"pending"})
    );
    assert!(owner.request(&app, &mine, None).await.1["request"].is_null());
    sqlx::query("UPDATE members SET google_name='@' WHERE id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    let mut list = owner.request(&app, &inbox, None).await.1;
    list["requests"][0]
        .as_object_mut()
        .unwrap()
        .remove("expiresAt");
    assert!(list["requests"] == json!([{"id":first,"name":"회원","kind":"view"}]));
    assert_eq!(
        guest
            .send(
                &app,
                "PUT",
                &format!("{inbox}/{first}"),
                Some(&json!({"kind":"view","approve":true,"downloadAllowed":true}))
            )
            .await
            .0,
        404
    );
    assert_eq!(decide(&first, "view", true, false).await, 422);
    assert_eq!(decide(&first, "edit", true, true).await, 409);
    assert_eq!(decide(&first, "view", false, false).await, 200);
    assert_eq!(
        request("view", Value::Null).await.1["request"]["state"],
        "declined"
    );
    assert_eq!(guest.request(&app, &root, None).await.0, 404);
    let id = submit("view").await;
    assert_ne!(first, id);
    assert_eq!(decide(&first, "view", true, true).await, 409);
    let pair = tokio::join!(
        decide(&id, "view", true, true),
        decide(&id, "view", true, true)
    );
    assert!(
        pair == (StatusCode::OK, StatusCode::CONFLICT)
            || pair == (StatusCode::CONFLICT, StatusCode::OK)
    );
    assert_eq!(status().await["state"], "approved");
    assert_eq!(cancel(&id).await, 409);
    let snapshot = async || guest.request(&app, &root, None).await.1;
    assert_eq!(snapshot().await["canEdit"], false);
    for kind in ["comment", "suggestion"] {
        let id = submit(kind).await;
        assert_eq!(decide(&id, kind, true, true).await, 200);
        assert_eq!(snapshot().await["canComment"], true);
        assert_eq!(snapshot().await["canSuggest"], kind == "suggestion");
        assert_eq!(snapshot().await["canEdit"], false);
        assert_eq!(request(kind, json!(id)).await.0, 404);
    }
    let id = submit("edit").await;
    let revoke = async || {
        app.clone()
            .oneshot(
                Request::delete(&grant)
                    .header(header::COOKIE, &owner.cookie)
                    .header("x-csrf-token", &owner.csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    };
    let direct = async |allow: bool| {
        owner
            .send(
                &app,
                "PUT",
                &grant,
                Some(&json!({"role":"view","downloadAllowed":allow})),
            )
            .await
            .0
    };
    assert_eq!(revoke().await, 204);
    assert_eq!(guest.request(&app, &root, None).await.0, 404);
    assert_eq!(direct(true).await, 200);
    assert_eq!(decide(&id, "edit", true, true).await, 409);
    assert_eq!(cancel(&id).await, 200);
    assert_eq!(cancel(&id).await, 409);
    let id = submit("edit").await;
    visible(false).await;
    assert_eq!(guest.request(&app, &mine, None).await.0, 404);
    assert_eq!(decide(&id, "edit", true, true).await, 404);
    visible(true).await;
    sqlx::query("UPDATE docs_access_requests SET requested_at=now()-interval '8 days' WHERE id=$1")
        .bind(Uuid::parse_str(&id).unwrap())
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(decide(&id, "edit", true, true).await, 409);
    assert!(status().await.is_null());
    for (query, undo, target) in [
        (
            "UPDATE members SET suspended=true WHERE id=$1",
            "UPDATE members SET suspended=false WHERE id=$1",
            guest.member,
        ),
        (
            "UPDATE members SET withdrawn_at=now() WHERE id=$1",
            "UPDATE members SET withdrawn_at=NULL WHERE id=$1",
            owner.member,
        ),
        (
            "UPDATE drive_items SET trashed_at=now() WHERE id=$1",
            "UPDATE drive_items SET trashed_at=NULL WHERE id=$1",
            file,
        ),
    ] {
        let id = submit("edit").await;
        for stmt in [query, undo] {
            sqlx::query(stmt).bind(target).execute(pool).await.unwrap();
        }
        assert_eq!(decide(&id, "edit", true, true).await, 409);
        assert_eq!(cancel(&id).await, 200);
    }
    assert_eq!(direct(false).await, 200);
    assert_eq!(request("comment", Value::Null).await.0, 404);
    let id = submit("view").await;
    assert_eq!(decide(&id, "view", true, true).await, 200);
    // 행·열 제한을 받은 상태에서 편집 승인이 나도 숨긴 내용은 열리지 않는다.
    let [_, db, row, child, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT p.document_id,p.source_id,p.id,p.kind,$1,'hidden',1 FROM docs_properties p
        JOIN docs_databases d ON d.id=p.source_id WHERE d.page_id=$2 AND p.name='장소'")
        .bind(guest.member).bind(db).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,'hidden',1 FROM docs_rows WHERE page_id=$2",
    )
    .bind(guest.member)
    .bind(row)
    .execute(pool)
    .await
    .unwrap();
    let id = submit("edit").await;
    assert_eq!(decide(&id, "edit", true, true).await, 200);
    for page in [row, child] {
        assert_eq!(
            guest
                .request(&app, &format!("{root}?pageId={page}"), None)
                .await
                .0,
            404
        );
    }
    let (code, table) = guest
        .request(&app, &format!("{root}?pageId={db}"), None)
        .await;
    assert_eq!(code, 200);
    assert!(!table.to_string().contains("장소"));
    assert!(!table.to_string().contains("개막"));
    assert_eq!(snapshot().await["canEdit"], true);
    assert_eq!(request("suggestion", json!(id)).await.0, 404);
    assert_eq!(revoke().await, 204);
    assert!(status().await.is_null());
    // 같은 신청자의 서로 다른 주소 동시 접수와 한도에서의 재전송.
    sqlx::query("DELETE FROM docs_access_requests WHERE requester=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_access_requests(requester,address_id,kind) SELECT $1, gen_random_uuid(),'view' FROM generate_series(1,49)").bind(guest.member).execute(pool).await.unwrap();
    let view = json!({"kind":"view"});
    let (a, b) = tokio::join!(
        guest.request(&app, &mine, Some(&view)),
        guest.request(&app, &unavailable, Some(&view))
    );
    let (ok, full, retry) = if a.0 == 200 {
        (a, b, &mine)
    } else {
        (b, a, &unavailable)
    };
    assert_eq!(ok.0, 200);
    assert_eq!(full.0, 422);
    assert!(guest.request(&app, retry, Some(&view)).await.1 == ok.1);
    sqlx::query(
        "UPDATE docs_access_requests SET requested_at=now()-interval '8 days' WHERE requester=$1",
    )
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(request("view", Value::Null).await.0, 200);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM docs_access_requests WHERE requester=$1"
        )
        .bind(guest.member)
        .fetch_one(pool)
        .await
        .unwrap(),
        1
    );
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &mine, None).await.0, 401);
}
