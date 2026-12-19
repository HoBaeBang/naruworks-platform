use std::sync::Arc;
#[path = "docs_presence.rs"]
pub mod presence;
#[path = "docs_public_reading.rs"]
pub mod reading;
#[path = "docs_reminders.rs"]
pub mod reminders;
#[path = "docs_access_requests.rs"]
pub mod requests;
#[path = "docs_search.rs"]
pub mod search;
#[path = "docs_suggestions.rs"]
pub mod suggestions;
#[path = "docs_threads.rs"]
pub mod threads;
#[path = "docs_versions.rs"]
pub mod versions;

use axum::Json;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use naru_core::application::docs::{
    DocsRepository, DocumentAccess, PageState, ParagraphChange, TextRange,
};
use naru_core::domain::auth::ActiveSessionContext;
use naru_core::domain::error::DomainError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{AuthenticatedSession, CsrfVerifiedSession, PollingSession, read_session};

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mark {
    start: i32,
    end: i32,
    kind: String,
    value: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pdf: bool,
    id: Uuid,
    name: String,
    mime: String,
    size: i64,
    sha256: String,
}

#[derive(Serialize, ToSchema)]
pub struct MediaInfo {
    mime: String,
    description: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    alt: String,
    caption: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    #[serde(skip_serializing_if = "Option::is_none")]
    synced: Option<SyncedSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    media: Option<MediaInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<ImageInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachment: Option<AttachmentInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cells: Option<Vec<Vec<String>>>,
    marks: Vec<Mark>,
    checked: bool,
    parent_id: Option<Uuid>,
    kind: String,
    block_id: Uuid,
    text: String,
    last_seq: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSource {
    id: Uuid,
    page_id: Option<Uuid>,
    editable: bool,
}

impl From<naru_core::application::docs::Paragraph> for Block {
    fn from(b: naru_core::application::docs::Paragraph) -> Self {
        Block {
            synced: b.synced.map(|(id, page_id, editable)| SyncedSource {
                id,
                page_id,
                editable,
            }),
            block_id: b.id,
            media: b.media.map(|m| MediaInfo {
                mime: m.mime,
                description: m.description,
            }),
            image: b.image.map(|i| ImageInfo {
                alt: i.alt,
                caption: i.caption,
            }),
            attachment: b.attachment.map(|a| AttachmentInfo {
                id: a.id,
                pdf: a.pdf,
                name: a.name,
                mime: a.mime,
                size: a.size,
                sha256: a.sha256,
            }),
            kind: b.kind,
            marks: b
                .marks
                .into_iter()
                .map(|m| Mark {
                    start: m.start,
                    end: m.end,
                    kind: m.kind,
                    value: m.value,
                })
                .collect(),
            language: b.language,
            cells: b.cells,
            checked: b.checked,
            parent_id: b.parent_id,
            text: b.text,
            last_seq: b.last_seq,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistoryTarget {
    seq: i64,
    block_id: Uuid,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WikiPage {
    id: Uuid,
    assignee: String,
    mine: bool,
    expires_on: Option<String>,
    remaining_ms: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct Wiki {
    assignments: Vec<WikiPage>,
    choices: Vec<AssigneeItem>,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PageStyle {
    /// none, book, leaf, star, flag, bulb
    icon: String,
    /// none, sea, forest, sunset
    cover: String,
    /// default, serif, mono
    font: String,
    /// normal, narrow, wide
    width: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(inline)]
    page_style: Option<PageStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wiki: Option<Wiki>,
    row_seq: i64,
    column_seq: i64,
    can_manage_pages: bool,
    /// 현재 페이지에서 보기 회원에게 별도로 허용한 댓글 권한
    can_comment: bool,
    /// 현재 페이지에서 보기 회원에게 별도로 허용한 제안 권한
    can_suggest: bool,
    #[schema(value_type = String)]
    page_state: PageState,
    inactive_pages: Vec<PageInfo>,
    pages: Vec<PageInfo>,
    undo: Option<HistoryTarget>,
    redo: Option<HistoryTarget>,
    full_snapshot: bool,
    document_id: Uuid,
    drive_file_id: Uuid,
    title: String,
    is_owner: bool,
    schema_version: i32,
    can_edit: bool,
    head_seq: i64,
    blocks: Vec<Block>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OptionInfo {
    id: Uuid,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionInput {
    id: Option<Uuid>,
    name: String,
    stage: Option<String>,
}

impl From<OptionInput> for naru_core::application::docs::OptionDraft {
    fn from(input: OptionInput) -> Self {
        Self {
            id: input.id,
            name: input.name,
            stage: input.stage,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ButtonInfo {
    pub field_id: Uuid,
    pub argument: String,
    pub paused: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VerificationInfo {
    pub actor: String,
    pub at: String,
    pub expires_on: String,
    pub cancelled: bool,
    pub expired: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<i64>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ButtonRunInfo {
    pub actor: String,
    pub at: String,
    pub execution_id: Uuid,
    pub field_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_row_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PropertyInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type=Option<ButtonInfo>)]
    button: Option<naru_core::application::docs::Button>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    can_rollup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expression: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    input_ids: Vec<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inverse_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inverse_name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    options: Vec<OptionInfo>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    read_only: bool,
    id: Uuid,
    kind: String,
    name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(untagged)]
pub enum PropertyInput {
    Text(String),
    Checked(bool),
    Options(Vec<Uuid>),
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowReactionInfo {
    pub kind: String,
    pub count: i64,
    pub mine: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowTemplateFieldInfo {
    pub property_id: Uuid,
    pub value: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunInfo {
    pub row_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_row_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_on: Option<String>,
    pub at: String,
    pub event_seq: i64,
    pub attempt_seq: i64,
    pub failure: Option<String>,
    pub retryable: bool,
    pub previous_definition: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomationInfo {
    pub id: Uuid,
    pub name: String,
    pub watch_id: Option<Uuid>,
    pub field_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_minute: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notify: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub template_changed: bool,
    pub argument: String,
    pub paused: bool,
    pub mine: bool,
    pub runs: Vec<AutomationRunInfo>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowRepeatInfo {
    pub frequency: String,
    pub day: i32,
    pub minute: i32,
    pub state: String,
    pub next_at: Option<String>,
    pub last_at: Option<String>,
    pub failure: Option<String>,
    pub mine: bool,
    pub refresh_ms: Option<i64>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowTemplateInfo {
    pub repeat: Option<RowRepeatInfo>,
    pub id: Uuid,
    pub name: String,
    pub title: String,
    pub body: String,
    pub fields: Vec<RowTemplateFieldInfo>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SprintInfo {
    pub id: Uuid,
    pub name: String,
    pub starts_on: String,
    pub ends_on: String,
    pub state: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskLinkInfo {
    pub related_id: Uuid,
    pub kind: String,
    pub date_by: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<AutomationInfo>)]
    automations: Vec<naru_core::application::docs::Automation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<RowTemplateInfo>)]
    row_templates: Vec<naru_core::application::docs::RowTemplate>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    my_task: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<SprintInfo>)]
    sprints: Vec<naru_core::application::docs::Sprint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sprint_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<TaskLinkInfo>)]
    task_links: Vec<naru_core::application::docs::TaskLink>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<RowReactionInfo>)]
    reactions: Vec<naru_core::application::docs::RowReaction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type=Vec<DatabaseView>)]
    views: Vec<naru_core::application::docs::DatabaseView>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[schema(value_type=std::collections::HashMap<String, VerificationInfo>)]
    verifications: std::collections::BTreeMap<Uuid, naru_core::application::docs::Verification>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[schema(value_type=std::collections::HashMap<String, Vec<ButtonRunInfo>>)]
    button_runs: std::collections::BTreeMap<Uuid, Vec<naru_core::application::docs::ButtonRun>>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[schema(value_type = std::collections::HashMap<String, AttachmentInfo>)]
    files: std::collections::BTreeMap<Uuid, naru_core::application::docs::Attachment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    linked_source_ids: Vec<Uuid>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    inline: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    columns_limited: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    rows_limited: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    row_read_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    shared_structure_editable: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    protected_branch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    structure_locked: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    properties: Vec<PropertyInfo>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[schema(value_type = std::collections::HashMap<String, PropertyInput>)]
    values: std::collections::BTreeMap<Uuid, naru_core::application::docs::PropertyValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title_property_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_id: Option<Uuid>,
    #[schema(value_type = String)]
    state: PageState,
    id: Uuid,
    parent_id: Option<Uuid>,
    position: i32,
    title: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditRange {
    /// UTF-16 시작 위치
    start: i32,
    /// UTF-16 끝 위치(제외)
    end: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotQuery {
    page_id: Option<Uuid>,
    after_seq: Option<i64>,
}

// 명시적인 null을 문단 전체 교체로 해석하지 않는다.
fn parse_range<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<EditRange>, D::Error> {
    EditRange::deserialize(d).map(Some)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    page_id: Option<Uuid>,
    change_id: Uuid,
    block_id: Uuid,
    base_seq: i64,
    /// 생략 시 문단 전체를 교체한다. 같은 시작과 끝은 삽입이다.
    #[serde(default, deserialize_with = "parse_range")]
    range: Option<EditRange>,
    text: String,
}

#[derive(Serialize, ToSchema)]
pub struct Approval {
    seq: i64,
}

fn access(document_id: Uuid, ctx: &ActiveSessionContext) -> DocumentAccess {
    DocumentAccess {
        page_id: None,
        document_id,
        member_id: ctx.member.id,
        session_id: ctx.session.id,
    }
}

fn repository(state: AppState, request_id: &str) -> Result<Arc<dyn DocsRepository>, ApiError> {
    state.docs_repo.ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("나루닥스 저장소가 설정되지 않았습니다.".into()),
            request_id,
        )
    })
}

#[derive(Deserialize)]
pub struct MentionQuery {
    #[serde(default)]
    q: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MentionItem {
    document_id: Uuid,
    title: String,
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}/mention-targets",tag="docs",
 params(("id"=Uuid,Path,description="편집 중인 문서 ID"),("q"=Option<String>,Query,description="제목 검색어")),
 responses((status=200,body=[MentionItem],description="연결할 수 있는 최근 문서 최대 12개"),(status=403,description="편집 권한 필요"),(status=404,description="열 수 없는 문서")))]
pub async fn mention_targets(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(id): Path<Uuid>,
    Query(query): Query<MentionQuery>,
) -> Result<Response, ApiError> {
    let items = repository(state, &session.request_id)?
        .mention_targets(access(id, &session.context), query.q.trim())
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    let result: Vec<_> = items
        .into_iter()
        .map(|t| MentionItem {
            document_id: t.document_id,
            title: t.title,
        })
        .collect();
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(result)).into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssigneeQuery {
    row_id: Uuid,
    property_id: Uuid,
    name: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AssigneeItem {
    label: String,
    choice: String,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/pages/{page}/assignees",tag="docs",
    params(("id"=Uuid,Path),("page"=Uuid,Path)),request_body=AssigneeQuery,
    responses((status=200,body=[AssigneeItem],description="해당 셀에서 지정 가능한 본인 또는 표시 이름 일치 후보"),
        (status=403,description="편집 권한 필요"),(status=422,description="잘못된 대상 또는 검색어")))]
pub async fn assignees(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, page)): Path<(Uuid, Uuid)>,
    input: Result<Json<AssigneeQuery>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(query) = input.map_err(|error| ApiError {
        status: error.status(),
        code: "INVALID_ASSIGNEE",
        message: "담당자 요청 형식을 확인해 주세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let candidates = repository(state, &session.request_id)?
        .assignees(
            DocumentAccess {
                page_id: Some(page),
                ..access(id, &session.context)
            },
            query.row_id,
            query.property_id,
            query.name.as_deref(),
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    let items: Vec<_> = candidates
        .into_iter()
        .map(|c| AssigneeItem {
            label: c.label,
            choice: c.choice,
        })
        .collect();
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(items)).into_response())
}

#[derive(Serialize, ToSchema)]
pub struct ColumnMemberInfo {
    id: Uuid,
    name: String,
    role: String,
    limits: std::collections::BTreeMap<Uuid, String>,
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}/pages/{page}/column-access/{source}", tag="docs",
    params(("id"=Uuid,Path),("page"=Uuid,Path),("source"=Uuid,Path)),
    responses((status=200,body=[ColumnMemberInfo],description="현재 공유 회원과 원본의 열 제한"),
              (status=403,description="문서 소유자만 조회 가능")))]
pub async fn column_access(
    State(state): State<AppState>,
    Path((id, page, source)): Path<(Uuid, Uuid, Uuid)>,
    request: Request,
) -> Result<Response, ApiError> {
    access_members(state, (id, page, source), request, false).await
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}/pages/{page}/row-access/{source}", tag="docs",
    params(("id"=Uuid,Path),("page"=Uuid,Path),("source"=Uuid,Path)),
    responses((status=200,body=[ColumnMemberInfo],description="현재 공유 회원과 원본의 행 제한"),
              (status=403,description="문서 소유자만 조회 가능")))]
