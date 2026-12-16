use super::*;
use arithmetic::Formula;
use naru_core::application::docs::PropertyOption;
use std::collections::{HashSet, VecDeque};

pub(super) fn computed(kind: &str) -> bool {
    matches!(kind, "formula" | "rollup")
}

fn numeric(kind: &str) -> bool {
    computed(kind) || matches!(kind, "number" | "autoNumber")
}

pub(crate) fn affects_inputs(op: &BlockOperation) -> bool {
    use DatabaseChange::*;
    matches!(
        op,
        BlockOperation::Database {
            change: SaveCalculation { .. }
                | DeleteCalculation { .. }
                | DeleteProperty { .. }
                | DeleteRelation { .. }
                | ChangeRelations { .. }
                | ApplyRowTemplate { .. }
                | RunButton { .. }
                | SetValue { .. }
                | ClearValue { .. },
            ..
        } | BlockOperation::CreateRow { .. }
            | BlockOperation::DuplicatePage { .. }
            | BlockOperation::MovePage { .. }
            | BlockOperation::SetPageState { .. }
    )
}

async fn available(tx: &mut Transaction<'_, Postgres>) -> Result<bool, DomainError> {
    sqlx::query_scalar("SELECT to_regclass('docs_calculated_values') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
}

// 숨긴 열·원본 및 상대편 행의 제한을 계산 그래프 끝까지 전파한다.
// 행 하나가 숨겨져도 해당 원본을 집계하는 모든 셀에 같은 정책을 적용해 연결 유무를 감춘다.
pub(crate) async fn restrictions(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &mut DocumentHead,
) -> Result<(), DomainError> {
    if !available(tx).await? {
        return Ok(());
    }
    let hidden:Vec<(Uuid,Uuid,String)>=sqlx::query_as(
        "WITH RECURSIVE inactive(id) AS (
            SELECT id FROM docs_pages WHERE document_id=$1 AND state IN ('archived','trashed')
            UNION SELECT p.id FROM docs_pages p JOIN inactive a ON a.id=p.parent_id WHERE p.document_id=$1
         ), blocked(id) AS (
           SELECT p.id FROM docs_properties p
           LEFT JOIN docs_databases t ON t.document_id=p.document_id AND t.id=p.target_id
           WHERE p.document_id=$1 AND (
              EXISTS(SELECT 1 FROM docs_column_limits l WHERE l.document_id=$1 AND l.member_id=$2
                AND l.mode='hidden' AND l.property_id IN(p.id,p.inverse_id))
              OR t.page_id=ANY($3) OR t.page_id IN (SELECT id FROM inactive)
              OR EXISTS(SELECT 1 FROM docs_rows r WHERE r.document_id=$1 AND r.source_id=p.target_id AND r.page_id=ANY($3))
              OR EXISTS(SELECT 1 FROM unnest(p.input_ids) a WHERE NOT EXISTS(
                  SELECT 1 FROM docs_properties i WHERE i.document_id=$1 AND i.id=a))
           )
           UNION SELECT p.id FROM docs_properties p JOIN blocked b ON b.id=ANY(p.input_ids)
           WHERE p.document_id=$1
         ) SELECT p.id,p.source_id,p.kind FROM blocked b JOIN docs_properties p ON p.document_id=$1 AND p.id=b.id"
    ).bind(access.document_id).bind(access.member_id).bind(&head.rows.hidden).fetch_all(&mut **tx).await.map_err(db_error)?;
    for (id, source, kind) in hidden {
        head.hidden_calculations.push(id);
        if computed(&kind) && !head.limited_sources.contains(&source) {
            head.limited_sources.push(source);
        }
    }
    Ok(())
}

fn invalid_calculation() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_CALCULATION",
        message: "식과 참조할 수 있는 속성을 확인해 주세요.".into(),
    }
}

