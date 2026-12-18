use super::*;

use naru_core::application::docs::reminders::{Change, Reminder, invalid};

async fn current(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
) -> Result<Reminder, DomainError> {
    // 첫 조회도 공유 회수 전의 오래된 설정 요청을 구분한다. 빈 페이지를 열어도 행을 만들지 않는다.
    let row=sqlx::query("SELECT COALESCE(r.version,md5(jsonb_build_array(d.mention_scope,d.id,$2::uuid,$3::uuid,
            extract(epoch FROM s.created_at),s.xmin::text)::text)::uuid) AS version,
            r.due_at,r.time_zone,coalesce(r.due_at<=statement_timestamp(),false) AS due,r.read_at IS NOT NULL AS seen
        FROM docs_documents d LEFT JOIN member_file_shares s ON s.file_id=d.file_id AND s.grantee_member_id=$3
        LEFT JOIN docs_page_reminders r ON r.document_id=d.id AND r.page_id IS NOT DISTINCT FROM $2 AND r.member_id=$3
        WHERE d.id=$1")
        .bind(a.document_id).bind(a.page_id).bind(a.member_id)
        .fetch_one(&mut **tx).await.map_err(db_error)?;
    Ok(Reminder {
        version: row.get("version"),
        at: row.get("due_at"),
        time_zone: row.get("time_zone"),
        due: row.get("due"),
        read: row.get("seen"),
    })
}

pub(super) async fn configure(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    change: Option<Change>,
) -> Result<Reminder, DomainError> {
    let state = current(tx, a).await?;
    let Some(change) = change else {
        return Ok(state);
    };
    let (at, zone) = change.schedule.unzip();
    if state.at == at && state.time_zone == zone {
        return Ok(state);
    }
    if state.version != change.version {
        return Err(DomainError::Conflict {
            code: "REMINDER_CHANGED",
            message: "다른 기기에서 바꾼 리마인더를 확인하세요.".into(),
        });
    }
    // 문서를 잠근 뒤 DB 시각으로 검사한다. 취소도 새 버전을 남겨 이전 기기의 재전송을 차단한다.
    let n = sqlx::query(
        "INSERT INTO docs_page_reminders(document_id,page_id,member_id,due_at,time_zone)
        SELECT $1,$2,$3,$4,$5 WHERE $4::timestamptz IS NULL OR $4>clock_timestamp()
        ON CONFLICT(document_id,page_id,member_id) DO UPDATE SET version=excluded.version,
            due_at=excluded.due_at,time_zone=excluded.time_zone,read_at=NULL",
    )
    .bind(a.document_id)
    .bind(a.page_id)
    .bind(a.member_id)
    .bind(at)
    .bind(zone)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?
    .rows_affected();
    if n == 0 {
        return Err(invalid());
    }
    current(tx, a).await
}