pub async fn row_access(
    State(state): State<AppState>,
    Path((id, page, source)): Path<(Uuid, Uuid, Uuid)>,
    request: Request,
) -> Result<Response, ApiError> {
    access_members(state, (id, page, source), request, true).await
}
async fn access_members(
    state: AppState,
    (id, page, source): (Uuid, Uuid, Uuid),
    request: Request,
    rows: bool,
) -> Result<Response, ApiError> {
    let (context, request_id) = read_session(&state, request, false).await?;
    let members = repository(state, &request_id)?
        .access_members(
            DocumentAccess {
                page_id: Some(page),
                ..access(id, &context)
            },
            source,
            rows,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, request_id))?;
    let body: Vec<_> = members
        .into_iter()
        .map(|m| ColumnMemberInfo {
            id: m.id,
            name: m.name,
            role: m.role,
            limits: m.limits,
        })
        .collect();
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Readership {
    eligible: i64,
    last_24_hours: i64,
    last_7_days: i64,
    last_30_days: i64,
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}/readership", tag="docs",
    params(("id" = Uuid, Path, description = "문서 ID")),
    responses((status=200, body=Readership, description="지금 열 수 있는 공유 회원 수와 최근 24시간·7일·30일에 연 고유 회원 수. 소유자 제외"),
              (status=401, description="로그인 필요"), (status=403, description="회원 권한 부족"),
              (status=404, description="열 수 없는 문서 또는 소유자 아님")))]
pub async fn document_readership(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let counts = repository(state, &session.request_id)?
        .readership(access(id, &session.context))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Readership {
            eligible: counts.eligible,
            last_24_hours: counts.last_24_hours,
            last_7_days: counts.last_7_days,
            last_30_days: counts.last_30_days,
        }),
    )
        .into_response())
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}", tag="docs",
    params(("id" = Uuid, Path, description = "문서 ID"),
           ("pageId" = Option<Uuid>, Query, description = "생략 시 루트"),
           ("afterSeq" = Option<i64>, Query, description = "이 순번 이후의 문단 변경을 조회하며 구조 변경 시 전체 목록을 반환")),
    responses((status=409, description="잘못된 기준 순번"),(status=200, body=Snapshot, description="문단과 마지막 승인 순번"),
              (status=404, description="열 수 없는 문서")))]
pub async fn get_document(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<SnapshotQuery>,
    request: Request,
) -> Result<Response, ApiError> {
    // 최초 열기만 활동으로 기록한다. 변경 조회는 상대방의 편집이나 재연결로도 발생한다.
    let (context, request_id) = read_session(&state, request, query.after_seq.is_some()).await?;
    let doc = repository(state, &request_id)?
        .snapshot(
            DocumentAccess {
                page_id: query.page_id,
                ..access(id, &context)
            },
            query.after_seq,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, request_id))?;
    let active = doc.page_state == PageState::Active
        && !query
            .page_id
            .is_some_and(|id| doc.head.rows.read_only.contains(&id));
    let page_info = |p: naru_core::application::docs::Page| PageInfo {
        my_task: p.my_task,
        automations: p.automations,
        row_templates: p.row_templates,
        sprints: p.sprints,
        sprint_id: p.sprint_id,
        task_links: p.task_links,
        reactions: p.reactions,
        views: p.views,
        verifications: p.verifications,
        button_runs: p.button_runs,
        files: p.files,
        linked_source_ids: p.linked_source_ids,
        inline: p.inline,
        shared_structure_editable: p.shared_structure_editable,
        rows_limited: p.rows_limited,
        row_read_only: p.row_read_only,
        columns_limited: p.columns_limited,
        protected_branch: doc.head.can_edit && !doc.head.is_owner && p.protected_branch,
        structure_locked: p.structure_locked,
        properties: p
            .properties
            .into_iter()
            .map(|prop| PropertyInfo {
                options: prop
                    .options
                    .into_iter()
                    .map(|o| OptionInfo {
                        id: o.id,
                        name: o.name,
                        stage: o.stage,
                    })
                    .collect(),
                button: prop.button,
                can_rollup: prop.can_rollup,
                expression: prop.expression,
                input_ids: prop.input_ids,
                target_id: prop.target_id,
                inverse_id: prop.inverse_id,
                inverse_name: prop.inverse_name,
                read_only: prop.read_only,
                id: prop.id,
                kind: prop.kind,
                name: prop.name,
            })
            .collect(),
        values: p.values,
        source_id: p.source_id,
        title_property_id: p.title_property_id,
        row_id: p.row_id,
        id: p.id,
        parent_id: p.parent_id,
        position: p.position,
        title: p.title,
        state: p.state,
    };
    let snapshot = Snapshot {
        page_style: doc.page_style.map(|s| PageStyle {
            icon: s.icon,
            cover: s.cover,
            font: s.font,
            width: s.width,
        }),
        wiki: doc.wiki.map(|wiki| Wiki {
            assignments: wiki
                .assignments
                .into_iter()
                .map(|p| WikiPage {
                    id: p.id,
                    assignee: p.assignee,
                    mine: p.mine,
                    expires_on: p.expires_on,
                    remaining_ms: p.remaining_ms,
                })
                .collect(),
            choices: wiki
                .choices
                .into_iter()
                .map(|a| AssigneeItem {
                    label: a.label,
                    choice: a.choice,
                })
                .collect(),
        }),
        can_manage_pages: doc.head.can_edit,
        page_state: doc.page_state,
        inactive_pages: doc.inactive_pages.into_iter().map(page_info).collect(),
        pages: doc.pages.into_iter().map(page_info).collect(),
        undo: doc.undo.map(|t| HistoryTarget {
            seq: t.seq,
            block_id: t.block_id,
        }),
        redo: doc.redo.map(|t| HistoryTarget {
            seq: t.seq,
            block_id: t.block_id,
        }),
        full_snapshot: doc.full_snapshot,
        document_id: id,
        drive_file_id: doc.file_id,
        title: doc.title,
        is_owner: doc.head.is_owner,
        schema_version: 1,
        row_seq: doc.head.rows.seq,
        can_edit: doc.head.can_edit && active,
        can_comment: active && doc.head.review.comment,
        can_suggest: active && doc.head.review.suggestion,
        column_seq: doc.head.column_seq,
        head_seq: doc.head.head_seq,
        blocks: doc.blocks.into_iter().map(Block::from).collect(),
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(snapshot)).into_response())
}

