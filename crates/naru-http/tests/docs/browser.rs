#[path = "public_expiry.rs"]
mod public_expiry;

use super::{Client, Fixture, LocalObjectStore, Uuid, router_with_admin};
use serde_json::json;
use sqlx::PgPool;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpListener, process::Command, time::timeout};

pub(super) async fn verify(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Live).await;
}

pub(super) async fn verify_editor(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Editor).await;
}

pub(super) async fn verify_templates(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Templates).await;
}

pub(super) async fn verify_presentation(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Presentation).await;
}

pub(super) async fn verify_sessions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Sessions).await;
}

pub(super) async fn verify_media(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Media).await;
}

pub(super) async fn verify_ime(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::KoreanIme).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_visibility() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_visibility).await;
}

async fn verify_visibility(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Visibility).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_property_threads() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_property_threads).await;
}

async fn verify_property_threads(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PropertyThreads).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_format_suggestions() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_format_suggestions).await;
}

async fn verify_format_suggestions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::FormatSuggestions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_text_suggestions() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_text_suggestions).await;
}

async fn verify_text_suggestions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::TextSuggestions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_range_threads() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_range_threads).await;
}

async fn verify_range_threads(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::RangeThreads).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_editor_mentions() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_editor_mentions).await;
}

async fn verify_editor_mentions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::EditorMentions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_comment_mentions() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_comment_mentions).await;
}

async fn verify_comment_mentions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::CommentMentions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_cursors() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_cursors).await;
}

async fn verify_cursors(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::LiveCursors).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_presence() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_presence).await;
}

async fn verify_presence(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::LivePresence).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_page_reminder() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_page_reminder).await;
}

async fn verify_page_reminder(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PageReminder).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_page_subscriptions() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_page_subscriptions).await;
}

async fn verify_page_subscriptions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PageSubscriptions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_page_threads() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_page_threads).await;
}

async fn verify_page_threads(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PageThreads).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_access_requests() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_access_requests).await;
}

async fn verify_access_requests(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::AccessRequests).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_review_access() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_review_access).await;
}

async fn verify_review_access(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::ReviewAccess).await;
}

pub(super) async fn verify_member_sharing(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::MemberSharing).await;
}

pub(super) async fn verify_public_links(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PublicLinks).await;
}

pub(super) async fn verify_pages(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Pages).await;
}

pub(super) async fn verify_synced(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Synced).await;
}

pub(super) async fn verify_layout(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Layout).await;
}

pub(super) async fn verify_toc(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Toc).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_concurrency() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_concurrency).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database).await;
}

async fn verify_database(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Database).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_properties() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_properties).await;
}

async fn verify_properties(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Properties).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_assignees() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_assignees).await;
}

async fn verify_database_assignees(pool: &PgPool, fixture: Fixture) {
    sqlx::query(
        "INSERT INTO member_settings(member_id,display_name) VALUES ($1,'기획팀'),($2,'운영팀')",
    )
    .bind(fixture.owner.member)
    .bind(fixture.guest.member)
    .execute(pool)
    .await
    .unwrap();
    run(pool, fixture, Suite::DatabaseAssignees).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_records() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_records).await;
}

async fn verify_database_records(pool: &PgPool, fixture: Fixture) {
    sqlx::query(
        "INSERT INTO member_settings(member_id,display_name) VALUES ($1,'기획팀'),($2,'운영팀')",
    )
    .bind(fixture.owner.member)
    .bind(fixture.guest.member)
    .execute(pool)
    .await
    .unwrap();
    run(pool, fixture, Suite::DatabaseRecords).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_fields() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_fields).await;
}

async fn verify_database_fields(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseFields).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_locations() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_locations).await;
}

async fn verify_database_locations(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseLocations).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_order() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_order).await;
}

async fn verify_database_order(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseOrder).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_options() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_options).await;
}

async fn verify_database_options(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseOptions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_restore_paragraph() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_restore_paragraph).await;
}
async fn verify_restore_paragraph(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::RestoreParagraph).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_screen_view() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_screen_view).await;
}
async fn verify_screen_view(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::ScreenView).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_retained_view() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_retained_view).await;
}
async fn verify_retained_view(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::RetainedView).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_public_reading() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_public_reading).await;
}
async fn verify_public_reading(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::PublicReading).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_readership() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_readership).await;
}
async fn verify_readership(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Readership).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_versions() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_versions).await;
}
async fn verify_versions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Versions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_tree_filter() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(verify_tree_filter).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_tree_transition() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::TreeTransition).await).await;
}

async fn verify_tree_filter(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::TreeFilter).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_drive_outline() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_drive_outline).await;
}

async fn verify_drive_outline(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DriveOutline).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_row_conflict_copy() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_row_conflict_copy).await;
}

async fn verify_row_conflict_copy(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::RowConflictCopy).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_conflict_copy() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_conflict_copy).await;
}

async fn verify_conflict_copy(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::ConflictCopy).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_reconnect_edits() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_reconnect_edits).await;
}

