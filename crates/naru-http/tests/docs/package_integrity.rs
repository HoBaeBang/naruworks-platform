use super::*;
use naru_core::application::ports::ObjectStore;

#[tokio::test]
async fn docs_package_external_change_holds_publication() {
    isolated(external_change).await;
}

async fn external_change(pool: &PgPool, f: Fixture) {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    tick(pool, &store).await.unwrap();
    let first = current(pool, f.file).await;
    assert_ne!(first, f.rev);
    let key = format!("docs-packages/{}/{first}.naru-meta.zip", f.doc);
    let original = store.get_bytes(&key).await.unwrap();
    let path = format!("/api/v1/docs/documents/{}", f.doc);
    let edit = json!({"changeId":Uuid::new_v4(),"blockId":f.a,"baseSeq":0,"text":"보호할 승인본"});
    assert_eq!(
        f.owner
            .request(&app, &format!("{path}/changes"), Some(&edit))
            .await
            .0,
        200
    );

    // 수집 이후 객체가 사라지거나, 길이가 같아도 내용이 다르면 발행을 보류한다.
    let candidate = async || capture(pool, f.doc).await.unwrap().unwrap();
    let missing = candidate().await;
    store.delete_if_exists(&key).await.unwrap();
    assert!(missing.publish(pool, &store).await.is_err());
    let mut changed = original.to_vec();
    changed[42] ^= 1;
    for bytes in [
        changed,
        original[1..].to_vec(),
        [original.as_ref(), &[0]].concat(),
    ] {
        store.put_bytes(&key, bytes.clone().into()).await.unwrap();
        tick(pool, &store).await.unwrap();
        assert_eq!(current(pool, f.file).await, first);
        assert_eq!(store.get_bytes(&key).await.unwrap().as_ref(), bytes);
        assert!(pending(pool).await.unwrap().contains(&f.doc));
        assert_eq!(download(&f.owner, &app, f.file).await.0, 404);
        assert_eq!(
            f.owner.request(&app, &path, None).await.1["blocks"][0]["text"],
            "보호할 승인본"
        );
    }
    store.put_bytes(&key, original).await.unwrap();

    // 수집한 뒤 DB의 동일 리비전만 바뀌어도 교체하지 않는다.
    let stale = candidate().await;
    let resize = async |delta: i64| {
        sqlx::query("UPDATE file_revisions SET size_bytes=size_bytes+$1 WHERE id=$2")
            .bind(delta)
            .bind(first)
            .execute(pool)
            .await
            .unwrap();
    };
    resize(1).await;
    assert!(!stale.publish(pool, &store).await.unwrap());
    resize(-1).await;
    assert_eq!(current(pool, f.file).await, first);
    let point = async |id: Uuid| {
        sqlx::query("UPDATE drive_files SET current_revision_id=$1 WHERE item_id=$2")
            .bind(id)
            .bind(f.file)
            .execute(pool)
            .await
            .unwrap();
    };
    point(f.rev).await;
    assert!(capture(pool, f.doc).await.is_err());
    point(first).await;
    tick(pool, &store).await.unwrap();
    assert_ne!(current(pool, f.file).await, first);
    check_zip(
        &download(&f.owner, &app, f.file).await.1,
        "문서",
        1,
        "보호할 승인본",
    );
    std::fs::remove_dir_all(root).unwrap();
}

fn unpack(bytes: &[u8]) -> (Value, Value, String, String) {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    let files = manifest["files"].as_object().unwrap();
    assert_eq!(zip.len(), files.len() + 1);
    for (name, meta) in files {
        let mut data = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut data).unwrap();
        assert_eq!(meta["size"], data.len());
        assert_eq!(meta["sha256"], format!("{:x}", Sha256::digest(&data)));
    }
    let doc: Value = serde_json::from_reader(zip.by_name("document.json").unwrap()).unwrap();
    for field in ["documentId", "snapshotSeq", "threadSeq"] {
        assert_eq!(manifest[field], doc[field]);
    }
    let mut read = |name: &str| {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    (doc, manifest, read("document.md"), read("blocks.csv"))
}

#[tokio::test]
async fn docs_package_two_round_trips() {
    isolated(round_trips).await;
}

