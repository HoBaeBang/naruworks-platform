use super::*;
use chrono::{DateTime, NaiveDate, Utc};
use naru_core::application::docs::{Automation, AutomationRun, PageState};
use sqlx::{Acquire, postgres::PgRow};

pub(super) fn in_use() -> DomainError {
    DomainError::Conflict {
        code: "AUTOMATION_IN_USE",
        message: "자동화에서 이 열이나 선택지를 먼저 해제해 주세요.".into(),
    }
}

async fn available(tx: &mut Transaction<'_, Postgres>) -> Result<bool, DomainError> {
    sqlx::query_scalar("SELECT to_regclass('docs_automations') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    sources: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
    actor: Uuid,
    head: &DocumentHead,
) -> Result<(), DomainError> {
    if !head.can_edit || !available(tx).await? {
        return Ok(());
    }
    let allowed: Vec<_> = index
        .values()
        .filter_map(|page| {
            let source = page.source_id?;
            (page.title_property_id.is_some()
                && sources.contains(&source)
                && page.effective == PageState::Active
                && !page.row_read_only
                && (head.is_owner
                    || (page.shared_structure_editable != Some(false)
                        && !head.limited_sources.contains(&source)
                        && !head.rows.sources.contains(&source))))
            .then_some(source)
        })
        .collect();
    if allowed.is_empty() {
        return Ok(());
    }
    let rules=sqlx::query("SELECT a.*,d.page_id,t.defined_seq IS DISTINCT FROM a.template_seq AS template_changed,COALESCE(a.option_id::text,a.argument) AS value FROM docs_automations a
        JOIN docs_databases d ON d.document_id=a.document_id AND d.id=a.source_id
        LEFT JOIN docs_row_templates t ON t.document_id=a.document_id AND t.source_id=a.source_id AND t.id=a.template_id
        WHERE a.document_id=$1 AND a.source_id=ANY($2) ORDER BY a.defined_seq")
        .bind(doc).bind(&allowed).fetch_all(&mut **tx).await.map_err(db_error)?;
    if rules.is_empty() {
        return Ok(());
    }
    let history=sqlx::query("SELECT a.id,c.created_at,h.*,COALESCE(r.edited_seq,0)=COALESCE(h.row_seq,h.event_seq) AS unchanged,a.defined_seq<>h.defined_seq AS previous,
        NOT h.superseded AND NOT EXISTS(SELECT 1 FROM docs_automation_runs n WHERE n.document_id=a.document_id AND n.source_id=a.source_id
        AND n.rule_id=a.id AND n.event_seq=h.event_seq AND n.attempt_seq>h.attempt_seq) AS latest
        FROM docs_automations a CROSS JOIN LATERAL (
        SELECT * FROM docs_automation_runs WHERE document_id=a.document_id AND source_id=a.source_id AND rule_id=a.id
        ORDER BY attempt_seq DESC LIMIT 20) h
        JOIN docs_changes c ON c.document_id=a.document_id AND c.seq=h.attempt_seq
        JOIN docs_rows r ON r.document_id=a.document_id AND r.id=h.row_id
        WHERE a.document_id=$1 AND a.source_id=ANY($2) ORDER BY h.attempt_seq DESC")
        .bind(doc).bind(&allowed).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut logs = HashMap::<Uuid, Vec<AutomationRun>>::new();
    for h in history {
        let failure: Option<String> = h.get("failure");
        let event_seq = h.get("event_seq");
        let previous_definition: bool = h.get("previous");
        logs.entry(h.get("id")).or_default().push(AutomationRun {
            row_id: h.get("row_id"),
            created_row_id: h.get("created_row_id"),
            due_on: h
                .get::<Option<NaiveDate>, _>("due_on")
                .map(|d| d.to_string()),
            at: h.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
            event_seq,
            attempt_seq: h.get("attempt_seq"),
            retryable: failure.is_some()
                && !previous_definition
                && h.get::<bool, _>("latest")
                && h.get::<bool, _>("unchanged"),
            failure,
            previous_definition,
        });
    }
    for a in rules {
        let page = index
            .get_mut(&a.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?;
        let id = a.get("id");
        page.automations.push(Automation {
            id,
            name: a.get("name"),
            watch_id: a.get("watch_id"),
            field_id: a.get("field_id"),
            template_id: a.get("template_id"),
            template_changed: a.get("template_changed"),
            due_minute: a.get("due_minute"),
            notify: a.get("notify"),
            assignee_id: a.get("assignee_id"),
            argument: a.get("value"),
            paused: a.get("paused"),
            mine: a.get::<Uuid, _>("member_id") == actor,
            runs: logs.remove(&id).unwrap_or_default(),
        });
    }
    Ok(())
}

pub(super) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    replay: Option<i64>,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    row_templates::authorize(tx, access, head, page, source, true).await?;
    let doc = access.document_id;
    let seq = head.head_seq + 1;
    let id = match change {
        SaveAutomation { rule_id, .. } => *rule_id,
        ChangeAutomation { rule_id, .. } => Some(*rule_id),
        _ => return Err(invalid()),
    };
    let rule = if let Some(id) = id {
        let found=sqlx::query("SELECT a.*,d.page_id FROM docs_automations a JOIN docs_databases d ON d.document_id=a.document_id AND d.id=a.source_id
           WHERE a.document_id=$1 AND a.source_id=$2 AND a.id=$3")
           .bind(doc).bind(source).bind(id).fetch_optional(&mut **tx).await.map_err(db_error)?;
        if found.is_none()
            && replay.is_some()
            && matches!(change,ChangeAutomation{transition,..} if transition=="remove")
        {
            return Ok(());
        }
        let a = found.ok_or_else(invalid)?;
        if !head.is_owner && a.get::<Uuid, _>("member_id") != access.member_id {
            return Err(rows::forbidden());
        }
        Some(a)
    } else {
        None
    };
    if replay.is_some() {
        return Ok(());
    }
    if let SaveAutomation {
        name: raw,
        watch_id,
        field_id,
        template_id,
        due_minute,
        notify,
        assignee_id,
        argument,
        ..
    } = change
    {
        let name = raw.trim();
        if name.is_empty()
            || name.chars().count() > 80
            || raw.contains(char::is_control)
            || (field_id.is_some() && watch_id == field_id)
            || [field_id.is_some(), template_id.is_some(), notify.is_some()]
                .into_iter()
                .filter(|v| *v)
                .count()
                != 1
            || !matches!(
                (notify.as_deref(), assignee_id),
                (None | Some("creator"), None) | (Some("assignee"), Some(_))
            )
            || (assignee_id.is_some() && watch_id.is_none())
        {
            return Err(invalid());
        }
        if id.is_none() && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM docs_automations WHERE document_id=$1 AND source_id=$2 OFFSET 31)")
            .bind(doc).bind(source).fetch_one(&mut **tx).await.map_err(db_error)?{return Err(invalid())}
        let (kind, option, template_seq) = if notify.is_some() {
            if !argument.is_empty() {
                return Err(invalid());
            }
            (None, None, None)
        } else if let Some(template) = template_id {
            if !argument.is_empty() || due_minute.is_some() {
                return Err(invalid());
            }
            let version:i64=sqlx::query_scalar("SELECT defined_seq FROM docs_row_templates WHERE document_id=$1 AND source_id=$2 AND id=$3")
                .bind(doc).bind(source).bind(template).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
            (None, None, Some(version))
        } else {
            let kind: String = sqlx::query_scalar(
                "SELECT kind FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=$3",
            )
            .bind(doc)
            .bind(source)
            .bind(field_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?
            .ok_or_else(invalid)?;
            let option = match actions::argument(&kind, argument)? {
                PropertyValue::Options(ids) => Some(ids[0]),
                _ => None,
            };
            (Some(kind), option, None)
        };
        let watch_kind:Option<String>=sqlx::query_scalar("SELECT kind FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=$3
          AND kind IN ('text','number','checkbox','select','status','date','dateRange','multiSelect','url','phone','email','assignee','location','place')")
            .bind(doc).bind(source).bind(watch_id).fetch_optional(&mut **tx).await.map_err(db_error)?;
        if watch_kind.is_some() != watch_id.is_some()
            || due_minute
                .is_some_and(|m| !(0..1440).contains(&m) || watch_kind.as_deref() != Some("date"))
        {
            return Err(invalid());
        }
        sqlx::query("INSERT INTO docs_automations(document_id,source_id,id,member_id,defined_seq,name,watch_id,watch_kind,field_id,field_kind,argument,option_id,
             template_id,template_seq,due_minute,eligible_from,notify,assignee_id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,
                 CASE WHEN $15::int IS NOT NULL THEN (now() AT TIME ZONE 'Asia/Seoul')::date END,$16,$17)
             ON CONFLICT(document_id,source_id,id) DO UPDATE SET member_id=excluded.member_id,defined_seq=excluded.defined_seq,
             name=excluded.name,watch_id=excluded.watch_id,watch_kind=excluded.watch_kind,field_id=excluded.field_id,
             field_kind=excluded.field_kind,argument=excluded.argument,option_id=excluded.option_id,
             template_id=excluded.template_id,template_seq=excluded.template_seq,
             due_minute=excluded.due_minute,eligible_from=excluded.eligible_from,last_deferred_at=NULL,notify=excluded.notify,assignee_id=excluded.assignee_id")
             .bind(doc).bind(source).bind(id.unwrap_or_else(Uuid::new_v4)).bind(access.member_id).bind(seq).bind(name)
             .bind(watch_id).bind(watch_kind).bind(field_id).bind(kind).bind(if option.is_some(){""}else{argument}).bind(option).bind(template_id).bind(template_seq).bind(due_minute).bind(notify).bind(assignee_id)
             .execute(&mut **tx).await.map_err(|e|if e.as_database_error().is_some_and(|d|d.is_foreign_key_violation()){invalid()}else{db_error(e)})?;
        return Ok(());
    }
    let ChangeAutomation {
        transition,
        attempt_seq,
        rule_id,
    } = change
    else {
        return Err(invalid());
    };
    let rule = rule.ok_or_else(invalid)?;
    let paused = rule.get("paused");
    let sql = match (transition.as_str(), paused, attempt_seq) {
        ("pause", false, None) => "UPDATE docs_automations SET paused=true",
        ("resume", true, None) => {
            ensure_template(tx, &rule).await?;
            "UPDATE docs_automations SET paused=false,last_deferred_at=NULL,
                eligible_from=CASE WHEN due_minute IS NOT NULL THEN (now() AT TIME ZONE 'Asia/Seoul')::date END"
        }
        ("remove", _, None) => "DELETE FROM docs_automations",
        ("retry", false, Some(previous)) => {
            let event=sqlx::query("SELECT h.row_id,h.event_seq,h.event_actor,h.due_on FROM docs_automation_runs h
                JOIN docs_rows r ON r.document_id=h.document_id AND r.id=h.row_id AND COALESCE(r.edited_seq,0)=COALESCE(h.row_seq,h.event_seq)
                WHERE h.document_id=$1 AND h.source_id=$2 AND h.rule_id=$3 AND h.attempt_seq=$4 AND h.defined_seq=$5
                AND h.failure IS NOT NULL AND NOT h.superseded AND NOT EXISTS(SELECT 1 FROM docs_automation_runs n
                WHERE n.document_id=$1 AND n.source_id=$2 AND n.rule_id=$3 AND n.event_seq=h.event_seq AND n.attempt_seq>$4)")
                .bind(doc).bind(source).bind(rule_id).bind(previous).bind(rule.get::<i64,_>("defined_seq"))
                .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
            return attempt(
                tx,
                &rule,
                event.get("row_id"),
                event.get("event_actor"),
                event.get("event_seq"),
                seq,
                event.get("due_on"),
            )
            .await;
        }
        _ => return Err(invalid()),
    };
    sqlx::query(&format!(
        "{sql} WHERE document_id=$1 AND source_id=$2 AND id=$3"
    ))
    .bind(doc)
    .bind(source)
    .bind(rule_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

// 최초 승인에서만 한 번 조회한다. 기본값이 있는 새 행은 추가로만 분류한다.
// 일정 연동으로 이동한 다른 행은 제외한다. SQL 결과를 모두 확정한 뒤 정의 순서로 실행하므로 규칙끼리 다시 발동하지 않는다.
pub(in crate::persistence::docs_repo) async fn fire(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    seq: i64,
    actor: Option<Uuid>,
    edited_row: Option<Uuid>,
) -> Result<(), DomainError> {
    if !available(tx).await? {
        return Ok(());
    }
    // 최초 입력자와 생성 경로만 남긴다. 연동으로 이동한 후행 작업은 직접 편집될 때까지 제외한다.
    sqlx::query(
        "UPDATE docs_property_values v SET date_actor=$4,
            automatic_date=r.created_seq IS DISTINCT FROM $3 AND r.id IS DISTINCT FROM $5
        FROM docs_rows r WHERE r.document_id=$1 AND r.source_id=$2 AND r.edited_seq=$3
            AND v.document_id=r.document_id AND v.row_id=r.id AND v.kind='date'
            AND (r.created_seq=$3 OR r.edited_property_id=v.property_id)",
    )
    .bind(doc)
    .bind(source)
    .bind(seq)
    .bind(actor)
    .bind(edited_row)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let rules=sqlx::query("SELECT a.*,r.source_page_id AS page_id,r.id AS row_id FROM docs_automations a
        JOIN docs_rows r ON r.document_id=a.document_id AND r.source_id=a.source_id AND r.edited_seq=$3
        WHERE a.document_id=$1 AND a.source_id=$2 AND NOT a.paused AND a.due_minute IS NULL AND
        ((r.created_seq=$3 AND a.watch_id IS NULL) OR (r.id=$4 AND r.created_seq IS DISTINCT FROM $3 AND r.edited_property_id=a.watch_id))
        ORDER BY a.defined_seq")
        .bind(doc).bind(source).bind(seq).bind(edited_row).fetch_all(&mut **tx).await.map_err(db_error)?;
    for a in rules {
        attempt(tx, &a, a.get("row_id"), actor, seq, seq, None).await?
    }
    Ok(())
}

async fn attempt(
    tx: &mut Transaction<'_, Postgres>,
    rule: &PgRow,
    row: Uuid,
    actor: Option<Uuid>,
    event: i64,
    seq: i64,
    due_on: Option<NaiveDate>,
) -> Result<(), DomainError> {
    let mut savepoint = tx.begin().await.map_err(db_error)?;
    let (failure, created) = match execute(&mut savepoint, rule, row, actor, event, seq).await {
        Ok(created) => {
            savepoint.commit().await.map_err(db_error)?;
            (None, created)
        }
        Err(e) => {
            savepoint.rollback().await.map_err(db_error)?;
            (
                Some(if matches!(e, DomainError::Internal(_)) {
                    "save"
                } else {
                    "access"
                }),
                None,
            )
        }
    };
    // 같은 사건에서 더 늦게 성공한 규칙의 값을 과거 실패 재시도로 덮어쓰지 않는다.
    if failure.is_none() && rule.get::<Option<Uuid>, _>("field_id").is_some() && event == seq {
        sqlx::query("UPDATE docs_automation_runs h SET superseded=true FROM docs_automations a
            WHERE h.document_id=$1 AND h.source_id=$2 AND h.event_seq=$3 AND h.failure IS NOT NULL
              AND a.document_id=h.document_id AND a.source_id=h.source_id AND a.id=h.rule_id AND a.field_id=$4")
            .bind(rule.get::<Uuid,_>("document_id")).bind(rule.get::<Uuid,_>("source_id"))
            .bind(event).bind(rule.get::<Uuid,_>("field_id")).execute(&mut **tx).await.map_err(db_error)?;
    }
    sqlx::query("INSERT INTO docs_automation_runs(document_id,source_id,rule_id,row_id,event_seq,attempt_seq,event_actor,defined_seq,failure,created_row_id,due_on,row_seq)
        SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,COALESCE(edited_seq,0)
        FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND id=$4")
        .bind(rule.get::<Uuid,_>("document_id")).bind(rule.get::<Uuid,_>("source_id")).bind(rule.get::<Uuid,_>("id"))
        .bind(row).bind(event).bind(seq).bind(actor).bind(rule.get::<i64,_>("defined_seq")).bind(failure).bind(created).bind(due_on)
        .execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

async fn ensure_template(
    tx: &mut Transaction<'_, Postgres>,
    rule: &PgRow,
) -> Result<(), DomainError> {
    if let Some(template) = rule.get::<Option<Uuid>, _>("template_id") {
        sqlx::query("SELECT 1 FROM docs_row_templates WHERE document_id=$1 AND source_id=$2 AND id=$3 AND defined_seq=$4")
            .bind(rule.get::<Uuid,_>("document_id")).bind(rule.get::<Uuid,_>("source_id")).bind(template)
            .bind(rule.get::<i64,_>("template_seq")).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
    }
    Ok(())
}

async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    rule: &PgRow,
    row: Uuid,
    actor: Option<Uuid>,
    event: i64,
    seq: i64,
) -> Result<Option<Uuid>, DomainError> {
    let doc = rule.get("document_id");
    let source = rule.get("source_id");
    let page = rule.get("page_id");
    let member = rule.get("member_id");
    let (access, head, _) = docs_repeat::execution_access(tx, doc, page, member).await?;
    if head.head_seq + 1 != seq {
        return Err(resync());
    }
    row_templates::authorize(tx, access, &head, page, source, true).await?;
    if rule.get::<Option<&str>, _>("notify").is_some() {
        notifications::deliver(tx, rule, row, actor, event, seq).await?;
        return Ok(None);
    }
    if let Some(template_id) = rule.get::<Option<Uuid>, _>("template_id") {
        ensure_template(tx, rule).await?;
        // 재시도 시에도 원인 행과 원래 편집자가 접근 가능한 원본만 사용한다.
        let origin: Uuid = sqlx::query_scalar(
            "SELECT page_id FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(row)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(invalid)?;
        pages::ensure_active(tx, doc, Some(origin)).await?;
        if let Some(actor) = actor.filter(|id| *id != member) {
            let (_, editor, _) = docs_repeat::execution_access(tx, doc, page, actor).await?;
            if editor.limited_sources.contains(&source) || editor.rows.sources.contains(&source) {
                return Err(rows::forbidden());
            }
        }
        let now = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
        let page_id = row_templates::scheduled(tx, access, &head, source, template_id, now).await?;
        calculations::refresh(
            tx,
            doc,
            &BlockOperation::Database {
                source_id: source,
                inline: false,
                linked: false,
                change: DatabaseChange::ApplyRowTemplate {
                    template_id,
                    page_id,
                },
            },
        )
        .await?;
        let created = sqlx::query_scalar(
            "SELECT id FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND page_id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(page_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE docs_property_values SET automatic_date=true
            WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND kind='date'",
        )
        .bind(doc)
        .bind(source)
        .bind(created)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        return Ok(Some(created));
    }
    let arg = rule
        .get::<Option<Uuid>, _>("option_id")
        .map(|id| id.to_string())
        .unwrap_or_else(|| rule.get("argument"));
    let set = DatabaseChange::SetValue {
        row_id: row,
        property_id: rule.get("field_id"),
        value: actions::argument(rule.get("field_kind"), &arg)?,
    };
    // 폼은 질문을 승인한 새 행만 처리한다. 일반 변경은 최초 편집자의 권한도 재시도까지 유지해야 한다.
    if let Some(actor) = actor.filter(|id| *id != member) {
        let (_, editor, _) = docs_repeat::execution_access(tx, doc, page, actor).await?;
        columns::authorize(tx, doc, source, actor, &set, &editor).await?;
        if let Some(property_id) = rule.get("watch_id") {
            columns::authorize(
                tx,
                doc,
                source,
                actor,
                &DatabaseChange::ClearValue {
                    row_id: row,
                    property_id,
                },
                &editor,
            )
            .await?;
        }
    }
    super::apply(tx, doc, page, source, &set, member, &head).await?;
    if rule.get::<&str, _>("field_kind") == "number" {
        calculations::refresh(
            tx,
            doc,
            &BlockOperation::Database {
                source_id: source,
                inline: false,
                linked: false,
                change: set,
            },
        )
        .await?;
    }
    Ok(None)
}

// 반복 예약과 같은 워커 주기에서 처리한다. 한 회차를 확정할 때마다 문서 잠금을 반환한다.
pub(in crate::persistence::docs_repo) async fn tick(pool: &PgPool) -> Result<(), DomainError> {
    let mut deferred = Vec::<Uuid>::new();
    for _ in 0..32 {
        let mut tx = pool.begin().await.map_err(db_error)?;
        let Some(candidate) = sqlx::query(
            "SELECT a.document_id,a.source_id,a.id,a.row_id,a.defined_seq
            FROM docs_automation_due a
            JOIN docs_documents d ON d.id=a.document_id
            JOIN services s ON s.slug='naru-docs' AND s.visible AND s.kind='native'
            WHERE NOT (a.id=ANY($1))
            ORDER BY a.last_deferred_at NULLS FIRST,a.due_date,a.due_minute,a.defined_seq,a.row_id
            LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
        )
        .bind(&deferred)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        else {
            break;
        };
        let doc = candidate.get("document_id");
        let source: Uuid = candidate.get("source_id");
        let id = candidate.get("id");
        let row = candidate.get("row_id");
        // 선행 편집이 먼저 확정된 경우 날짜·규칙·일시 정지·기존 이력을 다시 판정한다.
        let Some(job) = sqlx::query(
            "SELECT a.*,d.page_id,d.date_actor,d.due_date FROM docs_automation_due d JOIN docs_automations a
             ON a.document_id=d.document_id AND a.source_id=d.source_id AND a.id=d.id
            WHERE d.document_id=$1 AND d.source_id=$2 AND d.id=$3 AND d.row_id=$4 AND d.defined_seq=$5",
        )
        .bind(doc)
        .bind(source)
        .bind(id)
        .bind(row)
        .bind(candidate.get::<i64, _>("defined_seq"))
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        else {
            continue;
        };
        let actor = job.get("member_id");
        let page = job.get("page_id");
        let (access, head, file) =
            match docs_repeat::execution_access(&mut tx, doc, page, actor).await {
                Ok(context) => context,
                Err(e @ DomainError::Internal(_)) => return Err(e),
                Err(_) => {
                    // 문서 접근권이 없으면 승인 기록도 작성하지 않는다. 다음 주기에는 미확인 규칙을 먼저 검사한다.
                    sqlx::query(
                        "UPDATE docs_automations SET last_deferred_at=clock_timestamp()
                    WHERE document_id=$1 AND source_id=$2 AND id=$3",
                    )
                    .bind(doc)
                    .bind(source)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    deferred.push(id);
                    tx.commit().await.map_err(db_error)?;
                    continue;
                }
            };
        let seq = head.head_seq + 1;
        attempt(
            &mut tx,
            &job,
            row,
            job.get("date_actor"),
            seq,
            seq,
            Some(job.get("due_date")),
        )
        .await?;
        docs_repeat::approve(
            &mut tx,
            access,
            file,
            head.head_seq,
            r#"{"action":"database","scheduled":true}"#,
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
    }
    Ok(())
}