async fn verify_reconnect_edits(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::ReconnectEdits).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_rows() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_rows).await;
}

async fn verify_database_rows(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseRows).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_columns() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_columns).await;
}

async fn verify_database_columns(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseColumns).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_access() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_access).await;
}

async fn verify_database_access(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseAccess).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_copy() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_copy).await;
}

async fn verify_database_copy(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseCopy).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_structure() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_structure).await;
}

async fn verify_structure(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Structure).await;
}

async fn verify_concurrency(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::Concurrency).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_inline() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_inline).await;
}

async fn verify_database_inline(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseInline).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_sources() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_sources).await;
}

async fn verify_database_sources(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseSources).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_relations() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_relations).await;
}

async fn verify_database_relations(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseRelations).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_calculations() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_calculations).await;
}

async fn verify_database_calculations(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseCalculations).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_actions() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_actions).await;
}

async fn verify_database_actions(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseActions).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_views() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_views).await;
}

async fn verify_database_views(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseViews).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_dashboard() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_dashboard).await;
}

async fn verify_database_dashboard(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseDashboard).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_notices() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_notices).await;
}

async fn verify_database_notices(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseNotices).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_scheduled() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_scheduled).await;
}

async fn verify_database_scheduled(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseScheduled).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_automations() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_automations).await;
}

async fn verify_database_automations(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseAutomations).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_row_repeat() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_row_repeat).await;
}

async fn verify_database_row_repeat(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseRowRepeat).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_row_templates() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_row_templates).await;
}

async fn verify_database_row_templates(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseRowTemplates).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_sprints() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_sprints).await;
}

async fn verify_database_sprints(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseSprints).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_tasks() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_tasks).await;
}

async fn verify_database_tasks(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseTasks).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_feed() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_feed).await;
}

async fn verify_database_feed(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseFeed).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_map() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_map).await;
}

async fn verify_database_map(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseMap).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_charts() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_charts).await;
}

async fn verify_database_charts(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseCharts).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_calendar() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_calendar).await;
}

async fn verify_database_calendar(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseCalendar).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_cards() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_cards).await;
}

async fn verify_database_cards(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseCards).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_groups() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_groups).await;
}

async fn verify_database_groups(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseGroups).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_files() {
    assert!(
        std::env::var("DATABASE_URL").is_ok(),
        "테스트용 PostgreSQL이 필요합니다."
    );
    super::isolated(verify_database_files).await;
}

async fn verify_database_files(pool: &PgPool, fixture: Fixture) {
    run(pool, fixture, Suite::DatabaseFiles).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_wiki() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::Wiki).await).await;
}

enum Suite {
    Wiki,
    DatabaseFiles,
    DatabaseSources,
    DatabaseRelations,
    DatabaseCalculations,
    DatabaseActions,
    DatabaseViews,
    DatabaseGroups,
    DatabaseCards,
    DatabaseCalendar,
    DatabaseNotices,
    DatabaseScheduled,
    DatabaseAutomations,
    DatabaseRowRepeat,
    DatabaseRowTemplates,
    DatabaseSprints,
    DatabaseTasks,
    DatabaseFeed,
    DatabaseMap,
    DatabaseCharts,
    ChartCreator,
    DatabaseForms,
    PublicForms,
    DatabaseDashboard,
    DatabaseInline,
    Concurrency,
    Synced,
    Layout,
    Toc,
    Pages,
    Database,
    Properties,
    Structure,
    DatabaseCopy,
    DatabaseAccess,
    DatabaseOptions,
    DatabaseFields,
    DatabaseLocations,
    DatabaseOrder,
    DatabaseRecords,
    DatabaseAssignees,
    DatabaseRows,
    Versions,
    Readership,
    ScreenView,
    RetainedView,
    PublicReading,
    RestoreParagraph,
    TreeFilter,
    TreeTransition,
    DriveOutline,
    RowConflictCopy,
    ConflictCopy,
    ReconnectEdits,
    DatabaseColumns,
    PublicLinks,
    MemberSharing,
    ReviewAccess,
    AccessRequests,
    PageThreads,
    LivePresence,
    LiveCursors,
    PageReminder,
    PageSubscriptions,
    CommentMentions,
    EditorMentions,
    PropertyThreads,
    RangeThreads,
    TextSuggestions,
    FormatSuggestions,
    Visibility,
    Live,
    Editor,
    Sessions,
    Media,
    KoreanIme,
    GettingStarted,
    Templates,
    Presentation,
}

