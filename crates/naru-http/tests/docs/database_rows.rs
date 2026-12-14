use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

fn page(data: &Value, id: Uuid) -> &Value {
    data["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
}

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        owner,
        guest,
        key,
        doc,
        file,
        ..
    } = fixture;
    let other = Client::new(pool, &key, Uuid::new_v4()).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
        VALUES ($1,$2,'edit',true),($1,$3,'view',true)",
    )
    .bind(file)
    .bind(guest.member)
    .bind(other.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [folder, db, row, nested, leaf, second, note, _] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (code, result) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(code, 200);
        result
    };
    let original = read(&owner, db).await;
    let src = page(&original, db);
    let source = &src["sourceId"];
    let row_id = &page(&original, row)["rowId"];
    let private = &src["properties"][0]["id"];
    let editable = &src["properties"][3]["id"];

    let settings = format!("{path}/pages/{db}/row-access/{}", source.as_str().unwrap());
    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"baseSeq":current["headSeq"],"pageId":id,"blockId":current["blocks"][0]["blockId"],
            "changeId":Uuid::new_v4(),"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let check = async |user: &Client, id: Uuid, op: Value, code: u16| {
        let input = request(id, op).await;
        assert_eq!(send(user, &input).await, code);
    };
    let op = |change: Value| json!({"action":"database","sourceId":source,"change":change});
    let access = |member: Uuid, id: &Value, mode: &str| {
        op(json!({"action":"setRowAccess","rowId":id,"memberId":member,"mode":mode}))
    };
    let limit = |mode: &str| access(guest.member, row_id, mode);
    let value = |id: &Value, prop: &Value| {
        op(json!({"action":"setValue","rowId":id,"propertyId":prop,"value":"편집"}))
    };
    let duplicate = |id: Uuid, include: bool| json!({"action":"duplicatePage","id":id,"title":"사본","includeData":include});
    let move_to = |id: Uuid| json!({"action":"movePage","parentId":id,"position":0});
    let state = |id: Uuid| json!({"action":"setPageState","id":id,"state":"archived"});
    let other_row = &page(&original, second)["rowId"];
    let leaf_row = &page(&original, leaf)["rowId"];
    for user in [&guest, &other] {
        assert_eq!(user.request(&app, &settings, None).await.0, 403);
        check(user, db, limit("hidden"), 403).await;
    }
    for operation in [
        access(owner.member, row_id, "hidden"),
        access(Uuid::new_v4(), row_id, "hidden"),
        access(guest.member, leaf_row, "hidden"),
        limit("allow"),
    ] {
        check(&owner, db, operation, 422).await;
    }
    check(&owner, row, limit("hidden"), 422).await;
    let members = owner.request(&app, &settings, None).await.1;
    assert_eq!(members.as_array().unwrap().len(), 2);
    assert!(!members.to_string().contains('@'));
    let old = request(db, value(row_id, editable)).await;
    assert_eq!(send(&guest, &old).await, 200);
    let changes = format!("{path}/changes");
    let block = &read(&guest, leaf).await["blocks"][0]["blockId"];
    let text = json!({"pageId":leaf,"changeId":Uuid::new_v4(),"blockId":block,"baseSeq":1,"text":"내부 본문"});
    assert_eq!(guest.request(&app, &changes, Some(&text)).await.0, 200);
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::new(12, 10)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let upload = format!(
        "{path}/attachments?pageId={leaf}&blockId={}&baseSeq=2&changeId={}",
        block.as_str().unwrap(),
        Uuid::new_v4()
    );
    let attach = async || {
        attachments::upload(&app, &guest, &upload, "내부 문서.png", png.get_ref())
            .await
            .0
    };
    assert_eq!(attach().await, 200);
    let leaf_view = read(&guest, leaf).await;
    let attachment = leaf_view["blocks"][1]["attachment"]["id"].as_str().unwrap();
    let download = async |suffix: &str| {
        app.clone()
            .oneshot(
                Request::get(format!("{path}/attachments/{attachment}{suffix}"))
                    .header(header::COOKIE, &guest.cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    assert_eq!(download("/preview").await, 200);
    assert!(leaf_view["undo"].is_object());
    let policy = request(db, limit("readOnly")).await;
    let (a, b) = tokio::join!(send(&owner, &policy), send(&owner, &policy));
    assert_eq!((a, b), (200, 200));
    let mut reused = policy.clone();
    reused["operation"] = limit("hidden");
    assert_eq!(send(&owner, &reused).await, 409);
    check(&owner, db, limit("readOnly"), 409).await;
    let admin = owner.request(&app, &settings, None).await.1;
    assert!(
        admin
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!(guest.member)
                && m["limits"][row_id.as_str().unwrap()] == "readOnly")
    );
    for id in [row, nested, leaf] {
        let snapshot = read(&guest, id).await;
        assert_eq!(snapshot["canEdit"], false);
        assert_eq!(page(&snapshot, id)["rowReadOnly"], true);
        assert!(snapshot["undo"].is_null() && snapshot["redo"].is_null());
        for action in [
            state(id),
            json!({"action":"renamePage","title":"시도"}),
            json!({"action":"undo","targetSeq":3}),
            json!({"action":"createPage","id":Uuid::new_v4(),"title":"시도"}),
        ] {
            check(&guest, id, action, 403).await;
        }
    }
    assert_eq!(download("").await, 200);
    assert_eq!(attach().await, 403);
    assert_eq!(guest.request(&app, &changes, Some(&text)).await.0, 403);
    assert_eq!(send(&guest, &old).await, 403);
    let source_view = read(&guest, db).await;
    assert_eq!(
        page(&source_view, row)["values"][private.as_str().unwrap()],
        "본관"
    );
    assert_eq!(page(&source_view, db)["rowsLimited"], true);
    assert_eq!(page(&source_view, folder)["protectedBranch"], true);
    assert_eq!(source_view["canEdit"], true);
    check(&guest, db, value(other_row, editable), 200).await;
    check(&guest, db, value(row_id, private), 403).await;
    check(
        &guest,
        db,
        op(json!({"action":"clearValue","rowId":row_id,"propertyId":private})),
        403,
    )
    .await;
    check(
        &owner,
        db,
        op(json!({"action":"setStructureLock","locked":false})),
        200,
    )
    .await;
    check(
        &guest,
        db,
        op(json!({"action":"deleteProperty","propertyId":private,"confirm":true})),
        403,
    )
    .await;
    // 읽기 전용 아래의 별도 숨김과 이동으로 새로 생긴 상속을 교차 확인한다.
    let inner = |mode: &str| {
        json!({"action":"database","sourceId":page(&original,nested)["sourceId"],
        "change":{"action":"setRowAccess","memberId":guest.member,"rowId":leaf_row,"mode":mode}})
    };
    check(&owner, nested, inner("hidden"), 200).await;
    assert_eq!(download("").await, 404);
    assert!(
        !read(&guest, nested)
            .await
            .to_string()
            .contains(&leaf.to_string())
    );
    check(&owner, nested, inner("inherit"), 200).await;
    assert_eq!(read(&guest, leaf).await["canEdit"], false);
    check(&guest, note, move_to(leaf), 403).await;
    let before = read(&guest, note).await["rowSeq"].as_i64().unwrap();
    check(&owner, note, move_to(leaf), 200).await;
    let moved = read(&guest, note).await;
    assert!(moved["rowSeq"].as_i64().unwrap() > before);
    assert_eq!(moved["canEdit"], false);
    check(&guest, note, move_to(folder), 403).await;
    check(&owner, note, move_to(folder), 200).await;
    assert_eq!(read(&guest, note).await["canEdit"], true);
    check(&owner, db, limit("hidden"), 200).await;
    for id in [db, folder] {
        for action in [
            duplicate(Uuid::new_v4(), true),
            duplicate(Uuid::new_v4(), false),
            state(id),
            move_to(note),
        ] {
            check(&guest, id, action, 403).await;
        }
    }
    check(&guest, note, move_to(row), 403).await;
    for id in [row, nested, leaf] {
        for suffix in ["", "&afterSeq=0"] {
            assert_eq!(
                guest
                    .request(&app, &format!("{path}?pageId={id}{suffix}"), None)
                    .await
                    .0,
                404
            );
        }
    }
    for suffix in ["", "/preview", "/preview/pdf"] {
        assert_eq!(download(suffix).await, 404);
    }
    assert_eq!(attach().await, 404);
    assert_eq!(guest.request(&app, &changes, Some(&text)).await.0, 404);
    assert_eq!(send(&guest, &old).await, 403);
    let absent = |snapshot: &Value| {
        let output = snapshot.to_string();
        for field in [
            "개막",
            "촬영",
            "녹음",
            "본관",
            "내부 본문",
            "내부 문서",
            attachment,
            row_id.as_str().unwrap(),
            leaf_row.as_str().unwrap(),
            block.as_str().unwrap(),
            &row.to_string(),
            &nested.to_string(),
            &leaf.to_string(),
            &guest.member.to_string(),
        ] {
            assert!(!output.contains(field), "제한된 행 정보 포함");
        }
    };
    for suffix in [
        "".into(),
        "?afterSeq=0".into(),
        format!("?pageId={db}"),
        format!("?pageId={db}&afterSeq=0"),
    ] {
        let (code, result) = guest.request(&app, &format!("{path}{suffix}"), None).await;
        assert_eq!(code, 200);
        absent(&result);
    }
    assert_eq!(page(&read(&other, row).await, row)["title"], "개막");
    check(&owner, db, access(other.member, row_id, "hidden"), 200).await;
    absent(&read(&other, db).await);
    check(&owner, db, access(other.member, row_id, "inherit"), 200).await;
    check(&other, db, value(row_id, private), 403).await;

    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    check(&owner, db, limit("inherit"), 422).await;
    assert_eq!(send(&owner, &policy).await, 422);
    let (copy, empty) = (Uuid::new_v4(), Uuid::new_v4());
    check(&owner, db, duplicate(copy, true), 200).await;
    check(&owner, db, duplicate(empty, false), 200).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    for id in [db, copy, empty] {
        let current = read(&guest, id).await;
        absent(&current);
        assert_eq!(page(&current, id)["rowsLimited"] == true, id != empty);
    }
    let admin = read(&owner, copy).await;
    let copied = admin["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["parentId"] == json!(copy) && p["title"] == "개막")
        .unwrap();
    assert_ne!(copied["id"], json!(row));
    assert_ne!(copied["rowId"], *row_id);
    assert_eq!(
        guest
            .request(
                &app,
                &format!("{path}?pageId={}", copied["id"].as_str().unwrap()),
                None
            )
            .await
            .0,
        404
    );
    assert_eq!(download("").await, 404);
    assert!(
        docs_packages::capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(page(&saved, row)["title"], "개막");
    for field in [
        "rowReadOnly",
        "rowsLimited",
        "rowSeq",
        &guest.member.to_string(),
        &other.member.to_string(),
    ] {
        assert!(!saved.to_string().contains(field));
    }
    for suffix in ["download", "revisions"] {
        assert!(matches!(
            guest
                .request(&app, &format!("/api/v1/drive/files/{file}/{suffix}"), None)
                .await
                .0
                .as_u16(),
            403 | 404
        ));
    }
    // 상속은 열 제한을 풀지 않는다. 제한을 바꾸기 직전의 승인도 현재 권한으로 확인한다.
    let column = |mode: &str| {
        op(
            json!({"action":"setColumnAccess","propertyId":private,"memberId":guest.member,"mode":mode}),
        )
    };
    check(&owner, db, column("hidden"), 200).await;
    check(&owner, db, limit("inherit"), 200).await;
    let current = read(&guest, row).await;
    assert!(!current.to_string().contains("본관"));
    check(&guest, db, value(row_id, private), 403).await;
    check(&guest, db, value(row_id, editable), 200).await;
    check(&owner, db, column("inherit"), 200).await;
    let edit = request(db, value(row_id, private)).await;
    let restrict = request(db, limit("hidden")).await;
    let result = tokio::join!(send(&guest, &edit), send(&owner, &restrict));
    assert!(matches!(result, (409, 200) | (200, 409)));
    if result.0 == 200 {
        check(&owner, db, limit("hidden"), 200).await;
    }
    assert_eq!(
        send(&guest, &edit).await,
        if result.0 == 200 { 403 } else { 409 }
    );
    absent(&read(&guest, db).await);
    std::fs::remove_dir_all(root).unwrap();
}
