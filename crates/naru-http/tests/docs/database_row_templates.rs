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
    let reader = Client::new(pool, &key, Uuid::new_v4()).await;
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
    .bind(reader.member)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &key, store.clone());
    let path = format!("/api/v1/docs/documents/{doc}");
    let ops = format!("{path}/blocks");
    let [_, db, _, inner, ..] = database_copy::seed(pool, doc).await;
    let read = async |user: &Client, id: Uuid| {
        let (status, data) = user
            .request(&app, &format!("{path}?pageId={id}"), None)
            .await;
        assert_eq!(status, 200);
        data
    };
    let before = read(&owner, db).await;
    run_migrations(pool).await.unwrap();
    assert_eq!(before["pages"], read(&owner, db).await["pages"]);
    let source = &page(&before, db)["sourceId"];

    let request = async |id: Uuid, op: Value| {
        let current = read(&owner, id).await;
        json!({"pageId":id,"blockId":current["blocks"][0]["blockId"],"changeId":Uuid::new_v4(),
            "baseSeq":current["headSeq"],"operation":op})
    };
    let send =
        async |user: &Client, input: &Value| user.request(&app, &ops, Some(input)).await.0.as_u16();
    let change = |op: Value| json!({"action":"database","sourceId":source,"change":op});
    let execute = async |user: &Client, op: Value| send(user, &request(db, op).await).await;

    let lock = |locked: bool| change(json!({"action":"setStructureLock","locked":locked}));
    let save = |id: &Value, title: &str, fields: Value| {
        change(
            json!({"action":"saveRowTemplate","templateId":id,"name":"점검","title":title,"body":"현장 {{date}}\n기록 {{time}}","fields":fields}),
        )
    };
    let empty = || save(&Value::Null, "첫 점검", json!([]));
    assert_eq!(execute(&owner, lock(false)).await, 200);
    assert_eq!(execute(&reader, empty()).await, 403);
    assert_eq!(send(&owner, &request(inner, empty()).await).await, 403);
    for (name, kind) in [
        ("점검일", "date"),
        ("예정", "dateRange"),
        ("제외", "assignee"),
    ] {
        assert_eq!(
            execute(
                &owner,
                change(json!({"action":"createProperty","name":name,"kind":kind}))
            )
            .await,
            200
        );
    }
    assert_eq!(execute(&owner,change(json!({"action":"createProperty","name":"진행","kind":"status","options":[{"name":"예정","stage":"todo"},{"name":"완료","stage":"done"}]}))).await,200);
    assert_eq!(execute(&owner,change(json!({"action":"createProperty","name":"방식","kind":"select","options":[{"name":"방문"}]}))).await,200);
    let cost = &page(&before, db)["properties"][2]["id"];
    assert_eq!(execute(&owner,change(json!({"action":"saveCalculation","kind":"formula","name":"예산","expression":"$1 * 2","inputIds":[cost]}))).await,200);
    let current = read(&owner, db).await;
    let props = &page(&current, db)["properties"];
    let prop = |i: usize| &props[i]["id"];
    let option = &props[7]["options"][0]["id"];
    let field = |i: usize, v: &str| json!({"propertyId":prop(i),"value":v});
    let fields = json!([
        field(0, "내부 {{time}}"),
        field(1, "false"),
        field(2, "-2.50"),
        field(4, "{{date}}"),
        field(5, "{{date}}/{{date}}"),
        field(7, option.as_str().unwrap()),
        field(8, props[8]["options"][0]["id"].as_str().unwrap())
    ]);
    let create = save(&Value::Null, "점검 {{date}} {{time}}", fields.clone());
    let first = request(db, create.clone()).await;
    assert_eq!(send(&owner, &first).await, 200);
    assert_eq!(send(&owner, &first).await, 200);
    assert_eq!(execute(&owner, create).await, 409);
    let initial = read(&guest, db).await;
    let definitions = &page(&initial, db)["rowTemplates"];
    assert_eq!(definitions[0]["fields"], fields);
    let id = &definitions[0]["id"];
    for bad in [
        save(id, "{{member}}", json!([])),
        save(id, "수정", json!([field(0, "A"), field(0, "B")])),
        save(id, "수정", json!([field(6, "유출")])),
        save(id, "수정", json!([field(7, &Uuid::new_v4().to_string())])),
        save(id, "수정", json!([field(4, "{{time}}")])),
    ] {
        assert_eq!(execute(&owner, bad).await, 422);
    }
    assert_eq!(
        page(&read(&owner, db).await, db)["rowTemplates"],
        *definitions
    );
    let delete = change(json!({"action":"deleteProperty","propertyId":prop(4),"confirm":true}));
    assert_eq!(execute(&owner, delete.clone()).await, 409);
    let rename = |options: Value| {
        change(
            json!({"action":"renameProperty","propertyId":prop(7),"name":"단계","options":options}),
        )
    };
    assert_eq!(
        execute(&owner, rename(json!([props[7]["options"][1]]))).await,
        409
    );
    assert_eq!(
        execute(
            &owner,
            rename(json!([{"id":option,"name":"준비","stage":"todo"},props[7]["options"][1]]))
        )
        .await,
        200
    );
    let apply =
        |page: Uuid| change(json!({"action":"applyRowTemplate","templateId":id,"pageId":page}));
    let policy =
        |editable: bool| change(json!({"action":"setSharedStructure","editable":editable}));
    assert_eq!(execute(&owner, policy(false)).await, 200);
    assert_eq!(execute(&guest, empty()).await, 403);
    let row = Uuid::new_v4();
    let enter = request(db, apply(row)).await;
    let race = request(db, apply(Uuid::new_v4())).await;
    assert_eq!(send(&reader, &enter).await, 403);
    let (first, second) = tokio::join!(send(&guest, &enter), send(&guest, &enter));
    assert_eq!((first, second), (200, 200));
    assert_eq!(send(&guest, &race).await, 409);
    let result = read(&owner, row).await;
    let title = page(&result, row)["title"].as_str().unwrap();
    let mut pieces = title.split_whitespace();
    assert_eq!(pieces.next(), Some("점검"));
    let date = pieces.next().unwrap();
    let time = pieces.next().unwrap();
    assert_eq!(result["blocks"][0]["text"], format!("현장 {date}"));
    assert_eq!(result["blocks"][1]["text"], format!("기록 {time}"));
    let val = |i: usize| &page(&result, row)["values"][prop(i).as_str().unwrap()];
    assert_eq!(*val(0), format!("내부 {time}"));
    assert_eq!(*val(1), false);
    assert_eq!(*val(2), "-2.50");
    assert_eq!(*val(4), date);
    assert_eq!(*val(5), format!("{date}/{date}"));
    assert_eq!(*val(7), json!([option]));
    assert_eq!(*val(8), json!([props[8]["options"][0]["id"]]));
    assert_eq!(*val(9), "-5");
    assert_eq!(execute(&owner, apply(row)).await, 409);
    assert_eq!(
        page(&read(&owner, row).await, row)["values"],
        page(&result, row)["values"]
    );
    assert_eq!(execute(&owner, policy(true)).await, 200);
    assert_eq!(execute(&owner, lock(true)).await, 200);
    assert_eq!(send(&guest, &enter).await, 409);
    assert_eq!(execute(&owner, lock(false)).await, 200);
    for state in ["locked", "active"] {
        assert_eq!(
            execute(
                &owner,
                json!({"action":"setPageState","id":db,"state":state})
            )
            .await,
            200
        );
        if state == "locked" {
            assert_eq!(execute(&owner, apply(Uuid::new_v4())).await, 409);
        }
    }
    for mode in ["hidden", "readOnly", "inherit"] {
        assert_eq!(execute(&owner,change(json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":prop(0),"mode":mode}))).await,200);
        let view = read(&guest, db).await;
        if mode == "inherit" {
            continue;
        }
        if mode == "hidden" {
            for label in [id.as_str().unwrap(), "현장 {{date}}", "내부"] {
                assert!(!view.to_string().contains(label));
            }
        } else {
            assert_eq!(page(&view, db)["rowTemplates"], *definitions);
        }
        assert_eq!(execute(&guest, apply(Uuid::new_v4())).await, 403);
        assert_eq!(execute(&guest, empty()).await, 403);
        assert_eq!(send(&guest, &enter).await, 403);
    }
    for mode in ["hidden", "readOnly", "inherit"] {
        assert_eq!(execute(&owner,change(json!({"action":"setRowAccess","memberId":guest.member,"rowId":page(&result,row)["rowId"],"mode":mode}))).await,200);
        if mode != "inherit" {
            assert_eq!(send(&guest, &enter).await, 403);
            assert_eq!(execute(&guest, empty()).await, 403);
        }
    }
    // 셀 저장 실패 시 앞서 만든 행, 본문, 셀과 승인 순번이 모두 취소된다.
    let snapshot = read(&owner, db).await;
    sqlx::query(
        "ALTER TABLE docs_property_values ADD CONSTRAINT creation_failure CHECK (false) NOT VALID",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_ne!(execute(&guest, apply(Uuid::new_v4())).await, 200);
    sqlx::query("ALTER TABLE docs_property_values DROP CONSTRAINT creation_failure")
        .execute(pool)
        .await
        .unwrap();
    let after = read(&owner, db).await;
    assert_eq!(snapshot["headSeq"], after["headSeq"]);
    assert_eq!(snapshot["pages"], after["pages"]);
    for data in [false, true] {
        let copy = Uuid::new_v4();
        assert_eq!(
            execute(
                &owner,
                json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"사본"})
            )
            .await,
            200
        );
        let now = read(&guest, copy).await;
        let copied = page(&now, copy);
        let template = &copied["rowTemplates"][0];
        assert_ne!(&template["id"], id);
        assert_eq!(
            template["fields"][5]["value"],
            copied["properties"][7]["options"][0]["id"]
        );
        assert_ne!(&template["fields"][5]["value"], option);
        assert_eq!(
            template["fields"][0]["propertyId"],
            copied["properties"][0]["id"]
        );
        let mut op = apply(Uuid::new_v4());
        op["sourceId"] = copied["sourceId"].clone();
        assert_eq!(send(&owner, &request(copy, op.clone()).await).await, 403);
        op["change"]["templateId"] = template["id"].clone();
        assert_eq!(send(&owner, &request(copy, op).await).await, 200);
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

    assert_eq!(page(&saved, db)["rowTemplates"], *definitions);
    assert_eq!(page(&saved, row)["title"], title);
    assert_eq!(execute(&owner, save(id, "새 제목", json!([]))).await, 200);
    assert_eq!(send(&guest, &enter).await, 409);
    let removed = request(
        db,
        change(json!({"action":"deleteRowTemplate","templateId":id})),
    )
    .await;
    assert_eq!(send(&owner, &removed).await, 200);
    assert_eq!(send(&owner, &removed).await, 200);
    assert_eq!(execute(&owner, apply(Uuid::new_v4())).await, 403);
    assert_eq!(page(&read(&owner, row).await, row)["title"], title);
    assert_eq!(execute(&owner, delete).await, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &enter).await, 200);
    std::fs::remove_dir_all(root).unwrap();
}
