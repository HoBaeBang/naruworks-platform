use super::*;
use chrono::{Datelike, NaiveDate};
use naru_core::application::docs::TaskLink;
use std::collections::{HashSet, VecDeque};

fn invalid_link() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_TASK_LINK",
        message: "작업 연결과 일정 범위를 확인해 주세요.".into(),
    }
}

async fn available(tx: &mut Transaction<'_, Postgres>) -> Result<bool, DomainError> {
    sqlx::query_scalar("SELECT to_regclass('docs_task_links') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
}

// 행 상세에서도 양방향을 탐색한다. 현재 원본의 공개된 행과 열만 사용한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    sources: &[Uuid],
    visible: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
    package: bool,
) -> Result<(), DomainError> {
    if !available(tx).await? {
        return Ok(());
    }
    let pages: HashMap<_, _> = index
        .values()
        .filter(|p| package || !p.effective.inactive())
        .filter_map(|p| p.row_id.map(|id| (id, p.id)))
        .collect();
    let links = sqlx::query(
        "SELECT row_id,related_id,kind,date_by FROM docs_task_links
        WHERE document_id=$1 AND source_id=ANY($2) AND (date_by IS NULL OR date_by=ANY($3))
        ORDER BY row_id,kind,related_id",
    )
    .bind(doc)
    .bind(sources)
    .bind(visible)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for link in links {
        let related_id = link.get("related_id");
        if let Some(id) = pages.get(&link.get::<Uuid, _>("row_id"))
            && pages.contains_key(&related_id)
        {
            index
                .get_mut(id)
                .ok_or_else(invalid_link)?
                .task_links
                .push(TaskLink {
                    related_id,
                    kind: link.get("kind"),
                    date_by: link.get("date_by"),
                });
        }
    }
    Ok(())
}

fn writable(head: &DocumentHead, id: Uuid) -> Result<(), DomainError> {
    if head.rows.hidden.contains(&id) || head.rows.read_only.contains(&id) {
        return Err(rows::forbidden());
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
    replay: bool,
) -> Result<(), DomainError> {
    let DatabaseChange::SetTaskLink {
        row_id,
        related_id,
        kind,
        date_by,
        active,
    } = change
    else {
        return Err(invalid_link());
    };
    if row_id == related_id
        || !matches!(kind.as_str(), "parent" | "predecessor")
        || (kind == "parent" && date_by.is_some())
    {
        return Err(invalid_link());
    }
    let doc = access.document_id;
    // 행 페이지와 원본 양쪽에서 같은 명령을 사용한다. 제목·행·열의 존재를 오류에 넣지 않는다.
    let (origin, a, b, locked): (Uuid, Uuid, Uuid, bool) = sqlx::query_as(
        "SELECT d.page_id,a.page_id,b.page_id,d.structure_locked FROM docs_databases d
         JOIN docs_rows a ON a.document_id=d.document_id AND a.source_id=d.id
         JOIN docs_rows b ON b.document_id=d.document_id AND b.source_id=d.id
         WHERE d.document_id=$1 AND d.id=$2 AND a.id=$3 AND b.id=$4
           AND $5 IN (d.page_id,a.page_id,b.page_id)",
    )
    .bind(doc)
    .bind(source)
    .bind(row_id)
    .bind(related_id)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(rows::forbidden)?;
    for id in [origin, a, b] {
        writable(head, id)?;
    }
    if locked {
        return Err(pages::structure_forbidden());
    }
    for id in [a, b] {
        pages::ensure_active(tx, doc, Some(id)).await?;
    }
    let date_kind = if let Some(id) = date_by {
        let check = DatabaseChange::ClearValue {
            row_id: *row_id,
            property_id: *id,
        };
        columns::authorize(tx, doc, source, access.member_id, &check, head).await?;
        let field = cell_kind(tx, doc, origin, source, *row_id, *id).await?;
        if !matches!(field.as_str(), "date" | "dateRange") {
            return Err(invalid_link());
        }
        Some(field)
    } else {
        None
    };
    if replay {
        if *active && let Some(field) = date_by {
            schedule(tx, doc, head, *row_id, *field, Trigger::Replay).await?;
        }
        return Ok(());
    }
    if *active {
        // 두 그래프의 순환 검사는 독립적이다. 문서 잠금으로 동시 추가도 직렬화한다.
        let result = sqlx::query(
            "WITH RECURSIVE path(id) AS (
               SELECT $4::uuid UNION
               SELECT l.related_id FROM path p JOIN docs_task_links l ON l.row_id=p.id
               WHERE l.document_id=$1 AND l.source_id=$2 AND l.kind=$5
             ) INSERT INTO docs_task_links(document_id,source_id,row_id,related_id,kind,date_by,date_kind)
             SELECT $1,$2,$3,$4,$5,$6,$7 WHERE NOT EXISTS(SELECT 1 FROM path WHERE id=$3)
             ON CONFLICT DO NOTHING")
            .bind(doc).bind(source).bind(row_id).bind(related_id).bind(kind).bind(date_by).bind(date_kind)
            .execute(&mut **tx).await.map_err(db_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid_link());
        }
        if let Some(field) = date_by {
            schedule(tx, doc, head, *row_id, *field, Trigger::Link).await?;
        }
    } else {
        let result = sqlx::query(
            "DELETE FROM docs_task_links WHERE document_id=$1 AND source_id=$2
            AND row_id=$3 AND related_id=$4 AND kind=$5 AND date_by IS NOT DISTINCT FROM $6",
        )
        .bind(doc)
        .bind(source)
        .bind(row_id)
        .bind(related_id)
        .bind(kind)
        .bind(date_by)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid_link());
        }
    }
    Ok(())
}

