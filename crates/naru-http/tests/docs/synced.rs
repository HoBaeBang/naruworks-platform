use super::*;
use naru_adapters::persistence::docs_packages;
use std::io::{Cursor, Read};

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
    sqlx::query("UPDATE docs_blocks SET body='기존 문단' WHERE document_id=$1 AND id=$2")
        .bind(doc)
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    run_migrations(pool).await.unwrap();
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES($1,$2,'view',true)")
      .bind(file).bind(guest.member).execute(pool).await.unwrap();
    let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&folder);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let read = async || owner.request(&app, &path, None).await.1;
    let request = |seq: i64, id: Uuid, operation: Value| json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":seq,"operation":operation});
    let apply = async |seq: i64, id: Uuid, operation: Value, status: u16| {
        let (code, res) = owner
            .request(&app, &ops, Some(&request(seq, id, operation)))
            .await;
        assert_eq!(code.as_u16(), status);
        if status == 200 {
            assert_eq!(res["seq"], seq + 1);
        }
    };

    let id = |v: &Value| Uuid::parse_str(v["blockId"].as_str().unwrap()).unwrap();
    let page = Uuid::new_v4();
    let src = Uuid::new_v4();
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO docs_pages(document_id,id,position,title) VALUES ($1,$2,0,'작업 안내')",
    )
    .bind(doc)
    .bind(page)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO docs_blocks(document_id,page_id,id,position,body,marks) VALUES
        ($1,$2,$3,0,'출발 안내','[{"kind":"bold","start":0,"end":2}]'),($1,$2,$4,1,'','[]')"#,
    )
    .bind(doc)
    .bind(page)
    .bind(src)
    .bind(other)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO docs_wikis(document_id) VALUES ($1)")
        .bind(doc)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_wiki_pages(document_id,page_id,member_id,expires_on) VALUES($1,$2,$3,current_date+7)").bind(doc).bind(page).bind(owner.member).execute(pool).await.unwrap();
    let link = |source: Uuid| json!({"action":"linkSynced","source":source});
    let detach = json!({"action":"detachSynced","source":src});
    let edit = json!({"action":"editSynced","source":src,"start":5,"end":5,"text":" 오후"});
    let write = async |seq: i64, text: &str| {
        owner.request(&app,&format!("{path}/changes"),Some(&json!({"changeId":Uuid::new_v4(),"blockId":src,"pageId":page,"baseSeq":seq,"text":text}))).await.0
    };
    let req = request(0, b, link(src));
    assert_eq!(guest.request(&app, &ops, Some(&req)).await.0, 403);
    apply(0, a, link(src), 422).await;
    apply(0, b, link(b), 422).await;
    apply(0, b, link(Uuid::new_v4()), 422).await;
    assert_eq!(owner.request(&app, &ops, Some(&req)).await.0, 200);
    assert_eq!(read().await["blocks"][1]["text"], "출발 안내");
    let view = guest.request(&app, &path, None).await.1;
    assert_eq!(view["blocks"][1]["synced"]["editable"], false);
    assert_eq!(view["blocks"][1]["synced"]["pageId"], json!(page));
    let req = request(1, b, edit.clone());
    for _ in 0..2 {
        let (status, data) = owner.request(&app, &ops, Some(&req)).await;
        assert_eq!(status, 200);
        assert_eq!(data["seq"], 2);
    }
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT expires_on IS NULL FROM docs_wiki_pages WHERE document_id=$1"
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap()
    );
    apply(1, b, detach.clone(), 409).await;
    apply(2, b, json!({"action":"convert","kind":"paragraph"}), 422).await;
    apply(2, b, json!({"action":"split","offset":0}), 422).await;
    apply(2, b, json!({"action":"duplicate"}), 200).await;
    let snapshot = read().await;
    let copy = id(&snapshot["blocks"][2]);
    assert_eq!(snapshot["blocks"][2]["text"], "출발 안내 오후");
    assert_eq!(snapshot["blocks"][2]["marks"][0]["kind"], "bold");
    apply(3, b, detach.clone(), 200).await;
    assert_eq!(read().await["blocks"][1]["marks"][0]["kind"], "bold");
    assert_eq!(write(4, "새 출발").await, 200);
    let after = owner
        .request(&app, &format!("{path}?afterSeq=4"), None)
        .await
        .1;
    assert_eq!(after["blocks"][1]["text"], "출발 안내 오후");
    assert_eq!(after["blocks"][2]["text"], "새 출발");
    let sub = async |seq: i64, op: Value| {
        let mut r = request(seq, src, op);
        r["pageId"] = json!(page);
        owner.request(&app, &ops, Some(&r)).await.0
    };
    let state = |s: &str| json!({"action":"setPageState","id":page,"state":s});
    assert_eq!(sub(5, state("locked")).await, 200);
    let hidden = read().await;
    assert_eq!(hidden["blocks"][2]["text"], "");
    assert!(hidden["blocks"][2]["synced"].is_null());
    assert_eq!(owner.request(&app, &ops, Some(&req)).await.0, 409);
    assert_eq!(sub(6, state("active")).await, 200);
    assert_eq!(sub(7, state("trashed")).await, 200);
    assert_eq!(read().await["blocks"][2]["text"], "");
    apply(8, copy, detach.clone(), 409).await;
    apply(8, a, state("active"), 200).await;
    assert_eq!(read().await["blocks"][2]["text"], "새 출발");
    docs_packages::capture(pool, doc)
        .await
        .unwrap()
        .unwrap()
        .publish(pool, &store)
        .await
        .unwrap();
    let object:String=sqlx::query_scalar("SELECT r.object_key FROM file_revisions r JOIN drive_files f ON r.id=f.current_revision_id WHERE f.item_id=$1")
        .bind(file).fetch_one(pool).await.unwrap();
    let mut zip =
        zip::ZipArchive::new(Cursor::new(std::fs::read(folder.join(object)).unwrap())).unwrap();
    let mut read_zip = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };

    let blocks =
        serde_json::from_str::<Value>(&read_zip("document.json")).unwrap()["blocks"].clone();
    assert_eq!(blocks[2]["kind"], "synced");
    assert_eq!(blocks[2]["syncedSourceId"], json!(src));
    assert_eq!(read_zip("document.md").matches("새 출발").count(), 1);
    assert_eq!(read_zip("blocks.csv").matches(",synced,").count(), 1);
    drop(zip);
    assert_eq!(sub(9, json!({"action":"delete"})).await, 200);
    assert_eq!(read().await["blocks"][2]["text"], "");
    apply(10, copy, edit, 422).await;
    assert_eq!(read().await["headSeq"], 10);
    std::fs::remove_dir_all(folder).unwrap();
}

