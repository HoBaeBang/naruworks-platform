use super::*;
use naru_core::application::docs::{DatabaseChange, ViewRule, ViewSettings, ViewWidget};

pub(super) async fn populate(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    guide: templates::Guide,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let page = Uuid::new_v4();
    for (position, (title, blocks)) in guide.pages.into_iter().enumerate() {
        // 사용법 다음에 바로 원본을 배치하면서 첫 페이지에도 인라인 표로 표시한다.
        if position == 3 {
            pages::insert_page(tx, doc, None, page, guide.project, None, 0).await?;
        }
        let page = Uuid::new_v4();
        pages::insert_page_entry(tx, doc, None, page, title, None).await?;
        home::insert_blocks(tx, doc, Some(page), &blocks).await?;
    }

    let source = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO docs_databases(document_id,page_id,is_inline) VALUES($1,$2,true) RETURNING id",
    )
    .bind(doc)
    .bind(page)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    let [status, priority, date, hours] = std::array::from_fn(|_| Uuid::new_v4());
    let [s, p, d, h] = guide.columns;
    sqlx::query(
        "INSERT INTO docs_properties(document_id,source_id,id,kind,name) VALUES
            ($1,$2,gen_random_uuid(),'title',NULL),($1,$2,$3,'status',$4),($1,$2,$5,'select',$6),
            ($1,$2,$7,'dateRange',$8),($1,$2,$9,'number',$10)",
    )
    .bind(doc)
    .bind(source)
    .bind(status)
    .bind(s)
    .bind(priority)
    .bind(p)
    .bind(date)
    .bind(d)
    .bind(hours)
    .bind(h)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    for (i, (title, note)) in guide.tasks.into_iter().enumerate() {
        let task = Uuid::new_v4();
        // 초기 예시는 변경 이력을 위조하지 않는다. 삽입 후의 변경만 순번 1부터 기록한다.
        let row = pages::insert_page(tx, doc, Some(page), task, title, Some(source), 0)
            .await?
            .ok_or_else(unavailable)?;
        sqlx::query("UPDATE docs_blocks SET body=$3 WHERE document_id=$1 AND page_id=$2")
            .bind(doc)
            .bind(task)
            .bind(note)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        sqlx::query("WITH choices AS (
            INSERT INTO docs_property_options(document_id,source_id,property_id,kind,id,name,position,stage)
            VALUES ($1,$2,$3,'status',gen_random_uuid(),$5,$7,$8),($1,$2,$4,'select',gen_random_uuid(),$6,$7,NULL)
            RETURNING property_id,kind,id
        ) INSERT INTO docs_option_values(document_id,source_id,row_id,property_id,kind,option_id)
            SELECT $1,$2,$9,property_id,kind,id FROM choices")
            .bind(doc).bind(source).bind(status).bind(priority).bind(guide.statuses[i]).bind(guide.priorities[i])
            .bind(i as i32).bind(["todo","inProgress","done"][i]).bind(row)
            .execute(&mut **tx).await.map_err(db_error)?;
        sqlx::query("WITH dates AS (SELECT CURRENT_DATE+$6::int AS start)
            INSERT INTO docs_property_values(document_id,source_id,row_id,property_id,kind,value)
            VALUES ($1,$2,$3,$4,'number',to_jsonb($7::text)),($1,$2,$3,$5,'dateRange',
                (SELECT to_jsonb(to_char(start,'YYYY-MM-DD')||'/'||to_char(start+1,'YYYY-MM-DD')) FROM dates))")
            .bind(doc).bind(source).bind(row).bind(hours).bind(date).bind([1,0,-1][i]).bind(["2","4","1"][i])
            .execute(&mut **tx).await.map_err(db_error)?;
    }

    for (name, kind) in
        guide
            .views
            .into_iter()
            .zip(["board", "calendar", "timeline", "bar", "dashboard"])
    {
        let mut settings = ViewSettings {
            kind: kind.into(),
            name: name.into(),
            search: String::new(),
            match_any: false,
            filters: vec![],
            sorts: vec![],
            colors: vec![],
            widgets: vec![],
            aggregates: vec![],
            group_by: None,
            date_by: None,
            location_by: None,
        };
        if matches!(kind, "calendar" | "timeline") {
            settings.date_by = Some(date);
        } else {
            settings.group_by = Some(status);
        }
        if matches!(kind, "bar" | "dashboard") {
            settings.aggregates.push(ViewRule {
                property_id: hours,
                operator: "sum".into(),
                value: String::new(),
                color: None,
            });
        }
        if kind == "dashboard" {
            settings.aggregates.push(ViewRule {
                property_id: status,
                operator: "count".into(),
                value: String::new(),
                color: None,
            });
            settings.widgets = vec![
                ViewWidget {
                    kind: "bar".into(),
                    aggregate: Some(0),
                },
                ViewWidget {
                    kind: "donut".into(),
                    aggregate: Some(1),
                },
            ];
        }
        let change = DatabaseChange::SaveView {
            view_id: None,
            shared: true,
            settings,
        };
        properties::views::edit(tx, access, head, page, source, &change, false).await?;
    }
    Ok(())
}
