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

fn hidden(data: &Value, property: &Value) {
    let text = data.to_string();
    for field in [property.as_str().unwrap(), "장소", "본관", "비공개 장소"] {
        assert!(!text.contains(field), "숨긴 열 정보 포함");
    }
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
    let [folder, db, row, nested, _, _, _, _] = database_copy::seed(pool, doc).await;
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
    let readonly = &src["properties"][1]["id"];
    let editable = &src["properties"][3]["id"];
    let title = &src["titlePropertyId"];
    let settings = format!(
        "{path}/pages/{db}/column-access/{}",
        source.as_str().unwrap()
    );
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
    let access = |member: Uuid, property: &Value, mode: &str| {
        op(json!({"action":"setColumnAccess","propertyId":property,"memberId":member,"mode":mode}))
    };
    let limit = |property: &Value, mode: &str| access(guest.member, property, mode);
    let write = |property: &Value, value: Value| {
        op(json!({"action":"setValue","propertyId":property,"rowId":row_id,"value":value}))
    };
    let clear =
        |property: &Value| op(json!({"action":"clearValue","propertyId":property,"rowId":row_id}));
    let rename =
        |name: &str| op(json!({"action":"renameProperty","propertyId":private,"name":name}));
    let delete = || op(json!({"action":"deleteProperty","propertyId":private,"confirm":true}));
    let lock = |locked: bool| op(json!({"action":"setStructureLock","locked":locked}));
    let duplicate = |id: Uuid, include: bool| json!({"action":"duplicatePage","id":id,"title":"사본","includeData":include});
    let policy = |editable: bool| op(json!({"action":"setSharedStructure","editable":editable}));

    // 소유자만 실제 공유 회원을 조회하고 제목 외 속성에 제한을 둘 수 있다.
    for user in [&guest, &other] {
        assert_eq!(user.request(&app, &settings, None).await.0, 403);
        check(user, db, limit(private, "hidden"), 403).await;
    }
    let members = owner.request(&app, &settings, None).await.1;
    assert_eq!(members.as_array().unwrap().len(), 2);
    assert!(!members.to_string().contains('@'));
    let wrong = settings.replace(&db.to_string(), &nested.to_string());
    assert_eq!(owner.request(&app, &wrong, None).await.0, 422);
    for invalid in [
        limit(title, "hidden"),
        limit(private, "allow"),
        access(Uuid::new_v4(), private, "hidden"),
        access(owner.member, private, "hidden"),
        limit(
            &page(&read(&owner, nested).await, nested)["properties"][0]["id"],
            "hidden",
        ),
    ] {
        check(&owner, db, invalid, 422).await;
    }
    check(&owner, row, limit(private, "hidden"), 422).await;
    let first = request(row, write(private, json!("본관"))).await;
    assert_eq!(send(&guest, &first).await, 200);
    let hide = request(db, limit(private, "hidden")).await;
    let pending = request(row, write(private, json!("보류 값"))).await;
    let (success, retry) = tokio::join!(
        owner.request(&app, &ops, Some(&hide)),
        owner.request(&app, &ops, Some(&hide))
    );
    assert_eq!(success.0, 200);
    assert_eq!(success, retry);
    let mut changed = hide.clone();
    changed["operation"] = limit(private, "readOnly");
    assert_eq!(send(&owner, &changed).await, 409);
    assert_eq!(send(&guest, &pending).await, 409);
    assert_eq!(send(&guest, &first).await, 403);
    check(&owner, db, limit(private, "hidden"), 409).await;
    check(&owner, db, limit(readonly, "readOnly"), 200).await;
    check(&owner, db, lock(false), 200).await;
    let members = owner.request(&app, &settings, None).await.1;
    let current = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == json!(guest.member))
        .unwrap();
    assert_eq!(current["limits"][private.as_str().unwrap()], "hidden");
    assert_eq!(current["limits"][readonly.as_str().unwrap()], "readOnly");
    // 원본, 행, 증분 조회 어디에도 숨긴 속성의 이름·ID·값과 회원 목록을 노출하지 않는다.
    for id in [db, row] {
        let full = read(&guest, id).await;
        let delta = guest
            .request(&app, &format!("{path}?pageId={id}&afterSeq=0"), None)
            .await
            .1;
        for snapshot in [full, delta] {
            hidden(&snapshot, private);
            assert!(!snapshot.to_string().contains(&guest.member.to_string()));
            assert_eq!(page(&snapshot, db)["properties"][0]["readOnly"], true);
            assert_eq!(
                page(&snapshot, row)["values"][readonly.as_str().unwrap()],
                false
            );
            assert_eq!(page(&snapshot, db)["columnsLimited"], true);
            assert_eq!(page(&snapshot, folder)["protectedBranch"], true);
        }
        for action in [
            write(private, json!("비공개 변경")),
            write(readonly, json!(true)),
            clear(private),
            clear(readonly),
        ] {
            check(&guest, id, action, 403).await;
        }
    }
    check(&guest, row, write(editable, json!("허용")), 200).await;
    assert_eq!(
        page(&read(&owner, row).await, row)["values"][editable.as_str().unwrap()],
        "허용"
    );
    check(&guest, db, clear(editable), 200).await;
    let unrestricted = read(&other, db).await;
    assert_eq!(
        page(&unrestricted, row)["values"][private.as_str().unwrap()],
        "본관"
    );
    check(&other, row, write(private, json!("열람자")), 403).await;
    check(&owner, db, access(other.member, private, "hidden"), 200).await;
    hidden(&read(&other, db).await, private);
    check(&owner, db, access(other.member, private, "inherit"), 200).await;
    check(&other, row, write(private, json!("열람자")), 403).await;
    let foreign = read(&guest, nested).await;
    assert_eq!(page(&foreign, nested)["properties"][0]["name"], "장소");
    for action in [
        lock(true),
        rename("우회"),
        delete(),
        op(json!({"action":"createProperty","kind":"text","name":"장소"})),
        json!({"action":"renamePage","title":"우회"}),
    ] {
        check(&guest, db, action, 403).await;
    }
    for id in [db, folder] {
        for include in [true, false] {
            check(&guest, id, duplicate(Uuid::new_v4(), include), 403).await;
        }
        check(
            &guest,
            id,
            json!({"action":"movePage","parentId":null,"position":0}),
            403,
        )
        .await;
        check(
            &guest,
            id,
            json!({"action":"setPageState","id":id,"state":"locked"}),
            403,
        )
        .await;
    }
    check(&owner, db, rename("비공개 장소"), 200).await;
    hidden(&read(&guest, row).await, private);
    let (copy, empty) = (Uuid::new_v4(), Uuid::new_v4());
    check(&owner, db, duplicate(copy, true), 200).await;
    sqlx::query("DELETE FROM member_file_shares WHERE grantee_member_id=$1 AND file_id=$2")
        .bind(guest.member)
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &path, None).await.0, 404);
    assert_eq!(send(&guest, &first).await, 404);
    check(&owner, db, limit(private, "inherit"), 422).await;
    assert_eq!(
        owner
            .request(&app, &settings, None)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
    check(&owner, db, duplicate(empty, false), 200).await;
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)")
        .bind(file).bind(guest.member).execute(pool).await.unwrap();
    for id in [db, copy, empty] {
        let admin = read(&owner, id).await;
        let filtered = read(&guest, id).await;
        hidden(&filtered, &page(&admin, id)["properties"][0]["id"]);
        assert_eq!(page(&filtered, id)["properties"][0]["readOnly"], true);
        assert_eq!(
            page(&filtered, id)["properties"].as_array().unwrap().len(),
            3
        );
    }
    // 원본의 모든 정보는 소유자 전용 패키지로만 받는다. 열 제한과 회원 식별자를 넣지 않는다.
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
    assert_eq!(
        page(&saved, row)["values"][private.as_str().unwrap()],
        "본관"
    );
    assert_eq!(page(&saved, db)["properties"][0]["name"], "비공개 장소");
    for field in [
        guest.member.to_string(),
        other.member.to_string(),
        "columnsLimited".into(),
        "columnSeq".into(),
        "readOnly".into(),
    ] {
        assert!(!saved.to_string().contains(&field));
    }
    for suffix in ["download", "revisions"] {
        let denied = guest
            .request(&app, &format!("/api/v1/drive/files/{file}/{suffix}"), None)
            .await;
        assert!(matches!(denied.0.as_u16(), 403 | 404));
        hidden(&denied.1, private);
    }

    // 상속은 다른 권한을 높이지 않고, 사본의 제한은 독립적이다.
    check(&owner, db, policy(false), 200).await;
    check(&owner, db, limit(private, "inherit"), 200).await;
    check(&owner, db, limit(readonly, "inherit"), 200).await;
    check(&guest, db, lock(true), 403).await;
    check(&owner, db, policy(true), 200).await;
    check(&guest, db, lock(true), 200).await;
    check(&owner, db, lock(false), 200).await;
    assert_eq!(
        page(&read(&guest, copy).await, copy)["columnsLimited"],
        true
    );
    let edit = request(row, write(private, json!("동시 값"))).await;
    let restrict = request(db, limit(private, "hidden")).await;
    let result = tokio::join!(send(&guest, &edit), send(&owner, &restrict));
    assert!(matches!(result, (200, 409) | (409, 200)));
    if result.0 == 200 {
        check(&owner, db, limit(private, "hidden"), 200).await;
    }
    // 이미 승인된 요청이면 현재 열 권한으로 재판정하고, 먼저 거절된 요청이면 순번 불일치다.
    assert_eq!(
        send(&guest, &edit).await,
        if result.0 == 200 { 403 } else { 409 }
    );
    let filtered = read(&guest, db).await;
    hidden(&filtered, private);
    assert!(!filtered.to_string().contains("동시 값"));
    check(&owner, db, delete(), 200).await;
    assert!(
        page(&read(&guest, db).await, db)
            .get("columnsLimited")
            .is_none()
    );
    assert_eq!(
        page(&read(&guest, copy).await, copy)["columnsLimited"],
        true
    );
    std::fs::remove_dir_all(root).unwrap();
}
