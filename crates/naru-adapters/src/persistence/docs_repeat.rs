use super::*;
use chrono::{DateTime, Datelike, FixedOffset, TimeZone, Utc};
use naru_core::application::docs::{DatabaseChange, Page, RowRepeat};
use sqlx::Acquire;
use std::collections::HashMap;

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_ROW_REPEAT",
        message: "반복 설정과 현재 상태를 다시 확인해 주세요.".into(),
    }
}

fn korea() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

// 예약·재개·실행한 시각보다 엄격히 뒤인 첫 회차를 구한다.
// 월말 보정은 해당 달에만 적용하고 다음 달의 기준일은 바꾸지 않는다.
fn next_after(
    now: DateTime<Utc>,
    frequency: &str,
    day: i32,
    minute: i32,
) -> Result<DateTime<Utc>, DomainError> {
    if !(0..1440).contains(&minute)
        || !matches!(
            (frequency, day),
            ("daily", 0) | ("weekly", 1..=7) | ("monthly", 1..=31)
        )
    {
        return Err(invalid());
    }
    let mut date = now.with_timezone(&korea()).date_naive();
    for _ in 0..=31 {
        let tomorrow = date.succ_opt().ok_or_else(invalid)?;
        let matches = match frequency {
            "daily" => true,
            "weekly" => date.weekday().number_from_monday() == day as u32,
            _ => date.day() == day as u32 || (tomorrow.day() == 1 && date.day() < day as u32),
        };
        if matches {
            let time = date
                .and_hms_opt((minute / 60) as u32, (minute % 60) as u32, 0)
                .ok_or_else(invalid)?;
            let instant = korea()
                .from_local_datetime(&time)
                .single()
                .ok_or_else(invalid)?
                .to_utc();
            if instant > now {
                return Ok(instant);
            }
        }
        date = tomorrow;
    }
    Err(invalid())
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    sources: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
    actor: Uuid,
    head: &DocumentHead,
) -> Result<(), DomainError> {
    if !head.can_edit
        || !index.values().any(|p| !p.row_templates.is_empty())
        || !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_row_repeats') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?
    {
        return Ok(());
    }
    let items = sqlx::query(
        "SELECT d.page_id,r.*,member_id=$3 AS mine,now() AS observed_at FROM docs_row_repeats r
         JOIN docs_databases d ON d.document_id=r.document_id AND d.id=r.source_id
         WHERE r.document_id=$1 AND r.source_id=ANY($2)",
    )
    .bind(doc)
    .bind(sources)
    .bind(actor)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let format = |time: DateTime<Utc>| {
        time.with_timezone(&korea())
            .format("%Y-%m-%d %H:%M")
            .to_string()
    };
    for item in items {
        let source: Uuid = item.get("source_id");
        let Some(page) = index.get_mut(&item.get::<Uuid, _>("page_id")) else {
            continue;
        };
        if !head.is_owner
            && (page.shared_structure_editable == Some(false)
                || head.limited_sources.contains(&source)
                || head.rows.sources.contains(&source))
        {
            continue;
        }
        let Some(template) = page
            .row_templates
            .iter_mut()
            .find(|t| t.id == item.get::<Uuid, _>("template_id"))
        else {
            continue;
        };
        let state: String = item.get("state");
        let now: DateTime<Utc> = item.get("observed_at");
        let at: Option<DateTime<Utc>> = item.get("next_at");
        // 실패는 문서 내용을 변경하지 않는다. 예정 시각 근처에서만 상태를 다시 확인한다.
        let refresh_ms = at
            .filter(|_| state == "active")
            .map(|at| ((at - now).num_milliseconds() + 1000).max(10_000));
        template.repeat = Some(RowRepeat {
            frequency: item.get("frequency"),
            day: item.get("day"),
            minute: item.get("minute"),
            next_at: at.map(format),
            last_at: item.get::<Option<DateTime<Utc>>, _>("last_at").map(format),
            failure: item.get("failure"),
            state,
            mine: item.get("mine"),
            refresh_ms,
        });
    }
    Ok(())
}

