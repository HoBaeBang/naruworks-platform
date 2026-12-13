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
    let raw = "[x] **회의🚤** 일정";
    let write = json!({"changeId":Uuid::new_v4(),"baseSeq":0,"blockId":a,"text":raw});
    assert_eq!(
        owner
            .request(&app, &format!("{path}/changes"), Some(&write))
            .await
            .0,
        200
    );
    apply(
        1,
        json!({"action":"format","kind":"underline","start":13,"end":15,"remove":false}),
        200,
    )
    .await;
    let md = |marker: &str, start: i32, end: i32| json!({"action":"markdown","marker":marker,"start":start,"end":end});
    let req = request(2, md("[x] ", 0, 4));
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    for op in [
        md("[ ] ", 0, 4),
        md("[x] ", 1, 4),
        md("## ", 0, 3),
        md("**", 4, 9),
        md("**", 4, i32::MAX),
        md("**", i32::MIN, 6),
    ] {
        apply(2, op, 422).await;
    }
    for _ in 0..2 {
        assert_eq!(owner.request(&app, &ops, Some(&req)).await.1["seq"], 3);
    }
    apply(2, md("[x] ", 0, 4), 409).await;
    let checked = read().await;
    assert_eq!(checked["kind"], "checklist");
    assert_eq!(checked["checked"], true);
    assert_eq!(checked["marks"][0]["start"], 9);
    apply(3, md("**", 0, 8), 200).await;
    let styled = read().await;
    assert_eq!(styled["checked"], true);
    assert_eq!(styled["text"], "회의🚤 일정");
    assert_eq!(styled["marks"][0]["kind"], "bold");
    assert_eq!(styled["marks"][0]["end"], 4);
    assert_eq!(styled["marks"][1]["start"], 5);
    apply(4, json!({"action":"undo","targetSeq":4}), 200).await;
    assert_eq!(read().await["text"], checked["text"]);
    apply(5, json!({"action":"undo","targetSeq":3}), 200).await;
    assert_eq!(read().await["text"], raw);
    assert_eq!(read().await["kind"], "paragraph");
    apply(6, json!({"action":"redo","targetSeq":3}), 200).await;
    apply(7, json!({"action":"redo","targetSeq":4}), 200).await;
    assert_eq!(read().await["marks"], styled["marks"]);
}
