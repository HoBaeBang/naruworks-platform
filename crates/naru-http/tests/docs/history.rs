use super::*;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        file,
        a,
        b,
        key,
        ..
    } = fixture;
    let app = router(pool, &key);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async || owner.request(&app, &path, None).await.1;
    let request = |base: i64, id: Uuid, operation: Value| json!({"blockId":id,"baseSeq":base,"operation":operation,"changeId":Uuid::new_v4()});
    let run = async |req: Value, status: u16| {
        let (code, body) = owner.request(&app, &ops, Some(&req)).await;
        assert_eq!(code.as_u16(), status);
        body
    };
    let write = async |client: &Client, seq: i64, text: &str| {
        let req = json!({"changeId":Uuid::new_v4(),"baseSeq":seq,"blockId":a,"text":text});
        assert_eq!(
            client
                .request(&app, &format!("{path}/changes"), Some(&req))
                .await
                .0,
            200
        );
    };
    let undo = |base, id, seq: i64| request(base, id, json!({"action":"undo","targetSeq":seq}));
    let redo = |base, id, seq: i64| request(base, id, json!({"action":"redo","targetSeq":seq}));
    assert!(read().await["undo"].is_null());
    write(&owner, 0, "첫🚤기록").await;
    assert_eq!(read().await["undo"], json!({"seq":1,"blockId":a}));
    assert!(guest.request(&app, &path, None).await.1["undo"].is_null());
    assert_eq!(guest.request(&app, &ops, Some(&undo(1, a, 1))).await.0, 403);
    run(request(1, b, json!({"action":"indent"})), 200).await;
    run(undo(2, a, 1), 409).await;
    run(undo(2, a, 2), 409).await;
    run(undo(1, b, 2), 409).await;

    let deletion = request(2, a, json!({"action":"delete"}));
    run(deletion, 200).await;
    assert_eq!(read().await["blocks"][0]["blockId"], b.to_string());
    let revert = undo(3, a, 3);
    let (first, retry) = tokio::join!(run(revert.clone(), 200), run(revert, 200));
    assert_eq!(first, retry);
    assert_eq!(first["seq"], 4);
    let saved = read().await;
    assert_eq!(saved["blocks"][0]["text"], "첫🚤기록");
    assert_eq!(saved["blocks"][1]["parentId"], a.to_string());
    assert_eq!(saved["redo"]["seq"], 3);
    run(undo(4, b, 2), 200).await;
    run(undo(5, a, 1), 200).await;
    assert_eq!(read().await["blocks"][0]["text"], "");
    run(redo(6, b, 2), 409).await;
    run(redo(6, a, 1), 200).await;
    run(redo(7, b, 2), 200).await;
    assert_eq!(read().await["blocks"][1]["parentId"], a.to_string());
    let duplicated = run(request(8, a, json!({"action":"duplicate"})), 200).await;
    run(redo(9, a, 3), 409).await;
    run(undo(9, a, 9), 200).await;
    assert_eq!(read().await["blocks"].as_array().unwrap().len(), 2);
    run(redo(10, a, 9), 200).await;
    assert_eq!(
        read().await["blocks"][3]["parentId"],
        duplicated["createdBlockId"]
    );
    let split = run(request(11, a, json!({"action":"split","offset":3})), 200).await;
    run(undo(12, a, 12), 200).await;
    assert_eq!(read().await["blocks"][0]["text"], "첫🚤기록");
    run(redo(13, a, 12), 200).await;
    let restored = read().await;
    assert_eq!(restored["blocks"][1]["blockId"], split["createdBlockId"]);
    assert_eq!(restored["blocks"][1]["text"], "기록");

    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        guest.request(&app, &ops, Some(&undo(14, a, 12))).await.0,
        409
    );
    write(&guest, 14, "공동 편집").await;
    assert!(read().await["undo"].is_null());
    run(undo(15, a, 12), 409).await;
    run(undo(15, a, 15), 409).await;
    assert_eq!(read().await["blocks"][0]["text"], "공동 편집");
    for seq in 15..67 {
        write(&owner, seq, &seq.to_string()).await;
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM docs_edit_history WHERE document_id=$1")
            .bind(doc)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(count, 50);
    assert_eq!(read().await["undo"]["seq"], 67);

    // 일괄 삭제는 한 번에 복원하고 원래의 부모·순서·종류를 유지한다.
    let prior = read().await;
    run(
        request(
            67,
            a,
            json!({"action":"batch","ids":[a,b],"command":"delete"}),
        ),
        200,
    )
    .await;
    run(undo(68, a, 68), 200).await;
    let restored = read().await;
    for (index, row) in prior["blocks"].as_array().unwrap().iter().enumerate() {
        for field in ["blockId", "kind", "parentId", "text"] {
            assert_eq!(restored["blocks"][index][field], row[field]);
        }
    }
    run(request(69, a, json!({"action":"move","position":3})), 200).await;
    run(undo(70, a, 70), 200).await;
    assert_eq!(read().await["blocks"][0]["blockId"], a.to_string());
    run(redo(71, a, 70), 200).await;
    assert_eq!(read().await["blocks"][2]["blockId"], a.to_string());
}