pub(crate) async fn define(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    head: &DocumentHead,
    replay: bool,
) -> Result<(), DomainError> {
    if let DatabaseChange::DeleteCalculation {
        property_id,
        confirm: true,
    } = change
    {
        if replay {
            return Ok(());
        }
        let result=sqlx::query("DELETE FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind IN ('formula','rollup')")
            .bind(doc).bind(source).bind(property_id).execute(&mut **tx).await.map_err(db_error)?;
        return if result.rows_affected() == 1 {
            Ok(())
        } else {
            Err(invalid_calculation())
        };
    }
    let DatabaseChange::SaveCalculation {
        property_id,
        kind,
        name: raw,
        expression,
        input_ids,
    } = change
    else {
        return Err(invalid_calculation());
    };
    if input_ids.len() > 16
        || input_ids.iter().collect::<HashSet<_>>().len() != input_ids.len()
        || input_ids
            .iter()
            .any(|id| head.hidden_calculations.contains(id))
    {
        return Err(invalid_calculation());
    }
    let fields=sqlx::query(
        "SELECT id,kind,source_id,target_id FROM docs_properties WHERE document_id=$1 AND id=ANY($2)"
    ).bind(doc).bind(input_ids).fetch_all(&mut **tx).await.map_err(db_error)?;
    let inputs: HashMap<Uuid, _> = fields.into_iter().map(|r| (r.get("id"), r)).collect();
    let number = |id: &Uuid, origin: Uuid| {
        inputs
            .get(id)
            .is_some_and(|r| r.get::<Uuid, _>("source_id") == origin && numeric(r.get("kind")))
    };
    match kind.as_str() {
        "formula"
            if Formula::compile(expression, input_ids.len()).is_some()
                && input_ids.iter().all(|id| number(id, source)) => {}
        "rollup" if !input_ids.is_empty() => {
            let target = inputs
                .get(&input_ids[0])
                .filter(|r| r.get::<Uuid, _>("source_id") == source)
                .and_then(|r| r.get::<Option<Uuid>, _>("target_id"))
                .ok_or_else(invalid_calculation)?;
            let allowed = match expression.as_str() {
                "count" => input_ids.len() == 1,
                "sum" | "average" | "min" | "max" => {
                    input_ids.len() == 2 && number(&input_ids[1], target)
                }
                _ => false,
            };
            if !allowed {
                return Err(invalid_calculation());
            }
            let target_page = pages::list(tx, doc, &head.limited_sources, &head.rows)
                .await?
                .into_iter()
                .find(|p| p.title_property_id.is_some() && p.source_id == Some(target))
                .ok_or_else(invalid_calculation)?;
            if target_page.effective.inactive() {
                return Err(invalid_calculation());
            }
        }
        _ => return Err(invalid_calculation()),
    }
    if replay {
        return Ok(());
    }
    if let Some(id) = property_id {
        let result=sqlx::query("UPDATE docs_properties SET name=$5,expression=$6,input_ids=$7 WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind=$4")
            .bind(doc).bind(source).bind(id).bind(kind).bind(name(raw)?).bind(expression).bind(input_ids)
            .execute(&mut **tx).await.map_err(entry_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid_calculation());
        }
    } else {
        sqlx::query("INSERT INTO docs_properties(document_id,source_id,kind,name,expression,input_ids) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(doc).bind(source).bind(kind).bind(name(raw)?).bind(expression).bind(input_ids)
            .execute(&mut **tx).await.map_err(entry_error)?;
    }
    Ok(())
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    scope: &Scope<'_>,
    rows: &[Uuid],
    pages: &mut HashMap<Uuid, &mut Page>,
) -> Result<(), DomainError> {
    if !available(tx).await? {
        return Ok(());
    }
    let head = match scope {
        Scope::Page(_, _, head) => Some(*head),
        Scope::Package => None,
    };
    let hidden = head.map_or(&[][..], |h| h.hidden_calculations.as_slice());
    let ids: Vec<_> = pages
        .values()
        .flat_map(|p| p.properties.iter())
        .filter(|p| computed(&p.kind) && !hidden.contains(&p.id))
        .map(|p| p.id)
        .collect();
    let definitions = sqlx::query(
        "SELECT id,expression,input_ids FROM docs_properties WHERE document_id=$1 AND id=ANY($2)",
    )
    .bind(doc)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let definitions: HashMap<Uuid, _> = definitions.into_iter().map(|r| (r.get("id"), r)).collect();
    let targets: Vec<_> = pages
        .values()
        .flat_map(|p| p.properties.iter())
        .filter(|p| !hidden.contains(&p.id))
        .filter_map(|p| p.target_id)
        .collect();
    let choices = sqlx::query(
        "SELECT source_id,id,name FROM docs_properties WHERE document_id=$1 AND source_id=ANY($2)
          AND kind IN ('number','autoNumber','formula','rollup') AND id<>ALL($3) ORDER BY position",
    )
    .bind(doc)
    .bind(targets)
    .bind(hidden)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for page in pages.values_mut() {
        let manage = head.is_some_and(|h| {
            h.can_edit
                && !page.row_read_only
                && (h.is_owner
                    || (page.shared_structure_editable != Some(false)
                        && !page.columns_limited
                        && !page.rows_limited))
        });
        page.properties.retain_mut(|prop| {
            if computed(&prop.kind) {
                let Some(definition) = definitions.get(&prop.id) else {
                    return false;
                };
                if manage || head.is_none() {
                    prop.expression = definition.get("expression");
                    prop.input_ids = definition.get("input_ids");
                }
            } else if manage && prop.kind == "relation" && !hidden.contains(&prop.id) {
                prop.can_rollup = true;
                prop.options = choices
                    .iter()
                    .filter(|r| Some(r.get::<Uuid, _>("source_id")) == prop.target_id)
                    .map(|r| PropertyOption {
                        id: r.get("id"),
                        name: r.get("name"),
                        stage: None,
                    })
                    .collect();
            }
            true
        });
    }
    if ids.is_empty() || rows.is_empty() {
        return Ok(());
    }
    let results:Vec<(Uuid,Uuid,String)>=sqlx::query_as(
        "SELECT r.page_id,c.property_id,c.result FROM docs_calculated_values c JOIN docs_rows r
         ON r.document_id=c.document_id AND r.id=c.row_id WHERE c.document_id=$1 AND c.property_id=ANY($2)
         AND c.row_id=ANY($3) AND c.result<>''"
    ).bind(doc).bind(ids).bind(rows).fetch_all(&mut **tx).await.map_err(db_error)?;
    for (page, id, v) in results {
        pages
            .get_mut(&page)
            .ok_or_else(invalid)?
            .values
            .insert(id, PropertyValue::Text(v));
    }
    Ok(())
}

