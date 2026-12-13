use super::*;

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        a,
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
    let read = async || owner.request(&app, &path, None).await.1["blocks"][0].clone();
    let request = |seq: i64, op: Value| json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"blockId":a,"operation":op});
    let apply = async |seq: i64, op: Value, status: u16| {
        let (code, result) = owner.request(&app, &ops, Some(&request(seq, op))).await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(result["seq"], seq + 1);
        }
    };

    let paste = |start: i32, end: i32, text: &str, marks: Value| json!({"action":"paste","start":start,"end":end,"text":text,"marks":marks});
    let link = json!({"kind":"link","value":"https://example.org","start":0,"end":4});
    apply(0, paste(0, 0, "앞🚤뒤", json!([link])), 200).await;
    let before = read().await;
    let bold = json!({"kind":"bold","start":0,"end":4});
    let text = "회의🚤\n다음";
    let op = paste(
        1,
        3,
        text,
        json!([bold,{"kind":"color","value":"blue","start":0,"end":2}]),
    );
    let req = request(1, op.clone());
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for bad in [
        paste(2, 3, text, json!([])),
        paste(1, 3, "", json!([])),
        paste(1, 3, "a\0b", json!([])),
        paste(1, 3, &"b".repeat(65535), json!([])),
        paste(1, 3, text, json!([bold, bold])),
        paste(1, 3, text, json!([{"kind":"bold","start":0,"end":3}])),
        paste(1, 3, text, json!([{"kind":"bold","start":0,"end":8}])),
        paste(
            1,
            3,
            text,
            json!([{"kind":"page","value":doc,"start":0,"end":1}]),
        ),
        paste(
            1,
            3,
            text,
            json!([{"kind":"date","value":"2026-12-13","start":0,"end":1}]),
        ),
        paste(
            1,
            3,
            text,
            json!([{"kind":"link","value":"data:text/plain,test","start":0,"end":1}]),
        ),
        paste(
            1,
            3,
            text,
            json!([{"kind":"highlight","value":"orange","start":0,"end":1}]),
        ),
        paste(1, 3, text, json!(vec![bold.clone(); 513])),
    ] {
        apply(1, bad, 422).await;
    }
    assert_eq!(read().await, before);
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 2);
    }
    apply(1, op, 409).await;
    let block = guest
        .request(&app, &format!("{path}?afterSeq=1"), None)
        .await
        .1["blocks"][0]
        .clone();
    assert_eq!(block["text"], "앞회의🚤\n다음뒤");
    assert_eq!(
        block["marks"],
        json!([
            {"kind":"bold","value":null,"start":1,"end":5},
            {"kind":"color","value":"blue","start":1,"end":3},
            {"kind":"link","value":"https://example.org/","start":0,"end":1},
            {"kind":"link","value":"https://example.org/","start":8,"end":9}
        ])
    );
    apply(2, json!({"action":"undo","targetSeq":2}), 200).await;
    assert_eq!(read().await["text"], before["text"]);
    assert_eq!(read().await["marks"], before["marks"]);
    apply(3, json!({"action":"redo","targetSeq":2}), 200).await;
    assert_eq!(read().await["marks"], block["marks"]);
    let mut source = request(4, json!({"action":"setSource","kind":"math","text":"x^2"}));
    source["blockId"] = json!(fixture.b);
    assert_eq!(owner.request(&app, &ops, Some(&source)).await.0, 200);
    let mut blocked = request(5, paste(0, 0, text, json!([])));
    blocked["blockId"] = json!(fixture.b);
    assert_eq!(owner.request(&app, &ops, Some(&blocked)).await.0, 422);
}
