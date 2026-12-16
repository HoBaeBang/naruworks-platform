use super::*;
use chrono::{DateTime, NaiveDate, Utc};
use naru_core::application::docs::{Button, ButtonRun, PageState, Verification};

pub(super) fn in_use() -> DomainError {
    DomainError::Conflict {
        code: "BUTTON_IN_USE",
        message: "버튼 설정에서 이 열이나 선택지를 먼저 해제해 주세요.".into(),
    }
}

pub(super) fn argument(kind: &str, arg: &str) -> Result<PropertyValue, DomainError> {
    let value = match kind {
        "number" | "text" => PropertyValue::Text(arg.into()),
        "checkbox" => PropertyValue::Checked(arg.parse().map_err(|_| invalid())?),
        "status" | "select" => {
            return Ok(PropertyValue::Options(vec![
                arg.parse().map_err(|_| invalid())?,
            ]));
        }
        _ => return Err(invalid()),
    };
    valid(kind, &value).then_some(value).ok_or_else(invalid)
}

// 정의 시점과 실행 시점에 같은 허용 목록을 사용한다. 제목만 새 행을 만든다.
pub(super) async fn define(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    seq: i64,
) -> Result<(), DomainError> {
    let DatabaseChange::SaveButton {
        property_id,
        name: raw,
        field_id,
        argument: arg,
        paused,
    } = change
    else {
        return Err(invalid());
    };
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
    let mut option = None;
    let value = if kind == "title" {
        pages::title(arg)?
    } else if let PropertyValue::Options(ids) = argument(&kind, arg)? {
        option = Some(ids[0]);
        ""
    } else {
        arg
    };
    let id: Uuid = if let Some(id) = property_id {
        sqlx::query_scalar("UPDATE docs_properties SET name=$4 WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind='button' RETURNING id")
            .bind(doc).bind(source).bind(id).bind(name(raw)?).fetch_optional(&mut **tx).await.map_err(entry_error)?.ok_or_else(invalid)?
    } else {
        sqlx::query_scalar("INSERT INTO docs_properties(document_id,source_id,kind,name) VALUES ($1,$2,'button',$3) RETURNING id")
            .bind(doc).bind(source).bind(name(raw)?).fetch_one(&mut **tx).await.map_err(entry_error)?
    };
    sqlx::query("INSERT INTO docs_buttons(document_id,source_id,property_id,field_id,field_kind,argument,option_id,paused,defined_seq)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(document_id,property_id) DO UPDATE SET
        field_id=excluded.field_id,field_kind=excluded.field_kind,argument=excluded.argument,
        option_id=excluded.option_id,paused=excluded.paused,defined_seq=excluded.defined_seq")
        .bind(doc).bind(source).bind(id).bind(field_id).bind(kind).bind(value).bind(option).bind(paused).bind(seq)
        .execute(&mut **tx).await.map_err(|e| {
            if e.as_database_error().is_some_and(|d| d.is_foreign_key_violation()) {
                invalid()
            } else {
                db_error(e)
            }
        })?;
    Ok(())
}

pub(crate) fn handles(change: &DatabaseChange) -> bool {
    use DatabaseChange::*;
    matches!(
        change,
        SaveAutomation { .. }
            | ChangeAutomation { .. }
            | SetRowRepeat { .. }
            | ChangeRowRepeat { .. }
            | SaveRowTemplate { .. }
            | DeleteRowTemplate { .. }
            | ApplyRowTemplate { .. }
            | SaveSprint { .. }
            | ChangeSprint { .. }
            | AssignSprint { .. }
            | SetTaskLink { .. }
            | SetReaction { .. }
            | VerifyRow { .. }
            | CancelVerification { .. }
            | RunButton { .. }
    )
}

async fn verify(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    row: Uuid,
    prop: Uuid,
    change: &DatabaseChange,
    seq: i64,
) -> Result<(), DomainError> {
    let result = match change {
        DatabaseChange::VerifyRow { expires_on, .. } => {
            let date = NaiveDate::parse_from_str(expires_on, "%Y-%m-%d").map_err(|_| invalid())?;
            if expires_on.len() != 10 || date.to_string() != *expires_on {
                return Err(invalid());
            }
            sqlx::query("INSERT INTO docs_verifications(document_id,source_id,row_id,property_id,approved_seq,expires_on)
                SELECT $1,$2,$3,$4,$5,$6 WHERE $6 >= (statement_timestamp() AT TIME ZONE 'Asia/Seoul')::date
                ON CONFLICT(document_id,property_id,row_id) DO UPDATE SET
                approved_seq=excluded.approved_seq,expires_on=excluded.expires_on,cancelled=false")
                .bind(doc).bind(source).bind(row).bind(prop).bind(seq).bind(date).execute(&mut **tx).await
        }
        DatabaseChange::CancelVerification { .. } => sqlx::query("UPDATE docs_verifications SET cancelled=true,approved_seq=$5
            WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND property_id=$4 AND NOT cancelled")
            .bind(doc).bind(source).bind(row).bind(prop).bind(seq).execute(&mut **tx).await,
        _ => return Err(invalid()),
    };
    let result = result.map_err(db_error)?;
    if result.rows_affected() != 1 {
        return Err(DomainError::Unprocessable {
            code: "INVALID_VERIFICATION",
            message: "검증 상태와 한국시간 기준 만료일을 확인해 주세요.".into(),
        });
    }
    sqlx::query(
        "UPDATE docs_rows SET edited_seq=$3,edited_property_id=$4 WHERE document_id=$1 AND id=$2",
    )
    .bind(doc)
    .bind(row)
    .bind(seq)
    .bind(prop)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub(crate) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    replay: Option<i64>,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    let doc = access.document_id;
    let actor = access.member_id;
    if matches!(change, SaveAutomation { .. } | ChangeAutomation { .. }) {
        return automations::edit(tx, access, head, page, source, change, replay).await;
    }
    if matches!(
        change,
        SetRowRepeat { .. }
            | ChangeRowRepeat { .. }
            | SaveRowTemplate { .. }
            | DeleteRowTemplate { .. }
            | ApplyRowTemplate { .. }
    ) {
        return row_templates::edit(tx, access, head, page, source, change, replay).await;
    }
    if matches!(
        change,
        SaveSprint { .. } | ChangeSprint { .. } | AssignSprint { .. }
    ) {
        return sprints::edit(tx, access, head, page, source, change, replay.is_some()).await;
    }
    if matches!(change, SetTaskLink { .. }) {
        return tasks::edit(tx, access, head, page, source, change, replay.is_some()).await;
    }
    if matches!(change, SetReaction { .. }) {
        return reactions::edit(tx, access, head, page, source, change, replay.is_some()).await;
    }
    let (row, prop) = match change {
        VerifyRow {
            row_id,
            property_id,
            ..
        }
        | CancelVerification {
            row_id,
            property_id,
        }
        | RunButton {
            row_id,
            property_id,
            confirm: true,
        } => (*row_id, *property_id),
        _ => return Err(invalid()),
    };
    pages::ensure_active(tx, doc, Some(page)).await?;
    columns::authorize(tx, doc, source, actor, change, head).await?;
    let kind = cell_kind(tx, doc, page, source, row, prop).await?;
    let seq = head.head_seq + 1;
    if !matches!(change, RunButton { .. }) {
        if kind != "verification" {
            return Err(invalid());
        }
        if replay.is_some() {
            return Ok(());
        }
        return verify(tx, doc, source, row, prop, change, seq).await;
    }
    if kind != "button" {
        return Err(invalid());
    }
    let b = sqlx::query("SELECT d.page_id,b.field_id,b.field_kind,COALESCE(b.option_id::text,b.argument) AS argument,b.paused,b.defined_seq
        FROM docs_buttons b JOIN docs_databases d ON d.document_id=b.document_id AND d.id=b.source_id
        WHERE b.document_id=$1 AND b.source_id=$2 AND b.property_id=$3")
        .bind(doc).bind(source).bind(prop).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
    let field = b.get("field_id");
    let kind = b.get::<&str, _>("field_kind");
    let arg = b.get::<&str, _>("argument");
    let origin = b.get("page_id");
    pages::ensure_active(tx, doc, Some(origin)).await?;
    if head.rows.hidden.contains(&origin) || head.rows.read_only.contains(&origin) {
        return Err(rows::forbidden());
    }
    let update = if kind == "title" {
        None
    } else {
        let set = SetValue {
            row_id: row,
            property_id: field,
            value: argument(kind, arg)?,
        };
        columns::authorize(tx, doc, source, actor, &set, head).await?;
        Some(set)
    };
    if b.get::<bool, _>("paused") {
        return Err(DomainError::Conflict {
            code: "BUTTON_PAUSED",
            message: "버튼 실행이 일시중지되었습니다.".into(),
        });
    }
    if let Some(approved) = replay {
        if b.get::<i64, _>("defined_seq") > approved {
            return Err(resync());
        }
        if update.is_none() {
            let id: Uuid = sqlx::query_scalar("SELECT r.page_id FROM docs_button_runs e JOIN docs_rows r ON r.document_id=e.document_id AND r.id=e.created_row_id
                WHERE e.document_id=$1 AND e.approved_seq=$2 AND e.property_id=$3 AND e.row_id=$4")
                .bind(doc).bind(approved).bind(prop).bind(row).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
            if head.rows.hidden.contains(&id) || head.rows.read_only.contains(&id) {
                return Err(rows::forbidden());
            }
            pages::ensure_active(tx, doc, Some(id)).await?;
        }
        return Ok(());
    }
    let created = if let Some(set) = update {
        super::apply(tx, doc, page, source, &set, actor, head).await?;
        None
    } else {
        pages::insert_page(
            tx,
            doc,
            Some(origin),
            Uuid::new_v4(),
            arg,
            Some(source),
            seq,
        )
        .await?
    };
    sqlx::query("INSERT INTO docs_button_runs(document_id,source_id,property_id,row_id,approved_seq,field_id,created_row_id)
        VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(doc).bind(source).bind(prop).bind(row).bind(seq).bind(field).bind(created)
        .execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

// 같은 화면에서 조회가 허용된 두 행과 열의 기록만 돌려준다.
// 접근 제한을 적용한 다음 최근 10건을 고르며 복원용 ZIP에는 모두 남긴다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    scope: &Scope<'_>,
    rows: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
    visible: &[Uuid],
) -> Result<(), DomainError> {
    let package = matches!(scope, Scope::Package);
    let can_edit = match scope {
        Scope::Package => true,
        Scope::Page(current, _, head) => {
            head.can_edit
                && current.is_none_or(|id| {
                    index
                        .get(&id)
                        .is_some_and(|p| p.effective == PageState::Active && !p.row_read_only)
                })
        }
    };
    let allowed_rows: Vec<_> = index.values().filter_map(|p| p.row_id).collect();
    let included: std::collections::HashSet<_> = rows.iter().copied().collect();
    let writable_rows: Vec<_> = index
        .values()
        .filter(|p| package || (p.effective == PageState::Active && !p.row_read_only))
        .filter_map(|p| p.row_id)
        .filter(|r| included.contains(r))
        .collect();
    let mut buttons = Vec::new();
    let configs = sqlx::query("SELECT d.page_id,b.property_id,b.field_id,COALESCE(b.option_id::text,b.argument) AS argument,b.paused
        FROM docs_buttons b JOIN docs_databases d ON d.document_id=b.document_id AND d.id=b.source_id
        WHERE b.document_id=$1 AND b.property_id=ANY($2)")
        .bind(doc).bind(visible).fetch_all(&mut **tx).await.map_err(db_error)?;
    for b in configs {
        let page = index
            .get_mut(&b.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?;
        let id: Uuid = b.get("property_id");
        let field = b.get("field_id");
        let title = page.title_property_id == Some(field);
        let writable = title
            || page
                .properties
                .iter()
                .any(|p| p.id == field && !p.read_only);
        let editable =
            package || (can_edit && page.effective == PageState::Active && !page.row_read_only);
        let prop = page
            .properties
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(invalid)?;
        if !editable || !writable || prop.read_only {
            prop.read_only = true;
            continue;
        }
        prop.button = Some(Button {
            field_id: field,
            argument: b.get("argument"),
            paused: b.get("paused"),
        });
        buttons.push(id);
    }
    if rows.is_empty() {
        return Ok(());
    }
    let data = sqlx::query("SELECT r.page_id,v.property_id,v.cancelled,v.expires_on,c.created_at,
        COALESCE(ms.display_name,m.google_name) AS name,m.withdrawn_at IS NOT NULL AS withdrawn,
        ceil(extract(epoch FROM (((v.expires_on+1)::timestamp AT TIME ZONE 'Asia/Seoul')-statement_timestamp()))*1000)::bigint AS remaining
        FROM docs_verifications v JOIN docs_rows r ON r.document_id=v.document_id AND r.id=v.row_id
        JOIN docs_changes c ON c.document_id=v.document_id AND c.seq=v.approved_seq
        JOIN members m ON m.id=c.actor_id LEFT JOIN member_settings ms ON ms.member_id=m.id
        WHERE v.document_id=$1 AND v.row_id=ANY($2) AND v.property_id=ANY($3)")
        .bind(doc).bind(rows).bind(visible).fetch_all(&mut **tx).await.map_err(db_error)?;
    for v in data {
        let remaining: i64 = v.get("remaining");
        let cancelled = v.get("cancelled");
        index
            .get_mut(&v.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .verifications
            .insert(
                v.get("property_id"),
                Verification {
                    actor: records::member(v.get("name"), v.get("withdrawn")),
                    at: v.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
                    expires_on: v.get::<NaiveDate, _>("expires_on").to_string(),
                    cancelled,
                    expired: !cancelled && remaining <= 0,
                    remaining_ms: (!package && !cancelled && remaining > 0).then_some(remaining),
                },
            );
    }
    if buttons.is_empty() {
        return Ok(());
    }
    let data = sqlx::query("SELECT r.page_id,e.property_id,e.field_id,e.created_row_id,c.change_id,c.created_at,
        COALESCE(ms.display_name,m.google_name) AS name,m.withdrawn_at IS NOT NULL AS withdrawn
        FROM (SELECT *,row_number() OVER (PARTITION BY row_id,property_id ORDER BY approved_seq DESC) AS n
            FROM docs_button_runs WHERE document_id=$1 AND row_id=ANY($2) AND property_id=ANY($3)
            AND ($6 OR (created_row_id IS NULL AND field_id=ANY($4)) OR created_row_id=ANY($5))) e
        JOIN docs_rows r ON r.document_id=e.document_id AND r.id=e.row_id
        JOIN docs_changes c ON c.document_id=e.document_id AND c.seq=e.approved_seq
        JOIN members m ON m.id=c.actor_id LEFT JOIN member_settings ms ON ms.member_id=m.id
        WHERE $6 OR e.n<=10 ORDER BY e.approved_seq DESC")
        .bind(doc).bind(writable_rows).bind(buttons).bind(visible).bind(allowed_rows).bind(package)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    for v in data {
        index
            .get_mut(&v.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .button_runs
            .entry(v.get("property_id"))
            .or_default()
            .push(ButtonRun {
                actor: records::member(v.get("name"), v.get("withdrawn")),
                at: v.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
                execution_id: v.get("change_id"),
                field_id: v.get("field_id"),
                created_row_id: v.get("created_row_id"),
            });
    }
    Ok(())
}
