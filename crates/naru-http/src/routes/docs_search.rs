use super::*;
use naru_core::application::docs::SearchRequest;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentSearch {
    /// 생략하면 열람 가능한 전체 문서. 역링크는 대상 문서 필수.
    document_id: Option<Uuid>,
    /// title, body, all, backlinks 중 하나
    scope: String,
    /// document, page, database, row 중 하나
    kind: Option<String>,
    /// 최대 200자. 역링크는 빈 문자열.
    query: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMatch {
    document_id: Uuid,
    page_id: Option<Uuid>,
    title: String,
    path: Vec<String>,
    kind: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMatches {
    session_id: Uuid,
    more: bool,
    items: Vec<DocumentMatch>,
}

// 검색어를 주소에 남기지 않는 읽기 전용 요청이다. 자동 확인은 유휴 기한을 연장하지 않는다.
#[utoipa::path(post,path="/api/v1/docs/search",tag="docs",request_body=DocumentSearch,
    responses((status=200,body=DocumentMatches,description="열람 가능한 문서와 페이지 최대 50개. 본문 원문 제외"),
              (status=401,description="로그인 필요"),(status=403,description="회원 권한 부족"),
              (status=404,description="열 수 없는 문서"),(status=422,description="잘못된 검색 조건")))]
pub async fn search_documents(
    State(state): State<AppState>,
    session: PollingSession,
    Json(input): Json<DocumentSearch>,
) -> Result<Response, ApiError> {
    let hits = repository(state, &session.request_id)?
        .search(
            &session.context.session,
            SearchRequest {
                document_id: input.document_id,
                scope: input.scope,
                kind: input.kind,
                query: input.query,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(DocumentMatches {
            session_id: session.context.session.id,
            more: hits.len() > 50,
            items: hits
                .into_iter()
                .take(50)
                .map(|hit| DocumentMatch {
                    document_id: hit.document_id,
                    page_id: hit.page_id,
                    title: hit.title,
                    path: hit.path,
                    kind: hit.kind,
                })
                .collect(),
        }),
    )
        .into_response())
}