struct Definition {
    source: Uuid,
    kind: String,
    expression: String,
    inputs: Vec<Uuid>,
}

// 계산 열끼리의 참조만 정렬한다. 역방향 관계는 순환이 아니며 계산 의존성이 남는 열만 오류다.
fn plan(defs: &HashMap<Uuid, Definition>) -> Vec<(Uuid, usize)> {
    let mut outgoing: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut remaining = HashMap::new();
    let mut ready = VecDeque::new();
    for (&id, def) in defs {
        let mut waiting = 0;
        for dep in def.inputs.iter().filter(|id| defs.contains_key(id)) {
            outgoing.entry(*dep).or_default().push(id);
            waiting += 1;
        }
        if waiting == 0 {
            ready.push_back((id, 1));
        }
        remaining.insert(id, waiting);
    }
    let mut order = Vec::new();
    while let Some((id, depth)) = ready.pop_front() {
        order.push((id, depth));
        for next in outgoing.get(&id).into_iter().flatten() {
            if let Some(n) = remaining.get_mut(next) {
                *n -= 1;
                if *n == 0 {
                    ready.push_back((*next, depth + 1));
                }
            }
        }
    }
    order.extend(
        remaining
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(id, _)| (id, 0)),
    );
    order
}

type Cell = (Uuid, Uuid);
#[derive(Default)]
struct Data {
    rows: HashMap<Uuid, Vec<Uuid>>,
    links: HashMap<Cell, Vec<Uuid>>,
    values: HashMap<Cell, String>,
    numbers: HashMap<Uuid, String>,
    kinds: HashMap<Uuid, String>,
}

