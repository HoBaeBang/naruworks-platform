use super::*;

#[tokio::test]
async fn docs_page_style() {
    isolated(verify_style).await;
}

async fn verify_style(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        doc,
        file,
        key,
        ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'edit',true)",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let [parent, database, row, _, _, _, child, _] = database_copy::seed(pool, doc).await;
    let app = router(pool, &key);
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async |who: &Client, page: Option<Uuid>| {
        let url = page.map_or_else(|| path.clone(), |id| format!("{path}?pageId={id}"));
        let (status, data) = who.request(&app, &url, None).await;
        assert_eq!(status, 200);
        data
    };
    let request = async |page: Option<Uuid>, operation: &Value| {
        let current = read(&owner, page).await;
        json!({"pageId":page,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":operation})
    };
    let send = async |who: &Client, input: &Value, expected: u16| {
        let (status, data) = who.request(&app, &ops, Some(input)).await;
        assert_eq!(status, expected);
        data["seq"].clone()
    };
    let style = json!({"action":"setPageStyle","style":{"icon":"book","cover":"sea","font":"serif","width":"wide"}});
    let reset = json!({"action":"setPageStyle","style":{"icon":"none","cover":"none","font":"default","width":"normal"}});
    let state = |value: &str| json!({"action":"setPageState","id":parent,"state":value});
    let original = read(&owner, Some(child)).await;
    let stale = request(None, &style).await;
    let edit = request(Some(child), &style).await;
    assert_eq!(send(&guest, &edit, 200).await, 1);
    assert_eq!(send(&guest, &edit, 200).await, 1);
    send(&owner, &stale, 409).await;
    assert!(read(&owner, None).await["pageStyle"].is_null());
    let saved = read(&owner, Some(child)).await;
    assert_eq!(saved["pageStyle"], style["style"]);
    assert_eq!(saved["blocks"], original["blocks"]);
    assert_eq!(saved["undo"], original["undo"]);
    for field in ["icon", "cover", "font", "width"] {
        let mut invalid = style.clone();
        invalid["style"][field] = json!("url(unknown)");
        send(&owner, &request(None, &invalid).await, 422).await;
    }
    for id in [database, row] {
        send(&owner, &request(Some(id), &style).await, 422).await;
    }
    let lock = async |value: &str| {
        send(&owner, &request(Some(parent), &state(value)).await, 200).await;
    };
    lock("locked").await;
    assert_eq!(read(&guest, Some(child)).await["pageStyle"], style["style"]);
    send(&guest, &edit, 409).await;
    send(&owner, &request(Some(child), &reset).await, 409).await;
    lock("active").await;
    lock("archived").await;
    assert!(read(&owner, Some(child)).await["pageStyle"].is_null());
    send(&owner, &request(None, &state("active")).await, 200).await;
    let pending = request(Some(child), &reset).await;
    sqlx::query("UPDATE member_file_shares SET role='view' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    send(&guest, &pending, 403).await;
    assert_eq!(read(&guest, Some(child)).await["pageStyle"], style["style"]);
    send(&owner, &pending, 200).await;
    assert!(read(&guest, Some(child)).await["pageStyle"].is_null());
    send(&owner, &request(None, &style).await, 200).await;
    assert_eq!(read(&guest, None).await["pageStyle"], style["style"]);
    assert!(read(&guest, Some(child)).await["pageStyle"].is_null());
}
