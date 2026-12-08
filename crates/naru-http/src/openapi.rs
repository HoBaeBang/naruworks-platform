use utoipa::OpenApi;

use crate::error::ErrorBody;
use crate::routes::account::{
    __path_get_profile, __path_update_profile, __path_withdraw_account, ProfileResponse,
    UpdateProfileRequest,
};
use crate::routes::auth::{
    __path_complete_google_login, __path_get_session, __path_logout_current_device,
    __path_refresh_session, __path_start_google_login, SessionResponse,
};
use crate::routes::catalog::{
    __path_get_legal_document, __path_list_categories, __path_list_services, CategoryDto,
    CategoryListResponse, LegalDocumentResponse, ServiceDto, ServiceListResponse,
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
        list_categories,
        list_services,
        get_legal_document,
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
        restore_trash_item
    ),
    components(schemas(
        HealthResponse,
        ErrorBody,
        SessionResponse,
        ProfileResponse,
        UpdateProfileRequest,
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
        TrashListResponse
    )),
    tags(
        (name = "Health", description = "운영 헬스체크 프로브"),
        (name = "Auth", description = "Google OIDC 로그인, 세션, CSRF 및 현재 기기 통합 로그아웃"),
        (name = "Account", description = "프로필 설정 및 회원 탈퇴"),
        (name = "Catalog", description = "카테고리 및 이용 가능한 서비스 목록"),
        (name = "Legal", description = "이용약관·개인정보처리방침·오픈소스 라이선스"),
        (name = "Drive", description = "나루 드라이브 폴더·1 GiB 스트리밍 업로드·분할 업로드 예외·다운로드"),
        (name = "Trash", description = "단건 휴지통 이동·30일 보관 조회·복원")
    )
)]
pub struct ApiDoc;
