//! 실제 저장소와 다른 테스트를 건드리지 않도록 테스트마다 새 스키마와 임시 경로를 사용한다.
#![cfg(unix)]

use chrono::{DateTime, Duration, TimeZone, Utc};
use naru_adapters::{
    persistence::{
        account_repo::PgAccountRepository,
        auth_repo::PgAuthRepository,
        docs_packages,
        drive_repo::PgDriveRepository,
        expiry::{cleanup, sweep},
        run_migrations,
    },
    storage::local::LocalObjectStore,
};
use naru_core::{
    application::ports::{
        AccountRepository, AuthRepository, CompleteLoginOutcome, DriveRepository,
        UpdateProfileCommand,
    },
    domain::auth::GoogleOidcIdentity,
};
use sqlx::{PgPool, postgres::PgConnectOptions};
use std::{fs, path::PathBuf};
use uuid::Uuid;

struct Case {
    db: PgPool,
    root: PathBuf,
    schema: String,
    owner: Uuid,
    other: Uuid,
    start: DateTime<Utc>,
    boundary: DateTime<Utc>,
}

impl Case {
    async fn new() -> Option<Self> {
        let url = std::env::var("DATABASE_URL").ok()?;
        let schema = format!("expiry_{}", Uuid::new_v4().simple());
        let options = url
            .parse::<PgConnectOptions>()
            .unwrap()
            .options([("search_path", &schema)]);
        let db = PgPool::connect_with(options).await.unwrap();
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&db)
            .await
            .unwrap();
        run_migrations(&db).await.unwrap();
        let root = std::env::temp_dir().join(&schema);
        fs::create_dir(&root).unwrap();
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        for id in [owner, other] {
            sqlx::query(
                "INSERT INTO members(id,google_subject,google_name,google_email,photo_url)
                VALUES ($1,$1::uuid::text,'검증',$1::uuid::text,'검증')",
            )
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        }
        // KST 12월 7일 23:59:59 시작, 1월 6일 00:00:00 만료
        let start = Utc.with_ymd_and_hms(2026, 12, 7, 14, 59, 59).unwrap();
        let boundary = Utc.with_ymd_and_hms(2027, 1, 5, 15, 0, 0).unwrap();
        Some(Self {
            db,
            root,
            schema,
            owner,
            other,
            start,
            boundary,
        })
    }
    async fn item(
        &self,
        owner: Uuid,
        parent: Option<Uuid>,
        trashed: Option<DateTime<Utc>>,
        file: bool,
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO drive_items(id,owner_id,parent_id,original_parent_id,kind,name,trashed_at)
           VALUES($1,$2,$3,$3,$4,$1::uuid::text,$5)",
        )
        .bind(id)
        .bind(owner)
        .bind(parent)
        .bind(if file { "file" } else { "folder" })
        .bind(trashed)
        .execute(&self.db)
        .await
        .unwrap();
        if file {
            sqlx::query("INSERT INTO drive_files(item_id,mime_type) VALUES($1,'text/plain')")
                .bind(id)
                .execute(&self.db)
                .await
                .unwrap();
        }
        id
    }
    fn write(&self, key: &str) {
        let path = self.root.join(key);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"v").unwrap();
    }
    async fn revision(&self, file: Uuid, id: Uuid, key: &str) {
        self.write(key);
        sqlx::query(
            "INSERT INTO file_revisions(id,file_id,revision_no,object_key,size_bytes,sha256)
            VALUES($1,$2,1,$3,1,repeat('a',64))",
        )
        .bind(id)
        .bind(file)
        .bind(key)
        .execute(&self.db)
        .await
        .unwrap();
        sqlx::query("UPDATE drive_files SET current_revision_id=$1 WHERE item_id=$2")
            .bind(id)
            .bind(file)
            .execute(&self.db)
            .await
            .unwrap();
    }
    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&self.db)
            .await
            .unwrap()
    }
    async fn login(&self, now: DateTime<Utc>, seed: u8) -> (Uuid, bool) {
        let identity = GoogleOidcIdentity {
            subject: self.owner.to_string(),
            email: self.owner.to_string(),
            email_verified: true,
            name: "재가입".into(),
            photo_url: None,
        };
        let result = PgAuthRepository::new(self.db.clone())
            .upsert_member_and_create_session(&identity, "", &[seed; 32], now)
            .await
            .unwrap();
        let CompleteLoginOutcome::Authenticated {
            member,
            data_restored,
            ..
        } = result
        else {
            panic!("가입 실패")
        };
        (member.id, data_restored)
    }
    async fn finish(self) {
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.db)
            .await
            .unwrap();
        fs::remove_dir_all(self.root).unwrap();
    }
}

