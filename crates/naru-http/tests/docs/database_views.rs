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
    let [_, db, row, nested, _, _, _, _] = database_copy::seed(pool, doc).await;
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
        assert_eq!(
            send(user, &input).await,
            code,
            "{}",
            input["operation"]["change"]["action"]
        );
    };
    let before = read(&owner, db).await;
    let source = &page(&before, db)["sourceId"];
    let first = &page(&before, row)["rowId"];

    let change =
        |source: &Value, c: Value| json!({"action":"database","sourceId":source,"change":c});
    let lock = |s: &Value, locked| change(s, json!({"action":"setStructureLock","locked":locked}));
    let state = |id: Uuid, state: &str| json!({"action":"setPageState","id":id,"state":state});
    check(&owner, db, lock(source, false), 200).await;
    let property = async |id: Uuid, name: &str| {
        page(&read(&owner, id).await, id)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    run_migrations(pool).await.unwrap();
    let cost = property(db, "비용").await;
    let other_field = property(nested, "장소").await;
    let title = &page(&before, db)["titlePropertyId"];
    let action = |cmd: Value| change(source, cmd);
    check(&owner,db,action(json!({"action":"createProperty","name":"분류","kind":"select","options":[{"name":"낮"},{"name":"밤"}]})),200).await;
    let tag = property(db, "분류").await;
    let options = async |id| {
        page(&read(&owner, id).await, id)["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "분류")
            .unwrap()["options"]
            .clone()
    };
    let opts = options(db).await;
    let settings = json!({"kind":"table","name":"공개 조건","search":"","matchAny":true,
        "filters":[{"propertyId":tag,"operator":"has","value":opts[0]["id"]},
            {"propertyId":cost,"operator":"gt","value":"0"}],
        "groupBy":tag,
        "aggregates":[{"propertyId":title,"operator":"count","value":""},
            {"propertyId":cost,"operator":"sum","value":""},
            {"propertyId":cost,"operator":"average","value":""},
            {"propertyId":cost,"operator":"min","value":""},
            {"propertyId":cost,"operator":"max","value":""}],
        "colors":[{"propertyId":tag,"operator":"has","value":opts[0]["id"],"color":"green"},
            {"propertyId":cost,"operator":"gt","value":"1234567890.00012","color":"amber"}],
        "sorts":[{"propertyId":cost,"operator":"desc","value":""},{"propertyId":title,"operator":"asc","value":""}]});
    let save = |shared: bool, data: &Value| {
        action(json!({"action":"saveView","shared":shared,"settings":data}))
    };
    let mut private = settings.clone();
    private["kind"] = json!("list");
    private["search"] = json!("개인 검색어");
    private["colors"][1]["value"] = json!("404040.1234567");
    private["name"] = json!("개인 이름");
    let views = async |user: &Client| page(&read(user, db).await, db)["views"].clone();
    check(&other, db, save(false, &private), 403).await;
    check(&guest, db, save(true, &private), 422).await;
    for (key, value) in [
        ("propertyId", json!(other_field)),
        ("operator", json!("gt")),
        ("value", json!(Uuid::new_v4())),
    ] {
        let mut invalid = settings.clone();
        invalid["filters"][0][key] = value;
        check(&owner, db, save(true, &invalid), 422).await;
    }
    for (part, value) in [
        ("groupBy", json!(other_field)),
        (
            "colors",
            json!([{"propertyId":cost,"operator":"gt","value":"0","color":"invisible"}]),
        ),
        (
            "colors",
            json!([{"propertyId":cost,"operator":"desc","value":"","color":"blue"}]),
        ),
        (
            "colors",
            json!([{"propertyId":tag,"operator":"has","value":Uuid::new_v4(),"color":"red"}]),
        ),
        ("filters", settings["colors"].clone()),
        (
            "aggregates",
            json!([{"propertyId":title,"operator":"sum","value":""}]),
        ),
        (
            "aggregates",
            json!([settings["aggregates"][0], settings["aggregates"][0]]),
        ),
        (
            "aggregates",
            json!([{"propertyId":cost,"operator":"sum","value":"1"}]),
        ),
        (
            "aggregates",
            json!([{"propertyId":cost,"operator":"sum","value":"","color":"red"}]),
        ),
    ] {
        let mut invalid = settings.clone();
        invalid[part] = value;
        check(&owner, db, save(true, &invalid), 422).await;
    }
    for (kind, group) in [
        ("board", Value::Null),
        ("board", json!(cost)),
        ("board", json!(other_field)),
        ("calendar", json!(tag)),
    ] {
        let mut invalid = settings.clone();
        invalid["kind"] = json!(kind);
        invalid["groupBy"] = group;
        check(&owner, db, save(true, &invalid), 422).await;
    }
    let approved = request(db, save(false, &private)).await;
    assert_eq!(send(&guest, &approved).await, 200);
    assert_eq!(send(&guest, &approved).await, 200);
    let mut reused = approved.clone();
    reused["operation"]["change"]["settings"]["name"] = json!("다른 이름");
    assert_eq!(send(&guest, &reused).await, 409);
    let mine = &views(&guest).await[0];
    assert_eq!(mine["settings"], private);
    assert!(views(&owner).await.is_null());
    let delete = |view: &Value| {
        action(
            json!({"action":"deleteView","viewId":view["id"],"shared":view["shared"],"confirm":true}),
        )
    };
    check(&owner, db, delete(mine), 422).await;
    let shared = request(db, save(true, &settings)).await;
    assert_eq!(send(&guest, &shared).await, 200);
    let public = &views(&owner).await[0];
    assert_eq!(public["settings"], settings);
    assert_eq!(views(&other).await[0], *public);
    assert_eq!(views(&guest).await.as_array().unwrap().len(), 2);
    let update = |name: &str| {
        let mut op = save(true, &settings);
        op["change"]["viewId"] = public["id"].clone();
        op["change"]["settings"]["name"] = json!(name);
        op
    };
    let a = request(db, update("보기 가")).await;
    let b = request(db, update("보기 나")).await;
    let race = tokio::join!(send(&owner, &a), send(&guest, &b));
    assert!(matches!(race, (200, 409) | (409, 200)));
    assert_eq!(views(&owner).await[0]["id"], public["id"]);
    let access =
        |editable: bool| action(json!({"action":"setSharedStructure","editable":editable}));
    check(&owner, db, access(false), 200).await;
    assert_eq!(send(&guest, &shared).await, 403);
    check(&guest, db, delete(public), 403).await;
    check(&owner, db, lock(source, true), 200).await;
    check(&owner, db, update("공용"), 409).await;
    check(&guest, db, save(false, &settings), 200).await;
    check(&owner, db, lock(source, false), 200).await;
    check(&owner, db, access(true), 200).await;
    check(&owner, db, state(db, "locked"), 200).await;
    assert_ne!(send(&guest, &approved).await, 200);
    check(&owner, db, state(db, "active"), 200).await;
    let column = |mode: &str| {
        action(
            json!({"action":"setColumnAccess","propertyId":cost,"memberId":guest.member,"mode":mode}),
        )
    };
    let restrict = |mode: &str| {
        action(json!({"action":"setRowAccess","rowId":first,"memberId":guest.member,"mode":mode}))
    };
    check(&owner, db, column("hidden"), 200).await;
    assert!(views(&guest).await.is_null());
    assert_ne!(send(&guest, &approved).await, 200);
    check(&guest, db, save(false, &settings), 422).await;
    let (_, delta) = guest
        .request(&app, &format!("{path}?pageId={db}&afterSeq=0"), None)
        .await;
    assert!(!delta.to_string().contains("개인 검색어"));
    assert!(!delta.to_string().contains("1234567890.00012"));
    for part in ["groupBy", "aggregates", "colors"] {
        let mut hidden = json!({"kind":"table","name":"숨김 검사","search":"","matchAny":false,
            "filters":[],"sorts":[]});
        hidden[part] = if part == "groupBy" {
            json!(cost)
        } else {
            settings[part].clone()
        };
        check(&guest, db, save(false, &hidden), 422).await;
    }
    check(&owner, db, column("inherit"), 200).await;
    check(&owner, db, restrict("hidden"), 200).await;
    assert!(
        views(&guest)
            .await
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["shared"] == false)
    );
    check(&owner, db, restrict("inherit"), 200).await;
    check(
        &owner,
        db,
        action(json!({"action":"renameProperty","propertyId":cost,"name":"금액"})),
        200,
    )
    .await;
    // 같은 보기 ID를 유지해 형식을 바꾸고, 보드가 쓰는 셀 명령의 경합과 재전송을 확인한다.
    for kind in ["gallery", "list", "board"] {
        let mut next = update("공개 조건");
        next["change"]["settings"]["kind"] = json!(kind);
        check(&owner, db, next, 200).await;
        let saved = &views(&guest).await;
        let v = saved
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == public["id"])
            .unwrap();
        assert_eq!(v["settings"]["kind"], kind);
        assert_eq!(v["settings"]["groupBy"], tag);
    }
    let moved = |i: usize| {
        action(json!({"action":"setValue","propertyId":tag,"rowId":first,"value":[opts[i]["id"]]}))
    };
    let a = request(db, moved(0)).await;
    let b = request(db, moved(1)).await;
    let race = tokio::join!(send(&guest, &a), send(&owner, &b));
    let winner = match race {
        (200, 409) => {
            assert_eq!(send(&guest, &a).await, 200);
            0
        }
        (409, 200) => {
            assert_eq!(send(&owner, &b).await, 200);
            1
        }
        _ => panic!("카드 이동 경합 실패 {race:?}"),
    };
    assert_eq!(
        page(&read(&guest, db).await, row)["values"][&tag],
        json!([opts[winner]["id"]])
    );
    for mode in ["readOnly", "hidden"] {
        check(&owner, db, restrict(mode), 200).await;
        let attempt = request(db, moved(1 - winner)).await;
        assert_eq!(send(&guest, &attempt).await, 403);
    }
    check(&owner, db, restrict("inherit"), 200).await;
    for mode in ["readOnly", "hidden", "inherit"] {
        check(&owner,db,action(json!({"action":"setColumnAccess","propertyId":tag,"memberId":guest.member,"mode":mode})),200).await;
        if mode != "inherit" {
            let attempt = request(db, moved(1 - winner)).await;
            assert_eq!(send(&guest, &attempt).await, 403);
        }
        if mode == "hidden" {
            assert!(views(&guest).await.is_null());
        }
    }
    for id in [row, db] {
        check(&owner, id, state(id, "locked"), 200).await;
        let attempt = request(db, moved(1 - winner)).await;
        assert_eq!(send(&guest, &attempt).await, 409);
        check(&owner, id, state(id, "active"), 200).await;
    }
    let clear = request(
        db,
        action(json!({"action":"clearValue","propertyId":tag,"rowId":first})),
    )
    .await;
    assert_eq!(send(&guest, &clear).await, 200);
    assert_eq!(send(&guest, &clear).await, 200);
    assert!(page(&read(&guest, db).await, row)["values"][&tag].is_null());
    check(&owner, db, moved(0), 200).await;
    let history:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM docs_changes WHERE document_id=$1 AND block_operation ~ '개인 검색어|개인 이름|공개 조건|404040[.]1234567|1234567890[.]00012')").bind(doc).fetch_one(pool).await.unwrap();
    assert!(!history);
    for (kind, name) in [("date", "개막일"), ("dateRange", "운영 기간")] {
        check(
            &owner,
            db,
            action(json!({"action":"createProperty","kind":kind,"name":name})),
            200,
        )
        .await;
    }
    let day = property(db, "개막일").await;
    let span = property(db, "운영 기간").await;
    let schedule = |kind: &str, id: &str, name: &str| {
        let mut next = settings.clone();
        next["kind"] = json!(kind);
        next["dateBy"] = json!(id);
        next["name"] = json!(name);
        next
    };
    for (kind, id) in [
        ("table", &day),
        ("calendar", &cost),
        ("timeline", &other_field),
        ("board", &span),
    ] {
        check(
            &owner,
            db,
            save(true, &schedule(kind, id, "잘못된 기준")),
            422,
        )
        .await;
    }
    let plans = [
        schedule("calendar", &day, "개막 달력"),
        schedule("timeline", &span, "운영 계획"),
    ];
    for plan in &plans {
        check(&owner, db, save(true, plan), 200).await;
    }
    let personal = schedule("calendar", &span, "나만의 일정");
    check(&guest, db, save(false, &personal), 200).await;
    let private_plan = views(&guest)
        .await
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(private_plan["settings"], personal);
    assert!(!views(&owner).await.to_string().contains("나만의 일정"));
    let event = |value: &str| {
        action(json!({"action":"setValue","propertyId":span,"rowId":first,"value":value}))
    };
    check(&owner, db, event("2028-02-29/2028-02-28"), 422).await;
    check(&owner, db, event("2027-02-29/2027-03-01"), 422).await;
    let dates = "2028-02-29/2028-03-02";
    let valid = request(db, event(dates)).await;
    let outdated = request(db, event("2028-12-31/2029-01-02")).await;
    assert_eq!(send(&guest, &valid).await, 200);
    assert_eq!(send(&guest, &valid).await, 200);
    assert_eq!(send(&owner, &outdated).await, 409);
    for mode in ["readOnly", "hidden", "inherit"] {
        check(&owner,db,action(json!({"action":"setColumnAccess","propertyId":span,"memberId":guest.member,"mode":mode})),200).await;
        if mode != "inherit" {
            assert_eq!(send(&guest, &valid).await, 403);
            check(&guest, db, event("2028-12-31/2029-01-02"), 403).await;
        }
        if mode == "hidden" {
            check(&guest, db, save(false, &personal), 422).await;
            let data = read(&guest, db).await.to_string();
            for text in [&span, "운영 기간", "나만의 일정", "운영 계획", dates] {
                assert!(!data.contains(text));
            }
        }
    }
    for id in [row, db] {
        check(&owner, id, state(id, "locked"), 200).await;
        check(&guest, db, event("2028-12-31/2029-01-02"), 409).await;
        check(&owner, id, state(id, "active"), 200).await;
    }
    assert_eq!(page(&read(&guest, db).await, row)["values"][&span], dates);
    let mut chart = settings.clone();
    chart["name"] = json!("분류별 금액");
    chart["kind"] = json!("bar");
    chart["aggregates"].as_array_mut().unwrap().swap(0, 1);
    let mut invalid = chart.clone();
    invalid["aggregates"] = json!([]);
    check(&owner, db, save(true, &invalid), 422).await;
    check(&owner, db, save(true, &chart), 200).await;
    let chart_id = views(&owner).await[3]["id"].clone();
    for kind in ["number", "line", "donut"] {
        chart["kind"] = json!(kind);
        let mut op = save(true, &chart);
        op["change"]["viewId"] = chart_id.clone();
        let update = request(db, op).await;
        assert_eq!(send(&owner, &update).await, 200);
        assert_eq!(send(&owner, &update).await, 200);
        let actual = &views(&owner).await[3];
        assert_eq!(actual["settings"], chart);
        assert!(actual["missingMetric"].is_null());
    }
    let mut dashboard = chart.clone();
    dashboard["kind"] = json!("dashboard");
    dashboard["name"] = json!("비용 현황판");
    dashboard["aggregates"].as_array_mut().unwrap().truncate(2);
    dashboard["widgets"] = json!([{"kind":"bar","aggregate":0},{"kind":"number","aggregate":1},{"kind":"donut","aggregate":0}]);
    for widgets in [
        json!([]),
        json!([{"kind":"line","aggregate":0}]),
        json!([{"kind":"table","aggregate":1},{"kind":"line","aggregate":0}]),
        json!([{"kind":"number","aggregate":2},{"kind":"bar","aggregate":0}]),
        json!([{"kind":"line"},{"kind":"bar","aggregate":0}]),
        json!(vec![dashboard["widgets"][0].clone(); 9]),
    ] {
        let mut bad = dashboard.clone();
        bad["widgets"] = widgets;
        check(&owner, db, save(true, &bad), 422).await;
    }
    let mut bad = dashboard.clone();
    bad["kind"] = json!("bar");
    check(&owner, db, save(true, &bad), 422).await;
    check(&owner, db, lock(source, true), 200).await;
    check(&owner, db, save(true, &dashboard), 409).await;
    check(&owner, db, lock(source, false), 200).await;
    check(&owner, db, save(true, &dashboard), 200).await;
    let dashboard_id = views(&owner).await[4]["id"].clone();
    dashboard["widgets"][0]["kind"] = json!("line");
    let mut change_dashboard = save(true, &dashboard);
    change_dashboard["change"]["viewId"] = dashboard_id.clone();
    let current = request(db, change_dashboard.clone()).await;
    let stale = request(db, change_dashboard).await;
    assert_eq!(send(&owner, &current).await, 200);
    assert_eq!(send(&owner, &current).await, 200);
    assert_eq!(send(&guest, &stale).await, 409);
    assert_eq!(
        views(&guest).await.as_array().unwrap().last().unwrap()["settings"],
        dashboard
    );
    let mut personal_board = dashboard.clone();
    personal_board["name"] = json!("개인 현황판");
    personal_board["search"] = json!("개인 대시보드 검색어");
    check(&guest, db, save(false, &personal_board), 200).await;
    let guest_dashboard = views(&guest)
        .await
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(guest_dashboard["settings"], personal_board);
    assert!(!views(&owner).await.to_string().contains("개인 현황판"));
    let mut only_me = chart.clone();
    only_me["name"] = json!("나만의 지표");
    only_me["search"] = json!("차트 검색어");
    check(&guest, db, save(false, &only_me), 200).await;
    let private_chart = views(&guest)
        .await
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(private_chart["settings"], only_me);
    assert!(!views(&owner).await.to_string().contains("나만의 지표"));
    check(&owner, db, column("hidden"), 200).await;
    assert!(!views(&guest).await.to_string().contains("지표"));
    assert!(!views(&guest).await.to_string().contains("분류별 금액"));
    check(&guest, db, save(false, &only_me), 422).await;
    assert!(!views(&guest).await.to_string().contains("현황판"));
    check(&guest, db, save(false, &personal_board), 422).await;
    check(&owner, db, column("inherit"), 200).await;
    check(&owner, db, restrict("hidden"), 200).await;
    assert!(!views(&guest).await.to_string().contains("분류별 금액"));
    check(&owner, db, restrict("inherit"), 200).await;
    assert_eq!(
        views(&guest)
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["settings"]["kind"] == "dashboard")
            .count(),
        2
    );
    for (kind, name) in [("location", "집결 지점"), ("place", "행사장")] {
        check(
            &owner,
            db,
            action(json!({"action":"createProperty","kind":kind,"name":name})),
            200,
        )
        .await;
    }
    let point = property(db, "집결 지점").await;
    let place = property(db, "행사장").await;
    let mut map = settings.clone();
    map["name"] = json!("행사 지도");
    map["kind"] = json!("map");
    check(&owner, db, save(true, &map), 422).await;
    for id in [&cost, &other_field] {
        map["locationBy"] = json!(id);
        check(&owner, db, save(true, &map), 422).await;
    }
    map["locationBy"] = json!(place);
    let mut wrong = map.clone();
    wrong["kind"] = json!("table");
    check(&owner, db, save(true, &wrong), 422).await;
    let mut my_map = map.clone();
    my_map["locationBy"] = json!(point);
    my_map["name"] = json!("개인 지도");
    check(&guest, db, save(false, &my_map), 200).await;
    let private_map = views(&guest)
        .await
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(private_map["settings"], my_map);
    check(&owner, db, save(true, &map), 200).await;
    let pin_access = |mode: &str| {
        action(json!({
            "action":"setColumnAccess", "propertyId":point, "memberId":guest.member, "mode":mode
        }))
    };
    check(&owner, db, pin_access("hidden"), 200).await;
    assert!(!views(&guest).await.to_string().contains("지도"));
    check(&guest, db, save(false, &my_map), 422).await;
    check(&owner, db, pin_access("inherit"), 200).await;
    let venue = "전시장\n90,-180";
    check(
        &owner,
        db,
        action(json!({"action":"setValue","propertyId":place,"rowId":first,"value":venue})),
        200,
    )
    .await;
    for data in [false, true] {
        let copy = Uuid::new_v4();
        check(
            &owner,
            db,
            json!({"action":"duplicatePage","id":copy,"includeData":data,"title":"행사 사본"}),
            200,
        )
        .await;
        let snapshot = read(&guest, copy).await;
        let copied = &page(&snapshot, copy)["views"];
        assert_eq!(copied.as_array().unwrap().len(), 6);
        assert_eq!(copied[5]["settings"]["kind"], "map");
        assert_eq!(
            copied[5]["settings"]["locationBy"],
            property(copy, "행사장").await
        );
        assert_ne!(copied[5]["settings"]["locationBy"], place);
        assert_eq!(copied[4]["settings"]["widgets"], dashboard["widgets"]);
        assert_eq!(
            copied[4]["settings"]["aggregates"][0]["propertyId"],
            property(copy, "금액").await
        );
        assert_eq!(
            copied[4]["settings"]["aggregates"][1]["propertyId"],
            page(&snapshot, copy)["titlePropertyId"]
        );
        assert!(copied[3]["missingMetric"].is_null());
        assert_eq!(copied[3]["settings"]["kind"], "donut");
        assert_eq!(
            copied[3]["settings"]["aggregates"][0]["propertyId"],
            property(copy, "금액").await
        );
        assert_eq!(
            copied[3]["settings"]["groupBy"],
            property(copy, "분류").await
        );
        assert_eq!(copied[3]["settings"]["aggregates"][0]["operator"], "sum");
        for (i, name) in ["개막일", "운영 기간"].iter().enumerate() {
            let copy_plan = &copied[i + 1]["settings"];
            assert_eq!(copy_plan["kind"], plans[i]["kind"]);
            assert_eq!(copy_plan["dateBy"], property(copy, name).await);
            assert_ne!(copy_plan["dateBy"], plans[i]["dateBy"]);
            assert_eq!(copy_plan["groupBy"], property(copy, "분류").await);
        }
        assert_ne!(copied[0]["id"], public["id"]);
        let config = &copied[0]["settings"];
        assert_eq!(config["kind"], "board");
        let copied_row = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["parentId"] == json!(copy) && p["title"] == "개막");
        if data {
            assert_eq!(
                copied_row.unwrap()["values"][property(copy, "행사장").await.as_str()],
                venue
            );
            assert_eq!(
                copied_row.unwrap()["values"][property(copy, "운영 기간").await.as_str()],
                dates
            );
            assert_eq!(
                copied_row.unwrap()["values"][config["groupBy"].as_str().unwrap()],
                json!([options(copy).await[0]["id"]])
            );
        } else {
            assert!(copied_row.is_none());
        }
        assert_eq!(config["filters"][0]["value"], options(copy).await[0]["id"]);
        assert_ne!(config["filters"][0]["value"], opts[0]["id"]);
        assert_eq!(config["groupBy"], property(copy, "분류").await);
        assert_eq!(config["colors"][0]["propertyId"], config["groupBy"]);
        assert_eq!(config["colors"][0]["value"], options(copy).await[0]["id"]);
        assert_eq!(config["colors"][0]["color"], "green");
        assert_eq!(config["colors"][1]["color"], "amber");
        assert_eq!(
            config["colors"][1]["propertyId"],
            property(copy, "금액").await
        );
        assert_eq!(
            config["aggregates"][0]["propertyId"],
            page(&snapshot, copy)["titlePropertyId"]
        );
        for i in 1..=4 {
            assert_eq!(
                config["aggregates"][i]["propertyId"],
                config["sorts"][0]["propertyId"]
            );
        }
        assert_eq!(
            config["sorts"][0]["propertyId"],
            property(copy, "금액").await
        );
        assert_eq!(
            config["sorts"][1]["propertyId"],
            page(&snapshot, copy)["titlePropertyId"]
        );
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
    assert_eq!(page(&saved, db)["views"], views(&owner).await);
    assert_eq!(page(&saved, db)["views"][0]["settings"]["kind"], "board");
    assert!(!saved.to_string().contains("개인 검색어"));
    assert!(!saved.to_string().contains("개인 이름"));
    assert!(!saved.to_string().contains("404040.1234567"));
    assert!(!saved.to_string().contains("나만의 일정"));
    let saved_views = &page(&saved, db)["views"];
    for (i, plan) in plans.iter().enumerate() {
        assert_eq!(saved_views[i + 1]["settings"], *plan);
    }
    assert_eq!(saved_views[3]["settings"], chart);
    assert!(!saved.to_string().contains("나만의 지표"));
    assert!(!saved.to_string().contains("차트 검색어"));
    assert_eq!(saved_views[4]["settings"], dashboard);
    assert!(!saved.to_string().contains("개인 현황판"));
    assert!(!saved.to_string().contains("개인 대시보드 검색어"));
    assert_eq!(saved_views[5]["settings"], map);
    assert!(!saved.to_string().contains("개인 지도"));
    check(&guest, db, delete(&private_map), 200).await;
    check(
        &owner,
        db,
        action(json!({"action":"deleteProperty","propertyId":place,"confirm":true})),
        200,
    )
    .await;
    let maps = views(&owner).await;
    assert!(maps[5]["settings"]["locationBy"].is_null());
    check(&owner, db, save(true, &maps[5]["settings"]), 422).await;
    check(&owner, db, delete(&maps[5]), 200).await;
    check(&guest, db, delete(&guest_dashboard), 200).await;
    check(&guest, db, delete(&private_chart), 200).await;
    check(&guest, db, delete(&private_plan), 200).await;
    check(
        &owner,
        db,
        action(json!({"action":"deleteProperty","propertyId":span,"confirm":true})),
        200,
    )
    .await;
    let cleaned = views(&owner).await;
    assert!(cleaned[2]["settings"]["dateBy"].is_null());
    assert_eq!(cleaned[2]["settings"]["groupBy"], tag);
    assert_eq!(cleaned[1]["settings"]["dateBy"], day);
    for i in [1, 2] {
        check(&owner, db, delete(&cleaned[i]), 200).await;
    }
    let remove_option = action(
        json!({"action":"renameProperty","propertyId":tag,"name":"분류","options":[opts[1]]}),
    );
    check(&owner, db, remove_option.clone(), 409).await;
    check(
        &owner,
        db,
        action(json!({"action":"clearValue","propertyId":tag,"rowId":first})),
        200,
    )
    .await;
    check(&owner, db, remove_option, 200).await;
    check(&owner, db, moved(0), 422).await;
    check(
        &owner,
        db,
        action(json!({"action":"deleteProperty","propertyId":cost,"confirm":true})),
        200,
    )
    .await;
    assert!(page(&read(&owner, db).await, row)["values"][&tag].is_null());
    let after = views(&owner).await;
    assert_eq!(after[1]["missingMetric"], true);
    assert_eq!(
        after[1]["settings"]["aggregates"],
        json!([settings["aggregates"][0]])
    );
    assert_eq!(
        after[2]["settings"]["widgets"],
        json!([{"kind":"line"},{"kind":"number","aggregate":0},{"kind":"donut"}])
    );
    assert_eq!(
        after[2]["settings"]["aggregates"],
        json!([settings["aggregates"][0]])
    );
    check(&owner, db, save(true, &after[2]["settings"]), 422).await;
    check(&owner, db, delete(&after[2]), 200).await;
    check(&owner, db, delete(&after[1]), 200).await;
    assert_eq!(after[0]["settings"]["groupBy"], tag);
    assert!(after[0]["settings"]["colors"].is_null());
    assert_eq!(
        after[0]["settings"]["aggregates"],
        json!([settings["aggregates"][0]])
    );
    check(
        &owner,
        db,
        action(json!({"action":"deleteProperty","propertyId":tag,"confirm":true})),
        200,
    )
    .await;
    assert!(views(&owner).await[0]["settings"]["groupBy"].is_null());
    assert_eq!(after[0]["settings"]["filters"], json!([]));
    assert_eq!(after[0]["settings"]["sorts"], json!([settings["sorts"][1]]));
    // 체크·기록·롤업을 참조해 둔 뒤 값 변경과 열 삭제가 각 조건에만 반영되는지 확인한다.
    let flag = property(db, "확정").await;
    let mut references = vec![flag.clone()];
    for (kind, label) in [
        ("autoNumber", "번호"),
        ("createdBy", "생성자"),
        ("createdAt", "생성일"),
        ("editedBy", "수정자"),
        ("editedAt", "수정일"),
    ] {
        check(
            &owner,
            db,
            action(json!({"action":"createProperty","kind":kind,"name":label})),
            200,
        )
        .await;
        let id = property(db, label).await;
        let renamed = format!("기록 {label}");
        check(
            &owner,
            db,
            action(json!({"action":"renameProperty","propertyId":id,"name":renamed})),
            200,
        )
        .await;
        assert_eq!(property(db, &renamed).await, id);
        references.push(id);
    }
    let target = &page(&before, nested)["sourceId"];
    check(
        &owner,
        db,
        action(json!({"action":"createRelation","targetId":target,
        "name":"촬영 목록","inverseName":"행사 목록"})),
        200,
    )
    .await;
    let relation = property(db, "촬영 목록").await;
    let inverse = property(nested, "행사 목록").await;
    check(
        &owner,
        db,
        action(
            json!({"action":"saveCalculation","kind":"rollup","name":"촬영 수",
        "expression":"count","inputIds":[relation]}),
        ),
        200,
    )
    .await;
    let count = property(db, "촬영 수").await;
    let sorts: Vec<_> = references
        .iter()
        .chain([&relation, &count])
        .map(|id| json!({"propertyId":id,"operator":"asc","value":""}))
        .collect();
    let config = json!({"kind":"line","name":"촬영 기록","search":"","matchAny":false,
        "groupBy":relation,"aggregates":[{"propertyId":count,"operator":"sum","value":""}],
        "colors":[{"propertyId":count,"operator":"gt","value":"0","color":"blue"}],
        "filters":[{"propertyId":flag,"operator":"checked","value":""},
        {"propertyId":relation,"operator":"contains","value":"공유 필터 문구"}],"sorts":sorts});
    check(&owner, db, save(true, &config), 200).await;
    let mut stats = config.clone();
    stats["name"] = json!("촬영 대시보드");
    stats["kind"] = json!("dashboard");
    stats["widgets"] = json!([{"kind":"line","aggregate":0},{"kind":"number","aggregate":0}]);
    check(&owner, db, save(true, &stats), 200).await;
    let mut feed = config.clone();
    feed["kind"] = json!("feed");
    feed["name"] = json!("촬영 피드");
    check(&guest, db, save(false, &feed), 200).await;
    assert!(views(&guest).await.to_string().contains("촬영 피드"));
    let audit = views(&owner).await[1].clone();
    assert_eq!(audit["settings"], config);
    let limit = |mode: &str| {
        change(
            target,
            json!({"action":"setColumnAccess","memberId":guest.member,"propertyId":inverse,"mode":mode}),
        )
    };
    check(&owner, nested, limit("hidden"), 200).await;
    let restricted = read(&guest, db).await.to_string();
    for text in [
        "공유 필터 문구",
        "촬영 수",
        relation.as_str(),
        count.as_str(),
    ] {
        assert!(!restricted.contains(text));
    }
    assert!(!restricted.contains("촬영 대시보드"));
    assert!(!restricted.contains("촬영 피드"));
    check(&guest, db, save(false, &feed), 422).await;
    check(&guest, db, save(false, &stats), 422).await;
    check(&guest, db, save(false, &config), 422).await;
    check(&owner, nested, limit("inherit"), 200).await;
    check(
        &owner,
        db,
        action(json!({"action":"setValue","rowId":first,"propertyId":flag,"value":true})),
        200,
    )
    .await;
    assert_eq!(page(&read(&owner, db).await, row)["values"][&flag], true);
    check(
        &owner,
        db,
        action(json!({"action":"clearValue","rowId":first,"propertyId":flag})),
        200,
    )
    .await;
    assert!(page(&read(&owner, db).await, row)["values"][&flag].is_null());
    check(
        &owner,
        db,
        action(
            json!({"action":"saveCalculation","propertyId":count,"kind":"rollup",
        "name":"촬영 건수","expression":"count","inputIds":[relation]}),
        ),
        200,
    )
    .await;
    assert_eq!(property(db, "촬영 건수").await, count);
    check(
        &owner,
        db,
        action(json!({"action":"deleteCalculation","propertyId":count,"confirm":true})),
        200,
    )
    .await;
    check(&owner,db,action(json!({"action":"deleteRelation","propertyId":relation,"targetId":target,"confirm":true})),200).await;
    for id in references {
        check(
            &owner,
            db,
            action(json!({"action":"deleteProperty","propertyId":id,"confirm":true})),
            200,
        )
        .await;
        assert!(!page(&read(&owner, db).await, db).to_string().contains(&id));
    }
    let cleared = views(&owner).await;
    assert_eq!(cleared[1]["settings"]["sorts"], json!([]));
    for field in ["colors", "aggregates", "groupBy"] {
        assert!(cleared[1]["settings"][field].is_null());
    }
    assert_eq!(cleared[1]["settings"]["filters"], json!([]));
    assert_eq!(
        cleared[2]["settings"]["widgets"],
        json!([{"kind":"line"},{"kind":"number"}])
    );
    check(&owner, db, delete(&cleared[2]), 200).await;
    check(&owner, db, delete(&audit), 200).await;
    let deleted = request(db, delete(mine)).await;
    assert_eq!(send(&guest, &deleted).await, 200);
    assert_eq!(send(&guest, &deleted).await, 200);
    sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2")
        .bind(file)
        .bind(guest.member)
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(send(&guest, &deleted).await, 200);
    check(&owner, db, delete(public), 200).await;
    assert!(views(&owner).await.is_null());
    std::fs::remove_dir_all(root).unwrap();
}

