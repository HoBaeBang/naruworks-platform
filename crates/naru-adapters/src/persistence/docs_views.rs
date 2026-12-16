use super::*;
use naru_core::application::docs::{DatabaseView, ViewRule, ViewSettings, ViewWidget};
use std::collections::HashSet;

fn is_chart(kind: &str) -> bool {
    matches!(kind, "bar" | "line" | "donut" | "number")
}

fn invalid_view() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_DATABASE_VIEW",
        message: "보기 이름과 사용할 수 있는 조건을 확인해 주세요.".into(),
    }
}

// 검색어는 개인 보기에서만 저장한다. 공용 보기의 자유 입력 조건과 이름도 제한된 원본에서 감춘다.
// 한 조건이라도 보이지 않으면 일부만 적용한 결과로 오해하지 않도록 보기 전체를 제외한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    scope: &Scope<'_>,
    sources: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
) -> Result<(), DomainError> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_views') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
    {
        return Ok(());
    }
    let (actor, hidden) = match scope {
        Scope::Package => (None, &[][..]),
        Scope::Page(_, member, head) => (Some(*member), head.hidden_calculations.as_slice()),
    };
    let views = sqlx::query(
        "SELECT d.page_id,v.id,v.owner_id IS NULL AS shared,v.kind,v.name,v.search,v.match_any,
          COALESCE(to_jsonb(v)->'widgets','[]') AS widgets,
          ARRAY(SELECT m.position FROM docs_view_rules m
              WHERE m.document_id=$1 AND m.source_id=v.source_id AND m.view_id=v.id
              AND m.operator IN ('count','sum','average','min','max') ORDER BY m.position) AS positions,
          COALESCE((SELECT jsonb_agg(jsonb_build_object(
                'propertyId',r.property_id,'operator',r.operator,'value',coalesce(r.option_id::text,r.argument),
                'color',to_jsonb(r)->>'color')
                ORDER BY r.position) FROM docs_view_rules r
                WHERE r.document_id=$1 AND r.source_id=v.source_id AND r.view_id=v.id),'[]') AS rules
         FROM docs_views v JOIN docs_databases d ON d.document_id=v.document_id AND d.id=v.source_id
         WHERE v.document_id=$1 AND v.source_id=ANY($2) AND (v.owner_id IS NULL OR v.owner_id=$3)
         ORDER BY v.position"
    ).bind(doc).bind(sources).bind(actor).fetch_all(&mut **tx).await.map_err(db_error)?;
    for row in views {
        let page = index
            .get_mut(&row.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid_view)?;
        let shared = row.get("shared");
        let rules = row
            .try_get::<Json<Vec<ViewRule>>, _>("rules")
            .map_err(db_error)?
            .0;
        if shared
            && (page.columns_limited
                || page.rows_limited
                || page.properties.iter().any(|p| hidden.contains(&p.id)))
        {
            continue;
        }
        if rules.iter().any(|r| {
            hidden.contains(&r.property_id)
                || (Some(r.property_id) != page.title_property_id
                    && !page.properties.iter().any(|p| p.id == r.property_id))
        }) {
            continue;
        }
        // 원래 규칙 순번을 응답 배열의 순번으로 바꾼다. 삭제된 자리에는 다음 지표를 넣지 않는다.
        let positions: Vec<i32> = row.get("positions");
        let mut widgets = row
            .try_get::<Json<Vec<ViewWidget>>, _>("widgets")
            .map_err(db_error)?
            .0;
        for widget in &mut widgets {
            widget.aggregate = widget
                .aggregate
                .and_then(|index| positions.iter().position(|&p| p as usize == index));
        }
        let mut settings = ViewSettings {
            kind: row.get("kind"),
            name: row.get("name"),
            search: row.get("search"),
            match_any: row.get("match_any"),
            group_by: None,
            date_by: None,
            location_by: None,
            aggregates: Vec::new(),
            widgets,
            colors: Vec::new(),
            filters: Vec::new(),
            sorts: Vec::new(),
        };
        for rule in rules {
            match rule.operator.as_str() {
                "pin" => settings.location_by = Some(rule.property_id),
                "schedule" => settings.date_by = Some(rule.property_id),
                "group" => settings.group_by = Some(rule.property_id),
                "count" | "sum" | "average" | "min" | "max" => settings.aggregates.push(rule),
                "asc" | "desc" => settings.sorts.push(rule),
                _ if rule.color.is_some() => settings.colors.push(rule),
                _ => settings.filters.push(rule),
            }
        }
        page.views.push(DatabaseView {
            id: row.get("id"),
            shared,
            missing_metric: is_chart(&settings.kind) && positions.first() != Some(&0),
            settings,
        });
    }
    Ok(())
}