#[tokio::test]
async fn trash_clock_continues_after_withdrawal_and_protects_later_subtree() {
    let Some(f) = Case::new().await else { return };
    let root = f.item(f.owner, None, Some(f.start), false).await;
    let nested = f.item(f.owner, Some(root), None, false).await;
    let file = f.item(f.owner, Some(nested), None, true).await;
    let later = f.start + Duration::seconds(1);
    let kept = f.item(f.owner, Some(nested), Some(later), false).await;
    let kept_file = f.item(f.owner, Some(kept), None, true).await;
    let other = f.item(f.other, None, None, true).await;
    for id in [file, kept_file] {
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES($1,$2,'view')",
        )
        .bind(id)
        .bind(f.other)
        .execute(&f.db)
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO litpage_storage_folders(member_id,folder_item_id) VALUES($1,$2)")
        .bind(f.owner)
        .bind(nested)
        .execute(&f.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_storage_folders(member_id,folder_item_id) VALUES($1,$2)")
        .bind(f.owner)
        .bind(nested)
        .execute(&f.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public_file_links(file_id,link_key_digest) VALUES($1,$2)")
        .bind(file)
        .bind([1u8; 32].as_slice())
        .execute(&f.db)
        .await
        .unwrap();
    PgAccountRepository::new(f.db.clone())
        .withdraw_member(f.owner, later)
        .await
        .unwrap();

    sweep(&f.db, f.boundary - Duration::microseconds(1))
        .await
        .unwrap();
    assert_eq!(f.count("drive_items").await, 6);
    let (a, b) = tokio::join!(sweep(&f.db, f.boundary), sweep(&f.db, f.boundary));
    a.unwrap();
    b.unwrap();
    assert_eq!(f.count("deletion_events").await, 3);
    assert_eq!(f.count("drive_items").await, 3);
    assert_eq!(f.count("member_file_shares").await, 1);
    assert_eq!(f.count("public_file_links").await, 0);
    assert_eq!(f.count("docs_storage_folders").await, 0);
    assert_eq!(f.count("litpage_storage_folders").await, 0);
    assert_eq!(f.login(f.boundary, 1).await, (f.owner, true));
    let result = PgDriveRepository::new(f.db.clone())
        .restore_item(f.owner, kept, f.boundary)
        .await
        .unwrap();
    assert_eq!(result.parent_id, None);
    sweep(&f.db, f.boundary + Duration::days(31)).await.unwrap();
    for id in [kept, kept_file, other] {
        assert!(
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM drive_items WHERE id=$1)")
                .bind(id)
                .fetch_one(&f.db)
                .await
                .unwrap()
        );
    }
    f.finish().await;
}

#[tokio::test]
async fn signup_after_expiry_and_worker_never_reuse_the_old_identity() {
    let Some(f) = Case::new().await else { return };
    let account = PgAccountRepository::new(f.db.clone());
    let profile = || UpdateProfileCommand {
        display_name: Some("예약이름".into()),
        ..Default::default()
    };
    account
        .update_profile(f.owner, profile(), false, f.start)
        .await
        .unwrap();
    account.withdraw_member(f.owner, f.start).await.unwrap();
    assert!(
        account
            .update_profile(
                f.other,
                profile(),
                false,
                f.boundary - Duration::microseconds(1)
            )
            .await
            .is_err()
    );
    account
        .update_profile(f.other, profile(), false, f.boundary)
        .await
        .unwrap();
    let file = f.item(f.owner, None, None, true).await;
    let key = format!("objects/{}/{}", f.owner, Uuid::new_v4());
    f.revision(file, Uuid::new_v4(), &key).await;
    let (first, second, worker) = tokio::join!(
        f.login(f.boundary, 1),
        f.login(f.boundary, 2),
        sweep(&f.db, f.boundary)
    );
    worker.unwrap();
    assert_eq!(first, second);
    assert_ne!(first.0, f.owner);
    assert!(!first.1);
    assert_eq!(f.count("members").await, 2);
    assert_eq!(f.count("drive_items").await, 0);
    assert_eq!(f.count("deletion_events").await, 2);
    assert_eq!(f.count("expiry_object_cleanup").await, 1);
    assert!(f.root.join(&key).exists());
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM deletion_events WHERE target_id=$1)"
        )
        .bind(first.0)
        .fetch_one(&f.db)
        .await
        .unwrap()
    );
    cleanup(&f.db, &LocalObjectStore::new(&f.root))
        .await
        .unwrap();
    assert!(!f.root.join(&key).exists());
    f.finish().await;
}

