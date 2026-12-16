use super::*;
use chrono::{DateTime, FixedOffset, Utc};
use naru_core::application::docs::{RowTemplate, RowTemplateField};
use std::collections::HashSet;

pub(super) fn in_use() -> DomainError {
    DomainError::Conflict {
        code: "ROW_TEMPLATE_IN_USE",
        message: "행 템플릿에서 이 열이나 선택지의 기본값을 먼저 해제해 주세요.".into(),
    }
}

fn invalid_template() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_ROW_TEMPLATE",
        message: "행 템플릿의 제목, 본문, 변수와 기본값을 확인해 주세요.".into(),
    }
}

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    sources: &[Uuid],
    visible: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
) -> Result<(), DomainError> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_row_templates') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
    {
        return Ok(());
    }
    // 한 열이라도 공개되지 않으면 제목·본문·다른 기본값을 포함한 정의 전체를 제외한다.
    let items = sqlx::query(
        "SELECT d.page_id,t.id,t.name,t.title,t.body,
            COALESCE(jsonb_agg(jsonb_build_object('propertyId',f.property_id,'value',COALESCE(f.option_id::text,f.argument))
              ORDER BY p.position) FILTER(WHERE f.property_id IS NOT NULL),'[]') AS fields
         FROM docs_row_templates t JOIN docs_databases d ON d.document_id=t.document_id AND d.id=t.source_id
         LEFT JOIN docs_row_template_fields f ON f.document_id=t.document_id AND f.source_id=t.source_id AND f.template_id=t.id
         LEFT JOIN docs_properties p ON p.document_id=t.document_id AND p.id=f.property_id
         WHERE t.document_id=$1 AND t.source_id=ANY($2)
         GROUP BY d.page_id,t.document_id,t.source_id,t.id
         HAVING bool_and(f.property_id IS NULL OR f.property_id=ANY($3))
         ORDER BY t.name,t.id",
    ).bind(doc).bind(sources).bind(visible).fetch_all(&mut **tx).await.map_err(db_error)?;
    for item in items {
        index
            .get_mut(&item.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid_template)?
            .row_templates
            .push(RowTemplate {
                repeat: None,
                id: item.get("id"),
                name: item.get("name"),
                title: item.get("title"),
                body: item.get("body"),
                fields: item.get::<Json<Vec<RowTemplateField>>, _>("fields").0,
            });
    }
    Ok(())
}

// 한 실행의 모든 변수는 같은 시각을 쓴다. 표현식, 회원 정보나 다른 셀을 참조하지 않는다.
struct Variables {
    date: String,
    time: String,
}

