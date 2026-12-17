use super::*;
use naru_core::application::docs::requests::{ApplicantAction, Permission, RequestStatus};

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitAccess {
    /// view, comment, suggestion, edit 중 하나
    kind: String,
    /// 처리된 요청을 다시 신청할 때 본인이 확인한 결과의 식별자
    previous_id: Option<Uuid>,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecideAccess {
    kind: String,
    approve: bool,
    /// 승인 시에만 원문 다운로드에 명시적으로 동의
    download_allowed: bool,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MyRequest {
    expires_at: i64,
    id: Uuid,
    kind: &'static str,
    state: String,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccessResult {
    session_id: Uuid,
    request: Option<MyRequest>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PendingAccess {
    expires_at: i64,
    id: Uuid,
    kind: &'static str,
    name: String,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PendingList {
    session_id: Uuid,
    requests: Vec<PendingAccess>,
}

fn result(session_id: Uuid, status: Option<RequestStatus>) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(AccessResult {
            session_id,
            request: status.map(|r| MyRequest {
                id: r.id,
                expires_at: r.expires_at,
                kind: r.kind.as_str(),
                state: r.state,
            }),
        }),
    )
        .into_response()
}

#[utoipa::path(
    get,path="/api/v1/docs/documents/{id}/access-request",
    tag="docs",params(("id"=Uuid,Path)),responses(
        (status=200,body=AccessResult,description="본인이 접수한 요청 또는 결과"),
        (status=401,description="로그인 필요"),
        (status=403,description="요청 검증 실패"),
        (status=404,description="사용 불가")
    )
)]
pub async fn my_access_request(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let status = repo
        .applicant_request(access, ApplicantAction::Read)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(result(access.session_id, status))
}

#[utoipa::path(
    post,path="/api/v1/docs/documents/{id}/access-request",
    tag="docs",params(("id"=Uuid,Path)),request_body=SubmitAccess,responses(
        (status=200,body=AccessResult,description="문서 유무와 무관하게 같은 열람 요청 응답"),
        (status=401,description="로그인 필요"),
        (status=403,description="요청 검증 실패"),
        (status=404,description="사용 불가"),
        (status=409,description="이미 처리했거나 만료된 요청"),
        (status=422,description="권한·다운로드 동의·신청 한도 확인 필요")
    )
)]
pub async fn submit_access_request(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Json(input): Json<SubmitAccess>,
) -> Result<Response, ApiError> {
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let status = repo
        .applicant_request(
            access,
            ApplicantAction::Submit(
                Permission::parse(&input.kind)
                    .map_err(|e| ApiError::from_domain(e, session.request_id.clone()))?,
                input.previous_id,
            ),
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(result(access.session_id, status))
}

#[utoipa::path(
    delete,path="/api/v1/docs/documents/{id}/access-request/{request}",
    tag="docs",params(("id"=Uuid,Path),("request"=Uuid,Path)),responses(
        (status=200,body=AccessResult,description="본인의 대기 요청 취소"),
        (status=401,description="로그인 필요"),
        (status=403,description="요청 검증 실패"),
        (status=404,description="사용 불가"),
        (status=409,description="이미 처리했거나 만료된 요청")
    )
)]
pub async fn cancel_access_request(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, request)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let status = repo
        .applicant_request(access, ApplicantAction::Cancel(request))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(result(access.session_id, status))
}

#[utoipa::path(
    get,path="/api/v1/docs/documents/{id}/access-requests",
    tag="docs",params(("id"=Uuid,Path)),responses(
        (status=200,body=PendingList,description="문서 소유자만 볼 수 있는 미처리 목록"),
        (status=401,description="로그인 필요"),
        (status=403,description="요청 검증 실패"),
        (status=404,description="사용 불가")
    )
)]
pub async fn pending_access_requests(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let rows = repo
        .pending_requests(access)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(PendingList {
            session_id: access.session_id,
            requests: rows
                .into_iter()
                .map(|r| PendingAccess {
                    id: r.id,
                    expires_at: r.expires_at,
                    kind: r.kind.as_str(),
                    name: r.name,
                })
                .collect(),
        }),
    )
        .into_response())
}

#[utoipa::path(
    put,path="/api/v1/docs/documents/{id}/access-requests/{request}",
    tag="docs",params(("id"=Uuid,Path),("request"=Uuid,Path)),request_body=DecideAccess,responses(
        (status=200,body=AccessResult,description="소유자의 승인 또는 거절"),
        (status=401,description="로그인 필요"),
        (status=403,description="요청 검증 실패"),
        (status=404,description="사용 불가"),
        (status=409,description="이미 처리했거나 만료된 요청"),
        (status=422,description="권한·다운로드 동의·신청 한도 확인 필요")
    )
)]
pub async fn decide_access_request(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, request)): Path<(Uuid, Uuid)>,
    Json(input): Json<DecideAccess>,
) -> Result<Response, ApiError> {
    let repo = repository(state, &session.request_id)?;
    let access = access(id, &session.context);
    let kind = Permission::parse(&input.kind)
        .map_err(|e| ApiError::from_domain(e, session.request_id.clone()))?;
    repo.decide_request(access, request, kind, input.approve, input.download_allowed)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(result(access.session_id, None))
}