#[tokio::test]
async fn audit_actor_is_scrubbed_and_keeps_only_a_non_login_record() {
    let Some(f) = Case::new().await else { return };
    f.login(f.start, 7).await;
    sqlx::query(
        "INSERT INTO admin_audit_logs(actor_id,action,target_type,target_id,request_id)
        VALUES($1,'member_suspend','member',$2,'검증')",
    )
    .bind(f.owner)
    .bind(f.other)
    .execute(&f.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO member_settings(member_id,display_name) VALUES($1,'예약이름')")
        .bind(f.owner)
        .execute(&f.db)
        .await
        .unwrap();
    sqlx::query("UPDATE members SET withdrawn_at=$2 WHERE id=$1")
        .bind(f.owner)
        .bind(f.start)
        .execute(&f.db)
        .await
        .unwrap();
    let upload = Uuid::new_v4();
    sqlx::query("INSERT INTO upload_sessions(id,owner_id,desired_name,mime_type) VALUES($1,$2,'임시','text/plain')")
        .bind(upload).bind(f.owner).execute(&f.db).await.unwrap();
    sqlx::query("INSERT INTO upload_parts(upload_id,part_number,size_bytes,sha256) VALUES($1,1,1,repeat('a',64))")
        .bind(upload).execute(&f.db).await.unwrap();
    let part = format!(".uploads/{upload}/part-00001");
    f.write(&part);
    sweep(&f.db, f.boundary).await.unwrap();
    sweep(&f.db, f.boundary + Duration::days(60)).await.unwrap();
    assert_eq!(f.count("deletion_events").await, 1);
    assert_eq!(f.count("admin_audit_logs").await, 1);
    assert_eq!(f.count("sessions").await, 0);
    assert_eq!(f.count("member_settings").await, 0);
    assert_eq!(f.count("upload_sessions").await, 0);
    assert!(sqlx::query_scalar::<_,bool>("SELECT purged_at IS NOT NULL AND withdrawn_at IS NOT NULL
        AND google_name='' AND google_subject<>id::text AND google_email='purged' AND photo_url IS NULL FROM members WHERE id=$1")
        .bind(f.owner).fetch_one(&f.db).await.unwrap());
    cleanup(&f.db, &LocalObjectStore::new(&f.root))
        .await
        .unwrap();
    assert!(!f.root.join(&part).exists());
    let (id, restored) = f.login(f.boundary + Duration::days(61), 9).await;
    assert_ne!(id, f.owner);
    assert!(!restored);
    f.finish().await;
}

#[tokio::test]
async fn restore_lock_and_failure_to_record_purge_leave_data_intact() {
    let Some(f) = Case::new().await else { return };
    let folder = f.item(f.owner, None, Some(f.start), false).await;
    let file = f.item(f.owner, Some(folder), None, true).await;
    let key = format!("objects/{}/{}", f.owner, Uuid::new_v4());
    f.revision(file, Uuid::new_v4(), &key).await;

    let mut tx = f.db.begin().await.unwrap();
    sqlx::query("UPDATE drive_items SET trashed_at=NULL WHERE id=$1")
        .bind(folder)
        .execute(&mut *tx)
        .await
        .unwrap();
    sweep(&f.db, f.boundary).await.unwrap();
    tx.commit().await.unwrap();
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("drive_items").await, 2);
    let drive = PgDriveRepository::new(f.db.clone());
    drive.trash_item(f.owner, folder, f.start).await.unwrap();
    assert!(
        drive
            .restore_item(f.owner, folder, f.boundary)
            .await
            .is_err()
    );
    sqlx::query("ALTER TABLE deletion_events ADD CONSTRAINT reject_events CHECK(false)")
        .execute(&f.db)
        .await
        .unwrap();
    assert!(sweep(&f.db, f.boundary).await.is_err());
    assert_eq!(f.count("deletion_events").await, 0);
    assert_eq!(f.count("drive_items").await, 2);
    assert_eq!(f.count("expiry_object_cleanup").await, 0);
    assert!(f.root.join(&key).exists());
    sqlx::query("ALTER TABLE deletion_events DROP CONSTRAINT reject_events")
        .execute(&f.db)
        .await
        .unwrap();

    // 소유자가 다른 비정상 연결은 부모의 CASCADE 삭제를 막는다.
    let foreign = f.item(f.other, Some(folder), None, true).await;
    assert!(sweep(&f.db, f.boundary).await.is_err());
    assert_eq!(f.count("drive_items").await, 3);
    sqlx::query("UPDATE drive_items SET parent_id=NULL WHERE id=$1")
        .bind(foreign)
        .execute(&f.db)
        .await
        .unwrap();
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("drive_items").await, 1);
    assert_eq!(f.count("deletion_events").await, 2);
    assert_eq!(f.count("expiry_object_cleanup").await, 1);
    f.finish().await;
}