impl Change {
    fn paragraph(self) -> ParagraphChange {
        ParagraphChange {
            change_id: self.change_id,
            block_id: self.block_id,
            base_seq: self.base_seq,
            text: self.text,
            range: self.range.map(|r| TextRange {
                start: r.start,
                end: r.end,
            }),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConflictRequest {
    change: Change,
    base_text: String,
    /// 원래 저장 요청 이후 같은 문단에 입력한 최종 초안.
    draft: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConflictCopy {
    document_id: Uuid,
    title: String,
}

#[utoipa::path(post, path="/api/v1/docs/documents/{id}/conflict-copies", tag="docs",
    params(("id" = Uuid, Path, description = "원본 문서 ID")), request_body=ConflictRequest,
    responses((status=200, body=ConflictCopy, description="겹친 미승인 문단의 사본 또는 동일 요청의 기존 사본"),
              (status=403,description="편집 권한 또는 CSRF 확인 실패"),
              (status=404,description="열 수 없는 문서"),
              (status=409,description="병합 불가를 입증할 수 없거나 이미 승인된 변경"),
              (status=422,description="문단 또는 순번 형식 오류")))]
pub async fn conflict_copy(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(request): Json<ConflictRequest>,
) -> Result<Json<ConflictCopy>, ApiError> {
    let (document_id, title) = repository(state, &session.request_id)?
        .conflict_copy(
            DocumentAccess {
                page_id: request.change.page_id,
                ..access(id, &session.context)
            },
            request.change.paragraph(),
            request.base_text,
            request.draft,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(ConflictCopy { document_id, title }))
}

#[utoipa::path(post, path="/api/v1/docs/documents/{id}/changes", tag="docs",
    params(("id" = Uuid, Path, description = "문서 ID")), request_body=Change,
    responses((status=200, body=Approval, description="저장된 변경의 최초 승인 순번"),
              (status=403,description="편집 권한 또는 CSRF 확인 실패"),
              (status=404,description="열 수 없는 문서"),
              (status=409,description="기준 순번 충돌 또는 변경 ID 재사용"),
              (status=422,description="문단 또는 순번 형식 오류")))]
pub async fn apply_change(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(change): Json<Change>,
) -> Result<Json<Approval>, ApiError> {
    let seq = repository(state, &session.request_id)?
        .apply(
            DocumentAccess {
                page_id: change.page_id,
                ..access(id, &session.context)
            },
            change.paragraph(),
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(Approval { seq }))
}

#[utoipa::path(get, path="/api/v1/docs/documents/{id}/live", tag="docs",
    params(("id" = Uuid, Path, description = "문서 ID")),
    responses((status=101,description="기존 headSeq 변경 알림 유지. 연결당 LiveJoin 한 번으로 현재 페이지의 LivePresence를 별도 수신. 루트 pageId는 null. cursors=true로 참여 시 현재 승인 본문의 LiveJoin.cursor를 전송하고 LiveCursors를 별도 수신한다. 1KiB, 초당 8회 이내. 잘못된 메시지·세션 종료·접근 회수 시 연결 종료"),
              (status=401,description="로그인 필요"),
              (status=403,description="허용되지 않은 출처"),(status=404,description="열 수 없는 문서")))]
pub async fn live_document(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    axum::Extension(rooms): axum::Extension<presence::Rooms>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let scheme = if state.cookie_secure { "https" } else { "http" };
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    let origin = headers.get(header::ORIGIN).and_then(|h| h.to_str().ok());
    if host.is_empty() || origin != Some(format!("{scheme}://{host}").as_str()) {
        return Err(ApiError::from_domain(
            DomainError::Forbidden {
                code: "ORIGIN_REJECTED",
                message: "허용되지 않은 접속 출처입니다.".into(),
            },
            session.request_id,
        ));
    }
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let (initial, _) = repo
        .live_head(access, &[])
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(ws
        .max_frame_size(1024)
        .max_message_size(1024)
        .on_upgrade(move |socket| {
            presence::subscribe(socket, repo, access, initial.can_edit, rooms)
        }))
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderChoice {
    folder_id: Option<Uuid>,
    name: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectFolder {
    folder_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewDocument {
    title: String,
    /// 내장 템플릿 식별자. 생략하면 빈 문서로 시작한다.
    #[schema(nullable = false)]
    #[serde(default, deserialize_with = "template_id")]
    template_id: Option<String>,
    folder_id: Option<Uuid>,
}

fn template_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Serialize, ToSchema)]
pub struct DocumentTemplate {
    id: &'static str,
    language: &'static str,
    title: &'static str,
    description: &'static str,
    blocks: Vec<Block>,
}

#[utoipa::path(get,path="/api/v1/docs/templates",tag="docs",responses(
    (status=200,body=[DocumentTemplate],description="내장 문서 템플릿과 읽기 전용 미리보기"),
    (status=404,description="나루닥스를 사용할 수 없음")))]
pub async fn document_templates(
    State(state): State<AppState>,
    session: AuthenticatedSession,
) -> Result<Response, ApiError> {
    let templates = repository(state, &session.request_id)?
        .templates(&session.context.session)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    let items: Vec<_> = templates
        .into_iter()
        .map(|t| DocumentTemplate {
            id: t.id,
            language: t.language.as_str(),
            title: t.title,
            description: t.description,
            blocks: t.blocks.into_iter().map(Block::from).collect(),
        })
        .collect();
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(items)).into_response())
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedDocument {
    document_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameDocument {
    title: String,
    expected_title: String,
}

#[derive(Serialize, ToSchema)]
pub struct DocumentTitle {
    title: String,
}

#[utoipa::path(get,path="/api/v1/docs/storage-folder",tag="docs",responses((status=200,body=FolderChoice,description="등록된 활성 폴더. 없으면 null")))]
pub async fn storage_folder(
    State(state): State<AppState>,
    session: AuthenticatedSession,
) -> Result<Response, ApiError> {
    let folder = repository(state, &session.request_id)?
        .storage(&session.context.session)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(FolderChoice {
            folder_id: folder.as_ref().map(|f| f.id),
            name: folder.map(|f| f.name),
        }),
    )
        .into_response())
}

#[utoipa::path(put,path="/api/v1/docs/storage-folder",tag="docs",request_body=SelectFolder,responses((status=200,body=FolderChoice,description="새 문서의 기본 위치"),(status=404,description="사용할 수 없는 폴더")))]
pub async fn set_storage_folder(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<SelectFolder>,
) -> Result<Json<FolderChoice>, ApiError> {
    let folder = repository(state, &session.request_id)?
        .set_storage(&session.context.session, req.folder_id)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(FolderChoice {
        folder_id: Some(folder.id),
        name: Some(folder.name),
    }))
}

#[utoipa::path(post,path="/api/v1/docs/documents",tag="docs",request_body=NewDocument,responses((status=201,body=CreatedDocument,description="빈 문서 또는 내장 템플릿 사본과 드라이브 항목 생성"),(status=422,description="유효하지 않은 문서 템플릿"),(status=404,description="사용할 수 없는 폴더")))]
pub async fn create_document(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<NewDocument>,
) -> Result<(axum::http::StatusCode, Json<CreatedDocument>), ApiError> {
    let document_id = repository(state, &session.request_id)?
        .create(
            &session.context.session,
            req.folder_id,
            &req.title,
            req.template_id.as_deref(),
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(CreatedDocument { document_id }),
    ))
}