pub(crate) enum Trigger {
    Cell,
    Link,
    Replay,
}

#[derive(Clone, Copy)]
struct Span {
    start: NaiveDate,
    end: NaiveDate,
    range: bool,
}

impl Span {
    fn parse(text: &str) -> Result<Self, DomainError> {
        let (start, end) = text.split_once('/').unwrap_or((text, text));
        Ok(Self {
            start: start.parse().map_err(|_| invalid_link())?,
            end: end.parse().map_err(|_| invalid_link())?,
            range: text.contains('/'),
        })
    }
    fn after(self, last: NaiveDate) -> Result<Self, DomainError> {
        let start = last.succ_opt().ok_or_else(invalid_link)?;
        let end = start
            .checked_add_signed(self.end - self.start)
            .ok_or_else(invalid_link)?;
        if end.year() > 9999 {
            return Err(invalid_link());
        }
        Ok(Self { start, end, ..self })
    }
    fn value(self) -> String {
        if self.range {
            format!("{}/{}", self.start, self.end)
        } else {
            self.start.to_string()
        }
    }
}

// 같은 기준 열의 후속만 위상순으로 방문한다. 합류점은 갈래 밖 선행의 종료일도 비교한다.
pub(crate) async fn schedule(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    head: &DocumentHead,
    row: Uuid,
    field: Uuid,
    trigger: Trigger,
) -> Result<(), DomainError> {
    if !available(tx).await? {
        return Ok(());
    }
    let edges = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT related_id,row_id FROM docs_task_links
        WHERE document_id=$1 AND date_by=$2",
    )
    .bind(doc)
    .bind(field)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if !edges.iter().any(|&(a, b)| a == row || b == row) {
        return Ok(());
    }
    let mut next = HashMap::<Uuid, Vec<Uuid>>::new();
    let mut prev = HashMap::<Uuid, Vec<Uuid>>::new();
    for (a, b) in edges {
        next.entry(a).or_default().push(b);
        prev.entry(b).or_default().push(a);
    }
    let mut stack = vec![row];
    let mut affected = HashSet::new();
    while let Some(id) = stack.pop() {
        if affected.insert(id)
            && let Some(children) = next.get(&id)
        {
            stack.extend(children);
        }
    }
    let mut needed = affected.clone();
    let mut pending = HashMap::new();
    for &id in &affected {
        let parents = prev.get(&id).into_iter().flatten();
        needed.extend(parents.clone());
        pending.insert(id, parents.filter(|p| affected.contains(*p)).count());
    }
    let rows = sqlx::query("SELECT r.id,r.page_id,p.state,v.value #>> '{}' AS span
        FROM docs_rows r JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
        LEFT JOIN docs_property_values v ON v.document_id=r.document_id AND v.row_id=r.id AND v.property_id=$3
        WHERE r.document_id=$1 AND r.id=ANY($2)")
        .bind(doc).bind(needed.into_iter().collect::<Vec<_>>()).bind(field)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut dates = HashMap::new();
    for record in rows {
        writable(head, record.get("page_id"))?;
        if record.get::<&str, _>("state") != "active" {
            return Err(rows::forbidden());
        }
        if let Some(text) = record.get::<Option<&str>, _>("span") {
            dates.insert(record.get::<Uuid, _>("id"), Span::parse(text)?);
        }
    }
    if matches!(trigger, Trigger::Replay) {
        return Ok(());
    }
    let mut queue = VecDeque::from([row]);
    let mut ids = Vec::new();
    let mut values = Vec::new();
    while let Some(id) = queue.pop_front() {
        pending.remove(&id);
        if let Some(&date) = dates.get(&id)
            && let Some(last) = prev
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|p| dates.get(p).map(|d| d.end))
                .max()
            && date.start <= last
        {
            if id == row && matches!(trigger, Trigger::Cell) {
                return Err(invalid_link());
            }
            let moved = date.after(last)?;
            dates.insert(id, moved);
            ids.push(id);
            values.push(moved.value());
        }
        for &child in next.get(&id).into_iter().flatten() {
            let n = pending.get_mut(&child).ok_or_else(invalid_link)?;
            *n -= 1;
            if *n == 0 {
                queue.push_back(child);
            }
        }
    }
    if !pending.is_empty() {
        return Err(invalid_link());
    }
    if !ids.is_empty() {
        sqlx::query(
            "WITH moved AS (
            UPDATE docs_property_values v SET value=to_jsonb(m.val)
            FROM unnest($3::uuid[],$4::text[]) m(id,val)
            WHERE v.document_id=$1 AND v.property_id=$2 AND v.row_id=m.id RETURNING v.row_id
        ) UPDATE docs_rows SET edited_seq=$5,edited_property_id=$2
          WHERE document_id=$1 AND id IN (SELECT row_id FROM moved)",
        )
        .bind(doc)
        .bind(field)
        .bind(ids)
        .bind(values)
        .bind(head.head_seq + 1)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}