#[tokio::test]
async fn document_packages_and_attachments_use_their_own_retry_queue() {
    let Some(f) = Case::new().await else { return };
    let file = f.item(f.owner, None, Some(f.start), true).await;
    let (doc, rev, attachment) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let archive = format!("docs-packages/{doc}/{rev}.naru-meta.zip");
    let key = format!("docs-packages/{doc}/attachments/{attachment}");
    f.revision(file, rev, &archive).await;
    f.write(&key);
    sqlx::query("INSERT INTO docs_documents(id,file_id) VALUES($1,$2)")
        .bind(doc)
        .bind(file)
        .execute(&f.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO docs_packages(revision_id,document_id,snapshot_seq,title) VALUES($1,$2,0,'복원')")
        .bind(rev).bind(doc).execute(&f.db).await.unwrap();
    sqlx::query(
        "INSERT INTO docs_attachments(document_id,id,object_key,name,mime,sha256,size_bytes)
        VALUES($1,$2,$3,'첨부','image/png',repeat('a',64),1)",
    )
    .bind(doc)
    .bind(attachment)
    .bind(&key)
    .execute(&f.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,id,position,body,kind,attachment_id)
        VALUES($1,gen_random_uuid(),0,'','attachment',$2)",
    )
    .bind(doc)
    .bind(attachment)
    .execute(&f.db)
    .await
    .unwrap();
    let store = LocalObjectStore::new(&f.root);
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("docs_documents").await, 0);
    assert_eq!(f.count("docs_attachments").await, 0);
    assert_eq!(f.count("docs_packages").await, 0);
    assert_eq!(f.count("docs_package_cleanup").await, 2);
    assert_eq!(f.count("expiry_object_cleanup").await, 0);
    let mount = f.root.with_extension("offline");
    fs::rename(&f.root, &mount).unwrap();
    docs_packages::cleanup(&f.db, &store).await.unwrap();
    assert_eq!(f.count("docs_package_cleanup").await, 2);
    fs::rename(&mount, &f.root).unwrap();
    assert!(f.root.join(&archive).exists() && f.root.join(&key).exists());
    sqlx::query("UPDATE docs_package_cleanup SET retry_at=NULL")
        .execute(&f.db)
        .await
        .unwrap();
    docs_packages::cleanup(&f.db, &store).await.unwrap();
    assert!(!f.root.join(&archive).exists() && !f.root.join(&key).exists());
    assert_eq!(f.count("docs_package_cleanup").await, 0);
    f.finish().await;
}

