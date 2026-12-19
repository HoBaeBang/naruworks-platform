use super::super::*;

const SEARCH: &str = "/api/v1/docs/search";

#[tokio::test]
async fn docs_search_permissions_and_backlinks() {
    isolated(verify_search).await;
}

async fn verify_search(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        key,
        file,
        ..
    } = fixture;
    let app = router(pool, &key);
    let body = json!({"scope":"body","query":"  Winter_100%  "});
    assert_eq!(owner.request(&app, SEARCH, Some(&body)).await.0, 404);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let (status, guide) = owner
        .request(
            &app,
            "/api/v1/docs/getting-started",
            Some(&json!({"copyId":Uuid::new_v4()})),
        )
        .await;
    assert_eq!(status, 200);
    let guide: Uuid = serde_json::from_value(guide["documentId"].clone()).unwrap();
    let row: Uuid =
        sqlx::query_scalar("SELECT page_id FROM docs_rows WHERE document_id=$1 LIMIT 1")
            .bind(guide)
            .fetch_one(pool)
            .await
            .unwrap();
    let page: Uuid = sqlx::query_scalar("INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES($1,gen_random_uuid(),$2,99,'출처 페이지') RETURNING id")
        .bind(guide).bind(row).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,page_id,id,position,body,marks) VALUES($1,$2,gen_random_uuid(),0,'문서 winter_100%',$3)")
        .bind(guide).bind(page).bind(json!([{"start":0,"end":2,"kind":"page","value":doc}])).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,page_id,id,position,kind,body,cells)
        VALUES($1,$2,gen_random_uuid(),1,'table','',$3)",
    )
    .bind(guide)
    .bind(page)
    .bind(json!([["셀 검색", "검토"]]))
    .execute(pool)
    .await
    .unwrap();
    let cell = json!({"scope":"all","query":"셀 검색"});
    let links = json!({"scope":"backlinks","query":"","documentId":doc});
    let title = json!({"scope":"title","query":"출처","kind":"page"});
    let search = async |client: &Client, request: &Value| {
        let (status, response) = client.request(&app, SEARCH, Some(request)).await;
        assert_eq!(status, 200);
        assert_eq!(response["more"], false);
        response["items"].clone()
    };
    let source = search(&owner, &body).await;
    assert_eq!(source.as_array().unwrap().len(), 1);
    assert_eq!(source[0]["pageId"], json!(page));
    assert_eq!(source[0]["kind"], "page");
    assert!(!source.to_string().contains("winter"));
    assert_eq!(search(&owner, &links).await, source);
    assert_eq!(search(&owner, &title).await, source);
    assert_eq!(
        search(
            &owner,
            &json!({"scope":"body","query":"winter_100%","documentId":doc})
        )
        .await,
        json!([])
    );
    assert_eq!(
        search(
            &owner,
            &json!({"scope":"body","query":"winter_100%","kind":"row"})
        )
        .await,
        json!([])
    );
    for req in [
        json!({"scope":"body","query":" "}),
        json!({"scope":"backlinks","query":""}),
        json!({"scope":"all","query":"가".repeat(201)}),
    ] {
        assert_eq!(owner.request(&app, SEARCH, Some(&req)).await.0, 422);
    }
    assert_eq!(guest.request(&app, SEARCH, Some(&links)).await.0, 404);
    assert_eq!(search(&guest, &body).await, json!([]));
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        SELECT file_id,$1,'view',file_id=$2 FROM docs_documents WHERE id IN ($3,$4)",
    )
    .bind(guest.member)
    .bind(file)
    .bind(doc)
    .bind(guide)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(search(&guest, &links).await, json!([]));
    sqlx::query("UPDATE member_file_shares SET download_allowed=true WHERE grantee_member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    for req in [&body, &title, &links, &cell] {
        assert_eq!(search(&guest, req).await, source);
    }
    // 속성명과 셀 값은 열람 가능한 경우에도 페이지 본문이 아니다.
    sqlx::query(
        "UPDATE docs_property_values SET value=to_jsonb('1673509'::text)
        WHERE document_id=$1 AND kind='number'",
    )
    .bind(guide)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,kind,$2,'hidden',1 FROM docs_properties WHERE document_id=$1 AND kind='number'")
        .bind(guide).bind(guest.member).execute(pool).await.unwrap();
    for client in [&owner, &guest] {
        assert_eq!(
            search(client, &json!({"scope":"all","query":"1673509"})).await,
            json!([])
        );
    }
    sqlx::query(
        "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
        SELECT document_id,source_id,id,$2,'hidden',1 FROM docs_rows WHERE page_id=$1",
    )
    .bind(row)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    for req in [&body, &title, &links, &cell] {
        assert_eq!(search(&guest, req).await, json!([]));
        assert_eq!(search(&owner, req).await, source);
    }
    sqlx::query("UPDATE docs_row_limits SET mode='readOnly' WHERE member_id=$1")
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&guest, &links).await, source);
    sqlx::query("UPDATE docs_pages SET state='archived' WHERE id=$1")
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&owner, &links).await, json!([]));
    assert_eq!(search(&guest, &body).await, json!([]));
    sqlx::query("UPDATE docs_pages SET state='active' WHERE id=$1")
        .bind(row)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM member_file_shares WHERE file_id<>$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&guest, &links).await, json!([]));
    assert_eq!(search(&guest, &title).await, json!([]));
    let visits: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_visits WHERE member_id=$1")
        .bind(guest.member)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(visits, 0);
    sqlx::query(
        "INSERT INTO docs_pages(document_id,id,position,title)
        SELECT $1,gen_random_uuid(),n,'결과 상한' FROM generate_series(1,51) AS n",
    )
    .bind(doc)
    .execute(pool)
    .await
    .unwrap();
    let request = json!({"scope":"title","query":"결과 상한"});
    let (_, results) = guest.request(&app, SEARCH, Some(&request)).await;
    assert_eq!(results["items"].as_array().unwrap().len(), 50);
    assert_eq!(results["more"], true);
    sqlx::query("UPDATE drive_items SET trashed_at=now() WHERE id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(search(&guest, &request).await, json!([]));
    assert_eq!(owner.request(&app, SEARCH, Some(&links)).await.0, 404);
}
