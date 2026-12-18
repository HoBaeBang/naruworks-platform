use super::*;
use naru_core::application::docs::{DatabaseChange, Page, Property, PropertyValue};
use std::collections::HashMap;
#[path = "docs_actions.rs"]
pub(super) mod actions;
#[path = "docs_arithmetic.rs"]
mod arithmetic;
#[path = "docs_assignees.rs"]
pub(super) mod assignees;
#[path = "docs_automations.rs"]
pub(super) mod automations;
#[path = "docs_calculations.rs"]
pub(super) mod calculations;
#[path = "docs_fields.rs"]
mod fields;
#[path = "docs_options.rs"]
mod options;
#[path = "docs_property_order.rs"]
pub(super) mod order;
#[path = "docs_reactions.rs"]
mod reactions;
#[path = "docs_records.rs"]
pub(super) mod records;
#[path = "docs_relations.rs"]
pub(super) mod relations;
#[path = "docs_row_templates.rs"]
pub(super) mod row_templates;
#[path = "docs_sprints.rs"]
mod sprints;
#[path = "docs_tasks.rs"]
pub(super) mod tasks;
#[path = "docs_views.rs"]
pub(in crate::persistence::docs_repo) mod views;

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_PROPERTY",
        message: "속성 이름, 유형과 입력값을 확인해 주세요.".into(),
    }
}

fn name(raw: &str) -> Result<&str, DomainError> {
    let name = raw.trim();
    if !(1..=80).contains(&name.chars().count())
        || raw.contains(char::is_control)
        || name == "제목"
        || name.eq_ignore_ascii_case("title")
    {
        return Err(invalid());
    }
    Ok(name)
}

fn valid(kind: &str, value: &PropertyValue) -> bool {
    match (kind, value) {
        ("checkbox", PropertyValue::Checked(_)) => true,
        ("text", PropertyValue::Text(text)) => {
            (1..=2048).contains(&text.chars().count()) && !text.contains(char::is_control)
        }
        ("number", PropertyValue::Text(text)) if text.len() <= 128 => {
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            let unsigned = text.strip_prefix('-').unwrap_or(text);
            match unsigned.split_once('.') {
                None => digits(unsigned),
                Some((whole, fraction)) => digits(whole) && digits(fraction),
            }
        }
        (_, PropertyValue::Text(text)) => fields::valid(kind, text),
        _ => false,
    }
}

pub(crate) enum Scope<'a> {
    Package,
    // 소유자와 복원 ZIP은 공유 회원의 제한을 적용하지 않는다.
    Page(Option<Uuid>, Uuid, &'a DocumentHead),
}

// HTTP는 활성·잠금 트리에서 현재 원본·행과 본문에 표시할 직속 원본만 선택한다. 복원 ZIP은 비활성 가지도 담는다.
pub(crate) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    pages: &mut [Page],
    scope: Scope<'_>,
) -> Result<(), DomainError> {
    links::load(tx, doc, pages, &scope).await?;
    let (sources, rows): (Vec<Uuid>, Vec<Uuid>) = match scope {
        Scope::Package => (
            pages
                .iter()
                .filter(|p| p.title_property_id.is_some())
                .filter_map(|p| p.source_id)
                .collect(),
            pages.iter().filter_map(|p| p.row_id).collect(),
        ),
        Scope::Page(id, _, _) => {
            let current = pages.iter().find(|p| Some(p.id) == id);
            let mut tables: std::collections::HashSet<_> = pages
                .iter()
                .filter(|p| {
                    p.title_property_id.is_some()
                        && (Some(p.id) == id || (p.inline && p.parent_id == id))
                })
                .filter_map(|p| p.source_id)
                .collect();
            if let Some(page) = current {
                tables.extend(&page.linked_source_ids);
            }
            let rows = pages
                .iter()
                .filter(|p| Some(p.id) == id || p.source_id.is_some_and(|s| tables.contains(&s)))
                .filter_map(|p| p.row_id)
                .collect();
            let mut sources: Vec<_> = tables.into_iter().collect();
            if let Some(row) = current.filter(|p| p.row_id.is_some()) {
                sources.extend(row.source_id);
            }
            (sources, rows)
        }
    };
    sprints::load(tx, doc, pages, &scope, &sources).await?;
    load_fields(tx, doc, pages, scope, sources, rows, false).await
}