#[tokio::test]
async fn shared_keys_and_indirect_paths_survive_cleanup_and_retries() {
    let Some(f) = Case::new().await else { return };
    let file = f.item(f.owner, None, Some(f.start), true).await;
    let other = f.item(f.other, None, None, true).await;
    let rev = Uuid::new_v4();
    let key = format!("objects/{}/{}", f.owner, Uuid::new_v4());
    let thumbnail = format!("thumbnails/{file}/{rev}.webp");
    f.revision(file, rev, &key).await;
    f.revision(other, Uuid::new_v4(), &key).await;
    f.write(&thumbnail);
    sqlx::query("UPDATE drive_files SET thumbnail_key=$1 WHERE item_id=$2")
        .bind(&thumbnail)
        .bind(file)
        .execute(&f.db)
        .await
        .unwrap();
    let store = LocalObjectStore::new(&f.root);
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("expiry_object_cleanup").await, 2);
    let dir = f.root.join("thumbnails");
    let renamed = f.root.join("unrelated");
    fs::rename(&dir, &renamed).unwrap();
    std::os::unix::fs::symlink(&renamed, &dir).unwrap();
    f.write("unrelated/orphan");
    sqlx::query(
        "INSERT INTO expiry_object_cleanup(object_key) VALUES('objects/../unrelated/orphan')",
    )
    .execute(&f.db)
    .await
    .unwrap();
    cleanup(&f.db, &store).await.unwrap();
    assert_eq!(f.count("expiry_object_cleanup").await, 3);
    assert!(f.root.join(&key).exists() && f.root.join(&thumbnail).exists());
    assert!(f.root.join("unrelated/orphan").exists());
    fs::remove_file(&dir).unwrap();
    fs::rename(&renamed, dir).unwrap();
    sqlx::query("UPDATE expiry_object_cleanup SET retry_at=NULL")
        .execute(&f.db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(cleanup(&f.db, &store), cleanup(&f.db, &store));
    a.unwrap();
    b.unwrap();
    assert!(!f.root.join(&thumbnail).exists());
    assert!(f.root.join(&key).exists());
    assert_eq!(f.count("expiry_object_cleanup").await, 2);
    f.finish().await;
}

#[tokio::test]
async fn completed_upload_directory_can_be_absent_only_after_mount_check() {
    let Some(f) = Case::new().await else { return };
    for status in ["completed", "aborted"] {
        let upload = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO upload_sessions(id,owner_id,desired_name,mime_type,status)
            VALUES($1,$2,'정리','text/plain',$3)",
        )
        .bind(upload)
        .bind(f.owner)
        .bind(status)
        .execute(&f.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO upload_parts(upload_id,part_number,size_bytes,sha256)
            VALUES($1,1,1,repeat('a',64))",
        )
        .bind(upload)
        .execute(&f.db)
        .await
        .unwrap();
    }
    PgAccountRepository::new(f.db.clone())
        .withdraw_member(f.owner, f.start)
        .await
        .unwrap();
    sweep(&f.db, f.boundary).await.unwrap();
    let store = LocalObjectStore::new(&f.root);
    cleanup(&f.db, &store).await.unwrap();
    assert_eq!(f.count("expiry_object_cleanup").await, 2);
    fs::create_dir(f.root.join(".uploads")).unwrap();
    sqlx::query("UPDATE expiry_object_cleanup SET retry_at=NULL")
        .execute(&f.db)
        .await
        .unwrap();
    cleanup(&f.db, &store).await.unwrap();
    assert_eq!(f.count("expiry_object_cleanup").await, 0);
    f.finish().await;
}

