use utoipa::OpenApi;

use crate::error::ErrorBody;
use crate::routes::account::{
    __path_get_profile, __path_update_profile, __path_withdraw_account, ProfileResponse,
    UpdateProfileRequest,
};
use crate::routes::admin::{
    __path_assign_service_category, __path_create_admin_category, __path_delete_admin_category,
    __path_list_admin_audit_logs, __path_list_admin_categories, __path_list_admin_members,
    __path_list_admin_open_sources, __path_list_admin_services, __path_list_service_assignments,
    __path_set_member_suspension, __path_set_open_source_visibility, __path_set_service_visibility,
    __path_update_admin_category, AdminAuditLogDto, AdminAuditLogListResponse, AdminCategoryDto,
    AdminCategoryListResponse, AdminMemberDto, AdminMemberListResponse, AdminOpenSourceDto,
    AdminOpenSourceListResponse, AdminServiceAssignmentDto, AdminServiceAssignmentListResponse,
    AssignServiceCategoryRequest, CreateCategoryRequest, SetOpenSourceVisibilityRequest,
    SetSuspensionRequest, UpdateCategoryRequest,
};
use crate::routes::auth::{
    __path_complete_google_login, __path_get_session, __path_logout_current_device,
    __path_refresh_session, __path_start_google_login, SessionResponse,
};
use crate::routes::catalog::{
    __path_catalog_revision, __path_get_legal_document, __path_list_categories,
    __path_list_services, CatalogRevision, CategoryDto, CategoryListResponse,
    LegalDocumentResponse, ServiceDto, ServiceListResponse,
};
use crate::routes::docs::presence::{
    LiveCursors, LiveJoin, LivePerson, LivePresence, LiveSpan, RemoteCursor,
};
use crate::routes::docs::reading::{
    __path_manage_reading, __path_public_reading, __path_reading_preview, __path_retained_view,
    __path_screen_view, ReadingAction, ReadingCommand,
};
use crate::routes::docs::reminders::{
    __path_get_reminder, __path_set_reminder, PageReminder, ReminderCommand,
};
use crate::routes::docs::requests::{
    __path_cancel_access_request, __path_decide_access_request, __path_my_access_request,
    __path_pending_access_requests, __path_submit_access_request, AccessResult, DecideAccess,
    MyRequest, PendingAccess, PendingList, SubmitAccess,
};
use crate::routes::docs::search::{
    __path_search_documents, DocumentMatch, DocumentMatches, DocumentSearch,
};
use crate::routes::docs::suggestions::{
    __path_change_suggestion, __path_list_suggestions, SuggestedFormat, Suggestion,
    SuggestionCommand, Suggestions,
};
use crate::routes::docs::threads::{
    __path_change_thread, __path_comment_choices, __path_editor_mention, __path_get_subscription,
    __path_list_threads, __path_set_subscription, CommentChoices, CommentReaction, CommentSearch,
    Discussion, EditorMention, EditorTarget, PageComment, PageSubscription, SetSubscription,
    ThreadAnchor, ThreadCommand, ThreadSelection, Threads,
};
use crate::routes::docs::versions::{
    __path_list_versions, __path_preview_version, __path_restore_paragraph, __path_restore_version,
    __path_review_paragraph, __path_review_version, ConfirmParagraph, Counts, Preview, PreviewLine,
    ReviewBlock, ReviewParagraph, ReviewStyleChange, ReviewVersion, Version, Versions,
};
use crate::routes::docs::{
    __path_apply_change, __path_assignees, __path_change_form_link, __path_column_access,
    __path_configure_form, __path_conflict_copy, __path_create_document, __path_docs_home,
    __path_document_outline, __path_document_readership, __path_document_templates,
    __path_download_attachment, __path_edit_block, __path_form_settings, __path_get_document,
    __path_live_document, __path_mention_targets, __path_notices, __path_preview_image,
    __path_preview_pdf, __path_read_form, __path_read_notice, __path_read_public_form,
    __path_rename_document, __path_row_access, __path_set_favorite, __path_set_storage_folder,
    __path_start_guide, __path_storage_folder, __path_submit_form, __path_submit_public_form,
    __path_upload_attachment, Approval, AssigneeItem, AssigneeQuery, AttachmentInfo, BatchCommand,
    Block, BlockCommand, Change, ColumnMemberInfo, ConflictCopy, ConflictRequest, CreatedDocument,
    DocsHome, DocumentTemplate, DocumentTitle, EditBlock, EditRange, EditedBlock, Favorite,
    FolderChoice, FormatRange, HistoryTarget, HomeDocument, ImageInfo, Inbox, Mark, MediaInfo,
    MentionItem, NewDocument, NoticeItem, NoticePageLink, Outline, OutlineItem, Readership,
    RenameDocument, SelectFolder, Snapshot, StartGuide,
};
use crate::routes::drive::{
    __path_abort_upload_session, __path_complete_upload_session, __path_create_folder,
    __path_create_upload_session, __path_download_file, __path_list_drive_items,
    __path_update_folder, __path_upload_file, __path_upload_folder, __path_upload_session_part,
    BreadcrumbDto, CreateFolderRequest, CreateUploadSessionRequest, DriveItemDto,
    DriveItemListResponse, FolderUploadResponse, SkippedUploadFileDto, UpdateFolderRequest,
    UploadPartResponse, UploadSessionResponse,
};
use crate::routes::health::{__path_livez, __path_readyz, HealthResponse};
use crate::routes::sharing::{
    __path_delete_file_public_link, __path_delete_file_share, __path_download_public_link,
    __path_get_edit_content, __path_get_file_public_link, __path_get_public_link_metadata,
    __path_get_thumbnail, __path_list_file_revisions, __path_list_file_shares,
    __path_list_shared_with_me, __path_lookup_share_recipient, __path_save_file_revision,
    __path_upsert_file_public_link, __path_upsert_file_share, __path_view_member_file,
    __path_view_public_link, EditContentResponse, FileRevisionDto, FileRevisionListResponse,
    LookupRecipientRequest, MemberShareDto, MemberShareListResponse, PublicLinkConfigDto,
    PublicLinkMetadataResponse, SaveRevisionRequest, SaveRevisionResponse, ScreenViewResponse,
    ShareRecipientDto, SharedWithMeItemDto, SharedWithMeListResponse, UpsertPublicLinkRequest,
    UpsertShareRequest,
};
use crate::routes::trash::{
    __path_list_trash, __path_restore_trash_item, __path_trash_item, TrashItemDto,
    TrashListResponse,
};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "NaruWorks API",
        version = "0.1.0",
        description = "NaruWorks 1차 출시(MVP) REST API 및 OIDC OP 명세"
    ),
    paths(
        livez,
        readyz,
        start_google_login,
        complete_google_login,
        get_session,
        refresh_session,
        logout_current_device,
        get_profile,
        update_profile,
        withdraw_account,
        catalog_revision,
        list_categories,
        list_services,
        get_legal_document,
        reading_preview,manage_reading,retained_view,screen_view,public_reading,change_form_link,read_public_form,submit_public_form,form_settings,configure_form,read_form,submit_form,list_threads,change_thread,comment_choices,editor_mention,get_subscription,set_subscription,get_reminder,set_reminder,list_suggestions,change_suggestion,my_access_request,submit_access_request,cancel_access_request,pending_access_requests,decide_access_request,list_versions,preview_version,review_paragraph,restore_paragraph,review_version,restore_version,document_readership,document_outline,notices,search_documents,read_notice,docs_home,start_guide,set_favorite,storage_folder, set_storage_folder, document_templates, create_document, rename_document, get_document, assignees, column_access,row_access, mention_targets, upload_attachment, download_attachment, preview_image, preview_pdf, edit_block, apply_change, conflict_copy, live_document,
        list_drive_items,
        create_folder,
        update_folder,
        upload_file,
        upload_folder,
        create_upload_session,
        upload_session_part,
        complete_upload_session,
        abort_upload_session,
        download_file,
        trash_item,
        list_trash,
        restore_trash_item,
        lookup_share_recipient,
        list_file_shares,
        upsert_file_share,
        delete_file_share,
        list_shared_with_me,
        get_edit_content,
        list_file_revisions,
        save_file_revision,
        get_thumbnail,
        view_member_file,
        get_file_public_link,
        upsert_file_public_link,
        delete_file_public_link,
        get_public_link_metadata,
        view_public_link,
        download_public_link,
        list_admin_members,
        set_member_suspension,
        list_admin_services,set_service_visibility,list_admin_open_sources,
        set_open_source_visibility,
        list_admin_categories,
        create_admin_category,
        update_admin_category,
        delete_admin_category,
        list_service_assignments,
        assign_service_category,
        list_admin_audit_logs
    ),
    components(schemas(
        ReadingCommand,ReadingAction,DocumentSearch,DocumentMatch,DocumentMatches,DocsHome,HomeDocument,StartGuide,SubmitAccess,DecideAccess,ThreadAnchor,ThreadSelection,ThreadCommand,Threads,EditorTarget,EditorMention,CommentSearch,CommentChoices,PageSubscription,SetSubscription,PageReminder,ReminderCommand,LiveJoin,LivePresence,LivePerson,LiveSpan,LiveCursors,RemoteCursor,Discussion,SuggestionCommand,Suggestion,Suggestions,SuggestedFormat,PageComment,CommentReaction,MyRequest,AccessResult,PendingAccess,PendingList,Versions,Version,ReviewVersion,ReviewBlock,ReviewStyleChange,ReviewParagraph,ConfirmParagraph,Preview,PreviewLine,Counts,Readership,Outline,OutlineItem,Inbox,NoticeItem,NoticePageLink,Favorite,FolderChoice, SelectFolder, DocumentTemplate, NewDocument, CreatedDocument, RenameDocument, DocumentTitle, Snapshot, AssigneeQuery, AssigneeItem, ColumnMemberInfo, HistoryTarget, Block, AttachmentInfo, ImageInfo, MediaInfo, MentionItem, Mark, BlockCommand,BatchCommand,EditBlock,EditedBlock,ConflictCopy,ConflictRequest,Change, EditRange, FormatRange, Approval,
        HealthResponse,
        ErrorBody,
        SessionResponse,
        ProfileResponse,
        UpdateProfileRequest,
        CatalogRevision,
        CategoryDto,
        CategoryListResponse,
        ServiceDto,
        ServiceListResponse,
        LegalDocumentResponse,
        BreadcrumbDto,
        DriveItemDto,
        DriveItemListResponse,
        CreateFolderRequest,
        UpdateFolderRequest,
        SkippedUploadFileDto,
        FolderUploadResponse,
        CreateUploadSessionRequest,
        UploadSessionResponse,
        UploadPartResponse,
        TrashItemDto,
        TrashListResponse,
        LookupRecipientRequest,
        ShareRecipientDto,
        MemberShareDto,
        MemberShareListResponse,
        UpsertShareRequest,
        SharedWithMeItemDto,
        SharedWithMeListResponse,
        EditContentResponse,
        FileRevisionDto,
        FileRevisionListResponse,
        SaveRevisionRequest,
        SaveRevisionResponse,
        ScreenViewResponse,
        PublicLinkConfigDto,
        UpsertPublicLinkRequest,
        PublicLinkMetadataResponse,
        AdminMemberDto,
        AdminMemberListResponse,
        SetSuspensionRequest,
        AdminOpenSourceDto,
        AdminOpenSourceListResponse,
        SetOpenSourceVisibilityRequest,
        AdminCategoryDto,
        AdminCategoryListResponse,
        CreateCategoryRequest,
        UpdateCategoryRequest,
        AdminServiceAssignmentDto,
        AdminServiceAssignmentListResponse,
        AssignServiceCategoryRequest,
        AdminAuditLogDto,
        AdminAuditLogListResponse
    )),
    tags(
        (name = "Health", description = "운영 헬스체크 프로브"),
        (name = "Auth", description = "Google OIDC 로그인, 세션, CSRF 및 현재 기기 통합 로그아웃"),
        (name = "Account", description = "프로필 설정 및 회원 탈퇴"),
        (name = "Catalog", description = "카테고리 및 이용 가능한 서비스 목록"),
        (name = "Legal", description = "이용약관·개인정보처리방침·오픈소스 라이선스"),
        (name = "Drive", description = "나루 드라이브 폴더·1 GiB 스트리밍 업로드·분할 업로드 예외·다운로드"),
        (name = "Trash", description = "단건 휴지통 이동·30일 보관 조회·복원"),
        (name = "Sharing", description = "회원 공유·공유받은 파일·동시 편집 충돌 사본·버전 이력·화면용 보기"),
        (name = "PublicLinks", description = "비회원 공개 링크 설정 및 원본 보호 열람/다운로드"),
        (name = "Admin", description = "관리자 회원 20명 목록·정지·오픈소스 노출·카테고리/서비스 배정·감사 기록")
    )
)]
pub struct ApiDoc;
