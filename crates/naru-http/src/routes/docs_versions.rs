use super::*;

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    id: Uuid,
    number: i32,
    created_at: String,
    title: String,
    snapshot_seq: i64,
    thread_seq: i64,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Versions {
    session_id: Uuid,
    document_id: Uuid,
    title: String,
    head_seq: i64,
    thread_seq: i64,
    current: Option<Uuid>,
    versions: Vec<Version>,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/versions",tag="docs",params(("id"=Uuid,Path)),
    responses((status=200,body=Versions,description="소유자의 현재 승인 상태와 보관 중인 발행 버전"),
              (status=401,description="로그인 필요"),(status=403,description="회원 권한 부족"),
              (status=404,description="열 수 없는 문서 또는 소유자 아님")))]
pub async fn list_versions(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let history = repository(state, &session.request_id)?
        .versions(access(id, &session.context))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Versions {
            document_id: id,
            session_id: session.context.session.id,
            title: history.title,
            head_seq: history.head_seq,
            thread_seq: history.thread_seq,
            current: history.current,
            versions: history
                .versions
                .into_iter()
                .map(|v| Version {
                    id: v.id,
                    number: v.number,
                    created_at: v.created_at.to_rfc3339(),
                    title: v.title,
                    snapshot_seq: v.snapshot_seq,
                    thread_seq: v.thread_seq,
                })
                .collect(),
        }),
    )
        .into_response())
}

#[derive(Serialize, ToSchema)]
pub struct Counts {
    previous: Uuid,
    added: usize,
    edited: usize,
    removed: usize,
}

#[derive(Serialize, ToSchema)]
pub struct PreviewLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    change: Option<&'static str>,
    page: bool,
    depth: usize,
    text: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    session_id: Uuid,
    document_id: Uuid,
    revision: Uuid,
    changes: Option<Counts>,
    lines: Vec<PreviewLine>,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/versions/{revision}",tag="docs",
    params(("id"=Uuid,Path),("revision"=Uuid,Path)),
    responses((status=200,body=Preview,description="버전별 페이지 제목과 본문 텍스트, 직전 보관본 대비 변경 개수"),
              (status=401,description="로그인 필요"),(status=403,description="회원 권한 부족"),
              (status=404,description="열 수 없는 문서 또는 버전"),(status=422,description="저장 파일 누락, 손상 또는 미리보기 한도 초과")))]
pub async fn preview_version(
    State(state): State<AppState>,
    session: PollingSession,
    Path((id, revision)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let preview = repository(state, &session.request_id)?
        .preview_version(access(id, &session.context), revision)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Preview {
            session_id: session.context.session.id,
            document_id: id,
            revision,
            changes: preview.changes.map(|v| Counts {
                previous: v.previous,
                added: v.added,
                edited: v.edited,
                removed: v.removed,
            }),
            lines: preview
                .lines
                .into_iter()
                .map(|line| PreviewLine {
                    change: line.change,
                    page: line.page,
                    depth: line.depth,
                    text: line.text,
                })
                .collect(),
        }),
    )
        .into_response())
}
