use super::*;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        a,
        b,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
      .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async || owner.request(&app, &path, None).await.1;
    let request = |seq: i64, op: Value| json!({"baseSeq":seq,"blockId":a,"changeId":Uuid::new_v4(),"operation":op});
    let apply = async |seq: i64, op: Value, status: u16| {
        let (code, result) = owner.request(&app, &ops, Some(&request(seq, op))).await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(result["seq"], seq + 1);
        }
    };
    for (seq, id, text) in [(0, a, "앞 문단"), (1, b, "🚤 도착")] {
        let req = json!({"baseSeq":seq,"blockId":id,"changeId":Uuid::new_v4(),"text":text});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/changes"), Some(&req))
                .await
                .0,
            200
        );
    }
    let left = json!({"blockId":a,"start":2,"end":4});
    let right = json!({"blockId":b,"start":0,"end":2});
    let format = |ranges: Value| json!({"action":"formatRanges","kind":"bold","ranges":ranges,"remove":false});
    let both = format(json!([left, right]));
    let req = request(2, both.clone());
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for bad in [
        json!([]),
        json!([left]),
        json!([left, left]),
        json!([right, left]),
        json!([left,{"blockId":Uuid::new_v4(),"start":0,"end":1}]),
        json!([left,{"blockId":b,"start":0,"end":1}]),
        json!([left,{"blockId":b,"start":0,"end":9}]),
    ] {
        apply(2, format(bad), 422).await;
    }
    let before = read().await;
    assert_eq!(before["headSeq"], 2);
    assert_eq!(before["blocks"][0]["marks"], json!([]));
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 3);
    }
    apply(2, both.clone(), 409).await;
    let remote = guest
        .request(&app, &format!("{path}?afterSeq=2"), None)
        .await
        .1;
    let marked = &remote["blocks"];
    assert_eq!(marked[0]["marks"][0]["start"], 2);
    assert_eq!(marked[1]["marks"][0]["end"], 2);
    assert_eq!(marked[1]["text"], "🚤 도착");
    apply(3, json!({"action":"undo","targetSeq":3}), 200).await;
    let restored = read().await;
    for i in 0..2 {
        assert_eq!(restored["blocks"][i]["marks"], json!([]));
    }
    apply(4, json!({"action":"redo","targetSeq":3}), 200).await;
    let redone = read().await;
    for i in 0..2 {
        assert_eq!(redone["blocks"][i]["marks"], marked[i]["marks"]);
    }
    let mut remove = both;
    remove["remove"] = json!(true);
    apply(5, remove, 200).await;
    apply(6, json!({"action":"add"}), 200).await;
    let c = read().await["blocks"][1]["blockId"].clone();
    let source = json!({"baseSeq":7,"blockId":c,"changeId":Uuid::new_v4(),"operation":{"action":"setSource","kind":"math","text":"x^2"}});
    assert_eq!(owner.request(&app, &ops, Some(&source)).await.0, 200);
    let span = json!({"blockId":c,"start":0,"end":1});
    apply(8, format(json!([left, span, right])), 422).await;
    apply(8, format(json!([left, right])), 200).await;
    let result = read().await;
    assert_eq!(result["blocks"][1]["marks"], json!([]));
    assert_eq!(result["blocks"][2]["marks"][0]["kind"], "bold");
}
