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
#[serde(rename_all = "camelCase")]
pub struct PreviewLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    block_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_id: Option<Uuid>,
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
                    block_id: line.paragraph.map(|(block, _)| block),
                    page_id: line.paragraph.and_then(|(_, page)| page),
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

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewParagraph {
    session_id: Uuid,
    document_id: Uuid,
    revision: Uuid,
    block_id: Uuid,
    page_id: Option<Uuid>,
    position: i32,
    current: Uuid,
    base_seq: i64,
    previous_text: String,
    current_text: String,
    review: String,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/versions/{revision}/paragraphs/{block}",tag="docs",
    params(("id"=Uuid,Path),("revision"=Uuid,Path),("block"=Uuid,Path)),
    responses((status=200,body=ReviewParagraph,description="이전 본문과 현재 발행된 본문 검토"),
    (status=401,description="로그인 필요"),(status=403,description="회원 권한 부족"),
    (status=404,description="소유자가 아니거나 열 수 없는 버전"),(status=409,description="발행 대기 또는 기준 변경"),
    (status=422,description="복원할 수 없는 문단 또는 저장본")))]
pub async fn review_paragraph(
    State(state): State<AppState>,
    session: PollingSession,
    Path((id, revision, block)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let data = repository(state, &session.request_id)?
        .review_paragraph(access(id, &session.context), revision, block)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ReviewParagraph {
            session_id: session.context.session.id,
            document_id: id,
            revision,
            block_id: block,
            page_id: data.page_id,
            position: data.position,
            current: data.current,
            base_seq: data.base_seq,
            previous_text: data.previous_text,
            current_text: data.current_text,
            review: data.review,
        }),
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmParagraph {
    confirm: bool,
    change_id: Uuid,
    current: Uuid,
    base_seq: i64,
    review: String,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/versions/{revision}/paragraphs/{block}",tag="docs",
    params(("id"=Uuid,Path),("revision"=Uuid,Path),("block"=Uuid,Path)),request_body=ConfirmParagraph,
    responses((status=200,body=Approval,description="한 문단의 복원 승인 순번"),
    (status=401,description="로그인 필요"),(status=403,description="회원 권한 또는 CSRF 확인 실패"),
    (status=404,description="소유자가 아니거나 열 수 없는 버전"),(status=409,description="기준 변경 또는 변경 ID 재사용"),
    (status=422,description="확인 누락, 복원할 수 없는 문단 또는 저장본")))]
pub async fn restore_paragraph(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, revision, block)): Path<(Uuid, Uuid, Uuid)>,
    Json(req): Json<ConfirmParagraph>,
) -> Result<Response, ApiError> {
    if !req.confirm || req.review.len() != 64 || req.change_id.is_nil() {
        return Err(ApiError::from_domain(
            DomainError::Unprocessable {
                code: "RESTORE_CONFIRMATION",
                message: "복원할 문단을 확인해 주세요.".into(),
            },
            session.request_id,
        ));
    }
    let seq = repository(state, &session.request_id)?
        .restore_paragraph(
            access(id, &session.context),
            revision,
            block,
            naru_core::application::docs::RestoreParagraph {
                change_id: req.change_id,
                current: req.current,
                base_seq: req.base_seq,
                review: req.review,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Approval { seq }),
    )
        .into_response())
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStyleChange {
    page_title: Option<String>,
    current: Option<PageStyle>,
    previous: Option<PageStyle>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewBlock {
    start: i32,
    end: i32,
    position: i32,
    depth: usize,
    parent_position: Option<i32>,
    moved: bool,
    cells: Option<Vec<Vec<String>>>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewVersion {
    previous_blocks: Vec<ReviewBlock>,
    current_blocks: Vec<ReviewBlock>,
    style_changes: Vec<ReviewStyleChange>,
    previous_marks: Vec<Mark>,
    current_marks: Vec<Mark>,
    session_id: Uuid,
    document_id: Uuid,
    revision: Uuid,
    current: Uuid,
    base_seq: i64,
    previous_text: String,
    current_text: String,
    added: usize,
    removed: usize,
    review: String,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/versions/{revision}/restore",tag="docs",
    params(("id"=Uuid,Path),("revision"=Uuid,Path)),
    responses((status=200,body=ReviewVersion,description="소유자의 문서 전체 복원 검토"),
    (status=401,description="로그인 필요"),(status=403,description="회원 권한 부족"),
    (status=404,description="열 수 없는 문서 또는 버전"),(status=409,description="발행 대기 또는 기준 변경"),
    (status=422,description="동일하거나 손상 또는 미지원 버전")))]
pub async fn review_version(
    State(state): State<AppState>,
    session: PollingSession,
    Path((id, revision)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let data = repository(state, &session.request_id)?
        .review_version(access(id, &session.context), revision)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    let block = |b: naru_core::application::docs::VersionReviewBlock| ReviewBlock {
        start: b.start,
        end: b.end,
        position: b.position,
        depth: b.depth,
        parent_position: b.parent_position,
        moved: b.moved,
        cells: b.cells,
    };
    let style = |s: naru_core::application::docs::PageStyle| PageStyle {
        icon: s.icon,
        cover: s.cover,
        font: s.font,
        width: s.width,
    };
    let mark = |m: naru_core::application::docs::inline::InlineMark| Mark {
        start: m.start,
        end: m.end,
        kind: m.kind,
        value: m.value,
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ReviewVersion {
            previous_blocks: data.previous_blocks.into_iter().map(block).collect(),
            current_blocks: data.current_blocks.into_iter().map(block).collect(),
            style_changes: data
                .style_changes
                .into_iter()
                .map(|s| ReviewStyleChange {
                    page_title: s.page_title,
                    current: s.current.map(style),
                    previous: s.previous.map(style),
                })
                .collect(),
            previous_marks: data.previous_marks.into_iter().map(mark).collect(),
            current_marks: data.current_marks.into_iter().map(mark).collect(),
            session_id: session.context.session.id,
            document_id: id,
            revision,
            current: data.current,
            base_seq: data.base_seq,
            previous_text: data.previous_text,
            current_text: data.current_text,
            added: data.added,
            removed: data.removed,
            review: data.review,
        }),
    )
        .into_response())
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/versions/{revision}/restore",tag="docs",
    params(("id"=Uuid,Path),("revision"=Uuid,Path)),request_body=ConfirmParagraph,
    responses((status=200,body=Approval,description="문서 전체 복원 승인 순번"),
    (status=401,description="로그인 필요"),(status=403,description="회원 권한 또는 CSRF 확인 실패"),
    (status=404,description="열 수 없는 문서 또는 버전"),(status=409,description="기준 변경, 이름 충돌 또는 변경 ID 재사용"),
    (status=422,description="확인 누락, 동일하거나 손상 또는 미지원 버전")))]
pub async fn restore_version(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((id, revision)): Path<(Uuid, Uuid)>,
    Json(req): Json<ConfirmParagraph>,
) -> Result<Response, ApiError> {
    if !req.confirm || req.review.len() != 64 || req.change_id.is_nil() {
        return Err(ApiError::from_domain(
            DomainError::Unprocessable {
                code: "RESTORE_CONFIRMATION",
                message: "문서 전체 복원을 확인해 주세요.".into(),
            },
            session.request_id,
        ));
    }
    let seq = repository(state, &session.request_id)?
        .restore_version(
            access(id, &session.context),
            revision,
            naru_core::application::docs::RestoreParagraph {
                change_id: req.change_id,
                current: req.current,
                base_seq: req.base_seq,
                review: req.review,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Approval { seq }),
    )
        .into_response())
}
