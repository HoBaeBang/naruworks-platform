//! 워커가 다른 테스트의 객체를 회수하지 않도록 별도 스키마와 임시 저장소를 사용한다.
#![cfg(unix)]

use std::{fs, path::PathBuf, sync::Arc};

use chrono::{Duration, Utc};
use naru_adapters::{
    persistence::{drive_revisions::tick, run_migrations, sharing_repo::PgSharingRepository},
    storage::local::LocalObjectStore,
};
use naru_core::{
    application::{
        ports::{SharingRepository, SystemClock},
        sharing_service::SharingService,
    },
    domain::sharing::SaveRevisionOutcome,
};
use sqlx::{PgPool, postgres::PgConnectOptions};
use uuid::Uuid;

struct Fixture {
    pool: PgPool,
    root: PathBuf,
    store: Arc<LocalObjectStore>,
    owner: Uuid,
    editor: Uuid,
    file: Uuid,
    schema: String,
}

impl Fixture {
    async fn new() -> Option<Self> {
        let url = std::env::var("DATABASE_URL").ok()?;
        let schema = format!("retention_{}", Uuid::new_v4().simple());
        let options = url
            .parse::<PgConnectOptions>()
            .unwrap()
            .options([("search_path", &schema)]);
        let pool = PgPool::connect_with(options).await.unwrap();
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&pool)
            .await
            .unwrap();
        run_migrations(&pool).await.unwrap();
        let root = std::env::temp_dir().join(&schema);
        let owner = Uuid::new_v4();
        let editor = Uuid::new_v4();
        let file = Uuid::new_v4();
        for id in [owner, editor] {
            sqlx::query(
                "INSERT INTO members(id,google_subject,google_name,google_email)
                VALUES ($1,$1::uuid::text,'검증',$1::uuid::text)",
            )
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO drive_items(id,owner_id,kind,name) VALUES ($1,$2,'file','기록.md')",
        )
        .bind(file)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO drive_files(item_id,mime_type) VALUES ($1,'text/markdown')")
            .bind(file)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
                     VALUES($1,$2,'edit',TRUE)",
        )
        .bind(file)
        .bind(editor)
        .execute(&pool)
        .await
        .unwrap();
        let store = Arc::new(LocalObjectStore::new(&root));
        Some(Self {
            pool,
            root,
            store,
            owner,
            editor,
            file,
            schema,
        })
    }

    fn path(&self, object: Uuid) -> PathBuf {
        self.root.join(format!("objects/{}/{object}", self.owner))
    }

    async fn revision(&self, n: i32, days: i32) -> Uuid {
        let id = Uuid::new_v4();
        let path = self.path(id);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"v").unwrap();
        sqlx::query("INSERT INTO file_revisions(id,file_id,revision_no,object_key,size_bytes,sha256,created_at)
             VALUES ($1,$2,$3,$4,1,repeat('a',64),now()-make_interval(days=>$5))")
            .bind(id).bind(self.file).bind(n).bind(format!("objects/{}/{id}",self.owner))
            .bind(days).execute(&self.pool).await.unwrap();
        sqlx::query("UPDATE drive_files SET current_revision_id=$1 WHERE item_id=$2")
            .bind(id)
            .bind(self.file)
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn sweep(&self) {
        tick(&self.pool, &self.store).await.unwrap();
    }

    async fn retry(&self) {
        sqlx::query("UPDATE drive_revision_cleanup SET due_at=now()")
            .execute(&self.pool)
            .await
            .unwrap();
        self.sweep().await;
    }

    async fn finish(self) {
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.pool)
            .await
            .unwrap();
        fs::remove_dir_all(self.root).unwrap();
    }
}