fn filter_valid(kind: &str, rule: &ViewRule) -> bool {
    let value = &rule.value;
    if value.chars().count() > 200 || value.contains(char::is_control) {
        return false;
    }
    if matches!(rule.operator.as_str(), "empty" | "present") {
        return value.is_empty();
    }
    let op = rule.operator.as_str();
    match kind {
        "select" | "multiSelect" | "status" => op == "has" && value.parse::<Uuid>().is_ok(),
        "checkbox" => matches!(op, "checked" | "unchecked") && value.is_empty(),
        "number" | "autoNumber" | "formula" | "rollup" => {
            matches!(op, "equals" | "gt" | "lt")
                && valid("number", &PropertyValue::Text(value.clone()))
        }
        "date" | "dateRange" | "createdAt" | "editedAt" => {
            matches!(op, "equals" | "gt" | "lt") && fields::valid("date", value)
        }
        _ => matches!(op, "contains" | "equals") && !value.trim().is_empty(),
    }
}

pub(in crate::persistence::docs_repo) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    replay: bool,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    pages::ensure_active(tx, doc, access.page_id).await?;
    pages::ensure_active(tx, doc, Some(page)).await?;
    let (id, shared, settings) = match change {
        DatabaseChange::SaveView {
            view_id,
            shared,
            settings,
        } => (*view_id, *shared, Some(settings)),
        DatabaseChange::DeleteView {
            view_id,
            shared,
            confirm: true,
        } => (Some(*view_id), *shared, None),
        _ => return Err(invalid_view()),
    };
    let (locked, editable, blocked): (bool, bool, bool) = sqlx::query_as(
        "SELECT structure_locked,shared_structure_editable,
             EXISTS(SELECT 1 FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=ANY($4))
         FROM docs_databases WHERE document_id=$1 AND id=$2 AND page_id=$3",
    )
    .bind(doc)
    .bind(source)
    .bind(page)
    .bind(&head.hidden_calculations)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid_view)?;
    if shared {
        columns::authorize(tx, doc, source, access.member_id, change, head).await?;
        if !head.is_owner && (!editable || blocked) {
            return Err(pages::structure_forbidden());
        }
        if locked {
            return Err(DomainError::Conflict {
                code: "DATABASE_STRUCTURE_LOCKED",
                message: "구조 잠금을 해제한 뒤 공용 보기를 변경해 주세요.".into(),
            });
        }
    }
    let owner = (!shared).then_some(access.member_id);
    let Some(settings) = settings else {
        if !replay {
            let removed = sqlx::query(
                "DELETE FROM docs_views WHERE document_id=$1 AND source_id=$2
              AND id=$3 AND owner_id IS NOT DISTINCT FROM $4",
            )
            .bind(doc)
            .bind(source)
            .bind(id)
            .bind(owner)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            if removed.rows_affected() != 1 {
                return Err(invalid_view());
            }
        }
        return Ok(());
    };
    let name = settings.name.trim();
    let dashboard = settings.kind == "dashboard";
    if dashboard {
        let len = settings.aggregates.len();
        if !(1..=8).contains(&settings.widgets.len())
            || settings
                .widgets
                .iter()
                .any(|w| !is_chart(&w.kind) || !matches!(w.aggregate, Some(i) if i < len))
            || (0..len).any(|i| !settings.widgets.iter().any(|w| w.aggregate == Some(i)))
        {
            return Err(invalid_view());
        }
    } else if !settings.widgets.is_empty() {
        return Err(invalid_view());
    }
    let chart = is_chart(&settings.kind);
    if (!chart
        && !dashboard
        && !matches!(
            settings.kind.as_str(),
            "table" | "list" | "gallery" | "board" | "calendar" | "timeline" | "map" | "feed"
        ))
        || (chart && settings.aggregates.is_empty())
        || (settings.kind == "map") != settings.location_by.is_some()
        || (settings.kind == "board" && settings.group_by.is_none())
        || matches!(settings.kind.as_str(), "calendar" | "timeline") != settings.date_by.is_some()
        || !(1..=80).contains(&name.chars().count())
        || settings.name.contains(char::is_control)
        || settings.search.chars().count() > 200
        || settings.search.contains(char::is_control)
        || (shared && !settings.search.is_empty())
        || settings.filters.len() > 8
        || settings.sorts.len() > 8
        || settings.aggregates.len() > 8
        || settings.colors.len() > 8
    {
        return Err(invalid_view());
    }
    // 숨겨진 열, 관계 반대편과 계산 입력은 일반 조회와 같은 그래프로 검사한다.
    let reference = |property_id, operator: &str| ViewRule {
        property_id,
        operator: operator.into(),
        value: String::new(),
        color: None,
    };
    let group = settings.group_by.map(|id| reference(id, "group"));
    let date = settings.date_by.map(|id| reference(id, "schedule"));
    let pin = settings.location_by.map(|id| reference(id, "pin"));
    enum Purpose {
        Pin,
        Schedule,
        Filter,
        Sort,
        Group,
        Aggregate,
        Color,
    }
    // 차트의 0번은 선택한 집계다. 속성 삭제로 순번에 빈자리가 생겨도 다음 지표로 대체하지 않는다.
    let rules: Vec<_> = settings
        .aggregates
        .iter()
        .map(|r| (Purpose::Aggregate, r))
        .chain(settings.filters.iter().map(|r| (Purpose::Filter, r)))
        .chain(settings.sorts.iter().map(|r| (Purpose::Sort, r)))
        .chain(pin.iter().map(|r| (Purpose::Pin, r)))
        .chain(date.iter().map(|r| (Purpose::Schedule, r)))
        .chain(group.iter().map(|r| (Purpose::Group, r)))
        .chain(settings.colors.iter().map(|r| (Purpose::Color, r)))
        .collect();
    let ids: Vec<_> = rules.iter().map(|(_, rule)| rule.property_id).collect();
    let kinds: HashMap<Uuid, String> = sqlx::query_as(
        "SELECT id,kind FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=ANY($3)
         AND kind<>'button' AND id<>ALL($4)",
    )
    .bind(doc)
    .bind(source)
    .bind(&ids)
    .bind(&head.hidden_calculations)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?
    .into_iter()
    .collect();
    let mut sorted = HashSet::new();
    let mut aggregates = HashSet::new();
    let mut records = Vec::new();
    for (purpose, rule) in rules {
        let kind = kinds.get(&rule.property_id).ok_or_else(invalid_view)?;
        let plain = rule.color.is_none() && rule.value.is_empty();
        let valid = match purpose {
            Purpose::Filter => rule.color.is_none() && filter_valid(kind, rule),
            Purpose::Color => {
                matches!(
                    rule.color.as_deref(),
                    Some("blue" | "green" | "amber" | "red" | "purple")
                ) && filter_valid(kind, rule)
            }
            Purpose::Sort => {
                plain
                    && matches!(rule.operator.as_str(), "asc" | "desc")
                    && sorted.insert(rule.property_id)
            }
            Purpose::Pin => matches!(kind.as_str(), "location" | "place"),
            Purpose::Schedule => matches!(kind.as_str(), "date" | "dateRange"),
            Purpose::Group => {
                settings.kind != "board" || matches!(kind.as_str(), "select" | "status")
            }
            Purpose::Aggregate => {
                plain
                    && aggregates.insert((rule.property_id, &rule.operator))
                    && (rule.operator == "count"
                        || (matches!(
                            kind.as_str(),
                            "number" | "autoNumber" | "formula" | "rollup"
                        ) && matches!(
                            rule.operator.as_str(),
                            "sum" | "average" | "min" | "max"
                        )))
            }
        };
        if !valid {
            return Err(invalid_view());
        }
        let option = if rule.operator == "has" {
            let option = rule.value.parse::<Uuid>().map_err(|_| invalid_view())?;
            sqlx::query("SELECT 1 FROM docs_property_options WHERE document_id=$1 AND source_id=$2 AND property_id=$3 AND id=$4")
                .bind(doc).bind(source).bind(rule.property_id).bind(option)
                .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid_view)?;
            Some(option)
        } else {
            None
        };
        records.push((rule, kind, option));
    }
    if replay {
        return Ok(());
    }
    let view: Uuid = if let Some(id) = id {
        let updated = sqlx::query(
            "UPDATE docs_views SET name=$5,search=$6,match_any=$7,kind=$8,widgets=$9
            WHERE document_id=$1 AND source_id=$2 AND id=$3 AND owner_id IS NOT DISTINCT FROM $4",
        )
        .bind(doc)
        .bind(source)
        .bind(id)
        .bind(owner)
        .bind(name)
        .bind(&settings.search)
        .bind(settings.match_any)
        .bind(&settings.kind)
        .bind(Json(&settings.widgets))
        .execute(&mut **tx)
        .await
        .map_err(entry_error)?;
        if updated.rows_affected() != 1 {
            return Err(invalid_view());
        }
        sqlx::query(
            "DELETE FROM docs_view_rules WHERE document_id=$1 AND source_id=$2 AND view_id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        id
    } else {
        sqlx::query_scalar(
            "INSERT INTO docs_views(document_id,source_id,owner_id,kind,name,search,match_any,widgets)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
        )
        .bind(doc)
        .bind(source)
        .bind(owner)
        .bind(&settings.kind)
        .bind(name)
        .bind(&settings.search)
        .bind(settings.match_any)
        .bind(Json(&settings.widgets))
        .fetch_one(&mut **tx)
        .await
        .map_err(entry_error)?
    };
    for (i, (rule, kind, option)) in records.into_iter().enumerate() {
        sqlx::query("INSERT INTO docs_view_rules(document_id,source_id,view_id,position,property_id,kind,operator,argument,option_id,color)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
            .bind(doc).bind(source).bind(view).bind(i as i32).bind(rule.property_id).bind(kind).bind(&rule.operator)
            .bind(if option.is_some(){""}else{&rule.value}).bind(option).bind(&rule.color)
            .execute(&mut **tx).await.map_err(db_error)?;
    }
    Ok(())
}
