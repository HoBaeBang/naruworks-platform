use super::*;

#[tokio::test]
async fn docs_review_access() {
    isolated_at(Some(20261216000014), verify).await;
}

async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        file,
        key,
        a,
        ..
    } = fixture;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    run_migrations(pool).await.unwrap();
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let drive = format!("/api/v1/drive/files/{file}");
    let list = format!("{drive}/shares");
    let grant = format!("{list}/{}", guest.member);
    let view = |comment: bool, suggestion: bool| json!({"role":"view","downloadAllowed":true,"commentAllowed":comment,"suggestionAllowed":suggestion});
    let save = async |body: Value| owner.send(&app, "PUT", &grant, Some(&body)).await;
    let current = async || owner.request(&app, &list, None).await.1["items"][0].clone();
    let check = async |comment: bool, suggestion: bool| {
        let share = current().await;
        assert_eq!(share["commentAllowed"], comment);
        assert_eq!(share["suggestionAllowed"], suggestion);
        for target in [&path, &format!("{path}?afterSeq=0")] {
            let (status, data) = guest.request(&app, target, None).await;
            assert_eq!(status, 200);
            assert_eq!(data["canComment"], comment);
            assert_eq!(data["canSuggest"], suggestion);
            assert_eq!(data["canEdit"], false);
            assert_eq!(data["canManagePages"], false);
            assert_eq!(data["headSeq"], 0);
        }
    };
    let visible = async |flag: bool| {
        sqlx::query("UPDATE services SET visible=$1 WHERE slug='naru-docs'")
            .bind(flag)
            .execute(pool)
            .await
            .unwrap();
    };
    visible(false).await;
    assert_eq!(save(view(true, false)).await.0, 422);
    visible(true).await;
    check(false, false).await;
    for bad in [
        json!({"role":"view","commentAllowed":true}),
        json!({"role":"view","downloadAllowed":false,"suggestionAllowed":true}),
        json!({"role":"edit","commentAllowed":true}),
    ] {
        assert_eq!(save(bad).await.0, 422);
    }
    assert_eq!(
        guest
            .send(
                &app,
                "PUT",
                &format!("{list}/{}", owner.member),
                Some(&view(true, true))
            )
            .await
            .0,
        404
    );
    let link = Request::put(format!("{drive}/link"))
        .header(header::COOKIE, &owner.cookie)
        .header("x-csrf-token", &owner.csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"enabled":true,"downloadAllowed":true,"commentAllowed":true}).to_string(),
        ))
        .unwrap();
    assert_eq!(app.clone().oneshot(link).await.unwrap().status(), 422);
    let ordinary = Uuid::new_v4();
    sqlx::query("INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'file','일반')")
        .bind(ordinary)
        .bind(owner.member)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO drive_files(item_id,mime_type) VALUES ($1,'text/plain')")
        .bind(ordinary)
        .execute(pool)
        .await
        .unwrap();
    let other = format!("/api/v1/drive/files/{ordinary}/shares/{}", guest.member);
    assert_eq!(
        owner
            .send(&app, "PUT", &other, Some(&view(false, true)))
            .await
            .0,
        422
    );
    assert_eq!(
        owner
            .send(&app, "PUT", &other, Some(&json!({"role":"view"})))
            .await
            .0,
        200
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = app.clone();
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let mut ws = guest
        .socket(&addr, &path, &format!("http://{addr}"))
        .await
        .unwrap();
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":0})));
    for (comment, suggestion) in [(true, false), (false, true), (true, true)] {
        let (status, saved) = save(view(comment, suggestion)).await;
        assert_eq!(status, 200);
        assert_eq!(saved["commentAllowed"], comment);
        assert_eq!(saved["suggestionAllowed"], suggestion);
        assert_eq!(event(&mut ws).await, Some(json!({"headSeq":0})));
        check(comment, suggestion).await;
    }
    let write = json!({"blockId":a,"changeId":Uuid::new_v4(),"baseSeq":0,"text":"편집 금지"});
    assert_eq!(
        guest
            .request(&app, &format!("{path}/changes"), Some(&write))
            .await
            .0,
        403
    );
    assert_eq!(
        save(json!({"role":"view","downloadAllowed":true})).await.0,
        200
    );
    assert_eq!(event(&mut ws).await, Some(json!({"headSeq":0})));
    check(false, false).await;
    assert_eq!(save(json!({"role":"view"})).await.0, 200);
    assert_eq!(event(&mut ws).await, None);
    handle.abort();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    assert_eq!(current().await["downloadAllowed"], false);
    assert_eq!(save(view(true, true)).await.0, 200);
    let remove = Request::delete(&grant)
        .header(header::COOKIE, &owner.cookie)
        .header("x-csrf-token", &owner.csrf)
        .body(Body::empty())
        .unwrap();
    assert!(
        app.clone()
            .oneshot(remove)
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    assert_eq!(
        save(json!({"role":"view","downloadAllowed":true})).await.0,
        200
    );
    check(false, false).await;
    assert_eq!(save(view(true, true)).await.0, 200);
    visible(false).await;
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    visible(true).await;
    for member in [owner.member, guest.member] {
        sqlx::query("UPDATE members SET suspended=true WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
        assert!(!guest.request(&app, &path, None).await.0.is_success());
        sqlx::query("UPDATE members SET suspended=false WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE members SET withdrawn_at=now() WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
        assert!(!guest.request(&app, &path, None).await.0.is_success());
        sqlx::query("UPDATE members SET withdrawn_at=NULL WHERE id=$1")
            .bind(member)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    assert_eq!(save(view(true, false)).await.0, 404);
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    check(true, true).await;
    let [_, db, row, child, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT p.document_id,p.source_id,p.id,p.kind,$1,'hidden',1 FROM docs_properties p
        JOIN docs_databases d ON d.id=p.source_id WHERE d.page_id=$2 AND p.name='장소'")
        .bind(guest.member).bind(db).execute(pool).await.unwrap();
    let read = async |id: Uuid| {
        guest
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await
    };
    let (status, table) = read(db).await;
    assert_eq!(status, 200);
    assert!(!table.to_string().contains("본관"));
    assert_eq!(read(row).await.1["canComment"], true);
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$1,'readOnly',1 FROM docs_rows WHERE page_id=$2",
    )
    .bind(guest.member)
    .bind(row)
    .execute(pool)
    .await
    .unwrap();
    for id in [row, child] {
        let (status, page) = read(id).await;
        assert_eq!(status, 200);
        assert_eq!(page["canComment"], false);
        assert_eq!(page["canSuggest"], false);
    }
    sqlx::query("UPDATE docs_row_limits SET mode='hidden'")
        .execute(pool)
        .await
        .unwrap();
    for id in [row, child] {
        assert_eq!(read(id).await.0, 404);
    }
    assert!(!read(db).await.1.to_string().contains("개막"));
    sqlx::query("DELETE FROM sessions WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 401);
}