#[tokio::test]
async fn list_boundary_and_idle_cleanup_keep_current_and_retry_failures() {
    let Some(f) = Fixture::new().await else {
        return;
    };
    let expired = f.revision(1, 31).await;
    let boundary = f.revision(2, 30).await;
    let recent = f.revision(3, 29).await;
    let current = f.revision(4, 90).await;
    let now = sqlx::query_scalar::<_, chrono::DateTime<Utc>>(
        "SELECT created_at FROM file_revisions WHERE id=$1",
    )
    .bind(boundary)
    .fetch_one(&f.pool)
    .await
    .unwrap()
        + Duration::days(30);
    let repo = PgSharingRepository::new(f.pool.clone());
    for (delta, expected) in [
        (-1, vec![current, recent, boundary]),
        (0, vec![current, recent, boundary]),
        (1, vec![current, recent]),
    ] {
        let rows = repo
            .list_file_revisions(f.editor, f.file, now + Duration::microseconds(delta))
            .await
            .unwrap();
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
    }

    // 동시 저장이 파일을 잠근 동안에는 건너뛴다.
    let mut tx = f.pool.begin().await.unwrap();
    sqlx::query("SELECT item_id FROM drive_files FOR UPDATE")
        .execute(&mut *tx)
        .await
        .unwrap();
    f.sweep().await;
    assert_eq!(f.count("file_revisions").await, 4);
    tx.rollback().await.unwrap();

    // 첫 객체에만 삭제 실패를 유도한다. 다른 객체는 같은 주기에 계속 처리한다.
    fs::remove_file(f.path(expired)).unwrap();
    fs::create_dir(f.path(expired)).unwrap();
    f.sweep().await;
    assert_eq!(f.count("file_revisions").await, 2);
    assert_eq!(f.count("drive_revision_cleanup").await, 1);
    assert!(!f.path(boundary).exists());
    assert!(f.path(recent).exists() && f.path(current).exists());
    fs::remove_dir(f.path(expired)).unwrap();
    fs::write(f.path(expired), b"v").unwrap();
    f.retry().await;
    assert!(!f.path(expired).exists());
    assert_eq!(f.count("drive_revision_cleanup").await, 0);
    assert_eq!(
        repo.get_editable_file_meta(f.editor, f.file)
            .await
            .unwrap()
            .current_revision_id,
        current
    );
    f.finish().await;
}

#[tokio::test]
async fn save_prunes_atomically_and_concurrent_edits_keep_the_conflict_copy() {
    let Some(f) = Fixture::new().await else {
        return;
    };
    let oldest = f.revision(1, 1).await;
    for n in 2..10 {
        f.revision(n, 1).await;
    }
    let current = f.revision(10, 0).await;
    let service = SharingService::new(
        Arc::new(PgSharingRepository::new(f.pool.clone())),
        f.store.clone(),
        Arc::new(SystemClock),
        String::new(),
    );
    // 큐 삽입을 실패시키면 이전 버전 삭제와 현재 버전 갱신도 함께 롤백되어야 한다.
    sqlx::query("ALTER TABLE drive_revision_cleanup ADD CONSTRAINT only_staged CHECK(staged)")
        .execute(&f.pool)
        .await
        .unwrap();
    assert!(
        service
            .save_revision(f.editor, f.file, current, "실패")
            .await
            .is_err()
    );
    assert_eq!(f.count("file_revisions").await, 10);
    assert_eq!(f.count("drive_revision_cleanup").await, 1);
    assert!(f.path(oldest).exists());
    sqlx::query("ALTER TABLE drive_revision_cleanup DROP CONSTRAINT only_staged")
        .execute(&f.pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        service.save_revision(f.editor, f.file, current, "첫 저장"),
        service.save_revision(f.editor, f.file, current, "두 번째 저장")
    );
    let copy = match (a.unwrap(), b.unwrap()) {
        (
            SaveRevisionOutcome::Updated {
                revision_no: 11, ..
            },
            SaveRevisionOutcome::ConflictCopyCreated { conflict_copy, .. },
        )
        | (
            SaveRevisionOutcome::ConflictCopyCreated { conflict_copy, .. },
            SaveRevisionOutcome::Updated {
                revision_no: 11, ..
            },
        ) => conflict_copy.id,
        _ => panic!("동시 저장 결과 오류"),
    };
    assert_eq!(f.count("file_revisions").await, 11);
    assert_eq!(f.count("drive_revision_cleanup").await, 2);
    assert!(f.path(oldest).exists());
    // 작업 중단 후 재개 시 이미 삭제한 파일도 성공으로 마무리한다.
    fs::remove_file(f.path(oldest)).unwrap();
    f.retry().await;
    assert_eq!(f.count("drive_revision_cleanup").await, 0);
    assert_eq!(
        fs::read_dir(f.path(current).parent().unwrap())
            .unwrap()
            .count(),
        11
    );
    sqlx::query("UPDATE file_revisions SET created_at=now()-interval '60 days'")
        .execute(&f.pool)
        .await
        .unwrap();
    tokio::join!(f.sweep(), f.sweep());
    assert_eq!(f.count("file_revisions").await, 2);
    for file in [f.file, copy] {
        let meta = PgSharingRepository::new(f.pool.clone())
            .get_editable_file_meta(f.editor, file)
            .await
            .unwrap();
        assert_eq!(meta.owner_id, f.owner);
        assert!(f.root.join(meta.object_key).exists());
    }
    f.finish().await;
}

