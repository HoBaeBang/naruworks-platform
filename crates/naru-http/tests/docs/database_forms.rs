use super::*;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        ..
    } = fixture;
    let app = router(pool, &key);
    let [parent, db, row_page, inner, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let source: Uuid = sqlx::query_scalar(
        "UPDATE docs_databases SET structure_locked=false WHERE page_id=$1 RETURNING id",
    )
    .bind(db)
    .fetch_one(pool)
    .await
    .unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let settings = format!("{path}/forms/{source}");
    let mut questions = Vec::new();
    let mut ids = Vec::new();
    for kind in ["title", "text", "number", "checkbox", "date", "select"] {
        let id: Uuid = if matches!(kind, "date" | "select") {
            sqlx::query_scalar("INSERT INTO docs_properties(document_id,source_id,kind,name) VALUES($1,$2,$3,$3) RETURNING id")
            .bind(doc).bind(source).bind(kind).fetch_one(pool).await.unwrap()
        } else {
            sqlx::query_scalar("SELECT id FROM docs_properties WHERE source_id=$1 AND kind=$2 AND name IS DISTINCT FROM '비고'").bind(source).bind(kind).fetch_one(pool).await.unwrap()
        };
        ids.push(id);
        let options = if kind == "select" {
            let choice:Uuid=sqlx::query_scalar("INSERT INTO docs_property_options(id,document_id,source_id,property_id,kind,name,position) VALUES(gen_random_uuid(),$1,$2,$3,'select','오전',0) RETURNING id")
            .bind(doc).bind(source).bind(id).fetch_one(pool).await.unwrap();
            json!([{"id":choice,"name":"오전"}])
        } else {
            json!([])
        };
        questions.push(json!({"id":id,"kind":kind,"label":kind,"required":true,"options":options}));
    }
    let mut config = json!({"publish":true,"definition":{"title":"행사 신청","description":"참가자용","questions":questions}});
    let save = async |body: &Value| owner.send(&app, "PUT", &settings, Some(body)).await;
    assert_eq!(guest.request(&app, &settings, None).await.0, 404);
    assert_eq!(
        guest.send(&app, "PUT", &settings, Some(&config)).await.0,
        404
    );
    let mut malformed = config.clone();
    malformed["definition"]["questions"][0]["required"] = json!(false);
    assert_eq!(save(&malformed).await.0, 422);
    let (status, posted) = save(&config).await;
    assert_eq!(status, 200);
    assert_eq!(save(&config).await.0, 409);
    config["version"] = posted["version"].clone();
    let form = format!(
        "/api/v1/docs/forms/{}",
        posted["publication"].as_str().unwrap()
    );
    let (status, prompt) = guest.request(&app, &form, None).await;
    assert_eq!(status, 200);
    for id in [doc, file, db, source].iter().chain(ids.iter()) {
        assert!(!prompt.to_string().contains(&id.to_string()));
    }
    for private in ["비고", "개막", "장소", "별관", "본관", "publication"] {
        assert!(!prompt.to_string().contains(private));
    }
    let mut request = json!({"requestId":Uuid::new_v4(),"version":prompt["version"],"answers":["새 응답","남관","9007199254740993.0010",true,"2028-02-29",[0]]});
    let submit = async |body: &Value| guest.request(&app, &form, Some(body)).await;
    let csrf = Request::post(&form)
        .header(header::COOKIE, &guest.cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(request.to_string()))
        .unwrap();
    assert_eq!(app.clone().oneshot(csrf).await.unwrap().status(), 403);
    assert_eq!(
        app.clone()
            .oneshot(Request::get(&form).body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        401
    );
    let row_count = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_rows WHERE source_id=$1")
            .bind(source)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    for (i, value) in [
        (0, json!(" ")),
        (1, Value::Null),
        (2, json!("1e8")),
        (3, json!(false)),
        (4, json!("2027-02-29")),
        (5, json!([1])),
        (6, json!("숨긴 값")),
    ] {
        let mut bad = request.clone();
        if i == 6 {
            bad["answers"].as_array_mut().unwrap().push(value)
        } else {
            bad["answers"][i] = value;
        }
        assert_eq!(submit(&bad).await.0, 422);
    }
    assert_eq!(row_count().await, 2);
    let (first, retry) = tokio::join!(submit(&request), submit(&request));
    for response in [first, retry] {
        assert_eq!(response.0, 200);
        assert_eq!(response.1, json!({"submitted":true}));
    }
    assert_eq!(row_count().await, 3);
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    let actor:Uuid=sqlx::query_scalar("SELECT c.actor_id FROM docs_rows r JOIN docs_changes c ON c.document_id=r.document_id AND c.seq=r.created_seq AND c.seq=r.edited_seq WHERE r.source_id=$1 AND c.block_operation NOT LIKE '%새 응답%'").bind(source).fetch_one(pool).await.unwrap();
    assert_eq!(actor, guest.member);
    let data = owner
        .request(&app, &format!("{path}?pageId={db}"), None)
        .await
        .1;
    let row = data["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "새 응답")
        .unwrap();
    for (i, value) in [
        (1, json!("남관")),
        (2, json!("9007199254740993.0010")),
        (3, json!(true)),
        (4, json!("2028-02-29")),
    ] {
        assert_eq!(row["values"][ids[i].to_string()], value);
    }
    request["answers"][0] = json!("다른 응답");
    assert_eq!(submit(&request).await.0, 409);
    request["requestId"] = json!(Uuid::new_v4());
    let mut distinct = request.clone();
    distinct["requestId"] = json!(Uuid::new_v4());
    let (first, second) = tokio::join!(submit(&request), submit(&distinct));
    assert_eq!((first.0.as_u16(), second.0.as_u16()), (200, 200));
    assert_eq!(row_count().await, 5);
    let version = save(&config).await.1["version"].clone();
    assert_eq!(submit(&request).await.0, 409);
    request["version"] = version.clone();
    request["requestId"] = json!(Uuid::new_v4());
    let denied = async || {
        assert_eq!(guest.request(&app, &form, None).await.0, 404);
        assert_eq!(submit(&request).await.0, 404);
        assert_eq!(row_count().await, 5);
    };
    for (table, id, field, blocked, restore) in [
        ("docs_pages", parent, "state", "'locked'", "'active'"),
        ("docs_pages", db, "state", "'archived'", "'active'"),
        ("docs_pages", db, "state", "'trashed'", "'active'"),
        ("members", owner.member, "suspended", "true", "false"),
        (
            "docs_databases",
            source,
            "structure_locked",
            "true",
            "false",
        ),
        ("members", owner.member, "withdrawn_at", "now()", "null"),
        ("drive_items", file, "trashed_at", "now()", "null"),
    ] {
        let set = async |value: &str| {
            sqlx::query(&format!("UPDATE {table} SET {field}={value} WHERE id=$1"))
                .bind(id)
                .execute(pool)
                .await
                .unwrap()
        };
        set(blocked).await;
        denied().await;
        set(restore).await;
    }
    sqlx::query("UPDATE services SET visible=false WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    denied().await;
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
    assert_eq!(guest.request(&app, &settings, None).await.0, 404);
    // 상위 행을 볼 수 없는 회원에게 중첩한 원본의 질문도 보내지 않는다.
    let (nested,question):(Uuid,Uuid)=sqlx::query_as(
        "SELECT d.id,p.id FROM docs_databases d JOIN docs_properties p
            ON p.document_id=d.document_id AND p.source_id=d.id WHERE d.page_id=$1 AND p.kind='title'"
    ).bind(inner).fetch_one(pool).await.unwrap();
    let mut inner_config = config.clone();
    inner_config["version"] = Value::Null;
    inner_config["definition"]["questions"] =
        json!([{"id":question,"kind":"title","required":true,"label":"제목","options":[]}]);
    let (status, inner_posted) = owner
        .send(
            &app,
            "PUT",
            &format!("{path}/forms/{nested}"),
            Some(&inner_config),
        )
        .await;
    assert_eq!(status, 200);
    let inner_form = format!(
        "/api/v1/docs/forms/{}",
        inner_posted["publication"].as_str().unwrap()
    );
    assert_eq!(guest.request(&app, &inner_form, None).await.0, 200);
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
       SELECT document_id,source_id,id,$1,'hidden',1 FROM docs_rows WHERE page_id=$2",
    )
    .bind(guest.member)
    .bind(row_page)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(guest.request(&app, &inner_form, None).await.0, 404);
    assert_eq!(
        guest
            .request(
                &app,
                &inner_form,
                Some(&json!({
                    "version":inner_posted["version"],"requestId":Uuid::new_v4(),"answers":["제출"]
                }))
            )
            .await
            .0,
        404
    );
    assert_eq!(guest.request(&app, &form, None).await.0, 200);
    sqlx::query("INSERT INTO docs_column_limits(kind,document_id,source_id,property_id,member_id,mode,changed_seq) VALUES ('text',$1,$2,$3,$4,'hidden',1)").bind(doc).bind(source).bind(ids[1]).bind(guest.member).execute(pool).await.unwrap();
    denied().await;
    sqlx::query("DELETE FROM docs_column_limits")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE docs_property_options SET name='새 항목'")
        .execute(pool)
        .await
        .unwrap();
    denied().await;
    sqlx::query("UPDATE docs_property_options SET name='오전'")
        .execute(pool)
        .await
        .unwrap();
    let (status, stopped) = save(&json!({"publish":false,"version":version})).await;
    assert_eq!(status, 200);
    denied().await;
    config["version"] = stopped["version"].clone();
    assert_eq!(save(&config).await.0, 200);
    denied().await;
}
