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
    let request = |seq: i64, id: Uuid, op: Value| json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"blockId":id,"operation":op});
    let apply = async |seq: i64, id: Uuid, op: Value, status: u16| {
        let (code, result) = owner.request(&app, &ops, Some(&request(seq, id, op))).await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(result["seq"], seq + 1);
        }
        result
    };
    apply(0,a,json!({"action":"paste","start":0,"end":0,"text":"🌊항구 항구","marks":[{"kind":"bold","start":2,"end":4},{"kind":"link","start":5,"end":7,"value":"https://example.org"}]}),200).await;
    apply(
        1,
        b,
        json!({"action":"setTable","cells":[["항구","항구항구"]]}),
        200,
    )
    .await;
    let add = apply(2, b, json!({"action":"add"}), 200).await;
    let c = Uuid::parse_str(add["createdBlockId"].as_str().unwrap()).unwrap();
    apply(
        3,
        c,
        json!({"action":"setSource","kind":"code","text":"항구","language":"rust"}),
        200,
    )
    .await;
    let all = |replacement: &str| json!({"action":"replace","all":true,"query":"항구","replacement":replacement});
    let one = |start: i32| json!({"action":"replace","all":false,"start":start,"query":"항구","replacement":"나루터"});
    let original = read().await;
    let req = request(4, a, all("나루터"));
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for op in [
        one(1),
        one(3),
        all("항구"),
        all(&"x".repeat(1025)),
        json!({"action":"replace","query":"","replacement":"변경","all":true}),
        json!({"action":"replace","query":"항구","replacement":"","all":false}),
    ] {
        apply(4, a, op, 422).await;
    }
    apply(4, b, all("나루터"), 422).await;
    apply(4, c, one(0), 422).await;
    assert_eq!(original, read().await);
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 5);
    }
    apply(4, a, one(2), 409).await;
    let snapshot = read().await;
    let blocks = &snapshot["blocks"];
    assert_eq!(blocks[0]["text"], "🌊나루터 나루터");
    assert_eq!(blocks[0]["marks"][0]["end"], 5);
    assert_eq!(blocks[0]["marks"][1]["start"], 6);
    assert_eq!(blocks[0]["marks"][1]["end"], 9);
    assert_eq!(blocks[1]["cells"], json!([["나루터", "나루터나루터"]]));
    assert_eq!(blocks[2]["text"], "항구");
    assert_eq!(blocks[2]["lastSeq"], 4);
    apply(5, a, json!({"action":"undo","targetSeq":5}), 200).await;
    let restored = read().await;
    for k in ["text", "marks", "cells"] {
        for i in 0..2 {
            assert_eq!(restored["blocks"][i][k], original["blocks"][i][k]);
        }
    }
    apply(6, a, json!({"action":"redo","targetSeq":5}), 200).await;
    assert_eq!(read().await["blocks"][1]["cells"], blocks[1]["cells"]);
    apply(7,b,json!({"action":"replace","all":false,"start":3,"cell":[0,1],"query":"나루터","replacement":""}),200).await;
    assert_eq!(
        read().await["blocks"][1]["cells"],
        json!([["나루터", "나루터"]])
    );
    let mut source = one(0);
    source["sources"] = json!(true);
    apply(8, c, source, 200).await;
    assert_eq!(read().await["blocks"][2]["text"], "나루터");
}
