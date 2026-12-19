use crate::domain::auth::SessionRecord;
use crate::domain::error::DomainError;
use async_trait::async_trait;
#[path = "docs_forms.rs"]
pub mod forms;
#[path = "docs_public_reading.rs"]
pub mod reading;
use uuid::Uuid;
#[path = "docs_reminders.rs"]
pub mod reminders;
#[path = "docs_access_requests.rs"]
pub mod requests;
#[path = "docs_suggestions.rs"]
pub mod suggestions;
#[path = "docs_threads.rs"]
pub mod threads;
use requests::{ApplicantAction, PendingRequest, Permission, RequestStatus};

#[derive(Clone, Copy)]
pub struct DocumentAccess {
    pub page_id: Option<Uuid>,
    pub document_id: Uuid,
    pub member_id: Uuid,
    pub session_id: Uuid,
}

#[derive(Clone, Default)]
pub struct RowLimits {
    pub sources: Vec<Uuid>,
    pub hidden: Vec<Uuid>,
    pub read_only: std::collections::HashSet<Uuid>,
    pub seq: i64,
}

#[derive(Clone)]
pub struct DocumentHead {
    pub review: crate::domain::sharing::ReviewAccess,
    pub hidden_calculations: Vec<Uuid>,
    pub rows: RowLimits,
    pub limited_sources: Vec<Uuid>,
    pub column_seq: i64,
    pub is_owner: bool,
    pub head_seq: i64,
    pub can_edit: bool,
}

#[derive(Clone, Copy)]
pub struct CursorSpan {
    pub block_id: Uuid,
    pub block_seq: i64,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone)]
pub struct LiveCursor {
    pub base_seq: i64,
    pub spans: Vec<CursorSpan>,
    pub backward: bool,
}

pub struct LivePeer {
    pub session_id: Uuid,
    pub cursor: Option<LiveCursor>,
}

pub struct LiveMember {
    pub cursors: Vec<LiveCursor>,
    pub name: Option<String>,
    pub connections: usize,
    pub mine: bool,
}

pub struct ColumnMember {
    pub id: Uuid,
    pub name: String,
    pub role: String,
    pub limits: std::collections::BTreeMap<Uuid, String>,
}