#[utoipa::path(patch,path="/api/v1/docs/documents/{id}",tag="docs",params(("id"=Uuid,Path,description="문서 ID")),request_body=RenameDocument,responses((status=200,body=DocumentTitle,description="소유자 제목 변경"),(status=409,description="이름 중복 또는 기존 제목 불일치")))]
pub async fn rename_document(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(req): Json<RenameDocument>,
) -> Result<Json<DocumentTitle>, ApiError> {
    let title = repository(state, &session.request_id)?
        .rename(
            access(id, &session.context),
            &req.expected_title,
            &req.title,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(DocumentTitle { title }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatRange {
    block_id: Uuid,
    start: i32,
    end: i32,
}

#[derive(ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewRule {
    pub color: Option<String>,
    pub property_id: Uuid,
    pub operator: String,
    pub value: String,
}

#[derive(ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewWidget {
    pub kind: String,
    /// 이 보기의 집계 순번이다. 참조가 삭제된 경우 응답에서 생략한다.
    #[schema(required = false)]
    pub aggregate: Option<usize>,
}

#[derive(ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewSettings {
    /// table, list, gallery, board, calendar, timeline, map, feed, bar, line, donut, number 또는 dashboard.
    /// board에는 상태·단일 선택 속성이 필요하며, 차트 네 종류는 첫 집계를 지표로 사용한다.
    pub kind: String,
    pub name: String,
    pub search: String,
    pub match_any: bool,
    pub filters: Vec<ViewRule>,
    pub sorts: Vec<ViewRule>,
    pub group_by: Option<Uuid>,
    /// calendar와 timeline에서만 날짜·기간 속성 ID를 지정한다.
    pub date_by: Option<Uuid>,
    /// map에서만 위치·장소 속성 ID를 지정한다.
    pub location_by: Option<Uuid>,
    #[schema(required = false)]
    pub aggregates: Vec<ViewRule>,
    #[schema(required = false)]
    pub widgets: Vec<ViewWidget>,
    #[schema(required = false)]
    pub colors: Vec<ViewRule>,
}

#[derive(ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseView {
    pub id: Uuid,
    pub shared: bool,
    /// 선택한 차트 지표가 삭제된 경우 다시 지정해야 한다.
    #[schema(required = false)]
    pub missing_metric: bool,
    pub settings: ViewSettings,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum DatabaseCommand {
    SaveAutomation {
        #[serde(rename = "ruleId")]
        rule_id: Option<Uuid>,
        name: String,
        #[serde(rename = "watchId")]
        watch_id: Option<Uuid>,
        #[serde(rename = "fieldId")]
        field_id: Option<Uuid>,
        #[serde(rename = "templateId")]
        template_id: Option<Uuid>,
        #[serde(rename = "dueMinute")]
        due_minute: Option<i32>,
        notify: Option<String>,
        #[serde(rename = "assigneeId")]
        assignee_id: Option<Uuid>,
        #[serde(default)]
        argument: String,
    },
    ChangeAutomation {
        #[serde(rename = "ruleId")]
        rule_id: Uuid,
        transition: String,
        #[serde(rename = "attemptSeq")]
        attempt_seq: Option<i64>,
    },
    SetRowRepeat {
        #[serde(rename = "templateId")]
        template_id: Uuid,
        frequency: String,
        day: i32,
        minute: i32,
    },
    ChangeRowRepeat {
        #[serde(rename = "templateId")]
        template_id: Uuid,
        transition: String,
    },
    SaveRowTemplate {
        #[serde(rename = "templateId")]
        template_id: Option<Uuid>,
        name: String,
        title: String,
        body: String,
        #[schema(value_type=Vec<RowTemplateFieldInfo>)]
        fields: Vec<naru_core::application::docs::RowTemplateField>,
    },
    DeleteRowTemplate {
        #[serde(rename = "templateId")]
        template_id: Uuid,
    },
    ApplyRowTemplate {
        #[serde(rename = "templateId")]
        template_id: Uuid,
        #[serde(rename = "pageId")]
        page_id: Uuid,
    },
    SaveSprint {
        #[serde(rename = "sprintId")]
        sprint_id: Option<Uuid>,
        name: String,
        #[serde(rename = "startsOn")]
        starts_on: String,
        #[serde(rename = "endsOn")]
        ends_on: String,
    },
    ChangeSprint {
        #[serde(rename = "sprintId")]
        sprint_id: Uuid,
        transition: String,
    },
    AssignSprint {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "sprintId")]
        sprint_id: Option<Uuid>,
    },
    SetTaskLink {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "relatedId")]
        related_id: Uuid,
        kind: String,
        #[serde(rename = "dateBy")]
        date_by: Option<Uuid>,
        active: bool,
    },
    SetReaction {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        /// like, heart 또는 celebrate.
        kind: String,
        active: bool,
    },
    SaveView {
        #[serde(rename = "viewId")]
        view_id: Option<Uuid>,
        shared: bool,
        #[schema(value_type=ViewSettings)]
        settings: Box<naru_core::application::docs::ViewSettings>,
    },
    DeleteView {
        #[serde(rename = "viewId")]
        view_id: Uuid,
        shared: bool,
        confirm: bool,
    },
    SetRowAccess {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "memberId")]
        member_id: Uuid,
        mode: String,
    },
    SetColumnAccess {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        #[serde(rename = "memberId")]
        member_id: Uuid,
        mode: String,
    },
    SetSharedStructure {
        editable: bool,
    },
    LinkSource {
        #[serde(rename = "targetId")]
        target_id: Uuid,
    },
    MoveSource {
        #[serde(rename = "targetId")]
        target_id: Uuid,
        #[serde(rename = "destinationId")]
        destination_id: Uuid,
    },
    UnlinkSource {
        #[serde(rename = "targetId")]
        target_id: Uuid,
    },
    SetInline {
        inline: bool,
    },
    SetStructureLock {
        locked: bool,
    },
    SaveButton {
        #[serde(rename = "propertyId")]
        property_id: Option<Uuid>,
        name: String,
        #[serde(rename = "fieldId")]
        field_id: Uuid,
        argument: String,
        paused: bool,
    },
    VerifyRow {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        #[serde(rename = "expiresOn")]
        expires_on: String,
    },
    CancelVerification {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "propertyId")]
        property_id: Uuid,
    },
    RunButton {
        #[serde(rename = "rowId")]
        row_id: Uuid,
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        confirm: bool,
    },
    SaveCalculation {
        #[serde(rename = "propertyId")]
        property_id: Option<Uuid>,
        kind: String,
        name: String,
        expression: String,
        #[serde(rename = "inputIds")]
        input_ids: Vec<Uuid>,
    },
    DeleteCalculation {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        confirm: bool,
    },
    CreateRelation {
        #[serde(rename = "targetId")]
        target_id: Uuid,
        name: String,
        #[serde(rename = "inverseName")]
        inverse_name: String,
    },
    EditRelation {
        #[serde(rename = "targetId")]
        target_id: Uuid,
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        name: String,
        #[serde(rename = "inverseName")]
        inverse_name: String,
    },
    DeleteRelation {
        #[serde(rename = "targetId")]
        target_id: Uuid,
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        confirm: bool,
    },
    ChangeRelations {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        #[serde(rename = "rowId")]
        row_id: Uuid,
        add: Vec<Uuid>,
        remove: Vec<Uuid>,
    },
    CreateProperty {
        kind: String,
        name: String,
        options: Option<Vec<OptionInput>>,
    },
    RenameProperty {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        name: String,
        options: Option<Vec<OptionInput>>,
    },
    MoveProperty {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        position: i32,
    },
    DeleteProperty {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        confirm: bool,
    },
    SetValue {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        #[serde(rename = "rowId")]
        row_id: Uuid,
        value: PropertyInput,
    },
    ClearValue {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
        #[serde(rename = "rowId")]
        row_id: Uuid,
    },
}