// 원본을 제한한 행의 하위 페이지에 두고 루트에서 참조한다.
pub(super) async fn rows(pool: &PgPool, fixture: Fixture) {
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
    sqlx::query(
        "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,'edit')",
    )
    .bind(file)
    .bind(guest.member)
    .execute(pool)
    .await
    .unwrap();
    let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let app = router_with_store(pool, &key, LocalObjectStore::new(&folder));
    let [_, db, row, _, leaf, _, _, _] = database_copy::seed(pool, doc).await;
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let source:Uuid=sqlx::query_scalar("UPDATE docs_blocks SET body='원본 전용 문구' WHERE document_id=$1 AND page_id=$2 RETURNING id").bind(doc).bind(leaf).fetch_one(pool).await.unwrap();
    let data = owner
        .request(&app, &format!("{path}?pageId={db}"), None)
        .await
        .1;
    let page = |id: Uuid| {
        data["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == json!(id))
            .unwrap()
    };
    let setup = |seq: i64, id: Uuid, source: Uuid| json!({"changeId":Uuid::new_v4(),"blockId":id,"baseSeq":seq,"operation":{"action":"linkSynced","source":source}});
    let allow = setup(0, a, source);
    assert_eq!(guest.request(&app, &ops, Some(&allow)).await.0, 200);
    assert_eq!(
        owner.request(&app, &ops, Some(&setup(1, b, a))).await.0,
        422
    );
    let check = async |seq: i64, mode: &str| {
        let rule = json!({"changeId":Uuid::new_v4(),"baseSeq":seq,"pageId":db,"blockId":data["blocks"][0]["blockId"],
        "operation":{"action":"database","sourceId":page(db)["sourceId"],"change":{"action":"setRowAccess","memberId":guest.member,"rowId":page(row)["rowId"],"mode":mode}}});
        assert_eq!(owner.request(&app, &ops, Some(&rule)).await.0, 200);
    };
    let edit = |seq: i64, operation: Value| json!({"changeId":Uuid::new_v4(),"baseSeq":seq,"blockId":a,"operation":operation});
    let write = |seq| {
        edit(
            seq,
            json!({"action":"editSynced","source":source,"start":0,"end":0,"text":"변경"}),
        )
    };
    let detach = |seq| edit(seq, json!({"action":"detachSynced","source":source}));
    assert_eq!(owner.request(&app, &ops, Some(&detach(1))).await.0, 422);
    let accepted = write(1);
    assert_eq!(guest.request(&app, &ops, Some(&accepted)).await.0, 200);
    check(2, "readOnly").await;
    let view = guest.request(&app, &path, None).await.1;
    assert_eq!(view["blocks"][0]["text"], "변경원본 전용 문구");
    assert_eq!(view["blocks"][0]["synced"]["editable"], false);
    for req in [&accepted, &allow, &write(3), &detach(3)] {
        assert_eq!(guest.request(&app, &ops, Some(req)).await.0, 422);
    }
    check(3, "hidden").await;
    for url in [path.clone(), format!("{path}?afterSeq=1")] {
        let hidden = guest.request(&app, &url, None).await.1;
        assert_eq!(hidden["blocks"][0]["text"], "");
        assert!(hidden["blocks"][0]["synced"].is_null());
        assert!(!hidden.to_string().contains(&source.to_string()));
        assert!(!hidden.to_string().contains("원본 전용 문구"));
    }
    for req in [&accepted, &allow, &write(4), &detach(4)] {
        assert_eq!(guest.request(&app, &ops, Some(req)).await.0, 422);
    }
    check(4, "inherit").await;
    assert_eq!(guest.request(&app, &ops, Some(&write(3))).await.0, 409);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(guest.request(&app, &ops, Some(&accepted)).await.0, 404);
    assert_eq!(owner.request(&app, &path, None).await.1["headSeq"], 5);
}