pub struct VersionHistory {
    pub title: String,
    pub head_seq: i64,
    pub thread_seq: i64,
    pub current: Option<Uuid>,
    pub versions: Vec<SavedVersion>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SavedVersion {
    pub id: Uuid,
    pub number: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub title: String,
    pub snapshot_seq: i64,
    pub thread_seq: i64,
}

/// 소유자를 제외하고 문서를 열 수 있는 공유 회원과 각 기간의 고유 열람 인원.
pub struct Readership {
    pub eligible: i64,
    pub last_24_hours: i64,
    pub last_7_days: i64,
    pub last_30_days: i64,
}

pub struct VersionPreview {
    pub lines: Vec<VersionLine>,
    pub changes: Option<VersionCounts>,
}

pub struct VersionCounts {
    pub previous: Uuid,
    pub added: usize,
    pub edited: usize,
    pub removed: usize,
}

pub struct VersionStyleChange {
    pub page_title: Option<String>,
    pub current: Option<PageStyle>,
    pub previous: Option<PageStyle>,
}

// 본문과 서식이 공유하는 UTF-16 범위로 검토 화면의 블록을 구분한다.
pub struct VersionReviewBlock {
    pub start: i32,
    pub end: i32,
    pub position: i32,
    pub depth: usize,
    pub parent_position: Option<i32>,
    pub moved: bool,
    pub cells: Option<TableCells>,
}

pub struct VersionReview {
    pub previous_blocks: Vec<VersionReviewBlock>,
    pub current_blocks: Vec<VersionReviewBlock>,
    pub style_changes: Vec<VersionStyleChange>,
    pub previous_marks: Vec<inline::InlineMark>,
    pub current_marks: Vec<inline::InlineMark>,
    pub current: Uuid,
    pub base_seq: i64,
    pub previous_text: String,
    pub current_text: String,
    pub added: usize,
    pub removed: usize,
    pub review: String,
}

pub struct ParagraphReview {
    pub page_id: Option<Uuid>,
    pub position: i32,
    pub current: Uuid,
    pub base_seq: i64,
    pub previous_text: String,
    pub current_text: String,
    pub review: String,
}
pub struct RestoreParagraph {
    pub change_id: Uuid,
    pub base_seq: i64,
    pub current: Uuid,
    pub review: String,
}
pub struct VersionLine {
    pub paragraph: Option<(Uuid, Option<Uuid>)>,
    pub change: Option<&'static str>,
    pub page: bool,
    pub depth: usize,
    pub text: String,
}

pub struct SearchRequest {
    pub document_id: Option<Uuid>,
    pub scope: String,
    pub kind: Option<String>,
    pub query: String,
}

pub struct SearchHit {
    pub document_id: Uuid,
    pub page_id: Option<Uuid>,
    pub title: String,
    pub path: Vec<String>,
    pub kind: String,
}

pub struct DocumentOutline {
    pub file_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub revision: String,
    pub pages: Vec<OutlinePage>,
}

pub struct OutlinePage {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub kind: &'static str,
}

pub struct HomeDocument {
    pub id: Uuid,
    pub title: String,
    pub favorite: bool,
}

pub struct Subscription {
    pub enabled: bool,
    pub version: Option<Uuid>,
}

pub struct NoticeTarget {
    pub page_id: Option<Uuid>,
    pub comment_id: Option<Uuid>,
}

pub struct Notice {
    pub time_zone: Option<String>,
    pub id: Uuid,
    pub target: NoticeTarget,
    pub kind: String,
    pub at: String,
    pub read: bool,
}
pub struct NoticePage {
    pub items: Vec<Notice>,
    pub unread: i64,
    pub more: bool,
}

pub struct DocsHome {
    pub first_visit: bool,
    pub documents: Vec<HomeDocument>,
}

#[derive(Clone)]
pub struct StorageFolder {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HistoryTarget {
    pub seq: i64,
    pub block_id: Uuid,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PageState {
    #[default]
    Active,
    Locked,
    Archived,
    Trashed,
}

impl PageState {
    pub fn inactive(self) -> bool {
        matches!(self, Self::Archived | Self::Trashed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Locked => "locked",
            Self::Archived => "archived",
            Self::Trashed => "trashed",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PropertyOption {
    pub id: Uuid,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

#[derive(serde::Serialize)]
pub struct OptionDraft {
    pub id: Option<Uuid>,
    pub name: String,
    pub stage: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub field_id: Uuid,
    pub argument: String,
    pub paused: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    pub actor: String,
    pub at: String,
    pub expires_on: String,
    pub cancelled: bool,
    pub expired: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ButtonRun {
    pub actor: String,
    pub at: String,
    pub execution_id: Uuid,
    pub field_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_row_id: Option<Uuid>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Property {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<Button>,
    #[serde(skip)]
    pub can_rollup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_ids: Vec<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<PropertyOption>,
    #[serde(skip)]
    pub read_only: bool,
    pub id: Uuid,
    pub kind: String,
    pub name: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum PropertyValue {
    Text(String),
    Checked(bool),
    Options(Vec<Uuid>),
    // 업로드 처리기만 구성한다. 승인 지문에서 매번 새로 발급하는 원본 ID는 제외한다.
    File {
        #[serde(skip)]
        id: Uuid,
        name: String,
        mime: String,
        sha256: String,
        size: i64,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub property_id: Uuid,
    pub operator: String,
    pub value: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewWidget {
    pub kind: String,
    /// 이 보기의 집계 순번이다. 참조가 삭제된 경우 응답에서 생략한다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<usize>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewSettings {
    pub kind: String,
    pub name: String,
    pub search: String,
    pub match_any: bool,
    pub filters: Vec<ViewRule>,
    pub sorts: Vec<ViewRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_by: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location_by: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aggregates: Vec<ViewRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<ViewWidget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<ViewRule>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseView {
    pub id: Uuid,
    pub shared: bool,
    /// 선택한 차트 지표가 삭제된 경우 다시 지정해야 한다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing_metric: bool,
    pub settings: ViewSettings,
}

#[derive(serde::Serialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DatabaseChange {
    SaveAutomation {
        rule_id: Option<Uuid>,
        name: String,
        watch_id: Option<Uuid>,
        field_id: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        template_id: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        due_minute: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        notify: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        assignee_id: Option<Uuid>,
        argument: String,
    },
    ChangeAutomation {
        rule_id: Uuid,
        transition: String,
        attempt_seq: Option<i64>,
    },
    SetRowRepeat {
        template_id: Uuid,
        frequency: String,
        day: i32,
        minute: i32,
    },
    ChangeRowRepeat {
        template_id: Uuid,
        transition: String,
    },
    SaveRowTemplate {
        template_id: Option<Uuid>,
        name: String,
        title: String,
        body: String,
        fields: Vec<RowTemplateField>,
    },
    DeleteRowTemplate {
        template_id: Uuid,
    },
    ApplyRowTemplate {
        template_id: Uuid,
        page_id: Uuid,
    },
    SaveSprint {
        sprint_id: Option<Uuid>,
        name: String,
        starts_on: String,
        ends_on: String,
    },
    ChangeSprint {
        sprint_id: Uuid,
        transition: String,
    },
    AssignSprint {
        row_id: Uuid,
        sprint_id: Option<Uuid>,
    },
    SetTaskLink {
        row_id: Uuid,
        related_id: Uuid,
        kind: String,
        date_by: Option<Uuid>,
        active: bool,
    },
    SetReaction {
        row_id: Uuid,
        kind: String,
        active: bool,
    },
    SaveView {
        view_id: Option<Uuid>,
        shared: bool,
        settings: ViewSettings,
    },
    DeleteView {
        view_id: Uuid,
        shared: bool,
        confirm: bool,
    },
    SetRowAccess {
        row_id: Uuid,
        member_id: Uuid,
        mode: String,
    },
    SetColumnAccess {
        property_id: Uuid,
        member_id: Uuid,
        mode: String,
    },
    SetSharedStructure {
        editable: bool,
    },
    LinkSource {
        target_id: Uuid,
    },
    MoveSource {
        target_id: Uuid,
        destination_id: Uuid,
    },
    UnlinkSource {
        target_id: Uuid,
    },
    SetInline {
        inline: bool,
    },
    SetStructureLock {
        locked: bool,
    },
    SaveButton {
        property_id: Option<Uuid>,
        name: String,
        field_id: Uuid,
        argument: String,
        paused: bool,
    },
    VerifyRow {
        row_id: Uuid,
        property_id: Uuid,
        expires_on: String,
    },
    CancelVerification {
        row_id: Uuid,
        property_id: Uuid,
    },
    RunButton {
        row_id: Uuid,
        property_id: Uuid,
        confirm: bool,
    },
    SaveCalculation {
        property_id: Option<Uuid>,
        kind: String,
        name: String,
        expression: String,
        input_ids: Vec<Uuid>,
    },
    DeleteCalculation {
        property_id: Uuid,
        confirm: bool,
    },
    CreateRelation {
        target_id: Uuid,
        name: String,
        inverse_name: String,
    },
    EditRelation {
        target_id: Uuid,
        property_id: Uuid,
        name: String,
        inverse_name: String,
    },
    DeleteRelation {
        target_id: Uuid,
        property_id: Uuid,
        confirm: bool,
    },
    ChangeRelations {
        property_id: Uuid,
        row_id: Uuid,
        add: Vec<Uuid>,
        remove: Vec<Uuid>,
    },
    CreateProperty {
        kind: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        options: Option<Vec<OptionDraft>>,
    },
    RenameProperty {
        property_id: Uuid,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        options: Option<Vec<OptionDraft>>,
    },
    MoveProperty {
        property_id: Uuid,
        position: i32,
    },
    DeleteProperty {
        property_id: Uuid,
        confirm: bool,
    },
    SetValue {
        property_id: Uuid,
        row_id: Uuid,
        value: PropertyValue,
    },
    ClearValue {
        property_id: Uuid,
        row_id: Uuid,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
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

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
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
    pub runs: Vec<AutomationRun>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RowRepeat {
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

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RowTemplate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RowRepeat>,
    pub id: Uuid,
    pub name: String,
    pub title: String,
    pub body: String,
    pub fields: Vec<RowTemplateField>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RowTemplateField {
    pub property_id: Uuid,
    pub value: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sprint {
    pub id: Uuid,
    pub name: String,
    pub starts_on: String,
    pub ends_on: String,
    pub state: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskLink {
    pub related_id: Uuid,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_by: Option<Uuid>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RowReaction {
    pub kind: String,
    pub count: i64,
    pub mine: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automations: Vec<Automation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_templates: Vec<RowTemplate>,
    #[serde(skip)]
    pub my_task: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sprints: Vec<Sprint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub task_links: Vec<TaskLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<RowReaction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<DatabaseView>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub verifications: std::collections::BTreeMap<Uuid, Verification>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub button_runs: std::collections::BTreeMap<Uuid, Vec<ButtonRun>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub files: std::collections::BTreeMap<Uuid, Attachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_source_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_structure_editable: Option<bool>,
    #[serde(skip)]
    pub protected_branch: bool,
    #[serde(skip)]
    pub columns_limited: bool,
    #[serde(skip)]
    pub rows_limited: bool,
    #[serde(skip)]
    pub row_read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure_locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<Property>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub values: std::collections::BTreeMap<Uuid, PropertyValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_property_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_id: Option<Uuid>,
    #[serde(default)]
    pub state: PageState,
    #[serde(skip)]
    pub effective: PageState,
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub position: i32,
    pub title: String,
}

pub struct WikiPage {
    pub id: Uuid,
    pub assignee: String,
    pub mine: bool,
    pub expires_on: Option<String>,
    pub remaining_ms: Option<i64>,
}
pub struct Wiki {
    pub assignments: Vec<WikiPage>,
    pub choices: Vec<AssigneeChoice>,
}
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PageStyle {
    pub icon: String,
    pub cover: String,
    pub font: String,
    pub width: String,
}

impl PageStyle {
    pub fn is_valid(&self) -> bool {
        matches!(
            self.icon.as_str(),
            "none" | "book" | "leaf" | "star" | "flag" | "bulb"
        ) && matches!(self.cover.as_str(), "none" | "sea" | "forest" | "sunset")
            && matches!(self.font.as_str(), "default" | "serif" | "mono")
            && matches!(self.width.as_str(), "normal" | "narrow" | "wide")
    }

    pub fn is_default(&self) -> bool {
        self.icon == "none"
            && self.cover == "none"
            && self.font == "default"
            && self.width == "normal"
    }
}

pub struct DocumentSnapshot {
    pub page_style: Option<PageStyle>,
    pub wiki: Option<Wiki>,
    pub page_state: PageState,
    pub inactive_pages: Vec<Page>,
    pub pages: Vec<Page>,
    pub undo: Option<HistoryTarget>,
    pub redo: Option<HistoryTarget>,
    pub full_snapshot: bool,
    pub title: String,
    pub head: DocumentHead,
    pub file_id: Uuid,
    pub blocks: Vec<Paragraph>,
}

#[path = "docs_inline.rs"]
pub mod inline;
#[path = "docs_markdown.rs"]
pub mod markdown;
#[path = "docs_templates.rs"]
pub mod templates;
pub type TableCells = Vec<Vec<String>>;

pub fn validate_table(cells: &[Vec<String>]) -> Result<(), DomainError> {
    let width = cells.first().map_or(0, Vec::len);
    let valid = (1..=100).contains(&cells.len())
        && (1..=20).contains(&width)
        && cells.iter().all(|row| row.len() == width)
        && cells
            .iter()
            .flatten()
            .all(|s| s.len() <= 2048 && !s.contains(['\0', '\n', '\r']))
        && cells.iter().flatten().map(String::len).sum::<usize>() <= 65536;
    if !valid {
        return Err(DomainError::Unprocessable {
            code: "INVALID_TABLE",
            message: "표 크기와 셀 내용을 확인해 주세요.".into(),
        });
    }
    Ok(())
}

pub fn is_source(kind: &str) -> bool {
    matches!(kind, "code" | "math" | "mermaid")
}

pub fn validate_source(kind: &str, language: Option<&str>, text: &str) -> Result<(), DomainError> {
    let valid = match kind {
        "code" => matches!(
            language,
            Some(
                "plaintext"
                    | "typescript"
                    | "javascript"
                    | "python"
                    | "rust"
                    | "sql"
                    | "json"
                    | "bash"
            )
        ),
        "math" | "mermaid" => language.is_none(),
        _ => false,
    };
    if !valid || text.len() > 65536 || text.contains('\0') {
        return Err(DomainError::Unprocessable {
            code: "INVALID_SOURCE",
            message: "원문 종류, 언어와 크기를 확인해 주세요.".into(),
        });
    }
    Ok(())
}

pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;

pub struct PdfPage {
    pub png: Vec<u8>,
    pub pages: i32,
}

#[derive(Clone, Copy)]
pub struct FileCell {
    pub row_id: Uuid,
    pub property_id: Uuid,
}

#[derive(Clone, Copy)]
pub struct FileTarget {
    pub source_id: Uuid,
    pub cell: FileCell,
    pub inline: bool,
    pub linked: bool,
}

pub struct FileUpload {
    pub target: Option<FileTarget>,
    pub block_id: Uuid,
    pub base_seq: i64,
    pub change_id: Uuid,
    pub name: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
pub struct Attachment {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pdf: bool,
    pub id: Uuid,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
}

#[derive(Default, serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
pub struct ImageDescription {
    pub alt: String,
    pub caption: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
pub struct Media {
    pub mime: String,
    pub description: String,
}

pub struct Paragraph {
    pub synced: Option<(Uuid, Option<Uuid>, bool)>,
    pub media: Option<Media>,
    pub image: Option<ImageDescription>,
    pub attachment: Option<Attachment>,
    pub language: Option<String>,
    pub cells: Option<TableCells>,
    pub marks: Vec<inline::InlineMark>,
    pub checked: bool,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub id: Uuid,
    pub text: String,
    pub last_seq: i64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRange {
    pub block_id: Uuid,
    pub start: i32,
    pub end: i32,
}

#[derive(serde::Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum BlockOperation {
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
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        inline: bool,
        #[serde(rename = "sourceId")]
        source_id: Uuid,
        change: DatabaseChange,
    },
    CreateDatabase {
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        inline: bool,
        id: Uuid,
        title: String,
    },
    CreateRow {
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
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
        state: PageState,
    },
    DuplicatePage {
        id: Uuid,
        title: String,
        #[serde(rename = "includeData", skip_serializing_if = "Option::is_none")]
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
    Replace(inline::Replacement),
    SetMediaDescription {
        description: String,
    },
    SetImage(ImageDescription),
    Attach {
        #[serde(skip)]
        media: Option<Media>,
        #[serde(skip)]
        image: bool,
        #[serde(skip)]
        pdf: bool,
        #[serde(skip)]
        id: Uuid,
        name: String,
        mime: String,
        size: i64,
        sha256: String,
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
    SetTable {
        cells: TableCells,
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
        marks: Vec<inline::InlineMark>,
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
        mark: inline::InlineMark,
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
    Convert {
        kind: String,
    },
    Delete,
    Batch {
        ids: Vec<Uuid>,
        command: BatchAction,
    },
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BatchAction {
    Up,
    Down,
    Duplicate,
    Delete,
}

pub struct BlockChange {
    pub change_id: Uuid,
    pub base_seq: i64,
    pub block_id: Uuid,
    pub operation: BlockOperation,
}

pub struct BlockApproval {
    pub seq: i64,
    pub created_block_id: Option<Uuid>,
}

pub struct ParagraphChange {
    pub change_id: Uuid,
    pub block_id: Uuid,
    pub base_seq: i64,
    pub text: String,
    pub range: Option<TextRange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: i32,
    pub end: i32,
}

pub fn resync() -> DomainError {
    DomainError::Conflict {
        code: "DOC_RESYNC_REQUIRED",
        message: "문서를 다시 읽고 수정 내용을 확인해 주세요.".into(),
    }
}

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_PARAGRAPH",
        message: "기준 순번, 문자 범위 또는 문단 내용이 유효하지 않습니다.".into(),
    }
}

impl ParagraphChange {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.base_seq < 0
            || self.text.contains('\0')
            || self.text.len() > 65536
            || self.range.is_some_and(|r| {
                r.start < 0
                    || r.end < r.start
                    || r.end > 65536
                    || (r.start == r.end && self.text.is_empty())
            })
        {
            return Err(invalid());
        }
        Ok(())
    }
}

impl TextRange {
    // 위치는 브라우저 문자열과 같은 UTF-16 단위이며 끝 위치는 제외한다.
    // 같은 지점 삽입은 승인 순서대로 배치한다. 삭제 내부의 다른 입력은 덮어쓰지 않는다.
    pub fn rebase(&mut self, prior: TextRange, inserted_units: i32) -> Result<(), DomainError> {
        if prior.end <= self.start {
            let delta = inserted_units - (prior.end - prior.start);
            self.start += delta;
            self.end += delta;
        } else if prior.start < self.end {
            return Err(resync());
        }
        Ok(())
    }

    fn byte_range(&self, current: &str) -> Result<std::ops::Range<usize>, DomainError> {
        let offset = |target: i32| {
            let mut units = 0;
            for (index, c) in current.char_indices() {
                if units == target {
                    return Ok(index);
                }
                units += c.len_utf16() as i32;
            }
            (units == target)
                .then_some(current.len())
                .ok_or_else(invalid)
        };
        let start = offset(self.start)?;
        let end = offset(self.end)?;
        if end < start {
            return Err(invalid());
        }
        Ok(start..end)
    }

    pub fn selected<'a>(&self, current: &'a str) -> Result<&'a str, DomainError> {
        Ok(&current[self.byte_range(current)?])
    }

    pub fn splice(&self, mut current: String, insert: &str) -> Result<String, DomainError> {
        let range = self.byte_range(&current)?;
        if current.len() - range.len() + insert.len() > 65536 {
            return Err(invalid());
        }
        current.replace_range(range, insert);
        Ok(current)
    }
}

pub struct MentionTarget {
    pub document_id: Uuid,
    pub title: String,
}

pub struct AssigneeChoice {
    pub label: String,
    pub choice: String,
}

#[async_trait]
pub trait DocsRepository: Send + Sync {
    async fn suggestions(&self, access: DocumentAccess) -> Result<suggestions::Page, DomainError>;
    async fn change_suggestion(
        &self,
        access: DocumentAccess,
        id: Uuid,
        action: suggestions::Action,
    ) -> Result<(), DomainError>;
    async fn editor_mention(
        &self,
        access: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
    ) -> Result<String, DomainError>;
    async fn comment_choices(
        &self,
        access: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
        name: &str,
    ) -> Result<Vec<AssigneeChoice>, DomainError>;
    async fn threads(
        &self,
        access: DocumentAccess,
        change: Option<(Uuid, threads::Action)>,
    ) -> Result<threads::ThreadPage, DomainError>;
    async fn applicant_request(
        &self,
        access: DocumentAccess,
        action: ApplicantAction,
    ) -> Result<Option<RequestStatus>, DomainError>;
    async fn pending_requests(
        &self,
        access: DocumentAccess,
    ) -> Result<Vec<PendingRequest>, DomainError>;
    async fn decide_request(
        &self,
        access: DocumentAccess,
        request: Uuid,
        kind: Permission,
        approve: bool,
        download_allowed: bool,
    ) -> Result<(), DomainError>;
    async fn change_form_link(
        &self,
        access: DocumentAccess,
        source: Uuid,
        change: forms::LinkChange,
    ) -> Result<forms::LinkState, DomainError>;
    async fn member_view(
        &self,
        session: &SessionRecord,
        document_id: Uuid,
        mode: reading::ViewMode,
        check: bool,
    ) -> Result<reading::MemberView, DomainError>;
    async fn reading_preview(
        &self,
        access: DocumentAccess,
    ) -> Result<reading::Preview, DomainError>;
    async fn manage_reading(
        &self,
        access: DocumentAccess,
        change: reading::Change,
    ) -> Result<forms::LinkState, DomainError>;
    async fn public_reading(&self, digest: [u8; 32]) -> Result<reading::Text, DomainError>;
    async fn public_form(&self, digest: [u8; 32]) -> Result<forms::Form, DomainError>;
    async fn submit_public_form(
        &self,
        digest: [u8; 32],
        submission: forms::Submission,
    ) -> Result<forms::SubmissionResult, DomainError>;
    async fn manage_form(
        &self,
        access: DocumentAccess,
        source: Uuid,
        update: Option<forms::Configure>,
    ) -> Result<Option<forms::Settings>, DomainError>;
    async fn read_form(
        &self,
        session: &SessionRecord,
        publication: Uuid,
    ) -> Result<forms::Form, DomainError>;
    async fn submit_form(
        &self,
        session: &SessionRecord,
        publication: Uuid,
        submission: forms::Submission,
    ) -> Result<(), DomainError>;
    async fn upload(
        &self,
        access: DocumentAccess,
        upload: FileUpload,
    ) -> Result<BlockApproval, DomainError>;
    async fn preview_pdf(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
        page: i32,
    ) -> Result<PdfPage, DomainError>;
    async fn preview_image(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
    ) -> Result<Vec<u8>, DomainError>;
    async fn download(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
        cell: Option<FileCell>,
    ) -> Result<(String, Vec<u8>), DomainError>;
    async fn mention_targets(
        &self,
        access: DocumentAccess,
        query: &str,
    ) -> Result<Vec<MentionTarget>, DomainError>;
    async fn search(
        &self,
        session: &SessionRecord,
        search: SearchRequest,
    ) -> Result<Vec<SearchHit>, DomainError>;
    async fn home(&self, session: &SessionRecord) -> Result<DocsHome, DomainError>;
    async fn reminder(
        &self,
        access: DocumentAccess,
        change: Option<reminders::Change>,
    ) -> Result<reminders::Reminder, DomainError>;
    async fn subscription(
        &self,
        access: DocumentAccess,
        change: Option<Subscription>,
    ) -> Result<Subscription, DomainError>;
    async fn readership(&self, access: DocumentAccess) -> Result<Readership, DomainError>;
    async fn versions(&self, access: DocumentAccess) -> Result<VersionHistory, DomainError>;
    async fn review_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionReview, DomainError>;
    async fn restore_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError>;
    async fn review_paragraph(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
    ) -> Result<ParagraphReview, DomainError>;
    async fn restore_paragraph(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError>;
    async fn preview_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionPreview, DomainError>;
    async fn outline(
        &self,
        access: DocumentAccess,
        check: bool,
    ) -> Result<DocumentOutline, DomainError>;
    async fn notices(&self, access: DocumentAccess, offset: u32)
    -> Result<NoticePage, DomainError>;
    async fn read_notice(
        &self,
        access: DocumentAccess,
        notice: Uuid,
    ) -> Result<NoticeTarget, DomainError>;
    async fn favorite(&self, access: DocumentAccess, favorite: bool) -> Result<(), DomainError>;
    async fn start(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
        copy_id: Option<Uuid>,
        language: crate::domain::auth::Language,
    ) -> Result<Uuid, DomainError>;
    async fn templates(
        &self,
        session: &SessionRecord,
    ) -> Result<Vec<templates::Template>, DomainError>;
    async fn storage(&self, session: &SessionRecord) -> Result<Option<StorageFolder>, DomainError>;
    async fn set_storage(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
    ) -> Result<StorageFolder, DomainError>;
    async fn create(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
        title: &str,
        template_id: Option<&str>,
    ) -> Result<Uuid, DomainError>;
    async fn rename(
        &self,
        access: DocumentAccess,
        old: &str,
        title: &str,
    ) -> Result<String, DomainError>;
    async fn assignees(
        &self,
        access: DocumentAccess,
        row: Uuid,
        property: Uuid,
        name: Option<&str>,
    ) -> Result<Vec<AssigneeChoice>, DomainError>;
    async fn access_members(
        &self,
        access: DocumentAccess,
        source: Uuid,
        rows: bool,
    ) -> Result<Vec<ColumnMember>, DomainError>;
    /// 본문 순번은 문서 단위다. 참여 명단만 요청한 페이지의 현재 열람권으로 제한한다.
    async fn live_head(
        &self,
        access: DocumentAccess,
        peers: &[LivePeer],
    ) -> Result<(DocumentHead, Vec<LiveMember>), DomainError>;
    async fn snapshot(
        &self,
        access: DocumentAccess,
        after: Option<i64>,
    ) -> Result<DocumentSnapshot, DomainError>;
    async fn edit_block(
        &self,
        access: DocumentAccess,
        change: BlockChange,
    ) -> Result<BlockApproval, DomainError>;
    async fn conflict_copy(
        &self,
        access: DocumentAccess,
        change: ParagraphChange,
        base_text: String,
        draft: Option<String>,
    ) -> Result<(Uuid, String), DomainError>;
    async fn apply(
        &self,
        access: DocumentAccess,
        change: ParagraphChange,
    ) -> Result<i64, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_boundaries_and_size() {
        let text = "한🚤글";
        assert!(
            TextRange { start: 2, end: 3 }
                .splice(text.into(), "")
                .is_err()
        );
        assert_eq!(
            TextRange { start: 1, end: 3 }
                .splice(text.into(), "국")
                .unwrap(),
            "한국글"
        );
        assert!(
            TextRange { start: 0, end: 0 }
                .splice("a".repeat(65536), "가")
                .is_err()
        );
        assert!(
            TextRange { start: 5, end: 5 }
                .splice(text.into(), "가")
                .is_err()
        );
    }

    #[test]
    fn preserve_insertions_and_reject_overlap() {
        let mut r = TextRange { start: 2, end: 4 };
        r.rebase(TextRange { start: 2, end: 2 }, 2).unwrap();
        assert_eq!(r, TextRange { start: 4, end: 6 });
        r.rebase(TextRange { start: 6, end: 6 }, 3).unwrap();
        assert_eq!(r, TextRange { start: 4, end: 6 });
        assert!(r.rebase(TextRange { start: 5, end: 5 }, 2).is_err());
        assert!(r.rebase(TextRange { start: 3, end: 5 }, 0).is_err());
        r.rebase(TextRange { start: 1, end: 4 }, 0).unwrap();
        assert_eq!(r, TextRange { start: 1, end: 3 });
    }
}