impl From<DatabaseCommand> for naru_core::application::docs::DatabaseChange {
    fn from(command: DatabaseCommand) -> Self {
        match command {
            DatabaseCommand::SaveAutomation {
                rule_id,
                name,
                watch_id,
                field_id,
                template_id,
                due_minute,
                notify,
                assignee_id,
                argument,
            } => Self::SaveAutomation {
                rule_id,
                name,
                watch_id,
                field_id,
                template_id,
                due_minute,
                notify,
                assignee_id,
                argument,
            },
            DatabaseCommand::ChangeAutomation {
                rule_id,
                transition,
                attempt_seq,
            } => Self::ChangeAutomation {
                rule_id,
                transition,
                attempt_seq,
            },
            DatabaseCommand::SetRowRepeat {
                template_id,
                frequency,
                day,
                minute,
            } => Self::SetRowRepeat {
                template_id,
                frequency,
                day,
                minute,
            },
            DatabaseCommand::ChangeRowRepeat {
                template_id,
                transition,
            } => Self::ChangeRowRepeat {
                template_id,
                transition,
            },
            DatabaseCommand::SaveRowTemplate {
                template_id,
                name,
                title,
                body,
                fields,
            } => Self::SaveRowTemplate {
                template_id,
                name,
                title,
                body,
                fields,
            },
            DatabaseCommand::DeleteRowTemplate { template_id } => {
                Self::DeleteRowTemplate { template_id }
            }
            DatabaseCommand::ApplyRowTemplate {
                template_id,
                page_id,
            } => Self::ApplyRowTemplate {
                template_id,
                page_id,
            },
            DatabaseCommand::SaveSprint {
                sprint_id,
                name,
                starts_on,
                ends_on,
            } => Self::SaveSprint {
                sprint_id,
                name,
                starts_on,
                ends_on,
            },
            DatabaseCommand::ChangeSprint {
                sprint_id,
                transition,
            } => Self::ChangeSprint {
                sprint_id,
                transition,
            },
            DatabaseCommand::AssignSprint { row_id, sprint_id } => {
                Self::AssignSprint { row_id, sprint_id }
            }
            DatabaseCommand::SetTaskLink {
                row_id,
                related_id,
                kind,
                date_by,
                active,
            } => Self::SetTaskLink {
                row_id,
                related_id,
                kind,
                date_by,
                active,
            },
            DatabaseCommand::SetReaction {
                row_id,
                kind,
                active,
            } => Self::SetReaction {
                row_id,
                kind,
                active,
            },
            DatabaseCommand::SaveView {
                view_id,
                shared,
                settings,
            } => Self::SaveView {
                view_id,
                shared,
                settings: *settings,
            },
            DatabaseCommand::DeleteView {
                view_id,
                shared,
                confirm,
            } => Self::DeleteView {
                view_id,
                shared,
                confirm,
            },
            DatabaseCommand::SetRowAccess {
                row_id,
                member_id,
                mode,
            } => Self::SetRowAccess {
                row_id,
                member_id,
                mode,
            },
            DatabaseCommand::SetColumnAccess {
                property_id,
                member_id,
                mode,
            } => Self::SetColumnAccess {
                property_id,
                member_id,
                mode,
            },
            DatabaseCommand::SetSharedStructure { editable } => {
                Self::SetSharedStructure { editable }
            }
            DatabaseCommand::LinkSource { target_id } => Self::LinkSource { target_id },
            DatabaseCommand::MoveSource {
                target_id,
                destination_id,
            } => Self::MoveSource {
                target_id,
                destination_id,
            },
            DatabaseCommand::UnlinkSource { target_id } => Self::UnlinkSource { target_id },
            DatabaseCommand::SetInline { inline } => Self::SetInline { inline },
            DatabaseCommand::SetStructureLock { locked } => Self::SetStructureLock { locked },
            DatabaseCommand::SaveButton {
                property_id,
                name,
                field_id,
                argument,
                paused,
            } => Self::SaveButton {
                property_id,
                name,
                field_id,
                argument,
                paused,
            },
            DatabaseCommand::VerifyRow {
                row_id,
                property_id,
                expires_on,
            } => Self::VerifyRow {
                row_id,
                property_id,
                expires_on,
            },
            DatabaseCommand::CancelVerification {
                row_id,
                property_id,
            } => Self::CancelVerification {
                row_id,
                property_id,
            },
            DatabaseCommand::RunButton {
                row_id,
                property_id,
                confirm,
            } => Self::RunButton {
                row_id,
                property_id,
                confirm,
            },
            DatabaseCommand::SaveCalculation {
                property_id,
                kind,
                name,
                expression,
                input_ids,
            } => Self::SaveCalculation {
                property_id,
                kind,
                name,
                expression,
                input_ids,
            },
            DatabaseCommand::DeleteCalculation {
                property_id,
                confirm,
            } => Self::DeleteCalculation {
                property_id,
                confirm,
            },
            DatabaseCommand::CreateRelation {
                target_id,
                name,
                inverse_name,
            } => Self::CreateRelation {
                target_id,
                name,
                inverse_name,
            },
            DatabaseCommand::EditRelation {
                target_id,
                property_id,
                name,
                inverse_name,
            } => Self::EditRelation {
                target_id,
                property_id,
                name,
                inverse_name,
            },
            DatabaseCommand::DeleteRelation {
                target_id,
                property_id,
                confirm,
            } => Self::DeleteRelation {
                target_id,
                property_id,
                confirm,
            },
            DatabaseCommand::ChangeRelations {
                property_id,
                row_id,
                add,
                remove,
            } => Self::ChangeRelations {
                property_id,
                row_id,
                add,
                remove,
            },
            DatabaseCommand::CreateProperty {
                kind,
                name,
                options,
            } => Self::CreateProperty {
                kind,
                name,
                options: options.map(|list| list.into_iter().map(Into::into).collect()),
            },
            DatabaseCommand::RenameProperty {
                property_id,
                name,
                options,
            } => Self::RenameProperty {
                property_id,
                name,
                options: options.map(|list| list.into_iter().map(Into::into).collect()),
            },
            DatabaseCommand::MoveProperty {
                property_id,
                position,
            } => Self::MoveProperty {
                property_id,
                position,
            },
            DatabaseCommand::DeleteProperty {
                property_id,
                confirm,
            } => Self::DeleteProperty {
                property_id,
                confirm,
            },
            DatabaseCommand::SetValue {
                property_id,
                row_id,
                value,
            } => Self::SetValue {
                property_id,
                row_id,
                value: match value {
                    PropertyInput::Options(ids) => {
                        naru_core::application::docs::PropertyValue::Options(ids)
                    }
                    PropertyInput::Text(text) => {
                        naru_core::application::docs::PropertyValue::Text(text)
                    }
                    PropertyInput::Checked(checked) => {
                        naru_core::application::docs::PropertyValue::Checked(checked)
                    }
                },
            },
            DatabaseCommand::ClearValue {
                property_id,
                row_id,
            } => Self::ClearValue {
                property_id,
                row_id,
            },
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum BlockCommand {
    LinkSynced {
        source: Uuid,
    },
    DetachSynced {
        source: Uuid,
    },
    EditSynced {
        source: Uuid,
        start: i32,
        end: i32,
        text: String,
    },
    WrapColumns,
    WrapTabs,
    AddPanel {
        name: String,
    },
    RenamePanel {
        name: String,
    },
    RemovePanel,
    UnwrapLayout,
    AfterLayout,
    MoveIntoPanel {
        panel: Uuid,
    },
    Database {
        #[serde(default)]
        linked: bool,
        #[serde(default)]
        inline: bool,
        #[serde(rename = "sourceId")]
        source_id: Uuid,
        change: DatabaseCommand,
    },
    CreateDatabase {
        #[serde(default)]
        inline: bool,
        id: Uuid,
        title: String,
    },
    CreateRow {
        #[serde(default)]
        linked: bool,
        #[serde(default)]
        inline: bool,
        id: Uuid,
        title: String,
        #[serde(rename = "sourceId")]
        source_id: Uuid,
    },
    CreatePage {
        id: Uuid,
        title: String,
    },
    SetPageStyle {
        #[schema(inline)]
        style: PageStyle,
    },
    SetWiki {
        enabled: bool,
    },
    AssignWiki {
        choice: Option<String>,
    },
    VerifyWiki {
        #[serde(rename = "expiresOn")]
        expires_on: String,
    },
    CancelWikiVerification,
    SetPageState {
        id: Uuid,
        #[schema(value_type = String)]
        state: PageState,
    },
    DuplicatePage {
        id: Uuid,
        title: String,
        #[serde(rename = "includeData")]
        include_data: Option<bool>,
    },
    RenamePage {
        title: String,
    },
    MovePage {
        #[serde(rename = "parentId")]
        parent_id: Option<Uuid>,
        position: i32,
    },
    Replace {
        query: String,
        replacement: String,
        all: bool,
        start: Option<i32>,
        cell: Option<[usize; 2]>,
        #[serde(default)]
        sources: bool,
    },
    SetBookmark {
        title: String,
        url: String,
    },
    SetSource {
        kind: String,
        language: Option<String>,
        text: String,
    },
    SetMediaDescription {
        description: String,
    },
    SetImage {
        alt: String,
        caption: String,
    },
    SetTable {
        cells: Vec<Vec<String>>,
    },
    Mention {
        start: i32,
        end: i32,
        kind: String,
        value: String,
        label: String,
    },
    Paste {
        start: i32,
        end: i32,
        text: String,
        marks: Vec<Mark>,
    },
    Markdown {
        marker: String,
        start: i32,
        end: i32,
    },
    FormatRanges {
        ranges: Vec<FormatRange>,
        kind: String,
        value: Option<String>,
        remove: bool,
    },
    Format {
        start: i32,
        end: i32,
        kind: String,
        value: Option<String>,
        remove: bool,
    },
    SetChecked {
        checked: bool,
    },
    Undo {
        #[serde(rename = "targetSeq")]
        target_seq: i64,
    },
    Redo {
        #[serde(rename = "targetSeq")]
        target_seq: i64,
    },
    Indent,
    Outdent,
    Add,
    Duplicate,
    Split {
        offset: i32,
    },
    Move {
        position: i32,
    },
    Delete,
    Convert {
        kind: String,
    },
    /// 첫 블록 ID를 포함해 현재 문서 순서로 나열한 선택 목록
    Batch {
        ids: Vec<Uuid>,
        command: BatchCommand,
    },
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum BatchCommand {
    Up,
    Down,
    Duplicate,
    Delete,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditBlock {
    page_id: Option<Uuid>,
    change_id: Uuid,
    block_id: Uuid,
    base_seq: i64,
    operation: BlockCommand,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditedBlock {
    seq: i64,
    created_block_id: Option<Uuid>,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/blocks",tag="docs",
 params(("id"=Uuid,Path,description="문서 ID")),request_body=EditBlock,
 responses((status=200,body=EditedBlock,description="승인 순번과 생성된 블록 ID"),
 (status=403,description="편집 권한 또는 CSRF 확인 실패"),(status=404,description="열 수 없는 문서"),
 (status=409,description="기준 순번 충돌 또는 변경 ID 재사용"),(status=422,description="잘못된 위치·종류·선택 목록 또는 전체 블록 삭제")))]
pub async fn edit_block(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    input: Result<Json<EditBlock>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<EditedBlock>, ApiError> {
    use naru_core::application::docs::{BatchAction, BlockChange, BlockOperation};
    // 역직렬화 실패에도 필드명이나 입력한 값을 응답에 포함하지 않는다.
    let Json(req) = input.map_err(|error| ApiError {
        status: error.status(),
        code: "INVALID_BLOCK",
        message: "변경 요청 형식을 확인해 주세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let operation = match req.operation {
        BlockCommand::Database {
            linked,
            source_id,
            change,
            inline,
        } => BlockOperation::Database {
            linked,
            inline,
            source_id,
            change: change.into(),
        },
        BlockCommand::CreateDatabase { id, title, inline } => {
            BlockOperation::CreateDatabase { id, title, inline }
        }
        BlockCommand::CreateRow {
            linked,
            inline,
            id,
            title,
            source_id,
        } => BlockOperation::CreateRow {
            linked,
            inline,
            id,
            title,
            source_id,
        },
        BlockCommand::CreatePage { id, title } => BlockOperation::CreatePage { id, title },
        BlockCommand::SetPageStyle { style } => BlockOperation::SetPageStyle {
            style: naru_core::application::docs::PageStyle {
                icon: style.icon,
                cover: style.cover,
                font: style.font,
                width: style.width,
            },
        },
        BlockCommand::SetWiki { enabled } => BlockOperation::SetWiki { enabled },
        BlockCommand::AssignWiki { choice } => BlockOperation::AssignWiki { choice },
        BlockCommand::VerifyWiki { expires_on } => BlockOperation::VerifyWiki { expires_on },
        BlockCommand::CancelWikiVerification => BlockOperation::CancelWikiVerification,
        BlockCommand::SetPageState { id, state } => BlockOperation::SetPageState { id, state },
        BlockCommand::DuplicatePage {
            id,
            title,
            include_data,
        } => BlockOperation::DuplicatePage {
            id,
            title,
            include_data,
        },
        BlockCommand::RenamePage { title } => BlockOperation::RenamePage { title },
        BlockCommand::MovePage {
            parent_id,
            position,
        } => BlockOperation::MovePage {
            parent_id,
            position,
        },
        BlockCommand::Replace {
            query,
            replacement,
            all,
            start,
            cell,
            sources,
        } => BlockOperation::Replace(naru_core::application::docs::inline::Replacement {
            query,
            replacement,
            all,
            start,
            cell,
            sources,
        }),
        BlockCommand::SetBookmark { title, url } => BlockOperation::SetBookmark { title, url },
        BlockCommand::SetSource {
            kind,
            language,
            text,
        } => BlockOperation::SetSource {
            kind,
            language,
            text,
        },
        BlockCommand::SetMediaDescription { description } => {
            BlockOperation::SetMediaDescription { description }
        }
        BlockCommand::SetImage { alt, caption } => {
            BlockOperation::SetImage(naru_core::application::docs::ImageDescription {
                alt,
                caption,
            })
        }
        BlockCommand::SetTable { cells } => BlockOperation::SetTable { cells },
        BlockCommand::Batch { ids, command } => BlockOperation::Batch {
            ids,
            command: match command {
                BatchCommand::Up => BatchAction::Up,
                BatchCommand::Down => BatchAction::Down,
                BatchCommand::Duplicate => BatchAction::Duplicate,
                BatchCommand::Delete => BatchAction::Delete,
            },
        },
        BlockCommand::Undo { target_seq } => BlockOperation::Undo { target_seq },
        BlockCommand::Redo { target_seq } => BlockOperation::Redo { target_seq },
        BlockCommand::Mention {
            start,
            end,
            kind,
            value,
            label,
        } => BlockOperation::Mention {
            start,
            end,
            kind,
            value,
            label,
        },
        BlockCommand::Paste {
            start,
            end,
            text,
            marks,
        } => BlockOperation::Paste {
            start,
            end,
            text,
            marks: marks
                .into_iter()
                .map(|m| naru_core::application::docs::inline::InlineMark {
                    start: m.start,
                    end: m.end,
                    kind: m.kind,
                    value: m.value,
                })
                .collect(),
        },
        BlockCommand::Markdown { marker, start, end } => {
            BlockOperation::Markdown { marker, start, end }
        }
        BlockCommand::FormatRanges {
            ranges,
            kind,
            value,
            remove,
        } => BlockOperation::FormatRanges {
            ranges: ranges
                .into_iter()
                .map(|r| naru_core::application::docs::FormatRange {
                    block_id: r.block_id,
                    start: r.start,
                    end: r.end,
                })
                .collect(),
            kind,
            value,
            remove,
        },
        BlockCommand::Format {
            start,
            end,
            kind,
            value,
            remove,
        } => BlockOperation::Format {
            mark: naru_core::application::docs::inline::InlineMark {
                start,
                end,
                kind,
                value,
            },
            remove,
        },
        BlockCommand::SetChecked { checked } => BlockOperation::SetChecked { checked },
        BlockCommand::Indent => BlockOperation::Indent,
        BlockCommand::Outdent => BlockOperation::Outdent,
        BlockCommand::Add => BlockOperation::Add,
        BlockCommand::Duplicate => BlockOperation::Duplicate,
        BlockCommand::Split { offset } => BlockOperation::Split { offset },
        BlockCommand::Delete => BlockOperation::Delete,
        BlockCommand::Move { position } => BlockOperation::Move { position },
        BlockCommand::LinkSynced { source } => BlockOperation::LinkSynced { source },
        BlockCommand::DetachSynced { source } => BlockOperation::DetachSynced { source },
        BlockCommand::EditSynced {
            source,
            start,
            end,
            text,
        } => BlockOperation::EditSynced {
            source,
            start,
            end,
            text,
        },
        BlockCommand::WrapColumns => BlockOperation::WrapColumns,
        BlockCommand::WrapTabs => BlockOperation::WrapTabs,
        BlockCommand::AddPanel { name } => BlockOperation::AddPanel { name },
        BlockCommand::RenamePanel { name } => BlockOperation::RenamePanel { name },
        BlockCommand::RemovePanel => BlockOperation::RemovePanel,
        BlockCommand::UnwrapLayout => BlockOperation::UnwrapLayout,
        BlockCommand::AfterLayout => BlockOperation::AfterLayout,
        BlockCommand::MoveIntoPanel { panel } => BlockOperation::MoveIntoPanel { panel },
        BlockCommand::Convert { kind } => BlockOperation::Convert { kind },
    };
    let approval = repository(state, &session.request_id)?
        .edit_block(
            DocumentAccess {
                page_id: req.page_id,
                ..access(id, &session.context)
            },
            BlockChange {
                block_id: req.block_id,
                change_id: req.change_id,
                base_seq: req.base_seq,
                operation,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(EditedBlock {
        seq: approval.seq,
        created_block_id: approval.created_block_id,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadQuery {
    source_id: Option<Uuid>,
    row_id: Option<Uuid>,
    property_id: Option<Uuid>,
    #[serde(default)]
    inline: bool,
    #[serde(default)]
    linked: bool,
    page_id: Option<Uuid>,
    block_id: Uuid,
    change_id: Uuid,
    base_seq: i64,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/attachments",tag="docs",
 params(("id"=Uuid,Path,description="문서 ID"),("pageId"=Option<Uuid>,Query,description="생략 시 루트"),("blockId"=Uuid,Query,description="기준 블록"),("changeId"=Uuid,Query,description="변경 ID"),("baseSeq"=i64,Query,description="기준 순번"),
 ("sourceId"=Option<Uuid>,Query,description="첨부 셀 원본"),("rowId"=Option<Uuid>,Query,description="행"),("propertyId"=Option<Uuid>,Query,description="첨부 속성"),
 ("inline"=Option<bool>,Query,description="인라인 표"),("linked"=Option<bool>,Query,description="연결된 표")),
 request_body(content=inline(UploadBody),content_type="multipart/form-data"),
 responses((status=200,body=EditedBlock,description="첨부 블록 또는 셀 저장 승인"),(status=403,description="편집 권한 없음"),(status=404,description="열 수 없는 문서"),(status=409,description="변경 충돌"),(status=422,description="잘못된 파일 또는 용량 초과")))]
pub async fn upload_attachment(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(query): Query<UploadQuery>,
    mut form: axum::extract::Multipart,
) -> Result<Json<EditedBlock>, ApiError> {
    let invalid = || {
        ApiError::from_domain(
            DomainError::Unprocessable {
                code: "INVALID_ATTACHMENT",
                message: "첨부 파일 한 개를 선택해 주세요.".into(),
            },
            &session.request_id,
        )
    };
    use naru_core::application::docs::{FileCell, FileTarget};
    let target = match (query.source_id, query.row_id, query.property_id) {
        (None, None, None) if !query.inline && !query.linked => None,
        (Some(source_id), Some(row_id), Some(property_id)) if !(query.inline && query.linked) => {
            Some(FileTarget {
                source_id,
                cell: FileCell {
                    row_id,
                    property_id,
                },
                inline: query.inline,
                linked: query.linked,
            })
        }
        _ => return Err(invalid()),
    };
    let field = form
        .next_field()
        .await
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    if field.name() != Some("file") {
        return Err(invalid());
    }
    let name = field.file_name().ok_or_else(invalid)?.to_owned();
    let mime = field
        .content_type()
        .unwrap_or("application/octet-stream")
        .to_owned();
    let data = field.bytes().await.map_err(|_| invalid())?.to_vec();
    if form.next_field().await.map_err(|_| invalid())?.is_some() {
        return Err(invalid());
    }
    let approval = repository(state, &session.request_id)?
        .upload(
            DocumentAccess {
                page_id: query.page_id,
                ..access(id, &session.context)
            },
            naru_core::application::docs::FileUpload {
                target,
                block_id: query.block_id,
                change_id: query.change_id,
                base_seq: query.base_seq,
                name,
                mime,
                data,
            },
        )
        .await
        .map_err(|err| ApiError::from_domain(err, session.request_id))?;
    Ok(Json(EditedBlock {
        seq: approval.seq,
        created_block_id: approval.created_block_id,
    }))
}

#[derive(ToSchema)]
pub struct UploadBody {
    #[schema(value_type=String,format=Binary)]
    pub file: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DownloadQuery {
    row_id: Option<Uuid>,
    property_id: Option<Uuid>,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/attachments/{attachment}",tag="docs",
 params(("id"=Uuid,Path,description="문서 ID"),("attachment"=Uuid,Path,description="첨부 ID"),
 ("rowId"=Option<Uuid>,Query,description="행"),("propertyId"=Option<Uuid>,Query,description="첨부 속성")),
 responses((status=200,content_type="application/octet-stream",description="검증한 원본"),(status=404,description="열 수 없는 문서 또는 첨부")))]
pub async fn download_attachment(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path((id, attachment)): Path<(Uuid, Uuid)>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, ApiError> {
    let cell = match (query.row_id, query.property_id) {
        (None, None) => None,
        (Some(row_id), Some(property_id)) => Some(naru_core::application::docs::FileCell {
            row_id,
            property_id,
        }),
        _ => {
            return Err(ApiError::from_domain(
                DomainError::NotFound {
                    code: "DOCUMENT_UNAVAILABLE",
                    message: "열 수 없는 첨부입니다.".into(),
                },
                &session.request_id,
            ));
        }
    };
    let (name, data) = repository(state, &session.request_id)?
        .download(access(id, &session.context), attachment, cell)
        .await
        .map_err(|err| ApiError::from_domain(err, session.request_id))?;
    let disposition = super::drive::build_content_disposition(&name);
    Ok((
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CONTENT_DISPOSITION, disposition.as_str()),
        ],
        data,
    )
        .into_response())
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/attachments/{attachment}/preview",tag="docs",
 params(("id"=Uuid,Path,description="문서 ID"),("attachment"=Uuid,Path,description="첨부 ID")),
 responses((status=200,content_type="image/webp",description="이미지 미리보기"),(status=404,description="열 수 없는 문서 또는 이미지"),(status=422,description="이미지 변환 실패")))]
pub async fn preview_image(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path((id, attachment)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let data = repository(state, &session.request_id)?
        .preview_image(access(id, &session.context), attachment)
        .await
        .map_err(|err| ApiError::from_domain(err, session.request_id))?;
    Ok((
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_TYPE, "image/webp"),
        ],
        data,
    )
        .into_response())
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/attachments/{attachment}/preview/pdf",tag="docs",
 params(("id"=Uuid,Path,description="문서 ID"),("attachment"=Uuid,Path,description="첨부 ID"),
 ("page"=Option<i32>,Query,description="1부터 시작하는 쪽 번호, 기본값 1")),
 responses((status=200,content_type="image/png",description="PDF 한 쪽",headers(("X-Page-Count"=i32,description="전체 쪽 수"))),
 (status=400,description="잘못된 쪽 번호"),(status=404,description="열 수 없는 문서 또는 PDF"),(status=422,description="없는 쪽 또는 PDF 변환 실패")))]
pub async fn preview_pdf(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path((id, attachment)): Path<(Uuid, Uuid)>,
    Query(query): Query<super::sharing::PreviewQuery>,
) -> Result<Response, ApiError> {
    let page = query.page.unwrap_or(1);
    if page < 1 {
        return Err(ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_PREVIEW_PAGE",
                message: "PDF 쪽 번호는 1부터 지정할 수 있습니다.".into(),
            },
            session.request_id,
        ));
    }
    let result = repository(state, &session.request_id)?
        .preview_pdf(access(id, &session.context), attachment, page)
        .await
        .map_err(|err| ApiError::from_domain(err, session.request_id))?;
    Ok((
        [
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
            ("content-type", "image/png"),
            ("x-page-count", &result.pages.to_string()),
        ],
        result.png,
    )
        .into_response())
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocsHome {
    session_id: Uuid,
    first_visit: bool,
    documents: Vec<HomeDocument>,
}

#[derive(Serialize, ToSchema)]
pub struct HomeDocument {
    id: Uuid,
    title: String,
    favorite: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartGuide {
    folder_id: Option<Uuid>,
    /// 도움말에서 새 사본을 요청한 경우에만 보낸다. 재시도 시 같은 값을 사용한다.
    copy_id: Option<Uuid>,
    /// 계정에 언어 설정이 없을 때만 사용하는 기기 언어.
    #[serde(default)]
    english: bool,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    favorite: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticeItem {
    /// 1회 리마인더에만 예약할 때 선택한 IANA 시간대를 표시한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    time_zone: Option<String>,
    id: Uuid,
    /// 루트 페이지는 null이다.
    page_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment_id: Option<Uuid>,
    /// comment, reply, mention, editorMention, reminder, rowAdded, valueChanged, dateReached
    kind: String,
    at: String,
    read: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    items: Vec<NoticeItem>,
    unread: i64,
    more: bool,
    session_id: Uuid,
}

#[derive(Deserialize)]
pub struct ReadCheckQuery {
    #[serde(default)]
    check: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutlineItem {
    id: Uuid,
    parent_id: Option<Uuid>,
    title: String,
    kind: &'static str,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Outline {
    session_id: Uuid,
    file_id: Uuid,
    folder_id: Option<Uuid>,
    revision: String,
    pages: Vec<OutlineItem>,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/outline",tag="docs",
    params(("id"=Uuid,Path),("check"=Option<bool>,Query,description="권한과 변경 여부만 확인할 때 true")),
    responses((status=200,body=Outline,description="드라이브에서 열 수 있는 하위 페이지 목록. 확인 요청에서는 pages가 비어 있음"),
              (status=401,description="로그인 필요"), (status=403,description="회원 권한 부족"),
              (status=404,description="열 수 없는 문서")))]
pub async fn document_outline(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(query): Query<ReadCheckQuery>,
) -> Result<Response, ApiError> {
    let result = repository(state, &session.request_id)?
        .outline(access(id, &session.context), query.check)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Outline {
            session_id: session.context.session.id,
            file_id: result.file_id,
            folder_id: result.folder_id,
            revision: result.revision,
            pages: result
                .pages
                .into_iter()
                .map(|page| OutlineItem {
                    id: page.id,
                    parent_id: page.parent_id,
                    title: page.title,
                    kind: page.kind,
                })
                .collect(),
        }),
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct NoticeQuery {
    #[serde(default)]
    offset: u32,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticePageLink {
    page_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment_id: Option<Uuid>,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/notifications",tag="docs",params(("id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=Inbox,description="본인이 지금 열 수 있는 알림과 미확인 수"),(status=401,description="로그인 필요"),(status=403,description="회원 또는 요청 권한 부족"),(status=404,description="문서 또는 알림에 접근할 수 없음")))]
pub async fn notices(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(query): Query<NoticeQuery>,
) -> Result<Response, ApiError> {
    let page = repository(state, &session.request_id)?
        .notices(access(id, &session.context), query.offset)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Inbox {
            items: page
                .items
                .into_iter()
                .map(|item| NoticeItem {
                    time_zone: item.time_zone,
                    id: item.id,
                    page_id: item.target.page_id,
                    comment_id: item.target.comment_id,
                    kind: item.kind,
                    at: item.at,
                    read: item.read,
                })
                .collect(),
            unread: page.unread,
            more: page.more,
            session_id: session.context.session.id,
        }),
    )
        .into_response())
}

#[utoipa::path(put,path="/api/v1/docs/documents/{id}/notifications/{notice}/read",tag="docs",params(("id"=Uuid,Path),("notice"=Uuid,Path)),responses((status=200,body=NoticePageLink,description="본인의 알림 읽음과 권한을 확인한 페이지 및 댓글"),(status=401,description="로그인 필요"),(status=403,description="회원 또는 요청 권한 부족"),(status=404,description="문서 또는 알림에 접근할 수 없음")))]
pub async fn read_notice(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, notice)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let target = repository(state, &session.request_id)?
        .read_notice(access(id, &session.context), notice)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(NoticePageLink {
            page_id: target.page_id,
            comment_id: target.comment_id,
        }),
    )
        .into_response())
}