// 댓글 갱신은 같은 속성 접근 판정을 쓰되 행 값·첨부·자동화·보기는 읽지 않는다.
pub(super) async fn thread_fields(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    pages: &mut [Page],
    scope: Scope<'_>,
    sources: Vec<Uuid>,
) -> Result<(), DomainError> {
    load_fields(tx, doc, pages, scope, sources, Vec::new(), true).await
}

async fn load_fields(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    pages: &mut [Page],
    scope: Scope<'_>,
    sources: Vec<Uuid>,
    rows: Vec<Uuid>,
    definitions_only: bool,
) -> Result<(), DomainError> {
    let reader = match scope {
        Scope::Package => None,
        Scope::Page(_, actor, head) => (!head.is_owner).then_some(actor),
    };
    if sources.is_empty() {
        return Ok(());
    }
    let mut index: HashMap<_, _> = pages.iter_mut().map(|p| (p.id, p)).collect();
    let props = sqlx::query(
        "SELECT d.page_id,p.id,p.kind,p.name,c.mode IS NOT NULL AS read_only,
             (SELECT jsonb_agg(jsonb_build_object('id',o.id,'name',o.name,'stage',o.stage) ORDER BY o.position)
              FROM docs_property_options o WHERE o.document_id=p.document_id AND o.property_id=p.id) AS options
         FROM docs_properties p
         JOIN docs_databases d ON d.document_id=p.document_id AND d.id=p.source_id
         LEFT JOIN docs_column_limits c ON c.document_id=p.document_id AND c.source_id=p.source_id
             AND c.property_id=p.id AND c.member_id=$3
         WHERE c.mode IS DISTINCT FROM 'hidden' AND p.document_id=$1 AND p.source_id=ANY($2) AND p.kind<>'title' ORDER BY p.position",
    )
    .bind(doc)
    .bind(&sources)
    .bind(reader)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut files = Vec::new();
    let mut computed = Vec::new();
    let mut visible = Vec::new();
    for prop in props {
        visible.push(prop.get("id"));
        if prop.get::<&str, _>("kind") == "file" {
            files.push(prop.get::<Uuid, _>("id"));
        }
        let automatic = records::computed(prop.get("kind"));
        if automatic {
            computed.push(prop.get("id"));
        }
        index
            .get_mut(&prop.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .properties
            .push(Property {
                options: prop
                    .try_get::<Option<Json<_>>, _>("options")
                    .map_err(db_error)?
                    .map(|j| j.0)
                    .unwrap_or_default(),
                button: None,
                can_rollup: false,
                expression: None,
                input_ids: Vec::new(),
                target_id: None,
                inverse_id: None,
                inverse_name: None,
                read_only: automatic
                    || calculations::computed(prop.get("kind"))
                    || prop.get::<bool, _>("read_only"),
                id: prop.get("id"),
                kind: prop.get("kind"),
                name: prop.get("name"),
            });
    }
    if index
        .values()
        .any(|p| p.properties.iter().any(|prop| prop.kind == "relation"))
    {
        relations::load(tx, doc, reader, &rows, &mut index, &mut visible).await?;
    }
    if index.values().any(|p| {
        p.properties
            .iter()
            .any(|prop| calculations::computed(&prop.kind) || prop.kind == "relation")
    }) {
        calculations::load(tx, doc, &scope, &rows, &mut index).await?;
    }
    if index.values().any(|p| {
        p.properties
            .iter()
            .any(|prop| matches!(prop.kind.as_str(), "verification" | "button"))
    }) {
        actions::load(tx, doc, &scope, &rows, &mut index, &visible).await?;
    }
    if definitions_only {
        return Ok(());
    }
    row_templates::load(tx, doc, &sources, &visible, &mut index).await?;
    if let Scope::Page(_, actor, head) = &scope {
        automations::load(tx, doc, &sources, &mut index, *actor, head).await?;
        docs_repeat::load(tx, doc, &sources, &mut index, *actor, head).await?;
    }
    tasks::load(
        tx,
        doc,
        &sources,
        &visible,
        &mut index,
        matches!(scope, Scope::Package),
    )
    .await?;
    views::load(tx, doc, &scope, &sources, &mut index).await?;
    if rows.is_empty() {
        return Ok(());
    }
    if let Scope::Page(_, member, _) = scope {
        reactions::load(tx, doc, member, &rows, &mut index).await?;
    }
    records::load(
        tx,
        doc,
        &rows,
        reader.map(|_| visible.as_slice()),
        &computed,
        &mut index,
    )
    .await?;
    if !files.is_empty() {
        // 두 목록 모두 현재 조회자에게 보이는 행과 열만 포함한다.
        let cells=sqlx::query(
            "SELECT r.page_id,f.property_id,a.id,a.name,a.mime,a.sha256,a.size_bytes
             FROM docs_property_files f JOIN docs_rows r ON r.document_id=f.document_id AND r.id=f.row_id
             JOIN docs_attachments a ON a.document_id=f.document_id AND a.id=f.attachment_id
             WHERE f.document_id=$1 AND f.row_id=ANY($2) AND f.property_id=ANY($3)"
        ).bind(doc).bind(&rows).bind(files).fetch_all(&mut **tx).await.map_err(db_error)?;
        for file in cells {
            index
                .get_mut(&file.get::<Uuid, _>("page_id"))
                .ok_or_else(invalid)?
                .files
                .insert(
                    file.get("property_id"),
                    Attachment {
                        id: file.get("id"),
                        name: file.get("name"),
                        mime: file.get("mime"),
                        size: file.get("size_bytes"),
                        sha256: file.get("sha256"),
                        pdf: false,
                    },
                );
        }
    }
    let values = sqlx::query(
        "SELECT r.page_id,v.property_id,v.value FROM (
            SELECT document_id,source_id,row_id,property_id,value FROM docs_property_values
            WHERE document_id=$1 AND source_id=ANY($2) AND row_id=ANY($3)
            UNION ALL
            SELECT a.document_id,a.source_id,a.row_id,a.property_id,to_jsonb(coalesce(m.label,'지정 불가'))
            FROM docs_assignees a LEFT JOIN LATERAL docs_assignee_choices(a.document_id,a.source_id,a.row_id,a.property_id) m
                ON m.member_id=a.member_id
            WHERE a.document_id=$1 AND a.source_id=ANY($2) AND a.row_id=ANY($3)
            UNION ALL
            SELECT s.document_id,s.source_id,s.row_id,s.property_id,jsonb_agg(s.option_id ORDER BY o.position)
            FROM docs_option_values s JOIN docs_property_options o ON o.document_id=s.document_id AND o.id=s.option_id
            WHERE s.document_id=$1 AND s.source_id=ANY($2) AND s.row_id=ANY($3)
            GROUP BY s.document_id,s.source_id,s.row_id,s.property_id
         ) v
         JOIN docs_rows r ON r.document_id=v.document_id AND r.id=v.row_id
         WHERE NOT EXISTS (SELECT 1 FROM docs_column_limits c WHERE c.document_id=v.document_id
               AND c.source_id=v.source_id AND c.property_id=v.property_id AND c.member_id=$4 AND c.mode='hidden')",
    )
    .bind(doc)
    .bind(sources)
    .bind(rows)
    .bind(reader)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for value in values {
        index
            .get_mut(&value.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .values
            .insert(
                value.get("property_id"),
                value
                    .try_get::<Json<PropertyValue>, _>("value")
                    .map_err(db_error)?
                    .0,
            );
    }
    Ok(())
}

pub(super) async fn cell_kind(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Uuid,
    source: Uuid,
    row_id: Uuid,
    property_id: Uuid,
) -> Result<String, DomainError> {
    // 원본 표와 해당 행의 상세 페이지에서만 값을 쓸 수 있다.
    let (kind, state): (String, String) = sqlx::query_as(
        "SELECT t.kind,p.state FROM docs_rows r
             JOIN docs_properties t ON t.document_id=r.document_id AND t.source_id=r.source_id
             JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
             WHERE r.document_id=$1 AND r.source_id=$2 AND r.id=$3 AND t.id=$4 AND t.kind<>'title'
               AND $5 IN (r.source_page_id,r.page_id)",
    )
    .bind(doc)
    .bind(source)
    .bind(row_id)
    .bind(property_id)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    if state != "active" {
        return Err(DomainError::Conflict {
            code: "PAGE_NOT_EDITABLE",
            message: "행의 페이지 상태를 확인해 주세요.".into(),
        });
    }
    if calculations::computed(&kind) || kind == "relation" || records::computed(&kind) {
        return Err(invalid());
    }
    Ok(kind)
}

async fn set_file(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    row: Uuid,
    property: Uuid,
    change: &DatabaseChange,
) -> Result<bool, DomainError> {
    let result = match change {
        DatabaseChange::SetValue {
            value: PropertyValue::File { id, name, mime, size, sha256 }, ..
        } => {
            let file = Attachment {
                id: *id,
                name: name.clone(),
                mime: mime.clone(),
                sha256: sha256.clone(),
                size: *size,
                pdf: false,
            };
            attachments::claim(tx, doc, file).await?;
            sqlx::query(
                "INSERT INTO docs_property_files(document_id,source_id,row_id,property_id,attachment_id)
                 VALUES ($1,$2,$3,$4,$5) ON CONFLICT(document_id,row_id,property_id)
                 DO UPDATE SET attachment_id=excluded.attachment_id",
            )
            .bind(doc)
            .bind(source)
            .bind(row)
            .bind(property)
            .bind(id)
            .execute(&mut **tx)
            .await
        }
        DatabaseChange::ClearValue { .. } => sqlx::query(
            "DELETE FROM docs_property_files WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND property_id=$4",
        )
        .bind(doc)
        .bind(source)
        .bind(row)
        .bind(property)
        .execute(&mut **tx)
        .await,
        _ => return Err(invalid()),
    }.map_err(db_error)?;
    Ok(result.rows_affected() > 0)
}

// 문서 잠금·권한·순번과 현재 페이지의 상위 상태는 호출자가 검사했다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    actor: Uuid,
    head: &DocumentHead,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    columns::authorize(tx, doc, source, actor, change, head).await?;
    let is_owner = head.is_owner;
    if let SetValue {
        property_id,
        row_id,
        ..
    }
    | ClearValue {
        property_id,
        row_id,
    } = change
    {
        let kind = cell_kind(tx, doc, page, source, *row_id, *property_id).await?;
        if matches!(kind.as_str(), "button" | "verification") {
            return Err(invalid());
        }
        let changed = if kind == "file" {
            set_file(tx, doc, source, *row_id, *property_id, change).await?
        } else if kind == "assignee" {
            assignees::set(tx, doc, source, *row_id, *property_id, change).await?
        } else if options::selectable(&kind) {
            options::set(tx, doc, source, *property_id, *row_id, &kind, change).await?
        } else if let SetValue { value, .. } = change {
            if !valid(&kind, value) {
                return Err(invalid());
            }
            sqlx::query(
                "INSERT INTO docs_property_values(document_id,source_id,row_id,property_id,kind,value)
                 VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT(document_id,row_id,property_id)
                 DO UPDATE SET value=excluded.value WHERE docs_property_values.value IS DISTINCT FROM excluded.value",
            )
            .bind(doc)
            .bind(source)
            .bind(row_id)
            .bind(property_id)
            .bind(&kind)
            .bind(Json(value))
            .execute(&mut **tx)
            .await
            .map_err(db_error)?.rows_affected() > 0
        } else {
            sqlx::query(
                "DELETE FROM docs_property_values
                 WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND property_id=$4",
            )
            .bind(doc)
            .bind(source)
            .bind(row_id)
            .bind(property_id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?
            .rows_affected()
                > 0
        };
        if changed {
            if matches!(kind.as_str(), "date" | "dateRange") {
                tasks::schedule(tx, doc, head, *row_id, *property_id, tasks::Trigger::Cell).await?;
            }
            sqlx::query("UPDATE docs_rows SET edited_seq=$3,edited_property_id=$4 WHERE document_id=$1 AND id=$2")
                .bind(doc).bind(row_id).bind(head.head_seq+1).bind(property_id)
                .execute(&mut **tx).await.map_err(db_error)?;
        }
        return Ok(());
    }
    if let MoveProperty {
        property_id,
        position,
    } = change
    {
        order::authorize(tx, doc, source, page, is_owner).await?;
        return order::move_property(tx, doc, source, *property_id, *position).await;
    }
    // 순서 변경을 제외한 구조 관리는 원본 페이지에서만 허용한다.
    let (structure_locked, shared_editable): (bool, bool) = sqlx::query_as(
        "SELECT structure_locked,shared_structure_editable FROM docs_databases WHERE document_id=$1 AND id=$2 AND page_id=$3",
    )
    .bind(doc)
    .bind(source)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    if let SetRowAccess {
        row_id,
        member_id,
        mode,
    } = change
    {
        return rows::set(
            tx,
            doc,
            source,
            *row_id,
            *member_id,
            mode,
            head.head_seq + 1,
        )
        .await;
    }
    if let SetColumnAccess {
        member_id,
        property_id,
        mode,
    } = change
    {
        return columns::set(
            tx,
            doc,
            source,
            *property_id,
            *member_id,
            mode,
            head.head_seq + 1,
        )
        .await;
    }
    if !is_owner && (!shared_editable || matches!(change, SetSharedStructure { .. })) {
        return Err(pages::structure_forbidden());
    }
    // 권한 회수와 소유자의 구조 잠금 해제는 서로 막지 않는다.
    if let SetSharedStructure { editable } = change {
        if shared_editable == *editable {
            return Err(DomainError::Conflict {
                code: "DATABASE_ACCESS_UNCHANGED",
                message: "이미 적용된 공유 편집 권한입니다.".into(),
            });
        }
        sqlx::query(
            "UPDATE docs_databases SET shared_structure_editable=$3 WHERE document_id=$1 AND id=$2",
        )
        .bind(doc)
        .bind(source)
        .bind(editable)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        return Ok(());
    }
    if let SetStructureLock { locked } = change {
        if structure_locked == *locked {
            return Err(DomainError::Conflict {
                code: "STRUCTURE_LOCK_UNCHANGED",
                message: "이미 요청한 구조 잠금 상태입니다.".into(),
            });
        }
        sqlx::query("UPDATE docs_databases SET structure_locked=$3 WHERE document_id=$1 AND id=$2")
            .bind(doc)
            .bind(source)
            .bind(locked)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        return Ok(());
    }
    if structure_locked {
        return Err(DomainError::Conflict {
            code: "DATABASE_STRUCTURE_LOCKED",
            message: "데이터베이스 구조 잠금을 해제한 뒤 속성을 변경해 주세요.".into(),
        });
    }
    if matches!(change, SaveButton { .. }) {
        return actions::define(tx, doc, source, change, head.head_seq + 1).await;
    }
    if matches!(change, SaveCalculation { .. } | DeleteCalculation { .. }) {
        return calculations::define(tx, doc, source, change, head, false).await;
    }
    let result = match change {
        SetInline { inline } => sqlx::query(
            "UPDATE docs_databases SET is_inline=$3 WHERE document_id=$1 AND id=$2 AND is_inline<>$3"
        ).bind(doc).bind(source).bind(inline).execute(&mut **tx).await,
        CreateProperty {
            kind,
            name: raw,
            options,
        } => {
            if !(matches!(kind.as_str(), "text" | "number" | "checkbox" | "assignee" | "file" | "verification")
                || records::computed(kind)
                || fields::supported(kind)
                || options::selectable(kind))
                || options::selectable(kind) != options.is_some()
            {
                return Err(invalid());
            }
            let id = sqlx::query_scalar(
                "INSERT INTO docs_properties(document_id,source_id,kind,name)
                 VALUES ($1,$2,$3,$4) RETURNING id",
            )
            .bind(doc)
            .bind(source)
            .bind(kind)
            .bind(name(raw)?)
            .fetch_one(&mut **tx)
            .await
            .map_err(entry_error)?;
            if let Some(options) = options {
                options::define(tx, doc, source, id, kind, options).await?;
            }
            return Ok(());
        }
        RenameProperty {
            property_id,
            name: raw,
            options,
        } => {
            let kind: String = sqlx::query_scalar(
                "UPDATE docs_properties SET name=$4
                 WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind NOT IN ('title','relation','formula','rollup','button') RETURNING kind",
            )
            .bind(doc)
            .bind(source)
            .bind(property_id)
            .bind(name(raw)?)
            .fetch_optional(&mut **tx)
            .await
            .map_err(entry_error)?
            .ok_or_else(invalid)?;
            if let Some(options) = options {
                options::define(tx, doc, source, *property_id, &kind, options).await?;
            }
            return Ok(());
        }
        DeleteProperty {
            property_id,
            confirm: true,
        } => {
            // 보관·휴지통·잠금 행의 값은 연쇄 삭제로도 바꿀 수 없다.
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM (
                    SELECT document_id,source_id,date_by AS property_id,row_id FROM docs_task_links
                    UNION ALL
                    SELECT document_id,source_id,date_by,related_id FROM docs_task_links
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_verifications
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_button_runs
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_property_values
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_property_files
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_assignees
                    UNION ALL
                    SELECT document_id,source_id,property_id,row_id FROM docs_option_values
                 ) v JOIN docs_rows r ON r.document_id=v.document_id AND r.id=v.row_id
                 JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
                 WHERE v.document_id=$1 AND v.source_id=$2 AND v.property_id=$3
                   AND p.state<>'active')",
            )
            .bind(doc)
            .bind(source)
            .bind(property_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
            if blocked {
                return Err(DomainError::Conflict {
                    code: "PROPERTY_PROTECTED",
                    message: "잠금·보관·휴지통 상태의 행을 먼저 복원하거나 잠금 해제해 주세요."
                        .into(),
                });
            }
            sqlx::query(
                "DELETE FROM docs_properties
                 WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind NOT IN ('title','relation','formula','rollup')",
            )
            .bind(doc)
            .bind(source)
            .bind(property_id)
            .execute(&mut **tx)
            .await
        }
        _ => return Err(invalid()),
    }
    .map_err(|e| {
        if e.as_database_error().and_then(|d| d.constraint()) == Some("docs_row_template_field") {
            row_templates::in_use()
        } else if matches!(e.as_database_error().and_then(|d| d.constraint()),Some("docs_automation_watch"|"docs_automation_field"|"docs_automation_assignee")) {
            automations::in_use()
        } else if e.as_database_error().and_then(|d| d.constraint()) == Some("docs_button_field") {
            actions::in_use()
        } else {
            entry_error(e)
        }
    })?;
    if result.rows_affected() != 1 {
        return Err(invalid());
    }
    Ok(())
}
