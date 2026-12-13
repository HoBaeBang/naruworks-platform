use super::*;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        a,
        b,
        file,
        key,
        ..
    } = fixture;
    let c = Uuid::new_v4();
    let d = Uuid::new_v4();
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body,kind) VALUES ($1,$2,2,'회의','quote'),($1,$3,3,'기한','bullet')")
        .bind(doc).bind(c).bind(d).execute(pool).await.unwrap();
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}/blocks");
    let batch = |base: i64, ids: Vec<Uuid>, command: &str| {
        json!({"changeId":Uuid::new_v4(),"baseSeq":base,
        "blockId":ids.first().unwrap_or(&a),"operation":{"action":"batch","ids":ids,"command":command}})
    };
    let send = async |req: Value, expected: u16| {
        let (status, reply) = owner.request(&app, &path, Some(&req)).await;
        assert_eq!(status.as_u16(), expected);
        reply
    };
    let order = async || {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM docs_blocks WHERE document_id=$1 ORDER BY position",
        )
        .bind(doc)
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let up = batch(0, vec![b, d], "up");
    assert_eq!(guest.request(&app, &path, Some(&up)).await.0, 403);
    for ids in [
        vec![],
        vec![c, b],
        vec![b, b],
        vec![a, Uuid::new_v4()],
        vec![a, b, c, d],
    ] {
        send(batch(0, ids, "delete"), 422).await;
    }
    send(batch(0, vec![a, b], "up"), 422).await;
    send(batch(0, vec![b, d], "down"), 422).await;
    assert_eq!(order().await, vec![a, b, c, d]);
    assert_eq!(send(up, 200).await["seq"], 1);
    assert_eq!(order().await, vec![b, a, d, c]);
    send(batch(0, vec![b, d], "delete"), 409).await;
    send(batch(1, vec![b, d], "down"), 200).await;
    assert_eq!(order().await, vec![a, b, c, d]);
    let copy = batch(2, vec![b, c], "duplicate");
    let (first, retry) = tokio::join!(send(copy.clone(), 200), send(copy.clone(), 200));
    assert_eq!(first, retry);
    assert_eq!(first["seq"], 3);
    let mut reused = copy;
    reused["operation"]["ids"] = json!([b, d]);
    send(reused, 409).await;
    let list = order().await;
    assert_eq!(list.len(), 6);
    assert_eq!(&list[..3], &[a, b, c]);
    assert_eq!(list[5], d);
    let snapshot = guest
        .request(
            &app,
            &format!("/api/v1/docs/documents/{doc}?afterSeq=2"),
            None,
        )
        .await
        .1;
    assert_eq!(snapshot["fullSnapshot"], true);
    assert_eq!(snapshot["blocks"][4]["kind"], "quote");
    assert_eq!(snapshot["blocks"][4]["text"], "회의");
    let delete = batch(3, vec![a, c, list[3], list[4]], "delete");
    assert_eq!(send(delete.clone(), 200).await["seq"], 4);
    assert_eq!(send(delete, 200).await["seq"], 4);
    assert_eq!(order().await, vec![b, d]);
    let positions = sqlx::query_scalar::<_, i32>(
        "SELECT position FROM docs_blocks WHERE document_id=$1 ORDER BY position",
    )
    .bind(doc)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(positions, vec![0, 1]);
}