#[utoipa::path(get,path="/api/v1/docs/home",tag="docs",responses((status=200,body=DocsHome,description="최초 이용 여부와 접근 가능한 최근 문서·즐겨찾기")))]
pub async fn docs_home(
    State(state): State<AppState>,
    session: PollingSession,
) -> Result<Response, ApiError> {
    let home = repository(state, &session.request_id)?
        .home(&session.context.session)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(DocsHome {
            session_id: session.context.session.id,
            first_visit: home.first_visit,
            documents: home
                .documents
                .into_iter()
                .map(|doc| HomeDocument {
                    id: doc.id,
                    title: doc.title,
                    favorite: doc.favorite,
                })
                .collect(),
        }),
    )
        .into_response())
}

#[utoipa::path(post,path="/api/v1/docs/getting-started",tag="docs",request_body=StartGuide,responses((status=200,body=CreatedDocument,description="시작 문서 또는 같은 요청의 결과"),(status=409,description="이미 이용한 계정으로 최초 생성을 요청함")))]
pub async fn start_guide(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<StartGuide>,
) -> Result<Json<CreatedDocument>, ApiError> {
    use naru_core::domain::auth::Language;
    let language = session.context.settings.language.unwrap_or(if req.english {
        Language::En
    } else {
        Language::Ko
    });
    let document_id = repository(state, &session.request_id)?
        .start(
            &session.context.session,
            req.folder_id,
            req.copy_id,
            language,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(CreatedDocument { document_id }))
}

