use super::*;
use naru_adapters::persistence::docs_packages;
use naru_core::application::ports::ObjectStore;
use std::io::Cursor;

fn uuid(value: &Value) -> Uuid {
    serde_json::from_value(value.clone()).unwrap()
}

pub(super) async fn seed(pool: &PgPool, doc: Uuid) -> [Uuid; 8] {
    let ids = std::array::from_fn(|_| Uuid::new_v4());
    let [folder, db, row, inner, leaf, second, note, sibling] = ids;
    sqlx::query(
        "INSERT INTO docs_pages(document_id,id,parent_id,position,title) VALUES
        ($1,$2,NULL,0,'전시'), ($1,$3,$2,0,'행사'), ($1,$4,$3,0,'개막'),
        ($1,$5,$4,0,'촬영'), ($1,$6,$5,0,'녹음'), ($1,$7,$3,1,'폐막'),
        ($1,$8,$2,1,'메모'), ($1,$9,NULL,1,'다음 전시')",
    )
    .bind(doc)
    .bind(folder)
    .bind(db)
    .bind(row)
    .bind(inner)
    .bind(leaf)
    .bind(second)
    .bind(note)
    .bind(sibling)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,page_id,id,position,body,last_seq)
        SELECT document_id,id,gen_random_uuid(),0,CASE WHEN id=$2 THEN '안내' ELSE '' END,0
        FROM docs_pages WHERE document_id=$1",
    )
    .bind(doc)
    .bind(note)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("WITH parent AS (
        UPDATE docs_blocks SET kind='toggle',body='개막식' WHERE document_id=$1 AND page_id=$2 RETURNING id
        ) INSERT INTO docs_blocks(document_id,page_id,id,parent_id,position,body,last_seq)
        SELECT $1,$2,gen_random_uuid(),id,1,'발표',0 FROM parent")
        .bind(doc).bind(row).execute(pool).await.unwrap();
    let [source, nested] = std::array::from_fn(|_| Uuid::new_v4());
    sqlx::query(
        "INSERT INTO docs_databases(document_id,id,page_id,structure_locked)
        VALUES ($1,$2,$3,true),($1,$4,$5,false)",
    )
    .bind(doc)
    .bind(source)
    .bind(db)
    .bind(nested)
    .bind(inner)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO docs_rows(document_id,source_id,source_page_id,page_id) VALUES
        ($1,$2,$3,$4), ($1,$2,$3,$5), ($1,$6,$7,$8)",
    )
    .bind(doc)
    .bind(source)
    .bind(db)
    .bind(row)
    .bind(second)
    .bind(nested)
    .bind(inner)
    .bind(leaf)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO docs_properties(document_id,source_id,kind,name) VALUES
        ($1,$2,'title',NULL),($1,$2,'text','장소'),($1,$2,'checkbox','확정'),
        ($1,$3,'title',NULL),($1,$3,'text','장소'),($1,$2,'number','비용'),($1,$2,'text','비고')",
    )
    .bind(doc)
    .bind(source)
    .bind(nested)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO docs_property_values(document_id,source_id,row_id,property_id,kind,value)
        SELECT $1,r.source_id,r.id,p.id,p.kind,
          CASE WHEN r.page_id=$2 THEN '"별관"'::jsonb
               WHEN p.kind='checkbox' THEN 'false'::jsonb
               WHEN p.kind='number' THEN '"9007199254740993.0010"'::jsonb
               ELSE '"본관"'::jsonb END
        FROM docs_rows r JOIN docs_properties p USING(document_id,source_id)
        WHERE r.document_id=$1 AND r.page_id<>$3 AND p.name<>'비고'"#,
    )
    .bind(doc)
    .bind(leaf)
    .bind(second)
    .execute(pool)
    .await
    .unwrap();
    ids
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
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'view')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async |id: Uuid| {
        let (status, data) = owner
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let [folder, db, row, _, leaf, _, note, sibling] = seed(pool, doc).await;
    let anchor = uuid(&read(leaf).await["blocks"][0]["blockId"]);
    let upload = format!(
        "{path}/attachments?pageId={leaf}&blockId={anchor}&baseSeq=0&changeId={}",
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(
            &app,
            &owner,
            &upload,
            "음성.mp3",
            include_bytes!("../fixtures/notes.mp3")
        )
        .await
        .0,
        200
    );
    let recording = read(leaf).await;
    let [copy, blank] = std::array::from_fn(|_| Uuid::new_v4());
    let request = async |page: Uuid, id: Uuid, include: bool| {
        let original = read(page).await;
        json!({"baseSeq":original["headSeq"],"pageId":page,"blockId":original["blocks"][0]["blockId"],
            "changeId":Uuid::new_v4(),"operation":{"action":"duplicatePage","id":id,"title":"사본","includeData":include}})
    };
    let status = async |body: &Value| owner.request(&app, &ops, Some(body)).await.0;
    let full = request(folder, copy, true).await;
    let schema = request(folder, blank, false).await;
    let original = read(db).await;
    assert_eq!(guest.request(&app, &ops, Some(&full)).await.0, 403);
    for invalid in [row, note] {
        assert_eq!(status(&request(invalid, copy, true).await).await, 422);
    }
    for state in ["locked", "archived", "trashed", "active"] {
        sqlx::query("UPDATE docs_pages SET state=$1 WHERE document_id=$2 AND id=$3")
            .bind(state)
            .bind(doc)
            .bind(leaf)
            .execute(pool)
            .await
            .unwrap();
        if state != "active" {
            assert_eq!(status(&schema).await, 409);
            assert_eq!(status(&full).await, 409);
        }
    }
    // 값 삽입에 실패해도 형제 순서, 페이지, 원본, 속성, 행과 승인 순번은 함께 롤백한다.
    sqlx::query(
        "ALTER TABLE docs_property_values ADD CONSTRAINT copy_failure CHECK (false) NOT VALID",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(status(&full).await, 500);
    sqlx::query("ALTER TABLE docs_property_values DROP CONSTRAINT copy_failure")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(read(db).await, original);
    let (first, retry) = tokio::join!(
        owner.request(&app, &ops, Some(&full)),
        owner.request(&app, &ops, Some(&full))
    );
    assert_eq!(first.0, 200);
    assert_eq!(first.1["seq"], 2);
    assert_eq!(retry, first);
    let mut changed = full.clone();
    changed["operation"]["includeData"] = json!(false);
    assert_eq!(status(&changed).await, 409);
    assert_eq!(status(&schema).await, 409);
    let tree = read(copy).await;
    let pages = tree["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 15);
    assert_eq!(pages[7]["id"], json!(copy));
    assert_eq!(pages[7]["position"], 1);
    assert_eq!(pages[14]["id"], json!(sibling));
    assert_eq!(pages[14]["position"], 2);
    for (i, parent) in [(1, 0), (2, 1), (3, 2), (4, 3), (5, 1), (6, 0)] {
        let src = &pages[i];
        let dst = &pages[i + 7];
        assert_eq!(dst["parentId"], pages[parent + 7]["id"]);
        assert_eq!(dst["title"], src["title"]);
        assert_eq!(dst["position"], src["position"]);
        assert_eq!(dst["structureLocked"], src["structureLocked"]);
        for field in ["id", "sourceId", "titlePropertyId", "rowId"] {
            if !src[field].is_null() {
                assert_ne!(dst[field], src[field]);
                assert!(!dst[field].is_null());
            }
        }
        if !src["rowId"].is_null() {
            assert_eq!(dst["sourceId"], pages[parent + 7]["sourceId"]);
        }
    }
    let copied = read(uuid(&pages[8]["id"])).await;
    let defs = &copied["pages"][8]["properties"];
    assert_eq!(defs.as_array().unwrap().len(), 4);
    for i in 0..4 {
        let before = &original["pages"][1]["properties"][i];
        assert_ne!(defs[i]["id"], before["id"]);
        assert_eq!(defs[i]["kind"], before["kind"]);
        assert_eq!(defs[i]["name"], before["name"]);
    }
    let values = &copied["pages"][9]["values"];
    assert_eq!(values.as_object().unwrap().len(), 3);
    assert_eq!(values[defs[0]["id"].as_str().unwrap()], "본관");
    assert_eq!(values[defs[1]["id"].as_str().unwrap()], false);
    assert_eq!(
        values[defs[2]["id"].as_str().unwrap()],
        "9007199254740993.0010"
    );
    assert!(copied["pages"][12].get("values").is_none());
    let nested = read(uuid(&pages[10]["id"])).await;
    let nested_id = nested["pages"][10]["properties"][0]["id"].as_str().unwrap();
    assert_eq!(nested["pages"][11]["values"][nested_id], "별관");
    let body = read(uuid(&pages[9]["id"])).await;
    assert_ne!(
        body["blocks"][0]["blockId"],
        read(row).await["blocks"][0]["blockId"]
    );
    assert_eq!(body["blocks"][1]["parentId"], body["blocks"][0]["blockId"]);
    assert_eq!(body["blocks"][1]["text"], "발표");
    let audio = read(uuid(&pages[11]["id"])).await;
    assert_eq!(audio["blocks"][1]["media"], recording["blocks"][1]["media"]);
    assert_eq!(audio["blocks"][1]["media"]["mime"], "audio/mpeg");
    assert!(audio["undo"].is_null() && audio["redo"].is_null());
    assert_eq!(read(leaf).await["undo"]["seq"], 1);

    // 구조만 선택하면 행 안의 DB도 통째로 생략하고, 행 밖의 메모는 그대로 복제한다.
    assert_eq!(status(&request(folder, blank, false).await).await, 200);
    let next = read(blank).await;
    let next = next["pages"].as_array().unwrap();
    assert_eq!(next.len(), 18);
    assert_eq!(next[7]["id"], json!(blank));
    assert_eq!(next[8]["parentId"], json!(blank));
    assert_eq!(next[8]["structureLocked"], true);
    assert_eq!(next[9]["parentId"], json!(blank));
    assert_eq!(
        read(uuid(&next[9]["id"])).await["blocks"][0]["text"],
        "안내"
    );
    assert_eq!(next[10]["id"], json!(copy));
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
    assert_eq!(saved["snapshotSeq"], 3);
    assert_eq!(saved["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(saved["pages"][11]["properties"], *defs);
    assert_eq!(saved["pages"][12]["values"], *values);
    assert_eq!(saved["pages"][14]["values"][nested_id], "별관");
    let empty = &saved["pages"][8];
    assert_ne!(empty["sourceId"], pages[1]["sourceId"]);
    assert_ne!(empty["titlePropertyId"], pages[1]["titlePropertyId"]);
    assert_eq!(empty["properties"].as_array().unwrap().len(), 4);
    for i in 0..4 {
        assert_ne!(empty["properties"][i]["id"], defs[i]["id"]);
        assert_eq!(empty["properties"][i]["name"], defs[i]["name"]);
        assert_eq!(empty["properties"][i]["kind"], defs[i]["kind"]);
    }
    // 다른 선택을 동시에 요청한 편집자는 한 건만 승인받으며 권한 회수 후에는 재시도할 수 없다.
    sqlx::query("UPDATE member_file_shares SET role='edit' WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    let a = request(db, Uuid::new_v4(), true).await;
    let b = request(db, Uuid::new_v4(), false).await;
    let send = async |body: &Value| guest.request(&app, &ops, Some(body)).await.0.as_u16();
    let winner = match tokio::join!(send(&a), send(&b)) {
        (200, 409) => &a,
        (409, 200) => &b,
        pair => panic!("경합 결과 오류 {pair:?}"),
    };
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(send(winner).await, 404);
    assert_eq!(read(db).await["headSeq"], 4);
    std::fs::remove_dir_all(root).unwrap();
}
