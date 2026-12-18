use super::threads::Target;
use super::*;
use naru_core::application::docs::reminders::{Change, Reminder};

#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum ReminderCommand {
    Set {
        version: Uuid,
        /// 시간대가 없는 현지 날짜와 시각. YYYY-MM-DDTHH:mm 형식.
        local: String,
        /// IANA 시간대. 예를 들어 Asia/Seoul.
        #[serde(rename = "timeZone")]
        time_zone: String,
    },
    Cancel {
        version: Uuid,
    },
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageReminder {
    session_id: Uuid,
    version: Uuid,
    /// UTC 시각. 미설정 또는 취소한 경우 null.
    at: Option<String>,
    time_zone: Option<String>,
    due: bool,
    read: bool,
}

fn render(session_id: Uuid, r: Reminder) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(PageReminder {
            session_id,
            version: r.version,
            at: r
                .at
                .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
            time_zone: r.time_zone,
            due: r.due,
            read: r.read,
        }),
    )
        .into_response()
}

#[utoipa::path(get,path="/api/v1/docs/documents/{id}/reminder",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),responses(
        (status=200,body=PageReminder,description="내 페이지 리마인더 시각·시간대·도래·읽음과 버전"),
        (status=401,description="로그인 필요"),(status=403,description="정지된 회원"),
        (status=404,description="열 수 없는 페이지")
    )
)]
pub async fn get_reminder(
    State(state): State<AppState>,
    session: PollingSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
) -> Result<Response, ApiError> {
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let result = repository(state, &session.request_id)?
        .reminder(a, None)
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(render(a.session_id, result))
}

#[utoipa::path(put,path="/api/v1/docs/documents/{id}/reminder",tag="docs",
    params(("id"=Uuid,Path),("pageId"=Option<Uuid>,Query)),request_body=ReminderCommand,responses(
        (status=200,body=PageReminder,description="본인의 1회 알림 설정·변경·취소"),
        (status=401,description="로그인 필요"),(status=403,description="회원 또는 위조 방지 확인 실패"),
        (status=404,description="열 수 없는 페이지"),(status=409,description="다른 기기에서 변경한 설정"),
        (status=422,description="잘못된 요청, 과거·존재하지 않거나 중복되는 현지 시각")
    )
)]
pub async fn set_reminder(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(id): Path<Uuid>,
    Query(target): Query<Target>,
    body: Result<Json<ReminderCommand>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(cmd) = body.map_err(|err| ApiError {
        status: err.status(),
        code: "INVALID_REMINDER",
        message: "리마인더 입력을 확인하세요.".into(),
        request_id: session.request_id.clone(),
    })?;
    let mut a = access(id, &session.context);
    a.page_id = target.page_id;
    let next = match cmd {
        ReminderCommand::Set {
            version,
            local,
            time_zone,
        } => Change::set(version, &local, time_zone)
            .map_err(|e| ApiError::from_domain(e, session.request_id.clone()))?,
        ReminderCommand::Cancel { version } => Change {
            version,
            schedule: None,
        },
    };
    let result = repository(state, &session.request_id)?
        .reminder(a, Some(next))
        .await
        .map_err(|e| ApiError::from_domain(e, session.request_id))?;
    Ok(render(a.session_id, result))
}