#[utoipa::path(put,path="/api/v1/docs/documents/{id}/favorite",tag="docs",params(("id"=Uuid,Path,description="문서 ID")),request_body=Favorite,responses((status=200,body=Favorite,description="회원 본인의 즐겨찾기 상태")))]
pub async fn set_favorite(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(req): Json<Favorite>,
) -> Result<Json<Favorite>, ApiError> {
    repository(state, &session.request_id)?
        .favorite(access(id, &session.context), req.favorite)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(Json(req))
}

use naru_core::application::docs::forms::{Configure, Submission};

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/forms/{source}",tag="docs",
    params(("id"=Uuid,Path),("source"=Uuid,Path)),
    responses((status=200,description="소유자 전용 폼 구성 또는 null"),(status=404,description="접근 불가")))]
pub async fn form_settings(
    State(state): State<AppState>,
    Path((id, source)): Path<(Uuid, Uuid)>,
    session: AuthenticatedSession,
) -> Result<Response, ApiError> {
    let settings = repository(state, &session.request_id)?
        .manage_form(access(id, &session.context), source, None)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(settings)).into_response())
}

#[utoipa::path(put,path="/api/v1/docs/documents/{id}/forms/{source}",tag="docs",
    params(("id"=Uuid,Path),("source"=Uuid,Path)),request_body=Object,
    responses((status=200,description="폼 저장·게시·중지"),(status=409,description="구성 변경"),(status=422,description="잘못된 질문")))]