// 새 열이 없는 시점의 조회와 이행 이후를 같은 요청으로 대조한다.
pub(super) async fn upgrade(pool: &PgPool, fixture: Fixture) {
    upgrade_from(pool, fixture, false, "table").await;
}

pub(super) async fn cards_upgrade(pool: &PgPool, fixture: Fixture) {
    upgrade_from(pool, fixture, true, "table").await;
}

pub(super) async fn calendar_upgrade(pool: &PgPool, fixture: Fixture) {
    upgrade_from(pool, fixture, true, "gallery").await;
}

pub(super) async fn upgrade_with_chart(pool: &PgPool, fixture: Fixture) {
    upgrade_from(pool, fixture, true, "bar").await;
}

async fn upgrade_from(pool: &PgPool, fixture: Fixture, groups: bool, kind: &str) {
    let Fixture {
        owner, key, doc, ..
    } = fixture;
    let [_, db, ..] = database_copy::seed(pool, doc).await;
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("WITH old AS (
        INSERT INTO docs_views(document_id,source_id,owner_id,kind,name,search,match_any)
        SELECT $1,id,$3,$4,'기존 보기','이행 전 검색',true FROM docs_databases WHERE document_id=$1 AND page_id=$2
        RETURNING source_id,id)
        INSERT INTO docs_view_rules(document_id,source_id,view_id,position,property_id,kind,operator,argument)
        SELECT $1,old.source_id,old.id,CASE WHEN $4='bar' AND r.n=0 THEN 5 ELSE r.n END,p.id,p.kind,r.op,r.arg FROM old
        JOIN docs_properties p ON p.document_id=$1 AND p.source_id=old.source_id AND p.kind='number'
        CROSS JOIN (VALUES (0,'gt','12.3'),(1,'desc','')) AS r(n,op,arg)")
        .bind(doc).bind(db).bind(owner.member).bind(kind).execute(pool).await.unwrap();
    if groups {
        sqlx::query("INSERT INTO docs_view_rules(document_id,source_id,view_id,position,property_id,kind,operator,argument,color)
            SELECT $1,v.source_id,v.id,CASE WHEN v.kind='bar' AND r.n=3 THEN 0 ELSE r.n END,p.id,p.kind,r.op,r.arg,r.color
            FROM docs_views v JOIN docs_properties p ON p.document_id=v.document_id AND p.source_id=v.source_id AND p.kind='number'
            CROSS JOIN (VALUES (2,'group','',NULL),(3,'sum','',NULL),(4,'lt','70','blue')) AS r(n,op,arg,color)
            WHERE v.document_id=$1")
            .bind(doc).execute(pool).await.unwrap();
    }
    let app = router(pool, &key);
    let read = async || {
        let (code, data) = owner
            .request(
                &app,
                &format!("/api/v1/docs/documents/{doc}?pageId={db}"),
                None,
            )
            .await;
        assert_eq!(code, 200);
        page(&data, db)["views"].clone()
    };
    let before = read().await;
    assert!(before[0]["missingMetric"].is_null());
    assert_eq!(before[0]["settings"]["filters"][0]["value"], "12.3");
    assert_eq!(before[0]["settings"]["sorts"][0]["operator"], "desc");
    if groups {
        let config = &before[0]["settings"];
        assert_eq!(config["kind"], kind);
        assert_eq!(config["groupBy"], config["sorts"][0]["propertyId"]);
        assert_eq!(config["aggregates"][0]["operator"], "sum");
        assert_eq!(config["colors"][0]["color"], "blue");
    }
    run_migrations(pool).await.unwrap();
    assert_eq!(before, read().await);
}