pub(super) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    source: Uuid,
    change: &DatabaseChange,
    replay: bool,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    let id = match change {
        SetRowRepeat { template_id, .. } | ChangeRowRepeat { template_id, .. } => *template_id,
        _ => return Err(invalid()),
    };
    let doc = access.document_id;
    let current = sqlx::query(
        "SELECT t.defined_seq,r.member_id,r.state,r.frequency,r.day,r.minute,clock_timestamp() AS observed_at
        FROM docs_row_templates t LEFT JOIN docs_row_repeats r
        ON r.document_id=t.document_id AND r.source_id=t.source_id AND r.template_id=t.id
        WHERE t.document_id=$1 AND t.source_id=$2 AND t.id=$3",
    )
    .bind(doc)
    .bind(source)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    let creator: Option<Uuid> = current.get("member_id");
    if !head.is_owner && creator.is_some_and(|id| id != access.member_id) {
        return Err(rows::forbidden());
    }
    if replay {
        return Ok(());
    }
    let state: Option<&str> = current.get("state");
    let now = current.get("observed_at");
    let (frequency, day, minute) = match change {
        SetRowRepeat {
            frequency,
            day,
            minute,
            ..
        } => (frequency.as_str(), *day, *minute),
        ChangeRowRepeat { transition, .. } => {
            let command = match (transition.as_str(), state) {
                ("pause", Some("active")) => {
                    "UPDATE docs_row_repeats SET state='paused',next_at=NULL"
                }
                ("remove", Some(_)) => "DELETE FROM docs_row_repeats",
                ("retry", Some("failed")) => {
                    "UPDATE docs_row_repeats SET state='active',failure=NULL"
                }
                ("resume", Some("paused")) => "",
                _ => return Err(invalid()),
            };
            if !command.is_empty() {
                sqlx::query(&format!(
                    "{command} WHERE document_id=$1 AND source_id=$2 AND template_id=$3"
                ))
                .bind(doc)
                .bind(source)
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
                return Ok(());
            }
            (
                current.get("frequency"),
                current.get("day"),
                current.get("minute"),
            )
        }
        _ => return Err(invalid()),
    };
    let next = next_after(now, frequency, day, minute)?;
    // 새 설정·재개는 현재 사용자가 승인한다. 실패 재시도는 기존 등록자와 회차 그대로다.
    sqlx::query(
        "INSERT INTO docs_row_repeats(document_id,source_id,template_id,member_id,template_seq,frequency,day,minute,next_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT(document_id,source_id,template_id) DO UPDATE SET
         member_id=excluded.member_id, template_seq=excluded.template_seq,frequency=excluded.frequency,
         day=excluded.day,minute=excluded.minute,next_at=excluded.next_at,state='active',failure=NULL"
    ).bind(doc).bind(source).bind(id).bind(access.member_id).bind(current.get::<i64,_>("defined_seq"))
        .bind(frequency).bind(day).bind(minute).bind(next).execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