pub async fn configure_form(
    State(state): State<AppState>,
    Path((id, source)): Path<(Uuid, Uuid)>,
    session: CsrfVerifiedSession,
    Json(req): Json<Configure>,
) -> Result<Response, ApiError> {
    let settings = repository(state, &session.request_id)?
        .manage_form(access(id, &session.context), source, Some(req))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(settings)).into_response())
}

#[utoipa::path(get,path="/api/v1/docs/forms/{publication}",tag="docs",params(("publication"=Uuid,Path)),
    responses((status=200,description="회원에게 게시한 질문만 조회"),(status=404,description="접근 불가")))]
pub async fn read_form(
    State(state): State<AppState>,
    Path(publication): Path<Uuid>,
    session: PollingSession,
) -> Result<Response, ApiError> {
    let form = repository(state, &session.request_id)?
        .read_form(&session.context.session, publication)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(form)).into_response())
}

#[utoipa::path(post,path="/api/v1/docs/forms/{publication}",tag="docs",params(("publication"=Uuid,Path)),request_body=Object,
    responses((status=200,description="제출 완료"),(status=404,description="접근 불가"),(status=409,description="폼 변경 또는 키 충돌"),(status=422,description="응답 오류")))]
pub async fn submit_form(
    State(state): State<AppState>,
    Path(publication): Path<Uuid>,
    session: CsrfVerifiedSession,
    Json(req): Json<Submission>,
) -> Result<Response, ApiError> {
    repository(state, &session.request_id)?
        .submit_form(&session.context.session, publication, req)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"submitted":true})),
    )
        .into_response())
}

use axum::http::StatusCode;
use naru_core::application::docs::forms::{LinkAction, LinkChange, SubmissionResult};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormLinkCommand {
    action: FormLinkAction,
    version: Uuid,
    link_version: Uuid,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum FormLinkAction {
    Issue,
    Revoke,
    Copy,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/forms/{source}/link",tag="docs",
    params(("id"=Uuid,Path),("source"=Uuid,Path)),request_body=Object,
    responses((status=200,description="소유자가 비회원 폼 주소 발급·재발급·복사·회수"),(status=409,description="설정 변경")))]
pub async fn change_form_link(
    State(state): State<AppState>,
    Path((id, source)): Path<(Uuid, Uuid)>,
    session: CsrfVerifiedSession,
    Json(req): Json<FormLinkCommand>,
) -> Result<Response, ApiError> {
    let invalid = || {
        ApiError::from_domain(
            DomainError::Internal("폼 주소 처리 실패".into()),
            &session.request_id,
        )
    };
    let service = state.sharing_service.clone().ok_or_else(invalid)?;
    let action = match req.action {
        FormLinkAction::Issue => service.issue_link_key(),
        FormLinkAction::Revoke => LinkAction::Revoke,
        FormLinkAction::Copy => LinkAction::Copy,
    };
    let result = repository(state, &session.request_id)?
        .change_form_link(
            access(id, &session.context),
            source,
            LinkChange {
                version: req.version,
                link_version: req.link_version,
                action,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;
    let key = result
        .sealed
        .and_then(|sealed| service.open_link_key(&sealed));
    if key.is_none() && !matches!(req.action, FormLinkAction::Revoke) {
        return Err(invalid());
    }
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(serde_json::json!({"linkVersion":result.link_version,"key":key})),
    )
        .into_response())
}

fn public_digest(headers: &HeaderMap, name: &'static str) -> Option<[u8; 32]> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    (value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    .then(|| naru_core::domain::auth::sha256_bytes(value))
}

// 링크 원문·서버 내부 오류·입력한 값을 응답에 싣지 않는다.
fn public_result(status: StatusCode, body: serde_json::Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Json(body),
    )
        .into_response()
}
fn public_error(status: StatusCode) -> Response {
    public_result(status, serde_json::json!({"submitted":false}))
}

#[utoipa::path(get,path="/api/v1/public/forms",tag="docs",params(("X-Form-Link"=String,Header)),
    responses((status=200,description="비회원에게 허용된 질문만 조회"),(status=404,description="접근 불가")))]
pub async fn read_public_form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let (Some(repo), Some(digest)) = (state.docs_repo, public_digest(&headers, "x-form-link"))
        && let Ok(form) = repo.public_form(digest).await
    {
        return public_result(StatusCode::OK, serde_json::json!(form));
    }
    public_error(StatusCode::NOT_FOUND)
}

#[utoipa::path(post,path="/api/v1/public/forms",tag="docs",params(("X-Form-Link"=String,Header)),request_body=Object,
    responses((status=200,description="비회원 제출 완료"),(status=404,description="접근 불가"),(status=413,description="본문 크기 초과"),(status=429,description="접수 한도 도달")))]
pub async fn submit_public_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<Submission>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let (Some(repo), Some(digest)) = (state.docs_repo, public_digest(&headers, "x-form-link"))
    else {
        return public_error(StatusCode::NOT_FOUND);
    };
    let scheme = if state.cookie_secure { "https" } else { "http" };
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if host.is_empty() || origin != Some(format!("{scheme}://{host}").as_str()) {
        return public_error(StatusCode::FORBIDDEN);
    }
    let Json(request) = match body {
        Ok(body) => body,
        Err(error) => return public_error(error.status()),
    };
    match repo.submit_public_form(digest, request).await {
        Ok(SubmissionResult::Accepted) => {
            public_result(StatusCode::OK, serde_json::json!({"submitted":true}))
        }
        Ok(SubmissionResult::Limited) => public_error(StatusCode::TOO_MANY_REQUESTS),
        Err(DomainError::Unprocessable { .. }) => public_error(StatusCode::UNPROCESSABLE_ENTITY),
        Err(DomainError::Conflict { .. }) => public_error(StatusCode::CONFLICT),
        Err(_) => public_error(StatusCode::NOT_FOUND),
    }
}