async fn run(pool: &PgPool, fixture: Fixture, suite: Suite) {
    // CI에서 Chromium과 Vite를 동시에 세 묶음 이상 띄우면 기존 편집기 검사가 지연된다.
    // 대기 중에는 서버와 워커를 시작하지 않고, 실행 후 각 묶음의 90초 제한은 유지한다.
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _slot = SLOTS.acquire().await.unwrap();
    let media_suite = matches!(suite, Suite::Media);
    let presentation = matches!(suite, Suite::Presentation);
    let editor_suite = matches!(suite, Suite::Editor);
    let toc_suite = matches!(suite, Suite::Toc | Suite::Layout | Suite::Synced);
    let Fixture {
        key,
        owner,
        guest,
        file,
        doc,
        ..
    } = fixture;
    let mut service: Option<Uuid> = None;
    let public_links = matches!(suite, Suite::PublicLinks);
    let recipient = if public_links {
        None
    } else if matches!(
        suite,
        Suite::AccessRequests
            | Suite::TextSuggestions
            | Suite::FormatSuggestions
            | Suite::EditorMentions
            | Suite::CommentMentions
            | Suite::LivePresence
            | Suite::LiveCursors
            | Suite::PageReminder
            | Suite::PageSubscriptions
            | Suite::PageThreads
            | Suite::RangeThreads
            | Suite::PropertyThreads
    ) {
        if matches!(suite, Suite::EditorMentions) {
            sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'edit',true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
            sqlx::query("UPDATE members SET google_name='지민' WHERE id=$1")
                .bind(owner.member)
                .execute(pool)
                .await
                .unwrap();
        }
        if matches!(suite, Suite::TextSuggestions | Suite::FormatSuggestions) {
            sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,suggestion_allowed) VALUES ($1,$2,'view',true,true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
        }
        if matches!(
            suite,
            Suite::CommentMentions
                | Suite::LivePresence
                | Suite::LiveCursors
                | Suite::PageReminder
                | Suite::PageSubscriptions
                | Suite::PageThreads
                | Suite::RangeThreads
                | Suite::PropertyThreads
        ) {
            sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed,comment_allowed) VALUES ($1,$2,'view',true,true)").bind(file).bind(guest.member).execute(pool).await.unwrap();
            sqlx::query("UPDATE members SET google_name='지민' WHERE id=$1")
                .bind(owner.member)
                .execute(pool)
                .await
                .unwrap();
        }
        sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE members SET google_name='서윤' WHERE id=$1")
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE drive_items SET name='겨울 전시 기획안' WHERE id=$1")
            .bind(file)
            .execute(pool)
            .await
            .unwrap();
        None
    } else if matches!(suite, Suite::MemberSharing | Suite::ReviewAccess) {
        if matches!(suite, Suite::ReviewAccess) {
            sqlx::query("UPDATE services SET visible=true WHERE slug='naru-docs'")
                .execute(pool)
                .await
                .unwrap();
        }
        // 실제 회원 검색이 가능한 합성 주소만 만들고 공유 권한은 화면에서 부여한다.
        let address = format!("{}@example.invalid", guest.member);
        sqlx::query("UPDATE members SET google_email=$1 WHERE id=$2")
            .bind(&address)
            .bind(guest.member)
            .execute(pool)
            .await
            .unwrap();
        Some(address)
    } else {
        service = Some(
            sqlx::query_scalar(
                "UPDATE services SET visible=true WHERE slug='naru-docs' RETURNING id",
            )
            .fetch_one(pool)
            .await
            .unwrap(),
        );
        sqlx::query(
            "INSERT INTO member_file_shares(file_id,grantee_member_id,role) VALUES ($1,$2,$3)",
        )
        .bind(file)
        .bind(guest.member)
        .bind(
            if presentation
                || editor_suite
                || toc_suite
                || media_suite
                || matches!(
                    suite,
                    Suite::Pages
                        | Suite::Database
                        | Suite::Properties
                        | Suite::Structure
                        | Suite::DatabaseCopy
                )
            {
                "view"
            } else {
                "edit"
            },
        )
        .execute(pool)
        .await
        .unwrap();

        None
    };

    if matches!(suite, Suite::Wiki) {
        sqlx::query("UPDATE members SET google_name=CASE WHEN id=$1 THEN '김유진' ELSE '이서연' END WHERE id IN ($1,$2)")
            .bind(owner.member).bind(guest.member).execute(pool).await.unwrap();
        sqlx::query("UPDATE drive_items SET name='전시 운영 안내' WHERE id=$1")
            .bind(file)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE docs_blocks SET body='전시 일정과 현장 운영 기준을 이곳에서 확인하세요.' WHERE document_id=$1 AND position=0")
            .bind(doc).execute(pool).await.unwrap();
    }
    if matches!(
        suite,
        Suite::ConflictCopy
            | Suite::RowConflictCopy
            | Suite::DriveOutline
            | Suite::TreeFilter
            | Suite::TreeTransition
    ) {
        sqlx::query("INSERT INTO member_settings(member_id,language,theme) VALUES($1,'en','dark')")
            .bind(
                if matches!(
                    suite,
                    Suite::RowConflictCopy
                        | Suite::DriveOutline
                        | Suite::TreeFilter
                        | Suite::TreeTransition
                ) {
                    guest.member
                } else {
                    owner.member
                },
            )
            .execute(pool)
            .await
            .unwrap();
    }
    if matches!(suite, Suite::KoreanIme) {
        sqlx::query("UPDATE docs_blocks SET body='🌊' WHERE document_id=$1 AND position=1")
            .bind(doc)
            .execute(pool)
            .await
            .unwrap();
    }
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = LocalObjectStore::new(&root);
    let sessions = matches!(suite, Suite::Sessions);
    let visibility = matches!(suite, Suite::Visibility);
    if visibility {
        sqlx::query("UPDATE members SET google_name='일반 회원' WHERE id=$1")
            .bind(owner.member)
            .execute(pool)
            .await
            .unwrap();
    }
    let app = router_with_admin(
        pool,
        &key,
        store.clone(),
        (visibility || sessions).then_some(guest.member),
    );
    let app = if public_links {
        app.merge(public_expiry::router(
            pool.clone(),
            store.clone(),
            owner.member,
        ))
    } else {
        app
    };
    let app = if matches!(suite, Suite::RetainedView) {
        // 보관 중 공유 회수와 늦은 응답의 경합을 재현하는 격리 시험 전용 경로.
        let db = pool.clone();
        app.route(
            "/api/test/revoke-retained",
            axum::routing::post(move || async move {
                sqlx::query("DELETE FROM member_file_shares WHERE file_id=$1")
                    .bind(file)
                    .execute(&db)
                    .await
                    .unwrap();
            }),
        )
    } else {
        app
    };
    if matches!(
        suite,
        Suite::PublicReading | Suite::RetainedView | Suite::ScreenView
    ) {
        super::public_reading::seed(pool, doc, fixture.a, fixture.b).await;
    }
    if matches!(suite, Suite::Readership) {
        super::readership::seed(pool, &key, doc, file).await;
    }
    if matches!(suite, Suite::Versions | Suite::RestoreParagraph) {
        super::versions::seed(pool, &app, &owner, doc, [fixture.a, fixture.b], &store).await;
    }
    let mut guide_file: Option<Uuid> = None;
    let mut guide_doc = None;
    if matches!(
        suite,
        Suite::DriveOutline | Suite::TreeFilter | Suite::TreeTransition
    ) {
        let (status, guide) = owner
            .request(
                &app,
                "/api/v1/docs/getting-started",
                Some(&json!({"copyId":Uuid::new_v4()})),
            )
            .await;
        assert_eq!(status, 200);
        let id: Uuid = serde_json::from_value(guide["documentId"].clone()).unwrap();
        guide_doc = Some(id);
        guide_file = Some(
            sqlx::query_scalar(
                "INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed)
            SELECT file_id,$1,'view',true FROM docs_documents WHERE id=$2 RETURNING file_id",
            )
            .bind(guest.member)
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap(),
        );
        sqlx::query(
            "UPDATE member_file_shares SET role='view',download_allowed=false WHERE file_id=$1",
        )
        .bind(file)
        .execute(pool)
        .await
        .unwrap();
    }
    let worker_pool = pool.clone();
    let testing_reminder = matches!(suite, Suite::PageReminder);
    let testing_scheduled = matches!(suite, Suite::DatabaseScheduled | Suite::DatabaseNotices);
    let testing_repeats = matches!(suite, Suite::DatabaseRowRepeat);
    let worker = tokio::spawn(async move {
        let mut failed_once = false;
        loop {
            if testing_reminder {
                // 화면에서 예약 시각을 두 번째로 바꾸면 격리 DB의 이 예약만 도래시킨다.
                sqlx::query(
                    "UPDATE docs_page_reminders SET due_at=date_trunc('minute',now())
                    WHERE document_id=$1 AND due_at='2099-07-01 03:45:00+00'::timestamptz",
                )
                .bind(doc)
                .execute(&worker_pool)
                .await
                .unwrap();
            }
            if testing_scheduled {
                naru_adapters::persistence::docs_repeat::tick(&worker_pool)
                    .await
                    .unwrap();
            }
            if testing_repeats {
                // 처음 저장한 매일 예약의 시각만 앞당겨 첫 시도에 셀 삽입 실패를 주입한다.
                if !failed_once && sqlx::query("UPDATE docs_row_repeats SET next_at=now() WHERE frequency='daily' AND state='active'")
                    .execute(&worker_pool).await.unwrap().rows_affected()==1 {
                    sqlx::query("ALTER TABLE docs_property_values ADD CONSTRAINT reject_first_run CHECK (false) NOT VALID")
                        .execute(&worker_pool).await.unwrap();
                    // 브라우저의 읽기 잠금으로 건너뛴 회차는 다음 확인 때 실행한다.
                    loop {
                        naru_adapters::persistence::docs_repeat::tick(&worker_pool).await.unwrap();
                        let failed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM docs_row_repeats WHERE state='failed')")
                            .fetch_one(&worker_pool).await.unwrap();
                        if failed {break;}
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    sqlx::query("ALTER TABLE docs_property_values DROP CONSTRAINT reject_first_run")
                        .execute(&worker_pool).await.unwrap();
                    failed_once=true;
                }
                naru_adapters::persistence::docs_repeat::tick(&worker_pool)
                    .await
                    .unwrap();
            }
            naru_adapters::persistence::docs_packages::tick(&worker_pool, &store)
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // 합성 세션과 시험용 주소는 표준 입력으로만 전달한다.
    let mut child = Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"))
        .arg(match suite {
            Suite::KoreanIme => "tests/docs/ime/run.mjs",
            _ => "tests/docs/browser-live.mjs",
        })
        .env_remove("DATABASE_URL")
        .env_remove("POSTGRES_PASSWORD")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Node.js 실행 실패");
    let mut config = if public_links {
        json!({"origin": format!("http://{addr}"), "owner":owner.cookie, "publicLinks":true})
    } else {
        json!({
            "recipient":recipient, "visibility":visibility,
            "presentation":presentation,
            "templates": matches!(suite, Suite::Templates),
            "origin": format!("http://{addr}"),"doc":doc,"file":file,"member":guest.member,
            "owner":owner.cookie,"guest":guest.cookie,"editorSuite":editor_suite,"tocSuite":toc_suite, "mediaSuite":media_suite,
            "databaseAssigneesSuite": matches!(suite,Suite::DatabaseAssignees),
            "databaseRecordsSuite": matches!(suite,Suite::DatabaseRecords),
            "databaseFilesSuite": matches!(suite,Suite::DatabaseFiles),
            "databaseDashboardSuite": matches!(suite,Suite::DatabaseDashboard),
            "chartCreatorSuite": matches!(suite,Suite::ChartCreator),
            "databaseChartsSuite": matches!(suite,Suite::DatabaseCharts),
            "databaseCalendarSuite": matches!(suite,Suite::DatabaseCalendar),
            "databaseCardsSuite": matches!(suite,Suite::DatabaseCards),
            "databaseGroupsSuite": matches!(suite,Suite::DatabaseGroups),
            "databaseViewsSuite": matches!(suite,Suite::DatabaseViews),
            "databaseActionsSuite": matches!(suite,Suite::DatabaseActions),
            "databaseCalculationsSuite": matches!(suite,Suite::DatabaseCalculations),
            "databaseRelationsSuite": matches!(suite,Suite::DatabaseRelations),
            "databaseSourcesSuite": matches!(suite,Suite::DatabaseSources),
            "databaseInlineSuite": matches!(suite,Suite::DatabaseInline),
            "databaseOrderSuite": matches!(suite,Suite::DatabaseOrder),
            "databaseLocationsSuite": matches!(suite,Suite::DatabaseLocations),
            "databaseFieldsSuite": matches!(suite,Suite::DatabaseFields),
            "databaseOptionsSuite": matches!(suite,Suite::DatabaseOptions),
            "databaseRowsSuite": matches!(suite,Suite::DatabaseRows),
            "databaseColumnsSuite": matches!(suite,Suite::DatabaseColumns),
            "databaseAccessSuite": matches!(suite,Suite::DatabaseAccess),
            "databaseCopySuite": matches!(suite,Suite::DatabaseCopy),
            "structureSuite": matches!(suite,Suite::Structure),
            "propertiesSuite": matches!(suite,Suite::Properties),
            "databaseSuite":matches!(suite,Suite::Database),
            "pagesSuite":matches!(suite,Suite::Pages),
            "concurrency":matches!(suite,Suite::Concurrency)
        })
    };
    // 홈을 열어 둔 기기와 문서를 편집하는 기기의 활동 기록을 분리한다.
    let idle_session: Option<(Uuid, chrono::DateTime<chrono::Utc>)> = if visibility {
        let idle = sqlx::query_as(
            "UPDATE sessions SET login_started_at=now()-interval '8 days',
             last_activity_at=now()-interval '6 days' WHERE member_id=$1
             RETURNING id,last_activity_at",
        )
        .bind(owner.member)
        .fetch_one(pool)
        .await
        .unwrap();
        config["watcher"] = json!(owner.cookie);
        config["owner"] = json!(Client::new(pool, &key, owner.member).await.cookie);
        Some(idle)
    } else {
        None
    };
    config["syncedSuite"] = json!(matches!(suite, Suite::Synced));
    config["layoutSuite"] = json!(matches!(suite, Suite::Layout));
    config["wikiSuite"] = json!(matches!(suite, Suite::Wiki));
    config["propertyThreads"] = json!(matches!(suite, Suite::PropertyThreads));
    config["formatSuggestions"] = json!(matches!(suite, Suite::FormatSuggestions));
    config["textSuggestions"] = json!(matches!(suite, Suite::TextSuggestions));
    config["rangeThreads"] = json!(matches!(suite, Suite::RangeThreads));
    config["editorMentions"] = json!(matches!(suite, Suite::EditorMentions));
    config["commentMentions"] = json!(matches!(suite, Suite::CommentMentions));
    config["liveCursors"] = json!(matches!(suite, Suite::LiveCursors));
    if matches!(suite, Suite::RetainedView | Suite::ScreenView) {
        let mobile = Client::new(pool, &key, Uuid::new_v4()).await;
        sqlx::query("INSERT INTO member_file_shares(file_id,grantee_member_id,role,download_allowed) VALUES ($1,$2,'view',false)")
            .bind(file).bind(mobile.member).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO member_settings(member_id,language,theme) VALUES($1,'en','dark')")
            .bind(mobile.member)
            .execute(pool)
            .await
            .unwrap();
        config["memberViewer"] = json!(mobile.cookie);
        if matches!(suite, Suite::ScreenView) {
            config["screenView"] = json!({"block":fixture.a,"mobile":mobile.member});
        }
        config["otherDevice"] = json!(Client::new(pool, &key, guest.member).await.cookie);
    }
    config["publicReading"] = json!(matches!(suite, Suite::PublicReading));
    if matches!(
        suite,
        Suite::Versions | Suite::Readership | Suite::PublicReading
    ) {
        config["versions"] = json!(matches!(suite, Suite::Versions));
        config["readership"] = json!(matches!(suite, Suite::Readership));
        config["otherDevice"] = json!(Client::new(pool, &key, owner.member).await.cookie);
    }
    config["restoreParagraph"] = json!(matches!(suite, Suite::RestoreParagraph));
    if let Some(guide_file) = guide_file {
        config["driveOutline"] = json!(guide_file);
        if matches!(suite, Suite::TreeFilter) {
            config["treeFilter"] = json!(guide_doc);
        } else if matches!(suite, Suite::TreeTransition) {
            config["treeTransition"] = json!(guide_doc);
        }
        config["otherDevice"] = json!(Client::new(pool, &key, owner.member).await.cookie);
    }
    config["rowConflictCopy"] = json!(matches!(suite, Suite::RowConflictCopy));
    config["conflictCopy"] = json!(matches!(suite, Suite::ConflictCopy));
    config["reconnectEdits"] = json!(matches!(suite, Suite::ReconnectEdits));
    config["livePresence"] = json!(matches!(suite, Suite::LivePresence));
    config["pageReminder"] = json!(matches!(suite, Suite::PageReminder));
    config["pageSubscriptions"] = json!(matches!(suite, Suite::PageSubscriptions));
    config["pageThreads"] = json!(matches!(suite, Suite::PageThreads));
    config["accessRequests"] = json!(matches!(suite, Suite::AccessRequests));
    config["reviewAccess"] = json!(matches!(suite, Suite::ReviewAccess));
    config["databaseNoticesSuite"] = json!(matches!(suite, Suite::DatabaseNotices));
    config["databaseScheduledSuite"] = json!(matches!(suite, Suite::DatabaseScheduled));
    config["databaseAutomationsSuite"] = json!(matches!(suite, Suite::DatabaseAutomations));
    config["databaseRowRepeatSuite"] = json!(matches!(suite, Suite::DatabaseRowRepeat));
    config["databaseRowTemplatesSuite"] = json!(matches!(suite, Suite::DatabaseRowTemplates));
    config["databaseSprintsSuite"] = json!(matches!(suite, Suite::DatabaseSprints));
    config["databaseTasksSuite"] = json!(matches!(suite, Suite::DatabaseTasks));
    config["databaseFeedSuite"] = json!(matches!(suite, Suite::DatabaseFeed));
    config["databaseMapSuite"] = json!(matches!(suite, Suite::DatabaseMap));
    config["publicForms"] = json!(matches!(suite, Suite::PublicForms));
    if matches!(suite, Suite::DatabaseForms) {
        let respondent = Client::new(pool, &key, Uuid::new_v4()).await;
        sqlx::query(
            "INSERT INTO member_settings(member_id,language,theme) VALUES ($1,'en','dark')",
        )
        .bind(respondent.member)
        .execute(pool)
        .await
        .unwrap();
        config["respondent"] = json!(respondent.cookie);
    }
    if matches!(suite, Suite::GettingStarted) {
        let ko = Client::new(pool, &key, Uuid::new_v4()).await;
        let en = Client::new(pool, &key, Uuid::new_v4()).await;
        sqlx::query("INSERT INTO member_settings(member_id,language) VALUES($1,'ko'),($2,'en')")
            .bind(ko.member)
            .bind(en.member)
            .execute(pool)
            .await
            .unwrap();
        config["guides"] = json!([ko.cookie, en.cookie]);
    }
    if sessions {
        let other = Client::new(pool, &key, owner.member).await;
        config["devices"] =
            json!({"other":other.cookie, "ownerId":owner.member, "service":service});
    }
    child
        .stdin
        .take()
        .unwrap()
        .write_all(config.to_string().as_bytes())
        .await
        .unwrap();
    let status = timeout(Duration::from_secs(90), child.wait())
        .await
        .expect("브라우저 검사 시간 초과")
        .unwrap();
    server.abort();
    worker.abort();
    let _ = worker.await;
    if root.exists() {
        std::fs::remove_dir_all(root).unwrap();
    }
    assert!(status.success(), "브라우저 통합 검사 실패");
    if matches!(suite, Suite::RetainedView | Suite::ScreenView) {
        let records: (i64, i64, i64) = sqlx::query_as(
            // 문서 생성 트리거는 소유자 방문을 남긴다. 공유 회원의 방문만 센다.
            "SELECT (SELECT count(*) FROM docs_visits WHERE member_id<>$1),
            (SELECT count(*) FROM docs_changes),(SELECT count(*) FROM docs_public_reading)",
        )
        .bind(owner.member)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            records,
            (0, i64::from(matches!(suite, Suite::ScreenView)), 0)
        );
        return;
    }
    if matches!(suite, Suite::PublicReading) {
        let data:(i64,i64,bool)=sqlx::query_as("SELECT (SELECT count(*) FROM docs_visits WHERE document_id=$1),
            (SELECT count(*) FROM docs_changes WHERE document_id=$1),
            (SELECT key_digest IS NULL AND key_sealed IS NULL FROM docs_public_reading WHERE document_id=$1)")
            .bind(doc).fetch_one(pool).await.unwrap();
        assert_eq!(data, (2, 1, true));
        return;
    }
    if matches!(suite, Suite::Readership) {
        let data: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM docs_visits WHERE document_id=$1),
            (SELECT count(*) FROM docs_changes WHERE document_id=$1),
            (SELECT count(*) FROM docs_packages WHERE document_id=$1)",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(data, (4, 0, 1));
        return;
    }
    if matches!(suite, Suite::Versions | Suite::RestoreParagraph) {
        let data: (i64, i64, i64, i64, String) = sqlx::query_as(
            "SELECT d.head_seq,d.thread_seq,(SELECT count(*) FROM docs_changes),
                (SELECT count(*) FROM docs_packages WHERE document_id=d.id),b.body
             FROM docs_documents d JOIN docs_blocks b ON b.document_id=d.id
             WHERE d.id=$1 AND b.page_id IS NULL",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            data,
            if matches!(suite, Suite::RestoreParagraph) {
                (4, 1, 4, 6, "목요일에 회의를 시작합니다.".into())
            } else {
                (2, 1, 2, 4, "금요일 오후 두 시에 회의를 시작합니다.".into())
            }
        );
        return;
    }
    if matches!(
        suite,
        Suite::DriveOutline | Suite::TreeFilter | Suite::TreeTransition
    ) {
        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM drive_items WHERE kind='file'),
            (SELECT count(*) FROM docs_documents), (SELECT count(*) FROM member_file_shares)",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (2, 2, 1));
        return;
    }
    if matches!(suite, Suite::RowConflictCopy) {
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM docs_conflict_copies WHERE revoked AND copy_id IS NOT NULL),
            (SELECT count(*) FROM docs_documents), (SELECT count(*) FROM member_file_shares)")
            .fetch_one(pool).await.unwrap();
        assert_eq!(counts, (1, 2, 1));
        return;
    }
    if matches!(suite, Suite::ConflictCopy) {
        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM docs_conflict_copies),
            (SELECT count(*) FROM docs_documents), (SELECT count(*) FROM member_file_shares)",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (2, 3, 2));
        return;
    }
    if matches!(suite, Suite::ReconnectEdits) {
        // 화면은 두 기기의 최종 순번을 검증한다. DB에서도 누락·중복과 이력, 사본 생성을 검사한다.
        let (head, total, unique, first, last): (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT d.head_seq,count(*),count(DISTINCT c.change_id),min(c.seq),max(c.seq)
             FROM docs_documents d JOIN docs_changes c ON c.document_id=d.id
             WHERE d.id=$1 GROUP BY d.id",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!((total, unique, first, last), (head, head, 1, head));
        let history: Vec<i64> =
            sqlx::query_scalar("SELECT seq FROM docs_edit_history WHERE document_id=$1")
                .bind(doc)
                .fetch_all(pool)
                .await
                .unwrap();
        let last_text: i64 = sqlx::query_scalar(
            "SELECT max(seq) FROM docs_changes WHERE document_id=$1 AND block_operation IS NULL",
        )
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(history, vec![last_text]);
        let documents: i64 = sqlx::query_scalar("SELECT count(*) FROM docs_documents")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(documents, 1);
        let files: i64 = sqlx::query_scalar("SELECT count(*) FROM drive_items WHERE kind='file'")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(files, 1);
        return;
    }
    if public_links
        || matches!(
            suite,
            Suite::MemberSharing
                | Suite::ReviewAccess
                | Suite::AccessRequests
                | Suite::EditorMentions
                | Suite::CommentMentions
                | Suite::LivePresence
                | Suite::LiveCursors
                | Suite::PageReminder
                | Suite::PageSubscriptions
                | Suite::PageThreads
                | Suite::TextSuggestions
                | Suite::FormatSuggestions
                | Suite::RangeThreads
                | Suite::PropertyThreads
                | Suite::GettingStarted
        )
    {
        return;
    }
    if matches!(suite, Suite::KoreanIme) {
        let bodies: Vec<String> = sqlx::query_scalar(
            "SELECT body FROM docs_blocks WHERE document_id=$1 ORDER BY position",
        )
        .bind(doc)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(bodies, ["한 줄의 글", "나루", "🌊"]);
        return;
    }
    if let Some((id, idle)) = idle_session {
        // 최초 진입과 메뉴 열기만 활동이다. 이후 관리자 변경을 자동 반영한다.
        let preserved: bool = sqlx::query_scalar(
            "SELECT last_activity_at > $2 AND last_activity_at <=
                (SELECT min(occurred_at) FROM admin_audit_logs WHERE action='service_hide')
             FROM sessions WHERE id=$1",
        )
        .bind(id)
        .bind(idle)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(preserved, "열린 홈의 자동 조회로 유휴 기한이 연장됐다.");
        let actions: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM admin_audit_logs
             WHERE actor_id=$1 AND target_id=(SELECT id FROM services WHERE slug='naru-docs')
             ORDER BY occurred_at",
        )
        .bind(guest.member)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(actions, ["service_hide", "service_show"]);
        let membership: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM admin_audit_logs
             WHERE actor_id=$1 AND target_type='member' AND target_id=$2
             ORDER BY occurred_at",
        )
        .bind(guest.member)
        .bind(owner.member)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(membership, ["member_suspend", "member_unsuspend"]);
        return;
    }
    if matches!(suite, Suite::Templates) {
        let copies: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM docs_documents d JOIN drive_items f ON f.id=d.file_id
                JOIN docs_storage_folders s ON s.member_id=f.owner_id AND s.folder_item_id=f.parent_id
                WHERE f.owner_id=$1 AND d.id<>$2"
        ).bind(owner.member).bind(doc).fetch_one(pool).await.unwrap();
        assert_eq!(copies, 2, "확인한 두 사본만 선택한 폴더에 저장한다.");
        return;
    }
    if sessions {
        let text: String =
            sqlx::query_scalar("SELECT body FROM docs_blocks WHERE document_id=$1 AND position=0")
                .bind(doc)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(text, "두 번째 기기에서 저장");
        return;
    }
    if presentation
        || toc_suite
        || media_suite
        || matches!(
            suite,
            Suite::Pages
                | Suite::Database
                | Suite::Properties
                | Suite::Structure
                | Suite::DatabaseCopy
                | Suite::DatabaseOptions
                | Suite::DatabaseFiles
                | Suite::DatabaseDashboard
                | Suite::PublicForms
                | Suite::DatabaseForms
                | Suite::ChartCreator
                | Suite::Wiki
                | Suite::DatabaseNotices
                | Suite::DatabaseScheduled
                | Suite::DatabaseAutomations
                | Suite::DatabaseRowRepeat
                | Suite::DatabaseRowTemplates
                | Suite::DatabaseSprints
                | Suite::DatabaseTasks
                | Suite::DatabaseFeed
                | Suite::DatabaseMap
                | Suite::DatabaseCharts
                | Suite::DatabaseCalendar
                | Suite::DatabaseCards
                | Suite::DatabaseGroups
                | Suite::DatabaseViews
                | Suite::DatabaseActions
                | Suite::DatabaseCalculations
                | Suite::DatabaseRelations
                | Suite::DatabaseSources
                | Suite::DatabaseInline
                | Suite::DatabaseOrder
                | Suite::DatabaseLocations
                | Suite::DatabaseFields
                | Suite::DatabaseRecords
                | Suite::DatabaseAssignees
                | Suite::DatabaseRows
                | Suite::DatabaseColumns
                | Suite::DatabaseAccess
                | Suite::Concurrency
        )
    {
        return;
    }
    if editor_suite {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM docs_blocks WHERE kind='checklist' AND checked)",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(found, "완료된 체크 항목이 저장되어야 한다.");
        return;
    }
    let head: i64 = sqlx::query_scalar("SELECT head_seq FROM docs_documents WHERE id=$1")
        .bind(doc)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(head, 5, "중복 재전송은 순번을 늘리지 않는다.");
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_getting_started() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::GettingStarted).await).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_chart_creator() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::ChartCreator).await).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_database_forms() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::DatabaseForms).await).await;
}

#[tokio::test]
#[ignore = "테스트용 PostgreSQL, 웹 의존성과 Chromium이 필요합니다."]
async fn browser_live_public_forms() {
    assert!(std::env::var("DATABASE_URL").is_ok());
    super::isolated(async |pool, fixture| run(pool, fixture, Suite::PublicForms).await).await;
}