impl Variables {
    fn at(now: DateTime<Utc>) -> Self {
        let local = now.with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap());
        Self {
            date: local.format("%Y-%m-%d").to_string(),
            time: local.format("%H:%M").to_string(),
        }
    }

    fn expand(&self, raw: &str) -> Result<String, DomainError> {
        let result = raw
            .replace("{{date}}", &self.date)
            .replace("{{time}}", &self.time);
        if result.contains("{{")
            || result.contains("}}")
            || raw.contains("{{{")
            || raw.contains("}}}")
        {
            return Err(invalid_template());
        }
        Ok(result)
    }

    fn content(&self, title: &str, body: &str) -> Result<(String, Vec<String>), DomainError> {
        if title.chars().count() > 200
            || body.chars().count() > 8192
            || body.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(invalid_template());
        }
        let title = self.expand(title)?;
        pages::title(&title).map_err(|_| invalid_template())?;
        let text = self.expand(body)?;
        let lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
        if lines.len() > 64 || text.chars().count() > 8192 {
            return Err(invalid_template());
        }
        Ok((title, lines))
    }

    fn value(&self, kind: &str, raw: &str) -> Result<PropertyValue, DomainError> {
        if raw.chars().count() > 2048 {
            return Err(invalid_template());
        }
        let v = match kind {
            "status" | "select" => {
                return Ok(PropertyValue::Options(vec![
                    raw.parse().map_err(|_| invalid_template())?,
                ]));
            }
            "checkbox" => PropertyValue::Checked(raw.parse().map_err(|_| invalid_template())?),
            "text" | "date" => PropertyValue::Text(self.expand(raw)?),
            "number" => PropertyValue::Text(raw.into()),
            "dateRange" => {
                // 한쪽만 동적이면 실행 날짜에 따라 기간의 순서가 역전될 수 있다.
                if raw.contains("{{") && raw != "{{date}}/{{date}}" {
                    return Err(invalid_template());
                }
                PropertyValue::Text(self.expand(raw)?)
            }
            _ => return Err(invalid_template()),
        };
        valid(kind, &v).then_some(v).ok_or_else(invalid_template)
    }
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
    let doc = access.document_id;
    let manage = !matches!(change, ApplyRowTemplate { .. });
    authorize(tx, access, head, page, source, manage).await?;
    if matches!(change, SetRowRepeat { .. } | ChangeRowRepeat { .. }) {
        return docs_repeat::edit(tx, access, head, source, change, replay.is_some()).await;
    }
    if let ApplyRowTemplate {
        template_id,
        page_id,
    } = change
    {
        return Application {
            template_id: *template_id,
            page_id: *page_id,
            now: Utc::now(),
            replay,
        }
        .run(tx, access, head, page, source)
        .await;
    }
    if replay.is_some() {
        return Ok(());
    }
    if let DeleteRowTemplate { template_id } = change {
        let result = sqlx::query(
            "DELETE FROM docs_row_templates WHERE document_id=$1 AND source_id=$2 AND id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(template_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            if e.as_database_error().and_then(|d| d.constraint())
                == Some("docs_automation_template")
            {
                DomainError::Conflict {
                    code: "AUTOMATION_IN_USE",
                    message: "자동화에서 이 템플릿을 먼저 해제해 주세요.".into(),
                }
            } else {
                db_error(e)
            }
        })?;
        return if result.rows_affected() == 1 {
            Ok(())
        } else {
            Err(invalid_template())
        };
    }
    let SaveRowTemplate {
        template_id,
        name,
        title,
        body,
        fields,
    } = change
    else {
        return Err(invalid_template());
    };
    if !(1..=80).contains(&name.trim().chars().count())
        || name.contains(char::is_control)
        || fields.len() > 32
    {
        return Err(invalid_template());
    }
    let variables = Variables::at(Utc::now());
    variables.content(title, body)?;
    let command = if template_id.is_some() {
        "UPDATE docs_row_templates SET name=$3,title=$4,body=$5,defined_seq=$6
         WHERE document_id=$1 AND source_id=$2 AND id=$7 RETURNING id"
    } else {
        "INSERT INTO docs_row_templates(document_id,source_id,name,title,body,defined_seq)
         VALUES ($1,$2,$3,$4,$5,$6) RETURNING id"
    };
    let write = sqlx::query_scalar::<_, Uuid>(command)
        .bind(doc)
        .bind(source)
        .bind(name.trim())
        .bind(title)
        .bind(body)
        .bind(head.head_seq + 1);
    let id = if let Some(id) = template_id {
        write.bind(id)
    } else {
        write
    }
    .fetch_optional(&mut **tx)
    .await
    .map_err(entry_error)?
    .ok_or_else(invalid_template)?;
    if template_id.is_some() {
        // 다른 편집자가 등록자의 권한으로 수정한 내용을 실행할 수 없도록 재승인을 받는다.
        sqlx::query("UPDATE docs_row_repeats SET state='paused',next_at=NULL,failure=NULL WHERE document_id=$1 AND source_id=$2 AND template_id=$3")
            .bind(doc).bind(source).bind(id).execute(&mut **tx).await.map_err(db_error)?;
        sqlx::query("UPDATE docs_automations SET paused=true WHERE document_id=$1 AND source_id=$2 AND template_id=$3")
            .bind(doc).bind(source).bind(id).execute(&mut **tx).await.map_err(db_error)?;
        sqlx::query("DELETE FROM docs_row_template_fields WHERE document_id=$1 AND source_id=$2 AND template_id=$3")
            .bind(doc).bind(source).bind(id).execute(&mut **tx).await.map_err(db_error)?;
    }
    let mut seen = HashSet::new();
    for field in fields {
        if !seen.insert(field.property_id) {
            return Err(invalid_template());
        }
        let kind = sqlx::query_scalar::<_, String>(
            "SELECT kind FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=$3",
        )
        .bind(doc)
        .bind(source)
        .bind(field.property_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(invalid_template)?;
        let option = match variables.value(&kind, &field.value)? {
            PropertyValue::Options(ids) => Some(ids[0]),
            _ => None,
        };
        sqlx::query("INSERT INTO docs_row_template_fields(document_id,source_id,template_id,property_id,kind,argument,option_id)
            VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(doc).bind(source).bind(id).bind(field.property_id).bind(kind)
            .bind(if option.is_some(){""}else{&field.value}).bind(option)
            .execute(&mut **tx).await.map_err(|e| {
                if e.as_database_error().is_some_and(|d|d.is_foreign_key_violation()) {
                    invalid_template()
                } else {
                    db_error(e)
                }
            })?;
    }
    Ok(())
}

pub(super) async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    manage: bool,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    pages::ensure_active(tx, doc, Some(page)).await?;
    let (locked, shared): (bool, bool) = sqlx::query_as(
        "SELECT structure_locked,shared_structure_editable FROM docs_databases WHERE document_id=$1 AND id=$2 AND page_id=$3",
    )
        .bind(doc).bind(source).bind(page).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(rows::forbidden)?;
    if head.rows.hidden.contains(&page) || head.rows.read_only.contains(&page) {
        return Err(rows::forbidden());
    }
    if locked {
        return Err(DomainError::Conflict {
            code: "DATABASE_STRUCTURE_LOCKED",
            message: "구조 잠금을 해제한 뒤 다시 시도해 주세요.".into(),
        });
    }
    if manage
        && !head.is_owner
        && (!shared
            || head.limited_sources.contains(&source)
            || head.rows.sources.contains(&source))
    {
        return Err(pages::structure_forbidden());
    }
    Ok(())
}

