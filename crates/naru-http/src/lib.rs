pub mod cookies;
pub mod error;
pub mod extractors;
pub mod openapi;
pub mod routes;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::http::HeaderName;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use sqlx::PgPool;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;

use naru_core::application::account_service::AccountService;
use naru_core::application::admin_service::AdminService;
use naru_core::application::auth_service::AuthService;
use naru_core::application::catalog_service::CatalogService;
use naru_core::application::drive_service::DriveService;
use naru_core::application::sharing_service::SharingService;

use crate::openapi::ApiDoc;
use crate::routes::account::{get_profile, update_profile, withdraw_account};
use crate::routes::admin::{
    assign_service_category, create_admin_category, delete_admin_category, list_admin_audit_logs,
    list_admin_categories, list_admin_members, list_admin_open_sources, list_admin_services,
    list_service_assignments, set_member_suspension, set_open_source_visibility,
    set_service_visibility, update_admin_category,
};
use crate::routes::auth::{
    complete_google_login, get_session, logout_current_device, refresh_session, start_google_login,
};
use crate::routes::catalog::{
    catalog_revision, get_legal_document, list_categories, list_services,
};
use crate::routes::drive::{
    abort_upload_session, complete_upload_session, create_folder, create_upload_session,
    download_file, list_drive_items, update_folder, upload_file, upload_folder,
    upload_session_part,
};
use crate::routes::health::{livez, readyz};
use crate::routes::sharing::{
    delete_file_public_link, delete_file_share, download_public_link, get_edit_content,
    get_file_public_link, get_public_link_metadata, get_thumbnail, list_file_revisions,
    list_file_shares, list_shared_with_me, lookup_share_recipient, save_file_revision,
    upsert_file_public_link, upsert_file_share, view_member_file, view_public_link,
};
use crate::routes::trash::{list_trash, restore_trash_item, trash_item};

#[derive(Clone, Default)]
pub struct AppState {
    pub db_pool: Option<PgPool>,
    pub auth_service: Option<Arc<AuthService>>,
    pub account_service: Option<Arc<AccountService>>,
    pub catalog_service: Option<Arc<CatalogService>>,
    pub docs_repo: Option<Arc<dyn naru_core::application::docs::DocsRepository>>,
    pub drive_service: Option<Arc<DriveService>>,
    pub sharing_service: Option<Arc<SharingService>>,
    pub admin_service: Option<Arc<AdminService>>,
    pub cookie_secure: bool,
}

