use super::*;
use naru_core::application::docs::threads::{Action, ThreadPage};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    page_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum ThreadCommand {
    Create {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        text: String,
    },
    Reply {
        #[serde(rename = "changeId")]
        change_id: Uuid,
        #[serde(rename = "threadId")]
        thread_id: Uuid,
        text: String,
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
            Self::Create { change_id, text } => (change_id, Action::Create { text }),
            Self::Reply {
                change_id,
                thread_id,
                text,
            } => (
                change_id,
                Action::Reply {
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
    session_id: Uuid,
    can_write: bool,
    threads: Vec<Discussion>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Discussion {
    id: Uuid,
    resolved: bool,
    version: i64,
    can_resolve: bool,
    comments: Vec<PageComment>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageComment {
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
            session_id,
            can_write: page.can_write,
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
        (status=404,description="원문을 열 수 없거나 다른 페이지의 대상"),
        (status=409,description="변경 번호 재사용, 처리 상태 또는 버전 충돌"),
        (status=422,description="댓글 내용·길이 또는 반응 오류")
    )
)]
pub async fn change_thread(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    Json(input): Json<ThreadCommand>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .threads(a, Some(input.command()))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(render(a.session_id, result))
}