pub(in crate::persistence::docs_repo) async fn scheduled(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    source: Uuid,
    template_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Uuid, DomainError> {
    let page = access.page_id.ok_or_else(invalid_template)?;
    authorize(tx, access, head, page, source, true).await?;
    let page_id = Uuid::new_v4();
    Application {
        template_id,
        page_id,
        now,
        replay: None,
    }
    .run(tx, access, head, page, source)
    .await?;
    Ok(page_id)
}

// 실행 시각과 대상 ID를 명령에서 분리해 한 번의 생성에 같은 기준을 사용한다.
struct Application {
    template_id: Uuid,
    page_id: Uuid,
    now: DateTime<Utc>,
    replay: Option<i64>,
}
impl Application {
    async fn run(
        self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        head: &DocumentHead,
        page: Uuid,
        source: Uuid,
    ) -> Result<(), DomainError> {
        let doc = access.document_id;
        let Self {
            template_id,
            page_id,
            now,
            replay,
        } = self;
        // 숨김과 읽기 전용을 구별하지 않고 실행 대상의 존재도 드러내지 않는다.
        let template = sqlx::query("SELECT title,body,defined_seq FROM docs_row_templates t
            WHERE t.document_id=$1 AND t.source_id=$2 AND t.id=$3 AND NOT EXISTS (
                SELECT 1 FROM docs_row_template_fields f JOIN docs_column_limits c
                ON c.document_id=f.document_id AND c.source_id=f.source_id AND c.property_id=f.property_id
                WHERE f.document_id=$1 AND f.source_id=$2 AND f.template_id=$3 AND c.member_id=$4)")
            .bind(doc).bind(source).bind(template_id).bind(access.member_id)
            .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(rows::forbidden)?;
        if let Some(approved) = replay {
            if head.rows.hidden.contains(&page_id) || head.rows.read_only.contains(&page_id) {
                return Err(rows::forbidden());
            }
            if template.get::<i64, _>("defined_seq") > approved {
                return Err(resync());
            }
            pages::ensure_active(tx, doc, Some(page_id)).await?;
            return Ok(());
        }
        let fields = sqlx::query_as::<_,(Uuid,String,String)>(
            "SELECT property_id,kind,COALESCE(option_id::text,argument) FROM docs_row_template_fields
             WHERE document_id=$1 AND source_id=$2 AND template_id=$3 ORDER BY property_id")
            .bind(doc).bind(source).bind(template_id).fetch_all(&mut **tx).await.map_err(db_error)?;
        let variables = Variables::at(now);
        let (title, lines) = variables.content(template.get("title"), template.get("body"))?;
        let values = fields
            .into_iter()
            .map(|(id, kind, arg)| Ok((id, variables.value(&kind, &arg)?)))
            .collect::<Result<Vec<_>, DomainError>>()?;
        materialize(
            tx,
            access,
            head,
            page,
            source,
            page_id,
            ResolvedRow {
                title,
                lines,
                values,
            },
        )
        .await
    }
}

struct ResolvedRow {
    title: String,
    lines: Vec<String>,
    values: Vec<(Uuid, PropertyValue)>,
}

// 호출자가 문서 잠금과 실행 권한을 검사했다. 행과 문단·셀은 모두 같은 승인 순번으로 기록한다.
async fn materialize(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    id: Uuid,
    row: ResolvedRow,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let seq = head.head_seq + 1;
    let row_id = pages::insert_page(tx, doc, Some(page), id, &row.title, Some(source), seq)
        .await?
        .ok_or_else(invalid_template)?;
    sqlx::query(
        "UPDATE docs_blocks SET body=$3 WHERE document_id=$1 AND page_id=$2 AND position=0",
    )
    .bind(doc)
    .bind(id)
    .bind(&row.lines[0])
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if row.lines.len() > 1 {
        sqlx::query("INSERT INTO docs_blocks(document_id,page_id,id,position,body,last_seq)
            SELECT $1,$2,gen_random_uuid(),n::int,body,$3 FROM unnest($4::text[]) WITH ORDINALITY AS x(body,n)")
            .bind(doc).bind(id).bind(seq).bind(&row.lines[1..]).execute(&mut **tx).await.map_err(db_error)?;
    }
    for (property_id, value) in row.values {
        super::apply(
            tx,
            doc,
            page,
            source,
            &DatabaseChange::SetValue {
                row_id,
                property_id,
                value,
            },
            access.member_id,
            head,
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_template_variables_use_one_korean_minute() {
        let vars = Variables::at("2028-02-28T15:03:59Z".parse().unwrap());
        assert_eq!(
            vars.expand("{{date}} {{time}}").unwrap(),
            "2028-02-29 00:03"
        );
        for arg in ["{{member}}", "{{date", "{{{time}}}", "{{1+2}}"] {
            assert!(vars.expand(arg).is_err());
        }
        assert!(vars.value("dateRange", "{{date}}/2029-01-01").is_err());
        assert!(vars.content(&"{{date}}".repeat(21), "").is_err());
    }
}