impl Data {
    fn value(&self, row: Uuid, id: Uuid) -> &str {
        if self.kinds.get(&id).is_some_and(|k| k == "autoNumber") {
            return self.numbers.get(&row).map_or("", String::as_str);
        }
        self.values.get(&(row, id)).map_or("", String::as_str)
    }

    fn arguments<'a>(&'a self, row: Uuid, def: &Definition) -> Vec<&'a str> {
        if def.kind == "formula" {
            def.inputs.iter().map(|id| self.value(row, *id)).collect()
        } else {
            self.links
                .get(&(row, def.inputs[0]))
                .into_iter()
                .flatten()
                .map(|id| def.inputs.get(1).map_or("", |p| self.value(*id, *p)))
                .collect()
        }
    }
}

async fn data(tx: &mut Transaction<'_, Postgres>, doc: Uuid) -> Result<Data, DomainError> {
    let mut data = Data::default();
    let kinds: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id,kind FROM docs_properties WHERE document_id=$1")
            .bind(doc)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_error)?;
    data.kinds = kinds.into_iter().collect();
    let rows: Vec<(Uuid, Uuid, i64)> =
        sqlx::query_as("SELECT source_id,id,row_number FROM docs_rows WHERE document_id=$1")
            .bind(doc)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_error)?;
    for (source, row, n) in rows {
        data.rows.entry(source).or_default().push(row);
        data.numbers.insert(row, n.to_string());
    }
    let values:Vec<(Uuid,Uuid,String)>=sqlx::query_as(
        "SELECT row_id,property_id,value#>>'{}' FROM docs_property_values WHERE document_id=$1 AND kind='number'"
    ).bind(doc).fetch_all(&mut **tx).await.map_err(db_error)?;
    for (row, id, value) in values {
        data.values.insert((row, id), value);
    }
    let edges:Vec<(Uuid,Uuid,Uuid)>=sqlx::query_as(
        "WITH RECURSIVE active(id) AS (
            SELECT id FROM docs_pages WHERE document_id=$1 AND parent_id IS NULL AND state IN ('active','locked')
            UNION ALL SELECT p.id FROM docs_pages p JOIN active a ON a.id=p.parent_id
              WHERE p.document_id=$1 AND p.state IN ('active','locked')
         )
         SELECT v.row_id,v.property_id,v.related_id FROM docs_relation_values v JOIN docs_rows r
         ON r.document_id=v.document_id AND r.id=v.related_id JOIN active a ON a.id=r.page_id
         WHERE v.document_id=$1 ORDER BY v.related_id"
    ).bind(doc).fetch_all(&mut **tx).await.map_err(db_error)?;
    for (row, id, related) in edges {
        data.links.entry((row, id)).or_default().push(related);
    }
    Ok(data)
}