#[tokio::test]
async fn rejoining_at_midnight_before_worker_purges_and_creates_a_distinct_account() {
    let Some(f) = Case::new().await else { return };
    let account = PgAccountRepository::new(f.db.clone());
    account.withdraw_member(f.owner, f.start).await.unwrap();
    let previous = f.item(f.owner, None, None, false).await;
    let (fresh, restored) = f.login(f.boundary, 2).await;
    assert_ne!(fresh, f.owner);
    assert!(!restored);
    assert_eq!(f.count("drive_items").await, 0);
    assert_eq!(f.count("deletion_events").await, 2);
    let targets: Vec<Uuid> =
        sqlx::query_scalar("SELECT target_id FROM deletion_events WHERE occurred_at=$1")
            .bind(f.boundary)
            .fetch_all(&f.db)
            .await
            .unwrap();
    assert!(targets.contains(&previous) && targets.contains(&f.owner));
    f.item(fresh, None, None, false).await;
    sweep(&f.db, f.boundary + Duration::days(1)).await.unwrap();
    assert_eq!(f.count("drive_items").await, 1);
    assert_eq!(f.count("deletion_events").await, 2);
    f.finish().await;
}

#[tokio::test]
async fn sweep_limits_the_number_of_trash_roots_per_cycle() {
    let Some(f) = Case::new().await else { return };
    sqlx::query(
        "INSERT INTO drive_items(id,owner_id,kind,name,trashed_at)
        SELECT gen_random_uuid(),$1,'folder',n::text,$2 FROM generate_series(1,33) AS n",
    )
    .bind(f.owner)
    .bind(f.start)
    .execute(&f.db)
    .await
    .unwrap();
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("deletion_events").await, 32);
    assert_eq!(f.count("drive_items").await, 1);
    sweep(&f.db, f.boundary).await.unwrap();
    assert_eq!(f.count("deletion_events").await, 33);
    assert_eq!(f.count("drive_items").await, 0);
    f.finish().await;
}

#[tokio::test]
async fn rejoining_keeps_granted_shares_but_never_restores_received_shares() {
    use naru_adapters::persistence::sharing_repo::PgSharingRepository;
    use naru_core::{
        application::ports::SharingRepository,
        domain::{error::DomainError, sharing::ShareRole},
    };

    let Some(f) = Case::new().await else { return };
    let shares = PgSharingRepository::new(f.db.clone());
    let granted = f.item(f.owner, None, None, true).await;
    let received = f.item(f.other, None, None, true).await;
    for (owner, file, grantee) in [(f.owner, granted, f.other), (f.other, received, f.owner)] {
        let rev = Uuid::new_v4();
        f.revision(file, rev, &format!("objects/{owner}/{rev}"))
            .await;
        shares
            .upsert_file_share(owner, file, grantee, ShareRole::Edit, true, f.start)
            .await
            .unwrap();
        shares.get_editable_file_meta(grantee, file).await.unwrap();
    }

    let check = async |now, restored: bool| {
        // 탈퇴 직후부터 수신 권한 행 자체가 없어야 한다. 세션 차단만으로는 충분하지 않다.
        let remaining = sqlx::query_as::<_, (Uuid, Uuid)>(
            "SELECT file_id, grantee_member_id FROM member_file_shares",
        )
        .fetch_all(&f.db)
        .await
        .unwrap();
        assert_eq!(remaining, vec![(granted, f.other)]);
        assert!(matches!(
            shares
                .get_member_view_descriptor(f.owner, received, now)
                .await,
            Err(DomainError::NotFound { .. })
        ));
        let (view, _) = shares
            .get_member_view_descriptor(f.other, granted, now)
            .await
            .unwrap();
        assert_eq!(view.download_allowed, restored);
        let edit = shares.get_editable_file_meta(f.other, granted).await;
        if restored {
            assert_eq!(edit.unwrap().owner_id, f.owner);
        } else {
            assert!(matches!(edit, Err(DomainError::Forbidden { .. })));
        }
    };

    PgAccountRepository::new(f.db.clone())
        .withdraw_member(f.owner, f.start)
        .await
        .unwrap();
    check(f.start, false).await;
    let before = f.boundary - Duration::microseconds(1);
    assert_eq!(f.login(before, 1).await, (f.owner, true));
    check(before, true).await;
    sweep(&f.db, f.boundary).await.unwrap();
    check(f.boundary, true).await;
    f.finish().await;
}