// 먼저 문서를 잠가 일반 편집과 같은 순서를 지킨다. 트랜잭션 종료 전까지 다른 워커는 이 문서를 건너뛴다.
pub async fn tick(pool: &PgPool) -> Result<(), DomainError> {
    for _ in 0..32 {
        let mut tx = pool.begin().await.map_err(db_error)?;
        let Some(doc) = sqlx::query_scalar::<_, Uuid>(
            "SELECT d.id FROM docs_row_repeats r JOIN docs_documents d ON d.id=r.document_id
             WHERE r.state='active' AND r.next_at<=now() ORDER BY r.next_at,d.id
             LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        else {
            break;
        };
        let Some(job)=sqlx::query(
            "SELECT r.*, t.defined_seq, db.page_id FROM docs_row_repeats r
             JOIN docs_row_templates t ON t.document_id=r.document_id AND t.source_id=r.source_id AND t.id=r.template_id
             JOIN docs_databases db ON db.document_id=r.document_id AND db.id=r.source_id
             WHERE r.document_id=$1 AND r.state='active' AND r.next_at<=now()
             ORDER BY r.next_at,r.template_id LIMIT 1 FOR UPDATE OF r"
        ).bind(doc).fetch_optional(&mut *tx).await.map_err(db_error)? else {continue;};
        let source: Uuid = job.get("source_id");
        let id: Uuid = job.get("template_id");
        let mut attempt = tx.begin().await.map_err(db_error)?;
        match execute(&mut attempt, &job).await {
            Ok((created, next)) => {
                attempt.commit().await.map_err(db_error)?;
                sqlx::query(
                    "UPDATE docs_row_repeats SET last_at=$5,next_at=$4
                    WHERE document_id=$1 AND source_id=$2 AND template_id=$3",
                )
                .bind(doc)
                .bind(source)
                .bind(id)
                .bind(next)
                .bind(created)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            Err(err) => {
                attempt.rollback().await.map_err(db_error)?;
                let failure = if matches!(err, DomainError::Internal(_)) {
                    "save"
                } else {
                    "access"
                };
                sqlx::query(
                    "UPDATE docs_row_repeats SET state='failed',failure=$4
                    WHERE document_id=$1 AND source_id=$2 AND template_id=$3",
                )
                .bind(doc)
                .bind(source)
                .bind(id)
                .bind(failure)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
        }
        tx.commit().await.map_err(db_error)?;
    }
    properties::automations::tick(pool).await
}

async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    job: &sqlx::postgres::PgRow,
) -> Result<(DateTime<Utc>, DateTime<Utc>), DomainError> {
    let doc: Uuid = job.get("document_id");
    let page: Uuid = job.get("page_id");
    let source: Uuid = job.get("source_id");
    let actor: Uuid = job.get("member_id");
    let template: Uuid = job.get("template_id");
    if job.get::<i64, _>("defined_seq") != job.get::<i64, _>("template_seq") {
        return Err(invalid());
    }
    let (access, head, file) = execution_access(tx, doc, page, actor).await?;
    let seq = head.head_seq;
    // DB가 확인한 예약 시각보다 이전으로 돌아가지 않는다. 워커 간 시계 차이로 같은 회차를 다시 선택하지 않는다.
    let now: DateTime<Utc> =
        sqlx::query_scalar("SELECT GREATEST(clock_timestamp(),$1::timestamptz)")
            .bind(job.get::<DateTime<Utc>, _>("next_at"))
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    let next = next_after(now, job.get("frequency"), job.get("day"), job.get("minute"))?;
    let page_id =
        properties::row_templates::scheduled(tx, access, &head, source, template, now).await?;
    properties::automations::fire(tx, doc, source, seq + 1, Some(actor), None).await?;
    properties::calculations::refresh(
        tx,
        doc,
        &BlockOperation::Database {
            source_id: source,
            inline: false,
            linked: false,
            change: DatabaseChange::ApplyRowTemplate {
                template_id: template,
                page_id,
            },
        },
    )
    .await?;
    approve(
        tx,
        access,
        file,
        seq,
        r#"{"action":"database","repeat":true}"#,
    )
    .await?;
    Ok((now, next))
}

pub(super) async fn approve(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    file: Uuid,
    seq: i64,
    operation: &str,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let actor = access.member_id;
    let page = access.page_id.ok_or_else(invalid)?;
    let recorded=sqlx::query(
        "INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation,page_id)
         SELECT $1,$2+1,$3,gen_random_uuid(),id,$2,'',$4,$5,$6 FROM docs_blocks WHERE document_id=$1 AND page_id=$6 AND position=0 AND parent_id IS NULL"
    ).bind(doc).bind(seq).bind(actor).bind(Sha256::digest([]).to_vec()).bind(operation)
        .bind(page).execute(&mut **tx).await.map_err(db_error)?;
    if recorded.rows_affected() != 1 {
        return Err(invalid());
    }
    sqlx::query("UPDATE docs_documents SET head_seq=$2,structure_seq=$2 WHERE id=$1")
        .bind(doc)
        .bind(seq + 1)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query("UPDATE drive_items SET updated_at=now() WHERE id=$1")
        .bind(file)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}

// 문서 잠금을 획득한 호출자만 사용한다. 자동화와 반복 예약 모두 현재 권한으로 실행한다.
pub(super) async fn execution_access(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Uuid,
    actor: Uuid,
) -> Result<(DocumentAccess, DocumentHead, Uuid), DomainError> {
    let (file,owner,seq):(Uuid,Uuid,i64)=sqlx::query_as(
        "SELECT i.id,i.owner_id,d.head_seq FROM docs_documents d JOIN drive_items i ON i.id=d.file_id
         JOIN members m ON m.id=$2 JOIN members o ON o.id=i.owner_id
         JOIN services s ON s.slug='naru-docs' AND s.kind='native' AND s.visible
         WHERE d.id=$1 AND d.schema_version=1 AND i.kind='file' AND i.trashed_at IS NULL
         AND m.withdrawn_at IS NULL AND m.purged_at IS NULL AND NOT m.suspended
         AND o.withdrawn_at IS NULL AND o.purged_at IS NULL AND NOT o.suspended
         FOR UPDATE OF i FOR SHARE OF m,o,s"
    ).bind(doc).bind(actor).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
    // 상위 폴더의 이동·휴지통 처리와 같은 시점에 실행하지 않는다.
    let mut seen = std::collections::HashSet::new();
    let mut cursor = Some(file);
    while let Some(id) = cursor {
        if !seen.insert(id) {
            return Err(unavailable());
        }
        cursor=sqlx::query_scalar("SELECT parent_id FROM drive_items WHERE id=$1 AND trashed_at IS NULL AND owner_id=$2 FOR SHARE")
            .bind(id).bind(owner).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
    }
    let access = DocumentAccess {
        document_id: doc,
        member_id: actor,
        page_id: Some(page),
        session_id: Uuid::nil(),
    };
    let (_, mut head) =
        PgDocsRepository::authorize_locked(tx, access, true, file, owner, seq).await?;
    if !head.is_owner {
        properties::calculations::restrictions(tx, access, &mut head).await?;
    }
    Ok((access, head, file))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn next_korean_occurrence() {
        let next = |s: &str, f: &str, d| {
            next_after(s.parse().unwrap(), f, d, 0)
                .unwrap()
                .to_rfc3339()
        };
        assert_eq!(
            next("2028-01-30T15:00:00Z", "monthly", 31),
            "2028-02-28T15:00:00+00:00"
        );
        assert_eq!(
            next("2028-02-28T15:00:00Z", "monthly", 31),
            "2028-03-30T15:00:00+00:00"
        );
        assert_eq!(
            next("2027-02-01T03:00:00Z", "monthly", 31),
            "2027-02-27T15:00:00+00:00"
        );
        assert_eq!(
            next("2028-02-27T15:00:00Z", "weekly", 1),
            "2028-03-05T15:00:00+00:00"
        );
        assert_eq!(
            next("2027-12-31T14:59:59Z", "daily", 0),
            "2027-12-31T15:00:00+00:00"
        );
    }
}