#[tokio::test]
async fn cleanup_skips_packages_wrong_paths_and_referenced_keys() {
    let Some(f) = Fixture::new().await else {
        return;
    };
    let stale = f.revision(1, 31).await;
    let alias = f.revision(2, 31).await;
    let thumbnail = f.revision(3, 31).await;
    let invalid = f.revision(4, 31).await;
    let other = f.revision(5, 31).await;
    let zip = f.revision(6, 31).await;
    let current = f.revision(7, 0).await;
    let doc = Uuid::new_v4();
    sqlx::query("INSERT INTO docs_documents(id,file_id) VALUES($1,$2)")
        .bind(doc)
        .bind(f.file)
        .execute(&f.pool)
        .await
        .unwrap();
    f.sweep().await;
    assert_eq!(f.count("file_revisions").await, 7);
    sqlx::query("DELETE FROM docs_documents")
        .execute(&f.pool)
        .await
        .unwrap();

    let package_key = format!("docs-packages/{doc}/{zip}.naru-meta.zip");
    for (id, key) in [
        (alias, format!("objects/{}/{current}", f.owner)),
        (invalid, format!("objects/{}/../../{invalid}", f.owner)),
        (other, format!("objects/{}/{other}", f.editor)),
        (zip, package_key.clone()),
    ] {
        sqlx::query("UPDATE file_revisions SET object_key=$1 WHERE id=$2")
            .bind(&key)
            .bind(id)
            .execute(&f.pool)
            .await
            .unwrap();
        fs::create_dir_all(f.root.join(&key).parent().unwrap()).unwrap();
        fs::write(f.root.join(key), b"v").unwrap();
    }
    sqlx::query("UPDATE drive_files SET thumbnail_key=$1")
        .bind(format!("objects/{}/{thumbnail}", f.owner))
        .execute(&f.pool)
        .await
        .unwrap();
    f.sweep().await;
    assert_eq!(f.count("file_revisions").await, 4);
    assert_eq!(f.count("docs_package_cleanup").await, 0);
    assert!(!f.path(stale).exists());
    assert!(f.path(current).exists() && f.path(thumbnail).exists());
    assert!(f.root.join(invalid.to_string()).exists());
    assert!(
        f.root
            .join(format!("objects/{}/{other}", f.editor))
            .exists()
    );
    assert!(f.root.join(package_key).exists());
    f.finish().await;
}

#[tokio::test]
async fn cleanup_limits_each_batch_and_never_follows_directory_links() {
    let Some(f) = Fixture::new().await else {
        return;
    };
    let first = f.revision(1, 40).await;
    for n in 2..=66 {
        f.revision(n, 31).await;
    }
    let dir = f.path(first).parent().unwrap().to_owned();
    let original = f.root.join("original");
    fs::rename(&dir, &original).unwrap();
    std::os::unix::fs::symlink(&original, &dir).unwrap();
    f.sweep().await;
    assert_eq!(f.count("file_revisions").await, 2);
    assert_eq!(f.count("drive_revision_cleanup").await, 64);
    assert_eq!(fs::read_dir(&original).unwrap().count(), 66);

    fs::remove_file(&dir).unwrap();
    fs::rename(&original, &dir).unwrap();
    f.retry().await;
    assert_eq!(f.count("file_revisions").await, 1);
    assert_eq!(f.count("drive_revision_cleanup").await, 1);
    f.sweep().await;
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    f.finish().await;
}

#[tokio::test]
async fn missing_storage_mount_keeps_pending_deletes_until_recovery() {
    let Some(f) = Fixture::new().await else {
        return;
    };
    let expired = f.revision(1, 31).await;
    let current = f.revision(2, 0).await;
    let offline = f.root.with_extension("offline");
    fs::rename(&f.root, &offline).unwrap();
    f.sweep().await;
    assert_eq!(f.count("drive_revision_cleanup").await, 1);
    fs::create_dir(&f.root).unwrap();
    f.retry().await;
    assert_eq!(f.count("drive_revision_cleanup").await, 1);
    fs::remove_dir(&f.root).unwrap();
    fs::rename(&offline, &f.root).unwrap();
    assert!(f.path(expired).exists());
    f.retry().await;
    assert!(!f.path(expired).exists() && f.path(current).exists());
    assert_eq!(f.count("drive_revision_cleanup").await, 0);
    f.finish().await;
}
