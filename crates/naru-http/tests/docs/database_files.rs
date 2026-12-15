use super::*;
use attachments::upload;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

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
    let [folder, db, row, nested, leaf, second, _, _] = database_copy::seed(pool, doc).await;
    run_migrations(pool).await.unwrap();
    let read = async |user: &Client, id: Uuid| {
        let url = if id == doc {
            path.clone()
        } else {
            format!("{path}?pageId={id}")
        };
        let (status, data) = user.request(&app, &url, None).await;
        assert_eq!(status, 200);
        data
    };
    let request = async |id: Uuid, op: Value| {
        let snapshot = read(&owner, id).await;
        let mut input = json!({"blockId":snapshot["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":snapshot["headSeq"], "operation":op});
        if id != doc {
            input["pageId"] = json!(id);
        }
        input
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let check = async |user: &Client, id: Uuid, op: Value, code: u16| {
        let input = request(id, op).await;
        assert_eq!(send(user, &input).await, code);
    };
    let before = read(&owner, db).await;
    let source = &page(&before, db)["sourceId"];
    let text = &page(&before, db)["properties"][0]["id"];
    let row_id = &page(&before, row)["rowId"];
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let lock = |locked: bool| change(json!({"action":"setStructureLock","locked":locked}));
    let state = |id: Uuid, s: &str| json!({"action":"setPageState","id":id,"state":s});
    check(&owner, db, lock(false), 200).await;
    check(
        &owner,
        db,
        change(json!({"action":"createProperty","kind":"file","name":"진행 자료"})),
        200,
    )
    .await;
    let snapshot = read(&owner, db).await;
    let property = page(&snapshot, db)["properties"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let row_key = row_id.as_str().unwrap();
    let source_key = source.as_str().unwrap();
    let url = async |id: Uuid| {
        let data = read(&owner, id).await;
        let block = data["blocks"][0]["blockId"].as_str().unwrap();
        format!(
            "{path}/attachments?blockId={block}&baseSeq={}&changeId={}&pageId={id}&sourceId={source_key}&rowId={row_key}&propertyId={property}",
            data["headSeq"],
            Uuid::new_v4()
        )
    };
    let get = async |user: &Client, url: &str| {
        let req = Request::get(url)
            .header(header::COOKIE, &user.cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    let clear = || change(json!({"action":"clearValue","rowId":row_id,"propertyId":property}));
    let delete = || change(json!({"action":"deleteProperty","propertyId":property,"confirm":true}));
    let name = "순서.txt";
    let bytes = "준비 중";
    let put = async |user: &Client, address: &str| upload(&app, user, address, name, bytes).await.0;
    let original = url(db).await;
    assert_eq!(put(&other, &original).await, 403);
    assert_eq!(
        put(
            &owner,
            &original.replace(source_key, &Uuid::new_v4().to_string())
        )
        .await,
        422
    );
    assert_eq!(
        put(&owner, &original.replace(property, text.as_str().unwrap())).await,
        422
    );
    assert_eq!(put(&owner, &url(second).await).await, 422);
    assert_eq!(
        put(
            &owner,
            &original.replace(&doc.to_string(), &Uuid::new_v4().to_string())
        )
        .await,
        404
    );
    assert_eq!(upload(&app, &owner, &original, name, "").await.0, 422);
    assert_eq!(
        upload(&app, &owner, &original, "../bad", bytes).await.0,
        422
    );
    assert_eq!(put(&guest, &original).await, 200);
    assert_eq!(put(&guest, &original).await, 200);
    assert_eq!(
        upload(&app, &guest, &original, name, "다른 내용").await.0,
        409
    );
    let current = read(&guest, db).await;
    let info = &page(&current, row)["files"][property];
    assert_eq!(info["name"], name);
    assert_eq!(info["sha256"], format!("{:x}", Sha256::digest(bytes)));
    assert_eq!(info["size"], bytes.len());
    let id = info["id"].as_str().unwrap();
    let raw = format!("{path}/attachments/{id}");
    let original_get = format!("{raw}?rowId={row_key}&propertyId={property}");
    for invalid in [
        &raw,
        &format!("{raw}/preview/image"),
        &original_get.replace(row_key, &Uuid::new_v4().to_string()),
        &original_get.replace(property, text.as_str().unwrap()),
        &original_get.replace(&doc.to_string(), &Uuid::new_v4().to_string()),
    ] {
        assert_eq!(get(&owner, invalid).await.status(), 404);
    }
    let response = get(&other, &original_get).await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(to_bytes(response.into_body(), 1024).await.unwrap(), bytes);
    check(
        &owner,
        db,
        change(json!({"action":"setValue","rowId":row_id,"propertyId":property,"value":id})),
        422,
    )
    .await;

    // 현재 권한으로 조회·새 쓰기·동일 요청 재전송을 모두 판정한다.
    let column = |mode: &str| {
        change(
            json!({"action":"setColumnAccess","propertyId":property,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        change(json!({"action":"setRowAccess","rowId":row_id,"memberId":guest.member,"mode":mode}))
    };
    for access in ["readOnly", "hidden"] {
        for (limit, reset) in [
            (column(access), column("inherit")),
            (restrict(access), restrict("inherit")),
        ] {
            check(&owner, db, limit, 200).await;
            let visible = access == "readOnly";
            assert_eq!(read(&guest, db).await.to_string().contains(id), visible);
            assert_eq!(
                get(&guest, &original_get).await.status(),
                if visible { 200 } else { 404 }
            );
            assert_eq!(put(&guest, &original).await, 403);
            assert_eq!(put(&guest, &url(db).await).await, 403);
            check(&guest, db, clear(), 403).await;
            check(&owner, db, reset, 200).await;
        }
    }
    for target in [folder, db, row] {
        for mode in ["locked", "archived", "trashed"] {
            check(&owner, target, state(target, mode), 200).await;
            assert_eq!(
                get(&guest, &original_get).await.status(),
                if mode == "locked" { 200 } else { 404 }
            );
            assert_eq!(put(&guest, &original).await, 409);
            if target == row {
                check(&owner, db, delete(), 409).await;
                assert_eq!(
                    read(&guest, db).await.to_string().contains(id),
                    mode == "locked"
                );
            }
            check(
                &owner,
                if mode == "locked" { target } else { doc },
                state(target, "active"),
                200,
            )
            .await;
        }
    }
    // 데이터 포함 시에만 새 행과 열의 참조로 원본을 공유한다.
    let mut duplicate_get = String::new();
    for data in [false, true] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","title":"사본","id":copy,"includeData":data}),
            200,
        )
        .await;
        let snapshot = read(&owner, copy).await;
        let next = page(&snapshot, copy)["properties"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["id"]
            .as_str()
            .unwrap();
        assert_ne!(next, property);
        let child = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy));
        assert_eq!(child.is_some(), data);
        if let Some(p) = child {
            let row = p["rowId"].as_str().unwrap();
            assert_ne!(row, row_key);
            assert_eq!(&p["files"][next], info);
            duplicate_get = format!("{raw}?rowId={row}&propertyId={next}");
            assert_eq!(get(&guest, &duplicate_get).await.status(), 200);
        }
    }
    assert!(
        docs_packages::capture(pool, doc)
            .await
            .unwrap()
            .unwrap()
            .publish(pool, &store)
            .await
            .unwrap()
    );
    let object:String=sqlx::query_scalar("SELECT object_key FROM file_revisions WHERE id=(SELECT current_revision_id FROM drive_files WHERE item_id=$1)").bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(store.get_bytes(&object).await.unwrap())).unwrap();
    let saved: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    assert_eq!(&page(&saved, row)["files"][property], info);
    assert_eq!(saved["attachments"], json!([info]));
    let mut original_bytes = Vec::new();
    zip.by_name(&format!("attachments/{id}"))
        .unwrap()
        .read_to_end(&mut original_bytes)
        .unwrap();
    assert_eq!(original_bytes, bytes.as_bytes());
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(
        manifest["files"][format!("attachments/{id}")],
        json!({"size":bytes.len(),"sha256":info["sha256"]})
    );

    check(&owner, db, lock(true), 200).await;
    let left = url(row).await;
    let right = url(db).await;
    let (a, b) = tokio::join!(put(&guest, &left), put(&owner, &right));
    assert!(matches!((a, b), (200, 409) | (409, 200)));
    assert_eq!(get(&owner, &original_get).await.status(), 404);
    let current = read(&owner, row).await;
    let replacement = page(&current, row)["files"][property]["id"]
        .as_str()
        .unwrap();
    let next_get = original_get.replace(id, replacement);
    assert_eq!(get(&owner, &next_get).await.status(), 200);
    let remove = request(db, clear()).await;
    assert_eq!(send(&guest, &remove).await, 200);
    assert_eq!(send(&guest, &remove).await, 200);
    assert_eq!(get(&owner, &next_get).await.status(), 404);
    check(&owner, row, state(row, "locked"), 200).await;
    assert_eq!(send(&guest, &remove).await, 409);
    check(&owner, row, state(row, "active"), 200).await;
    check(&owner, db, lock(false), 200).await;
    let final_put = url(db).await;
    assert_eq!(put(&guest, &final_put).await, 200);
    let current = read(&owner, row).await;
    let last = page(&current, row)["files"][property]["id"]
        .as_str()
        .unwrap();
    check(&owner, db, delete(), 200).await;
    assert_eq!(
        get(&owner, &original_get.replace(id, last)).await.status(),
        404
    );
    assert_eq!(put(&guest, &final_put).await, 422);
    docs_packages::cleanup(pool, &store).await.unwrap();
    sqlx::query("UPDATE docs_package_cleanup SET due_at=now()-interval '1 minute'")
        .execute(pool)
        .await
        .unwrap();
    docs_packages::cleanup(pool, &store).await.unwrap();
    assert_eq!(get(&guest, &duplicate_get).await.status(), 200);
    assert!(
        store
            .get_bytes(&format!("docs-packages/{doc}/attachments/{replacement}"))
            .await
            .is_err()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_attachments")
            .fetch_one(pool)
            .await
            .unwrap(),
        1
    );
    // 상위 행의 제한은 연결된 표·원본·직접 다운로드·재전송에도 전파된다.
    let target = page(&before, nested)["sourceId"].as_str().unwrap();
    let target_row = page(&before, leaf)["rowId"].as_str().unwrap();
    check(&owner,nested,json!({"action":"database","sourceId":target,"change":{"action":"createProperty","kind":"file","name":"사진"}}),200).await;
    let data = read(&owner, nested).await;
    let target_property = page(&data, nested)["properties"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_str()
        .unwrap();
    check(
        &owner,
        db,
        change(json!({"action":"linkSource","targetId":target})),
        200,
    )
    .await;
    let linked = async || {
        format!(
            "{}&linked=true",
            url(db)
                .await
                .replace(source_key, target)
                .replace(row_key, target_row)
                .replace(property, target_property)
        )
    };
    let nested_put = linked().await;
    assert_eq!(put(&guest, &nested_put).await, 200);
    let data = read(&guest, db).await;
    let nested_id = page(&data, leaf)["files"][target_property]["id"]
        .as_str()
        .unwrap();
    let nested_get =
        format!("{path}/attachments/{nested_id}?rowId={target_row}&propertyId={target_property}");
    for (access, code, download) in [("readOnly", 403, 200), ("hidden", 422, 404)] {
        check(&owner, db, restrict(access), 200).await;
        assert_eq!(get(&guest, &nested_get).await.status(), download);
        assert_eq!(
            read(&guest, db).await.to_string().contains(nested_id),
            access == "readOnly"
        );
        assert_eq!(put(&guest, &nested_put).await, code);
        assert_eq!(put(&guest, &linked().await).await, code);
        check(&owner, db, restrict("inherit"), 200).await;
    }
    check(
        &owner,
        db,
        change(json!({"action":"unlinkSource","targetId":target})),
        200,
    )
    .await;
    assert_eq!(put(&guest, &nested_put).await, 422);
    assert_eq!(get(&guest, &nested_get).await.status(), 200);
    sqlx::query(
        "UPDATE member_file_shares SET role='view',download_allowed=false WHERE file_id=$1",
    )
    .bind(file)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(get(&guest, &duplicate_get).await.status(), 404);
    assert_eq!(put(&guest, &original).await, 404);
    std::fs::remove_dir_all(root).unwrap();
}

// 본문과 셀의 고유 원본을 합산한다. 저장소 실패·복제·교체 중에도 한도를 유지한다.
pub(super) async fn storage(pool: &PgPool, fixture: Fixture) {
    let Fixture {
        key, owner, doc, a, ..
    } = fixture;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let [_, db, row, ..] = database_copy::seed(pool, doc).await;
    run_migrations(pool).await.unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let read = async || {
        owner
            .request(&app, &format!("{path}?pageId={db}"), None)
            .await
            .1
    };
    let snapshot = read().await;
    let source = page(&snapshot, db)["sourceId"].as_str().unwrap();
    let row = page(&snapshot, row)["rowId"].as_str().unwrap();
    let block = snapshot["blocks"][0]["blockId"].as_str().unwrap();
    let edit = async |seq: i32, op: Value| {
        let input = json!({"baseSeq":seq,"changeId":Uuid::new_v4(),"pageId":db,"blockId":block,"operation":op});
        assert_eq!(
            owner
                .request(&app, &format!("{path}/blocks"), Some(&input))
                .await
                .0,
            200
        );
    };
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    edit(
        0,
        change(json!({"action":"setStructureLock","locked":false})),
    )
    .await;
    edit(
        1,
        change(json!({"action":"createProperty","kind":"file","name":"자료"})),
    )
    .await;
    let snapshot = read().await;
    let property = page(&snapshot, db)["properties"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let cell = |seq| {
        format!(
            "{path}/attachments?blockId={block}&baseSeq={seq}&changeId={}&pageId={db}&sourceId={source}&rowId={row}&propertyId={property}",
            Uuid::new_v4()
        )
    };
    let body = |seq| {
        format!(
            "{path}/attachments?blockId={a}&baseSeq={seq}&changeId={}",
            Uuid::new_v4()
        )
    };
    let name = "첨부.txt";
    let mib = 1 << 20;
    let data = vec![b'a'; 10 * mib + 1];
    assert_eq!(upload(&app, &owner, &cell(2), name, &data).await.0, 422);
    // 저장소 경로가 막혀도 정리 예약이 남고 같은 요청을 다시 시도할 수 있다.
    let address = cell(2);
    std::fs::write(&root, []).unwrap();
    assert_eq!(
        upload(&app, &owner, &address, name, &data[..2 * mib])
            .await
            .0,
        500
    );
    std::fs::remove_file(&root).unwrap();
    assert_eq!(read().await["headSeq"], 2);
    assert_eq!(
        sqlx::query("UPDATE docs_package_cleanup SET due_at=now()-interval '1 minute'")
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
        1
    );
    assert_eq!(
        upload(&app, &owner, &address, name, &data[..2 * mib])
            .await
            .0,
        200
    );
    docs_packages::cleanup(pool, &store).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM docs_package_cleanup")
            .fetch_one(pool)
            .await
            .unwrap(),
        0
    );
    for seq in 3..6 {
        assert_eq!(
            upload(&app, &owner, &body(seq), name, &data[..10 * mib])
                .await
                .0,
            200
        );
    }
    assert_eq!(upload(&app, &owner, &body(6), name, "1").await.0, 422);
    assert_eq!(
        upload(&app, &owner, &cell(6), name, &data[..2 * mib + 1])
            .await
            .0,
        422
    );
    assert_eq!(
        upload(&app, &owner, &cell(6), name, &data[..2 * mib])
            .await
            .0,
        200
    );
    edit(
        7,
        json!({"action":"duplicatePage","title":"사본","id":Uuid::new_v4(),"includeData":true}),
    )
    .await;
    assert_eq!(upload(&app, &owner, &cell(8), name, "1").await.0, 422);
    assert_eq!(read().await["headSeq"], 8);
    std::fs::remove_dir_all(root).unwrap();
}