async fn round_trips(pool: &PgPool, f: Fixture) {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let app = router_with_store(pool, &f.key, store.clone());
    let path = format!("/api/v1/docs/documents/{}", f.doc);
    sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
        .execute(pool)
        .await
        .unwrap();
    let [_, _, _, _, _, _, _, sibling] = database_copy::seed(pool, f.doc).await;
    sqlx::query("UPDATE docs_pages SET title=$1 WHERE id=$2")
        .bind("\u{feff}=제목")
        .bind(sibling)
        .execute(pool)
        .await
        .unwrap();
    let synced = Uuid::new_v4();
    let note = Uuid::new_v4();
    sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body) VALUES ($1,$2,2,''),($1,$3,3,'검토 문단')")
        .bind(f.doc).bind(synced).bind(note).execute(pool).await.unwrap();
    let post = async |endpoint: &str, body: Value, status: u16| {
        assert_eq!(
            f.owner
                .request(&app, &format!("{path}/{endpoint}"), Some(&body))
                .await
                .0
                .as_u16(),
            status
        );
    };
    let op = async |seq: i64, id: Uuid, operation: Value| {
        post(
            "blocks",
            json!({"changeId":Uuid::new_v4(),"baseSeq":seq,"blockId":id,"operation":operation}),
            200,
        )
        .await;
    };
    op(0, f.a, json!({"action":"wrapTabs"})).await;
    op(1, synced, json!({"action":"linkSynced","source":f.a})).await;
    let diagram = "graph LR\nA-->B";
    op(
        2,
        f.b,
        json!({"action":"setSource","kind":"mermaid","text":diagram}),
    )
    .await;
    let media = include_bytes!("../fixtures/sunrise.webm");
    let upload = format!(
        "{path}/attachments?blockId={}&baseSeq=3&changeId={}",
        f.b,
        Uuid::new_v4()
    );
    assert_eq!(
        attachments::upload(&app, &f.owner, &upload, "합성.webm", media)
            .await
            .0,
        200
    );
    post(
        "threads",
        json!({"action":"create","changeId":Uuid::new_v4(),"text":"별도 댓글"}),
        200,
    )
    .await;
    post(
        "suggestions",
        json!({"action":"insert","changeId":Uuid::new_v4(),"text":"별도 제안",
        "anchor":{"blockId":note,"baseSeq":4,"start":0,"end":0,"quote":""}}),
        204,
    )
    .await;

    let mut prior = None;
    for (base, text) in [
        (4, "=첫째, \"인용\"\n둘째 🌊"),
        (5, "\u{feff} +수정한 내용"),
    ] {
        post(
            "changes",
            json!({"blockId":f.a,"baseSeq":base,"text":text,"changeId":Uuid::new_v4()}),
            200,
        )
        .await;
        let before = f.owner.request(&app, &path, None).await.1;
        if base == 5 {
            // 직전 ZIP이 온전해도 현재 첨부가 없거나 손상됐으면 최신본으로 제공하지 않는다.
            let first = current(pool, f.file).await;
            let id = before["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|b| b["attachment"]["id"].as_str())
                .unwrap();
            let key = format!("docs-packages/{}/attachments/{id}", f.doc);
            let original = store.get_bytes(&key).await.unwrap();
            let mut edited = original.to_vec();
            edited[0] ^= 1;
            for corrupt in [
                None,
                Some(edited),
                Some(original[1..].to_vec()),
                Some([original.as_ref(), &[0]].concat()),
            ] {
                if let Some(bytes) = corrupt {
                    store.put_bytes(&key, bytes.into()).await.unwrap();
                } else {
                    store.delete_if_exists(&key).await.unwrap();
                }
                tick(pool, &store).await.unwrap();
                assert_eq!(current(pool, f.file).await, first);
                assert!(pending(pool).await.unwrap().contains(&f.doc));
                assert_eq!(download(&f.owner, &app, f.file).await.0, 404);
            }
            store.put_bytes(&key, original).await.unwrap();
        }
        tick(pool, &store).await.unwrap();
        let reopened = router_with_store(pool, &f.key, LocalObjectStore::new(&root));
        let snapshot = f.owner.request(&reopened, &path, None).await.1;
        assert_eq!(snapshot["blocks"], before["blocks"]);
        assert_eq!(snapshot["headSeq"], base + 1);
        let (status, bytes) = download(&f.owner, &reopened, f.file).await;
        assert_eq!(status, 200);
        let (doc, manifest, md, csv) = unpack(&bytes);
        assert_eq!(doc["snapshotSeq"], base + 1);
        assert_eq!(doc["threads"][0]["comments"][0]["text"], "별도 댓글");
        assert_eq!(doc["suggestions"][0]["insertion"], "별도 제안");
        assert!(doc["pages"].to_string().contains("9007199254740993.0010"));
        let summary = &manifest["conversion"];
        assert_eq!(summary["unavailableSyncedBlocks"], 0);
        assert_eq!(summary["unsupportedBlocks"], 0);
        assert_eq!(summary["databaseRows"], 3);
        assert_eq!(summary["threads"], 1);
        assert_eq!(summary["suggestions"], 1);
        assert_eq!(summary["escapedCsvCells"], 2);
        assert!(md.contains("manifest.json") && md.contains(diagram));
        assert!(csv.contains(&format!("\"'{}\"", text.replace('"', "\"\""))));
        assert!(csv.contains("\"'\u{feff}=제목\""));
        for copy in [md, csv] {
            assert!(!copy.contains("별도 댓글") && !copy.contains("별도 제안"));
        }
        let blocks = snapshot["blocks"].as_array().unwrap();
        let saved: Vec<_> = doc["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["pageId"].is_null())
            .collect();
        assert_eq!(saved.len(), blocks.len());
        assert_eq!(saved[0]["kind"], "tabs");
        for (block, record) in blocks.iter().zip(saved) {
            assert_eq!(block["blockId"], record["id"]);
            for field in ["kind", "parentId", "marks", "media", "lastSeq", "checked"] {
                assert_eq!(block[field], record[field]);
            }
            if block["kind"] == "synced" {
                assert_eq!(record["syncedSourceId"], json!(f.a));
                assert_eq!(block["synced"]["id"], json!(f.a));
                assert_eq!(block["text"], text);
            } else {
                assert_eq!(block["text"], record["text"]);
            }
            if block["kind"] == "attachment" {
                assert_eq!(block["attachment"]["id"], record["attachmentId"]);
                assert_eq!(block["attachment"], doc["attachments"][0]);
            }
        }
        let id = doc["attachments"][0]["id"].as_str().unwrap();
        assert_eq!(
            manifest["files"][format!("attachments/{id}")]["sha256"],
            format!("{:x}", Sha256::digest(media))
        );
        let stable = json!([
            doc["pages"],
            doc["threads"],
            doc["suggestions"],
            doc["attachments"],
            blocks.iter().map(|b| &b["blockId"]).collect::<Vec<_>>()
        ]);
        if let Some(old) = prior {
            assert_eq!(stable, old);
        }
        prior = Some(stable);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn docs_package_unknown_and_missing_sources() {
    isolated(unknown_and_missing).await;
}

async fn unknown_and_missing(pool: &PgPool, f: Fixture) {
    // 이 시험만의 임시 스키마에 이전 워커가 모르는 새 블록 종류를 재현한다.
    sqlx::query("ALTER TABLE docs_blocks DROP CONSTRAINT docs_blocks_kind_check")
        .execute(pool)
        .await
        .unwrap();
    let source = Uuid::new_v4();
    sqlx::query(
        "UPDATE docs_blocks SET kind=CASE WHEN id=$1 THEN 'future' ELSE 'synced' END,
        body=CASE WHEN id=$1 THEN '보존할 AI 결과' ELSE $2 END WHERE document_id=$3",
    )
    .bind(f.a)
    .bind(source.to_string())
    .bind(f.doc)
    .execute(pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    tick(pool, &store).await.unwrap();
    let rev = current(pool, f.file).await;
    let key = format!("docs-packages/{}/{rev}.naru-meta.zip", f.doc);
    let (doc, manifest, md, csv) = unpack(&store.get_bytes(&key).await.unwrap());
    assert_eq!(doc["blocks"][0]["kind"], "future");
    assert_eq!(doc["blocks"][0]["text"], "보존할 AI 결과");
    assert_eq!(doc["blocks"][1]["syncedSourceId"], json!(source));
    assert_eq!(manifest["conversion"]["unsupportedBlocks"], 1);
    assert_eq!(manifest["conversion"]["unavailableSyncedBlocks"], 1);
    for copy in [md, csv] {
        assert!(copy.contains("미지원 블록") && copy.contains("동기화 원본을 열 수 없음"));
        assert!(!copy.contains("보존할 AI 결과") && !copy.contains(&source.to_string()));
    }
    std::fs::remove_dir_all(root).unwrap();
}