pub(crate) async fn refresh(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    op: &BlockOperation,
) -> Result<(), DomainError> {
    // 숫자가 아닌 일반 셀과 관계없는 속성을 쓸 때는 행·그래프를 읽지 않는다.
    let changed = match op {
        BlockOperation::Database {
            change:
                DatabaseChange::SetValue { property_id, .. }
                | DatabaseChange::ClearValue { property_id, .. },
            ..
        } => Some(*property_id),
        _ => None,
    };
    if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM docs_properties WHERE document_id=$1 AND kind IN ('formula','rollup'))
        AND ($2::uuid IS NULL OR EXISTS(SELECT 1 FROM docs_properties WHERE document_id=$1 AND id=$2 AND kind='number'))")
        .bind(doc).bind(changed).fetch_one(&mut **tx).await.map_err(db_error)? {return Ok(());}
    if let Some(property)=changed
        && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM docs_properties WHERE document_id=$1 AND $2=ANY(input_ids))")
            .bind(doc).bind(property).fetch_one(&mut **tx).await.map_err(db_error)? {return Ok(());}
    let mut defs = HashMap::new();
    for p in sqlx::query("SELECT id,source_id,kind,expression,input_ids FROM docs_properties WHERE document_id=$1 AND kind IN ('formula','rollup')")
        .bind(doc).fetch_all(&mut **tx).await.map_err(db_error)?{
        defs.insert(p.get("id"),Definition{source:p.get("source_id"),kind:p.get("kind"),expression:p.get("expression"),inputs:p.get("input_ids")});
    }
    let mut data = data(tx, doc).await?;
    let mut previous = HashMap::new();
    for c in sqlx::query("SELECT property_id,row_id,fingerprint,result FROM docs_calculated_values WHERE document_id=$1")
        .bind(doc).fetch_all(&mut **tx).await.map_err(db_error)?{
        previous.insert((c.get::<Uuid,_>("row_id"),c.get::<Uuid,_>("property_id")),(c.get::<Vec<u8>,_>("fingerprint"),c.get::<String,_>("result")));
    }
    let mut updates = vec![];
    for (id, depth) in plan(&defs) {
        let def = &defs[&id];
        let formula = if def.kind == "formula" {
            Formula::compile(&def.expression, def.inputs.len())
        } else {
            None
        };
        let error = if depth == 0 {
            "#CYCLE!"
        } else if depth > 32 {
            "#DEPTH!"
        } else if def.inputs.iter().any(|i| !data.kinds.contains_key(i))
            || (def.kind == "rollup" && def.inputs.is_empty())
        {
            "#REF!"
        } else {
            ""
        };
        let mut base = Sha256::new()
            .chain_update(def.expression.as_bytes())
            .chain_update([0])
            .chain_update(error);
        for input in &def.inputs {
            base.update(input.as_bytes());
        }
        for &row in data.rows.get(&def.source).into_iter().flatten() {
            let args = if error.is_empty() {
                data.arguments(row, def)
            } else {
                Vec::new()
            };
            let mut hasher = base.clone();
            for value in &args {
                hasher.update([0]);
                hasher.update(value.as_bytes());
            }
            let hash = hasher.finalize().to_vec();
            let result = if let Some((_, value)) =
                previous.remove(&(row, id)).filter(|(old, _)| old == &hash)
            {
                value
            } else {
                let next = if !error.is_empty() {
                    error.to_owned()
                } else {
                    arithmetic::evaluate(formula.as_ref(), &def.expression, &args)
                };
                updates.push(serde_json::json!({"row_id":row,"property_id":id,"fingerprint":hex::encode(hash),"result":next}));
                next
            };
            data.values.insert((row, id), result);
        }
    }
    if !updates.is_empty() {
        sqlx::query(
            "INSERT INTO docs_calculated_values(document_id,source_id,property_id,kind,row_id,fingerprint,result)
             SELECT $1,p.source_id,p.id,p.kind,c.row_id,decode(c.fingerprint,'hex'),c.result
             FROM jsonb_to_recordset($2) AS c(property_id uuid,row_id uuid,fingerprint text,result text)
             JOIN docs_properties p ON p.id=c.property_id AND p.document_id=$1
             ON CONFLICT(document_id,property_id,row_id) DO UPDATE SET fingerprint=excluded.fingerprint,result=excluded.result"
        ).bind(doc).bind(Json(updates)).execute(&mut **tx).await.map_err(db_error)?;
    }
    Ok(())
}
