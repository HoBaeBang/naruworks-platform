use super::*;
use axum::Extension;
use naru_core::application::docs::reading::{Change, ViewMode};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/retained-view",tag="docs",
    params(("id"=Uuid,Path),("check"=Option<bool>,Query,description="본문 없이 권한과 변경 여부만 다시 확인")),
    responses((status=200,description="탈퇴 보관 중 공유 회원의 첫 화면 제한 보기"),
              (status=401,description="로그인 필요"),(status=404,description="열 수 없는 문서")))]
pub async fn retained_view(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(query): Query<ReadCheckQuery>,
) -> Result<Response, ApiError> {
    member_view(state, session, id, ViewMode::Retained, query.check).await
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/screen-view",tag="docs",
    params(("id"=Uuid,Path),("check"=Option<bool>,Query,description="본문 없이 권한과 변경 여부만 다시 확인")),
    responses((status=200,description="다운로드 금지 보기 회원의 첫 화면 제한 보기"),
              (status=401,description="로그인 필요"),(status=404,description="열 수 없는 문서")))]
pub async fn screen_view(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(query): Query<ReadCheckQuery>,
) -> Result<Response, ApiError> {
    member_view(state, session, id, ViewMode::NoDownload, query.check).await
}

async fn member_view(
    state: AppState,
    session: PollingSession,
    id: Uuid,
    mode: ViewMode,
    check: bool,
) -> Result<Response, ApiError> {
    let view = repository(state, &session.request_id)?
        .member_view(&session.context.session, id, mode, check)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(public_result(
        StatusCode::OK,
        serde_json::json!({
            "sessionId":session.context.session.id,"text":view.text,
            "revision":view.revision, "remainingMs":view.remaining_ms
        }),
    ))
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/reading-link",tag="docs",params(("id"=Uuid,Path)),
    responses((status=200,description="소유자용 공개 범위 미리보기와 현재 링크 상태"),(status=404,description="열 수 없는 문서")))]
pub async fn reading_preview(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let view = repository(state, &session.request_id)?
        .reading_preview(access(id, &session.context))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(public_result(
        StatusCode::OK,
        serde_json::json!({
            "sessionId":session.context.session.id,"text":view.text,"headSeq":view.head_seq,
            "version":view.version,"review":view.review,"issued":view.issued,"active":view.approved
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadingCommand {
    action: ReadingAction,
    version: Uuid,
    review: String,
    #[serde(default)]
    confirm: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ReadingAction {
    Issue,
    Revoke,
    Copy,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/reading-link",tag="docs",params(("id"=Uuid,Path)),request_body=ReadingCommand,
    responses((status=200,description="소유자의 발급·교체·복사·회수"),(status=403,description="권한 또는 CSRF 확인 실패"),
        (status=404,description="열 수 없는 문서"),(status=409,description="승인·세션·링크 상태 변경"),(status=422,description="공개 확인 필요")))]
pub async fn manage_reading(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(req): Json<ReadingCommand>,
) -> Result<Response, ApiError> {
    let invalid = || {
        ApiError::from_domain(
            DomainError::Internal("문서 공개 주소 처리 실패".into()),
            &session.request_id,
        )
    };
    let service = state.sharing_service.clone().ok_or_else(invalid)?;
    let action = match req.action {
        ReadingAction::Issue if req.confirm => service.issue_link_key(),
        ReadingAction::Issue => {
            return Err(ApiError::from_domain(
                DomainError::Unprocessable {
                    code: "READING_CONFIRMATION",
                    message: "공개할 내용을 확인해 주세요.".into(),
                },
                &session.request_id,
            ));
        }
        ReadingAction::Revoke => LinkAction::Revoke,
        ReadingAction::Copy => LinkAction::Copy,
    };
    let result = repository(state, &session.request_id)?
        .manage_reading(
            access(id, &session.context),
            Change {
                action,
                version: req.version,
                review: req.review,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;
    // 발급·교체·회수에서는 주소를 보내지 않는다.
    let mut data = serde_json::json!({"version":result.link_version});
    if matches!(req.action, ReadingAction::Copy) {
        let key = result
            .sealed
            .and_then(|bytes| service.open_link_key(&bytes))
            .ok_or_else(invalid)?;
        data["key"] = key.into();
    }
    Ok(public_result(StatusCode::OK, data))
}

// 인증 정보나 주소를 보관하지 않는다. 임의 키로도 메모리와 DB 조회가 무한히 늘어나지 않게 한다.
#[derive(Clone, Default)]
pub struct Limits(Arc<Mutex<Option<Window>>>);
struct Window {
    since: Instant,
    total: u32,
    keys: HashMap<[u8; 32], u32>,
}
impl Limits {
    fn allow(&self, key: [u8; 32]) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        if state
            .as_ref()
            .is_some_and(|window| window.since.elapsed() >= Duration::from_secs(60))
        {
            *state = None;
        }
        let window = state.get_or_insert_with(|| Window {
            since: Instant::now(),
            total: 0,
            keys: HashMap::new(),
        });
        if window.total >= 6000 {
            return false;
        }
        let visits = window.keys.entry(key).or_default();
        if *visits >= 240 {
            return false;
        }
        *visits += 1;
        window.total += 1;
        true
    }
}

#[utoipa::path(get,path="/api/v1/public/reading",tag="docs",params(("X-Reading-Link"=String,Header)),
    responses((status=200,description="소유자가 확인한 제목과 첫 화면의 공개 문장"),
    (status=404,description="열 수 없는 주소"),(status=429,description="요청 한도 초과")))]
pub async fn public_reading(
    State(state): State<AppState>,
    Extension(limits): Extension<Limits>,
    headers: HeaderMap,
) -> Response {
    let denied = |status| public_result(status, serde_json::json!({"available":false}));
    let digest = public_digest(&headers, "x-reading-link");
    if !limits.allow(digest.unwrap_or_default()) {
        return denied(StatusCode::TOO_MANY_REQUESTS);
    }
    let (Some(repo), Some(key)) = (state.docs_repo, digest) else {
        return denied(StatusCode::NOT_FOUND);
    };
    match repo.public_reading(key).await {
        Ok(text) => public_result(StatusCode::OK, serde_json::json!(text)),
        Err(_) => denied(StatusCode::NOT_FOUND),
    }
}