// 공개 링크, 폼, WebSocket을 포함하여 새 경로도 기본적으로 보호한다.
async fn private_access(
    axum::extract::State(state): axum::extract::State<AppState>,
    route: axum::extract::MatchedPath,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, error::ApiError> {
    use axum::RequestExt;

    if !matches!(
        route.as_str(),
        "/livez" | "/readyz" | "/api/v1/auth/google/start" | "/api/v1/auth/google/callback"
    ) {
        request
            .extract_parts_with_state::<extractors::PollingSession, _>(&state)
            .await?;
    }
    Ok(next.run(request).await)
}

pub fn build_router(state: AppState) -> Router {
    let x_request_id = HeaderName::from_static("x-request-id");

    // 1 GiB 스트리밍 업로드는 LocalObjectStore가 바이트 경계를 직접 강제하므로
    // Axum 기본 2 MiB 바디 제한을 업로드 스트리밍 경로에서만 해제한다.
    let streaming_upload_routes = Router::new()
        .route("/api/v1/drive/uploads/file", post(upload_file))
        .route("/api/v1/drive/uploads/folder", post(upload_folder))
        .route(
            "/api/v1/drive/uploads/sessions/{uploadId}/parts/{partNumber}",
            put(upload_session_part),
        )
        .layer(DefaultBodyLimit::disable());

    let router = Router::new()
        // Health
        .route("/livez", get(livez))
        .route("/readyz", get(readyz))
        .route("/api/v1/openapi.json", get(openapi_json))
        // Auth
        .route("/api/v1/auth/google/start", get(start_google_login))
        .route("/api/v1/auth/google/callback", get(complete_google_login))
        .route("/api/v1/auth/session", get(get_session))
        .route("/api/v1/auth/session/refresh", post(refresh_session))
        .route("/api/v1/auth/logout", post(logout_current_device))
        // Account
        .route(
            "/api/v1/account/profile",
            get(get_profile).patch(update_profile),
        )
        .route("/api/v1/account", delete(withdraw_account))
        // Catalog & Legal
        .route("/api/v1/catalog/revision", get(catalog_revision))
        .route("/api/v1/catalog/categories", get(list_categories))
        .route("/api/v1/catalog/services", get(list_services))
        .route("/api/v1/legal/{document}", get(get_legal_document))
        .route(
            "/api/v1/docs/documents/{id}",
            get(routes::docs::get_document).patch(routes::docs::rename_document),
        )
        .route(
            "/api/v1/docs/documents/{id}/forms/{source}",
            get(routes::docs::form_settings).put(routes::docs::configure_form),
        )
        .route(
            "/api/v1/docs/documents/{id}/forms/{source}/link",
            post(routes::docs::change_form_link),
        )
        .route(
            "/api/v1/docs/documents/{id}/screen-view",
            get(routes::docs::reading::screen_view),
        )
        .route(
            "/api/v1/docs/documents/{id}/retained-view",
            get(routes::docs::reading::retained_view),
        )
        .route(
            "/api/v1/docs/documents/{id}/reading-link",
            get(routes::docs::reading::reading_preview)
                .post(routes::docs::reading::manage_reading)
                .layer(DefaultBodyLimit::max(2048)),
        )
        .route(
            "/api/v1/public/reading",
            get(routes::docs::reading::public_reading)
                .layer(axum::Extension(routes::docs::reading::Limits::default())),
        )
        .route(
            "/api/v1/public/forms",
            get(routes::docs::read_public_form)
                .post(routes::docs::submit_public_form)
                .layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/v1/docs/forms/{publication}",
            get(routes::docs::read_form).post(routes::docs::submit_form),
        )
        .route(
            "/api/v1/docs/documents/{id}/suggestions",
            get(routes::docs::suggestions::list_suggestions)
                .post(routes::docs::suggestions::change_suggestion),
        )
        .route(
            "/api/v1/docs/documents/{id}/threads/editor-mention",
            post(routes::docs::threads::editor_mention),
        )
        .route(
            "/api/v1/docs/documents/{id}/threads/mention-choices",
            post(routes::docs::threads::comment_choices),
        )
        .route(
            "/api/v1/docs/documents/{id}/threads",
            get(routes::docs::threads::list_threads).post(routes::docs::threads::change_thread),
        )
        .route(
            "/api/v1/docs/documents/{id}/access-request",
            get(routes::docs::requests::my_access_request)
                .post(routes::docs::requests::submit_access_request),
        )
        .route(
            "/api/v1/docs/documents/{id}/access-request/{request}",
            delete(routes::docs::requests::cancel_access_request),
        )
        .route(
            "/api/v1/docs/documents/{id}/access-requests",
            get(routes::docs::requests::pending_access_requests),
        )
        .route(
            "/api/v1/docs/documents/{id}/access-requests/{request}",
            put(routes::docs::requests::decide_access_request),
        )
        .route(
            "/api/v1/docs/documents/{id}/reminder",
            get(routes::docs::reminders::get_reminder).put(routes::docs::reminders::set_reminder),
        )
        .route(
            "/api/v1/docs/documents/{id}/subscription",
            get(routes::docs::threads::get_subscription)
                .put(routes::docs::threads::set_subscription),
        )
        .route(
            "/api/v1/docs/documents/{id}/readership",
            get(routes::docs::document_readership),
        )
        .route(
            "/api/v1/docs/documents/{id}/versions",
            get(routes::docs::versions::list_versions),
        )
        .route(
            "/api/v1/docs/documents/{id}/versions/{revision}",
            get(routes::docs::versions::preview_version),
        )
        .route(
            "/api/v1/docs/documents/{id}/versions/{revision}/restore",
            get(routes::docs::versions::review_version)
                .post(routes::docs::versions::restore_version),
        )
        .route(
            "/api/v1/docs/documents/{id}/versions/{revision}/paragraphs/{block}",
            get(routes::docs::versions::review_paragraph)
                .post(routes::docs::versions::restore_paragraph),
        )
        .route(
            "/api/v1/docs/documents/{id}/outline",
            get(routes::docs::document_outline),
        )
        .route(
            "/api/v1/docs/documents/{id}/notifications",
            get(routes::docs::notices),
        )
        .route(
            "/api/v1/docs/documents/{id}/notifications/{notice}/read",
            put(routes::docs::read_notice),
        )
        .route(
            "/api/v1/docs/search",
            post(routes::docs::search::search_documents),
        )
        .route("/api/v1/docs/home", get(routes::docs::docs_home))
        .route(
            "/api/v1/docs/getting-started",
            post(routes::docs::start_guide),
        )
        .route(
            "/api/v1/docs/documents/{id}/favorite",
            put(routes::docs::set_favorite),
        )
        .route(
            "/api/v1/docs/templates",
            get(routes::docs::document_templates),
        )
        .route(
            "/api/v1/docs/storage-folder",
            get(routes::docs::storage_folder).put(routes::docs::set_storage_folder),
        )
        .route(
            "/api/v1/docs/documents",
            post(routes::docs::create_document),
        )
        .route(
            "/api/v1/docs/documents/{id}/pages/{page}/row-access/{source}",
            get(routes::docs::row_access),
        )
        .route(
            "/api/v1/docs/documents/{id}/pages/{page}/assignees",
            post(routes::docs::assignees),
        )
        .route(
            "/api/v1/docs/documents/{id}/pages/{page}/column-access/{source}",
            get(routes::docs::column_access),
        )
        .route(
            "/api/v1/docs/documents/{id}/mention-targets",
            get(routes::docs::mention_targets),
        )
        .route(
            "/api/v1/docs/documents/{id}/attachments",
            post(routes::docs::upload_attachment).layer(DefaultBodyLimit::max(
                naru_core::application::docs::MAX_ATTACHMENT_BYTES + 65536,
            )),
        )
        .route(
            "/api/v1/docs/documents/{id}/attachments/{attachment}",
            get(routes::docs::download_attachment),
        )
        .route(
            "/api/v1/docs/documents/{id}/attachments/{attachment}/preview",
            get(routes::docs::preview_image),
        )
        .route(
            "/api/v1/docs/documents/{id}/attachments/{attachment}/preview/pdf",
            get(routes::docs::preview_pdf),
        )
        .route(
            "/api/v1/docs/documents/{id}/blocks",
            post(routes::docs::edit_block),
        )
        .route(
            "/api/v1/docs/documents/{id}/conflict-copies",
            post(routes::docs::conflict_copy),
        )
        .route(
            "/api/v1/docs/documents/{id}/changes",
            post(routes::docs::apply_change),
        )
        .route(
            "/api/v1/docs/documents/{id}/live",
            get(routes::docs::live_document)
                .layer(axum::Extension(routes::docs::presence::Rooms::default())),
        )
        // Drive
        .route("/api/v1/drive/items", get(list_drive_items))
        .route("/api/v1/drive/folders", post(create_folder))
        .route("/api/v1/drive/folders/{folderId}", patch(update_folder))
        .route(
            "/api/v1/drive/uploads/sessions",
            post(create_upload_session),
        )
        .route(
            "/api/v1/drive/uploads/sessions/{uploadId}/complete",
            post(complete_upload_session),
        )
        .route(
            "/api/v1/drive/uploads/sessions/{uploadId}",
            delete(abort_upload_session),
        )
        .route("/api/v1/drive/files/{fileId}/download", get(download_file))
        // Trash
        .route("/api/v1/drive/items/{itemId}", delete(trash_item))
        .route("/api/v1/drive/trash", get(list_trash))
        .route(
            "/api/v1/drive/trash/{itemId}/restore",
            post(restore_trash_item),
        )
        // Sharing & PublicLinks
        .route("/api/v1/drive/shared-with-me", get(list_shared_with_me))
        .route(
            "/api/v1/drive/files/{fileId}/share-recipient-lookup",
            post(lookup_share_recipient),
        )
        .route("/api/v1/drive/files/{fileId}/shares", get(list_file_shares))
        .route(
            "/api/v1/drive/files/{fileId}/shares/{memberId}",
            put(upsert_file_share).delete(delete_file_share),
        )
        .route(
            "/api/v1/drive/files/{fileId}/edit-content",
            get(get_edit_content),
        )
        .route(
            "/api/v1/drive/files/{fileId}/revisions",
            get(list_file_revisions).post(save_file_revision),
        )
        .route("/api/v1/drive/files/{fileId}/thumbnail", get(get_thumbnail))
        .route("/api/v1/drive/files/{fileId}/view", get(view_member_file))
        .route(
            "/api/v1/drive/files/{fileId}/link",
            get(get_file_public_link)
                .put(upsert_file_public_link)
                .delete(delete_file_public_link),
        )
        .route(
            "/api/v1/public/links/{linkKey}",
            get(get_public_link_metadata),
        )
        .route("/api/v1/public/links/{linkKey}/view", get(view_public_link))
        .route(
            "/api/v1/public/links/{linkKey}/download",
            get(download_public_link),
        )
        // Admin
        .route("/api/v1/admin/members", get(list_admin_members))
        .route(
            "/api/v1/admin/members/{memberId}/suspension",
            put(set_member_suspension),
        )
        .route("/api/v1/admin/services", get(list_admin_services))
        .route(
            "/api/v1/admin/services/{serviceId}/visibility",
            put(set_service_visibility),
        )
        .route("/api/v1/admin/open-sources", get(list_admin_open_sources))
        .route(
            "/api/v1/admin/open-sources/{serviceId}/visibility",
            put(set_open_source_visibility),
        )
        .route(
            "/api/v1/admin/categories",
            get(list_admin_categories).post(create_admin_category),
        )
        .route(
            "/api/v1/admin/categories/{categoryId}",
            patch(update_admin_category).delete(delete_admin_category),
        )
        .route(
            "/api/v1/admin/service-assignments",
            get(list_service_assignments),
        )
        .route(
            "/api/v1/admin/services/{serviceId}/category",
            put(assign_service_category),
        )
        .route("/api/v1/admin/audit-logs", get(list_admin_audit_logs))
        .merge(streaming_upload_routes);
    let router = if state.auth_service.as_ref().is_some_and(|a| a.is_private()) {
        router.route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            private_access,
        ))
    } else {
        router
    };
    router
        .with_state(state)
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid))
        // 경로 변수와 쿼리가 들어 있는 실제 URI는 기록하지 않는다.
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::extract::Request| {
                let route = req
                    .extensions()
                    .get::<axum::extract::MatchedPath>()
                    .map_or("unmatched", |path| path.as_str());
                tracing::debug_span!("request", method = %req.method(), route)
            }),
        )
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn livez_and_openapi_and_legal_respond_ok_with_request_id() {
        let app = build_router(AppState::default());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/livez")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().contains_key("x-request-id"));

        let ready_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/readyz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ready_resp.status(), StatusCode::SERVICE_UNAVAILABLE);

        let legal_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/legal/terms?lang=en")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(legal_resp.status(), StatusCode::OK);

        let spec_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/openapi.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spec_resp.status(), StatusCode::OK);
    }
}
