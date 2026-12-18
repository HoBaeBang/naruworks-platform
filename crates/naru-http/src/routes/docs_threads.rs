use super::*;
use naru_core::application::docs::threads::{Action, Anchor, Selection, ThreadPage};

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadSelection {
    /// 같은 페이지에서 선택한 일반 본문 블록
    block_id: Uuid,
    /// 선택 당시 문서 순번. 응답에서는 현재 문서 순번이다.
    base_seq: i64,
    /// UTF-16 기준 시작 위치 (포함)
    start: i32,
    /// UTF-16 기준 끝 위치 (제외). 삽입 제안은 시작 위치와 같고 quote는 빈 문자열이다.
    end: i32,
    /// 현재 범위와 같은 내용이어야 하며 별도 보존하지 않는다.
    quote: String,
}
impl From<ThreadSelection> for Selection {
    fn from(a: ThreadSelection) -> Self {
        Self {
            block_id: a.block_id,
            base_seq: a.base_seq,
            start: a.start,
            end: a.end,
            quote: a.quote,
        }
    }
}
impl From<Selection> for ThreadSelection {
    fn from(a: Selection) -> Self {
        Self {
            block_id: a.block_id,
            base_seq: a.base_seq,
            start: a.start,
            end: a.end,
            quote: a.quote,
        }
    }
}
#[derive(Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ThreadAnchor {
    Property {
        #[serde(rename = "propertyId")]
        property_id: Uuid,
    },
    DeletedProperty,
    Active {
        range: ThreadSelection,
    },
    Changed,
    Deleted,
}
impl From<Anchor> for ThreadAnchor {
    fn from(anchor: Anchor) -> Self {
        match anchor {
            Anchor::Property(property_id) => Self::Property { property_id },
            Anchor::DeletedProperty => Self::DeletedProperty,
            Anchor::Changed => Self::Changed,
            Anchor::Deleted => Self::Deleted,
            Anchor::Active(a) => Self::Active { range: a.into() },
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub(super) page_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum ThreadCommand {
    Create {
        anchor: Option<ThreadSelection>,
        /// 행의 현재 속성. 본문 선택과 동시에 지정할 수 없다.
        #[serde(rename = "propertyId")]
        property_id: Option<Uuid>,
        #[serde(rename = "changeId")]
        change_id: Uuid,
        text: String,
        /// 회원 한 명 또는 소유자가 확인한 공유 편집자 그룹의 선택값 하나
        mention: Option<String>,
    },
    Reply {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        #[serde(rename = "threadId")]
        thread_id: Uuid,
        text: String,
        /// 회원 한 명 또는 소유자가 확인한 공유 편집자 그룹의 선택값 하나
        mention: Option<String>,
    },
    React {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        #[serde(rename = "commentId")]
        comment_id: Uuid,
        kind: String,
        active: bool,
    },
    Resolve {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        #[serde(rename = "threadId")]
        thread_id: Uuid,
        version: i64,
        resolved: bool,
    },
}

impl ThreadCommand {
    fn command(self) -> (Uuid, Action) {
        match self {
            Self::Create {
                change_id,
                text,
                mention,
                property_id,
                anchor,
            } => (
                change_id,
                Action::Create {
                    mention,
                    property_id,
                    text,
                    anchor: anchor.map(Into::into),
                },
            ),
            Self::Reply {
                change_id,
                thread_id,
                text,
                mention,
            } => (
                change_id,
                Action::Reply {
                    mention,
                    thread: thread_id,
                    text,
                },
            ),
            Self::React {
                change_id,
                comment_id,
                kind,
                active,
            } => (
                change_id,
                Action::React {
                    comment: comment_id,
                    kind,
                    active,
                },
            ),
            Self::Resolve {
                change_id,
                thread_id,
                version,
                resolved,
            } => (
                change_id,
                Action::Resolve {
                    thread: thread_id,
                    version,
                    resolved,
                },
            ),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Threads {
    can_mention_editors: bool,
    writable_properties: Vec<Uuid>,
    head_seq: i64,
    session_id: Uuid,
    can_write: bool,
    threads: Vec<Discussion>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Discussion {
    can_write: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    anchor: Option<ThreadAnchor>,
    id: Uuid,
    resolved: bool,
    version: i64,
    can_resolve: bool,
    comments: Vec<PageComment>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageComment {
    editor_mention: bool,
    mentioned: bool,
    mentioned_me: bool,
    id: Uuid,
    author: Option<String>,
    mine: bool,
    text: String,
    created_at: i64,
    reactions: Vec<CommentReaction>,
}
#[derive(Serialize, ToSchema)]
pub struct CommentReaction {
    kind: String,
    count: i64,
    mine: bool,
}

fn render(session_id: Uuid, page: ThreadPage) -> Response {
    let threads = page
        .threads
        .into_iter()
        .map(|t| Discussion {
            can_write: t.can_write,
            anchor: t.anchor.map(ThreadAnchor::from),
            id: t.id,
            resolved: t.resolved,
            version: t.version,
            can_resolve: t.can_resolve,
            comments: t
                .comments
                .into_iter()
                .map(|c| PageComment {
                    id: c.id,
                    mine: c.mine,
                    author: c.author,
                    mentioned: c.mentioned,
                    editor_mention: c.editor_mention,
                    mentioned_me: c.mentioned_me,
                    text: c.text,
                    created_at: c.created_at,
                    reactions: c
                        .reactions
                        .into_iter()
                        .map(|r| CommentReaction {
                            kind: r.kind,
                            count: r.count,
                            mine: r.mine,
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(Threads {
            writable_properties: page.writable_properties,
            head_seq: page.head_seq,
            session_id,
            can_write: page.can_write,
            can_mention_editors: page.can_mention_editors,
            threads,
        }),
    )
        .into_response()
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/threads",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),responses(
        (status=200,body=Threads,description="접근 가능한 페이지의 댓글과 내 권한"),
        (status=401,description="로그인 필요"),(status=403,description="정지된 회원"),
        (status=404,description="원문을 열 수 없는 페이지")
    )
)]
pub async fn list_threads(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .threads(a, None)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(render(a.session_id, result))
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/threads",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=ThreadCommand,responses(
        (status=200,body=Threads,description="댓글 작성·답글·반응·해결·재개 후 현재 상태"),
        (status=401,description="로그인 필요"),(status=403,description="댓글 작성·해결 권한 또는 위조 방지 확인 실패"),
        (status=404,description="원문을 열 수 없거나 다른 페이지·숨긴 열·삭제한 속성의 대상"),
        (status=409,description="변경 번호 재사용, 처리 상태, 선택문·버전 충돌 또는 유효하지 않은 멘션 대상"),
        (status=422,description="댓글 내용·길이, 선택 범위, 속성과 선택 중복 또는 멘션·반응 오류")
    )
)]
pub async fn change_thread(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    input: Result<Json<ThreadCommand>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) = input.map_err(|error| ApiError {
        status: error.status(),
        code: "INVALID_COMMENT",
        message: "댓글과 멘션 입력 형식을 확인하세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .threads(a, Some(input.command()))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(render(a.session_id, result))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSubscription {
    enabled: bool,
    /// 마지막 조회에서 받은 설정 버전. 첫 구독에서는 null이다.
    version: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageSubscription {
    enabled: bool,
    version: Option<Uuid>,
    session_id: Uuid,
}

fn subscription_result(
    session_id: Uuid,
    result: naru_core::application::docs::Subscription,
) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(PageSubscription {
            session_id,
            enabled: result.enabled,
            version: result.version,
        }),
    )
        .into_response()
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/subscription",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),responses(
        (status=200,body=PageSubscription,description="현재 회원의 페이지 댓글·답글 구독과 버전"),
        (status=401,description="로그인 필요"),(status=403,description="정지된 회원"),
        (status=404,description="원문을 열 수 없는 페이지")
    )
)]
pub async fn get_subscription(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .subscription(a, None)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(subscription_result(a.session_id, result))
}

#[utoipa::path(put,path="/api/v1/docs/documents/{id}/subscription",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=SetSubscription,responses(
        (status=200,body=PageSubscription,description="본인만 구독·해제, 같은 상태 재전송은 그대로 반환"),
        (status=401,description="로그인 필요"),(status=403,description="회원 또는 위조 방지 확인 실패"),
        (status=404,description="원문을 열 수 없는 페이지"),
        (status=409,description="다른 기기에서 변경한 구독"),
        (status=422,description="잘못된 상태 또는 버전")
    )
)]
pub async fn set_subscription(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    Json(input): Json<SetSubscription>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .subscription(
            a,
            Some(naru_core::application::docs::Subscription {
                enabled: input.enabled,
                version: input.version,
            }),
        )
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(subscription_result(a.session_id, result))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CommentSearch {
    /// 표시 이름 전체만 검색한다.
    name: String,
    /// 속성 댓글 작성 시에만 지정한다.
    property_id: Option<Uuid>,
    /// 답글은 스레드에서 속성 대상을 확인한다.
    thread_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommentChoices {
    session_id: Uuid,
    items: Vec<AssigneeItem>,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/threads/mention-choices",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=CommentSearch,
    responses(
        (status=200,body=CommentChoices,description="표시 이름 전체가 일치하고 해당 댓글을 열 수 있는 다른 회원"),
        (status=401,description="로그인 필요"),(status=403,description="작성 권한 또는 위조 방지 검사 실패"),
        (status=404,description="열 수 없는 페이지·속성·대화"),(status=409,description="이미 해결된 대화"),
        (status=422,description="잘못된 이름이나 중복 대상")
    )
)]
pub async fn comment_choices(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    input: Result<Json<CommentSearch>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(query) = input.map_err(|error| ApiError {
        status: error.status(),
        code: "INVALID_COMMENT_SEARCH",
        message: "표시 이름과 댓글 대상을 확인하세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let items = repository(state, &session.request_id)?
        .comment_choices(a, query.property_id, query.thread_id, &query.name)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?
        .into_iter()
        .map(|c| AssigneeItem {
            label: c.label,
            choice: c.choice,
        })
        .collect();
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(CommentChoices {
            session_id: a.session_id,
            items,
        }),
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EditorTarget {
    /// 속성 댓글은 해당 열, 답글은 threadId를 지정한다.
    property_id: Option<Uuid>,
    thread_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditorMention {
    session_id: Uuid,
    /// 현재 공유 편집자 범위를 확인한 뒤 댓글의 mention에 그대로 보낸다.
    choice: String,
}

#[utoipa::path(post,path="/api/v1/docs/documents/{id}/threads/editor-mention",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=EditorTarget,
    responses(
        (status=200,body=EditorMention,description="해당 대화를 읽을 수 있는 공유 편집자 그룹의 선택값"),
        (status=401,description="로그인 필요"),(status=403,description="소유자·작성 권한 또는 위조 방지 검사 실패"),
        (status=404,description="열 수 없는 대상"),(status=409,description="해결된 대화 또는 수신할 편집자 없음"),
        (status=422,description="잘못된 대상")
    )
)]
pub async fn editor_mention(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    input: Result<Json<EditorTarget>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(query) = input.map_err(|error| ApiError {
        status: error.status(),
        code: "INVALID_EDITOR_TARGET",
        message: "댓글 대상을 확인하세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let choice = repository(state, &session.request_id)?
        .editor_mention(a, query.property_id, query.thread_id)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(EditorMention {
            session_id: a.session_id,
            choice,
        }),
    )
        .into_response())
}
