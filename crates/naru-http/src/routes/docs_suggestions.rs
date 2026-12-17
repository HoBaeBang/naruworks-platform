use super::{
    threads::{Target, ThreadSelection},
    *,
};
use naru_core::application::docs::suggestions::{Action, Format};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListTarget {
    page_id: Option<Uuid>,
    #[serde(default)]
    include_formatting: bool,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestedFormat {
    /// bold, italic, underline, strike, code, color, highlight
    kind: String,
    /// true이면 해당 종류만 해제한다.
    remove: bool,
    /// 색 지정일 때만 blue, red, green, amber 중 하나를 보낸다.
    value: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SuggestionCommand {
    /// 빈 범위에 일반 텍스트를 추가한다.
    Insert {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        anchor: ThreadSelection,
        text: String,
    },
    /// 현재 본문과 정확히 일치하는 선택 영역을 지운다.
    Delete {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        anchor: ThreadSelection,
    },
    /// 현재 선택문에 기본 인라인 서식 한 종류의 지정 또는 해제를 제안한다.
    Format {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        anchor: ThreadSelection,
        format: SuggestedFormat,
    },
    /// 검토 중인 본문 순번이 그대로일 때만 편집자가 처리한다.
    Decide {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        #[serde(rename = "suggestionId")]
        suggestion_id: Uuid,
        #[serde(rename = "baseSeq")]
        base_seq: i64,
        accept: bool,
    },
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suggestions {
    session_id: Uuid,
    head_seq: i64,
    can_propose: bool,
    can_decide: bool,
    suggestions: Vec<Suggestion>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    id: Uuid,
    /// pending, accepted, rejected, changed, deleted
    state: String,
    insertion: bool,
    /// 서식 제안에만 포함한다. 이전 버전에서는 이를 삭제 제안으로 해석하므로 명시적으로 요청한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<SuggestedFormat>,
    /// 진행 중인 삽입 내용만 반환한다.
    text: Option<String>,
    /// 진행 중인 위치와 현재 본문만 반환한다.
    anchor: Option<ThreadSelection>,
    author: Option<String>,
    mine: bool,
    created_at: i64,
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/suggestions",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query),("includeFormatting"=Option<bool>,Query,description="서식 제안 포함 여부. 기본값은 false")),responses(
        (status=200,body=Suggestions,description="현재 페이지의 제안과 작성·처리 권한"),
        (status=401,description="로그인 필요"),(status=403,description="정지된 회원"),
        (status=404,description="원문을 열 수 없는 페이지")
    )
)]
pub async fn list_suggestions(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(target): Query<ListTarget>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let page = repository(state, &session.request_id)?
        .suggestions(a)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Suggestions {
            session_id: a.session_id,
            head_seq: page.head_seq,
            can_propose: page.can_propose,
            can_decide: page.can_decide,
            suggestions: page
                .suggestions
                .into_iter()
                .filter(|s| target.include_formatting || s.format.is_none())
                .map(|s| Suggestion {
                    format: s.format.map(|f| SuggestedFormat {
                        kind: f.kind,
                        value: f.value,
                        remove: f.remove,
                    }),
                    id: s.id,
                    state: s.state,
                    insertion: s.insertion,
                    text: s.text,
                    anchor: s.anchor.map(Into::into),
                    author: s.author,
                    mine: s.mine,
                    created_at: s.created_at,
                })
                .collect(),
        }),
    )
        .into_response())
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/suggestions",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=SuggestionCommand,responses(
        (status=204,description="제안 등록·수락·거절 또는 동일 명령 재전송 완료"),
        (status=401,description="로그인 필요"),(status=403,description="제안 또는 편집 권한, 위조 방지 검사 실패"),
        (status=404,description="원문을 열 수 없거나 다른 페이지 또는 지원하지 않는 대상"),
        (status=409,description="변경 번호 재사용, 처리 상태, 본문·서식 충돌 또는 변경 없음"),
        (status=422,description="유효하지 않은 위치·내용·서식")
    )
)]
pub async fn change_suggestion(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    Json(input): Json<SuggestionCommand>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let (id, action) = match input {
        SuggestionCommand::Insert {
            change_id,
            anchor,
            text,
        } => (
            change_id,
            Action::Insert {
                anchor: anchor.into(),
                text,
            },
        ),
        SuggestionCommand::Delete { change_id, anchor } => (
            change_id,
            Action::Delete {
                anchor: anchor.into(),
            },
        ),
        SuggestionCommand::Format {
            change_id,
            anchor,
            format,
        } => (
            change_id,
            Action::Format {
                anchor: anchor.into(),
                format: Format {
                    kind: format.kind,
                    remove: format.remove,
                    value: format.value,
                },
            },
        ),
        SuggestionCommand::Decide {
            change_id,
            suggestion_id,
            base_seq,
            accept,
        } => (
            change_id,
            Action::Decide {
                suggestion: suggestion_id,
                base_seq,
                accept,
            },
        ),
    };
    repository(state, &session.request_id)?
        .change_suggestion(a, id, action)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(axum::http::StatusCode::NO_CONTENT.into_response())
}
