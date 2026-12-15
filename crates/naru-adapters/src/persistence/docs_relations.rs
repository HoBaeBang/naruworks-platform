use super::*;
use naru_core::application::docs::PageState;
use std::collections::HashSet;

pub(crate) fn handles(change: &DatabaseChange) -> bool {
    use DatabaseChange::*;
    matches!(
        change,
        CreateRelation { .. }
            | EditRelation { .. }
            | DeleteRelation { .. }
            | ChangeRelations { .. }
    )
}

// pages에는 현재 사용자가 열 수 있는 페이지(복원본은 전체)만 있다.
// 제목은 페이지에서 읽고 관계에는 ID만 둔다. 역방향 열을 숨기면 양쪽에서 관계를 제외한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    reader: Option<Uuid>,
    rows: &[Uuid],
    pages: &mut HashMap<Uuid, &mut Page>,
    visible: &mut Vec<Uuid>,
) -> Result<(), DomainError> {
    let sources: Vec<_> = pages
        .values()
        .filter(|p| p.title_property_id.is_some())
        .filter_map(|p| p.source_id)
        .collect();
    let pairs = sqlx::query(
        "SELECT p.id,p.target_id,p.inverse_id,i.name,c.mode IS NOT NULL AS limited
         FROM docs_properties p JOIN docs_properties i ON i.document_id=p.document_id AND i.id=p.inverse_id
         LEFT JOIN docs_column_limits c ON c.document_id=i.document_id AND c.source_id=i.source_id
           AND c.property_id=i.id AND c.member_id=$4
         WHERE p.document_id=$1 AND p.id=ANY($2) AND p.target_id=ANY($3) AND c.mode IS DISTINCT FROM 'hidden'"
    ).bind(doc).bind(&*visible).bind(sources).bind(reader).fetch_all(&mut **tx).await.map_err(db_error)?;
    let pairs: HashMap<Uuid, _> = pairs.into_iter().map(|p| (p.get("id"), p)).collect();
    let mut withheld = HashSet::new();
    let restricted: HashSet<Uuid> = pages
        .values()
        .filter(|p| p.rows_limited)
        .filter_map(|p| p.source_id)
        .collect();
    for page in pages.values_mut() {
        page.properties.retain_mut(|p| {
            if p.kind != "relation" {
                return true;
            }
            let Some(pair) = pairs.get(&p.id) else {
                withheld.insert(p.id);
                return false;
            };
            let target = pair.get("target_id");
            p.target_id = Some(target);
            p.inverse_id = Some(pair.get("inverse_id"));
            p.inverse_name = Some(pair.get("name"));
            p.read_only |= pair.get::<bool, _>("limited");
            // 일부 행을 볼 수 없으면 과거 해제까지 포함해 해당 열의 수정자·시각은 공개하지 않는다.
            if restricted.contains(&target) {
                withheld.insert(p.id);
            }
            true
        });
    }
    visible.retain(|id| !withheld.contains(id));
    let allowed: Vec<_> = pages.values().filter_map(|p| p.row_id).collect();
    let cells: Vec<(Uuid,Uuid,Vec<Uuid>)> = sqlx::query_as(
        "SELECT r.page_id,v.property_id,array_agg(v.related_id ORDER BY v.related_id)
         FROM docs_relation_values v JOIN docs_rows r ON r.document_id=v.document_id AND r.id=v.row_id
         WHERE v.document_id=$1 AND v.property_id=ANY($2) AND v.row_id=ANY($3) AND v.related_id=ANY($4)
         GROUP BY r.page_id,v.property_id"
    ).bind(doc).bind(pairs.keys().copied().collect::<Vec<_>>()).bind(rows).bind(allowed)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    for (page, prop, ids) in cells {
        pages
            .get_mut(&page)
            .ok_or_else(invalid)?
            .values
            .insert(prop, PropertyValue::Options(ids));
    }
    Ok(())
}

fn active(page: &Page) -> Result<(), DomainError> {
    if page.row_read_only {
        return Err(rows::forbidden());
    }
    if page.effective != PageState::Active {
        return Err(DomainError::Conflict {
            code: "PROPERTY_PROTECTED",
            message: "페이지와 행의 잠금·보관·휴지통 상태를 확인해 주세요.".into(),
        });
    }
    Ok(())
}

pub(crate) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    page: Uuid,
    source: Uuid,
    change: &DatabaseChange,
    replay: bool,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    let doc = access.document_id;
    let pages = pages::list(tx, doc, &head.limited_sources, &head.rows).await?;
    let database = |source| {
        pages
            .iter()
            .find(|p| p.source_id == Some(source) && p.title_property_id.is_some())
            .ok_or_else(invalid)
    };
    let host = database(source)?;
    active(host)?;
    if let ChangeRelations {
        property_id,
        row_id,
        add,
        remove,
    } = change
    {
        let (target,inverse,limited):(Uuid,Uuid,bool)=sqlx::query_as(
            "SELECT target_id,inverse_id,EXISTS(SELECT 1 FROM docs_column_limits c
             WHERE c.document_id=p.document_id AND c.source_id=p.target_id AND c.property_id=p.inverse_id
               AND c.member_id=$4)
             FROM docs_properties p WHERE document_id=$1 AND source_id=$2 AND id=$3 AND kind='relation'"
        ).bind(doc).bind(source).bind(property_id).bind((!head.is_owner).then_some(access.member_id))
            .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
        if limited {
            return Err(pages::structure_forbidden());
        }
        active(database(target)?)?;
        let rows: HashMap<_, _> = pages
            .iter()
            .filter_map(|p| p.row_id.map(|id| (id, p)))
            .collect();
        let host_row = rows
            .get(row_id)
            .filter(|r| r.source_id == Some(source))
            .ok_or_else(invalid)?;
        if page != host.id && page != host_row.id {
            return Err(invalid());
        }
        active(host_row)?;
        let mut ids = HashSet::new();
        for id in add.iter().chain(remove) {
            if !ids.insert(*id) {
                return Err(invalid());
            }
            active(
                rows.get(id)
                    .filter(|p| p.source_id == Some(target))
                    .ok_or_else(invalid)?,
            )?;
        }
        if ids.is_empty() {
            return Err(invalid());
        }
        if replay {
            return Ok(());
        }
        let cell = Cell {
            doc,
            source,
            property: *property_id,
            row: *row_id,
            target,
            inverse,
        };
        cell.change(tx, add, remove, head.head_seq + 1).await?;
        return Ok(());
    }
    let target = match change {
        CreateRelation { target_id, .. }
        | EditRelation { target_id, .. }
        | DeleteRelation {
            target_id,
            confirm: true,
            ..
        } => *target_id,
        _ => return Err(invalid()),
    };
    if host.id != page || source == target {
        return Err(invalid());
    }
    let other = database(target)?;
    active(other)?;
    for db in [host, other] {
        if db.columns_limited || db.rows_limited {
            return Err(pages::structure_forbidden());
        }
        order::authorize(
            tx,
            doc,
            db.source_id.ok_or_else(invalid)?,
            db.id,
            head.is_owner,
        )
        .await?;
    }
    if replay {
        return Ok(());
    }
    match change {
        CreateRelation {
            name: raw,
            inverse_name,
            ..
        } => {
            let (id, inverse) = (Uuid::new_v4(), Uuid::new_v4());
            sqlx::query(
                "INSERT INTO docs_properties(document_id,source_id,id,kind,name,target_id,inverse_id)
                 VALUES ($1,$2,$3,'relation',$4,$5,$6),($1,$5,$6,'relation',$7,$2,$3)"
            ).bind(doc).bind(source).bind(id).bind(name(raw)?).bind(target).bind(inverse).bind(name(inverse_name)?)
                .execute(&mut **tx).await.map_err(entry_error)?;
        }
        EditRelation {
            property_id,
            name: raw,
            inverse_name,
            ..
        } => {
            let result = sqlx::query(
                "UPDATE docs_properties SET name=CASE WHEN id=$3 THEN $4 ELSE $6 END
                 WHERE document_id=$1 AND ((source_id=$2 AND id=$3 AND target_id=$5)
                    OR (target_id=$2 AND inverse_id=$3 AND source_id=$5))",
            )
            .bind(doc)
            .bind(source)
            .bind(property_id)
            .bind(name(raw)?)
            .bind(target)
            .bind(name(inverse_name)?)
            .execute(&mut **tx)
            .await
            .map_err(entry_error)?;
            if result.rows_affected() != 2 {
                return Err(invalid());
            }
        }
        DeleteRelation { property_id, .. } => {
            let inactive: Vec<_> = pages
                .iter()
                .filter(|p| p.effective != PageState::Active)
                .filter_map(|p| p.row_id)
                .collect();
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM docs_relation_values v JOIN docs_properties p
                 ON p.document_id=v.document_id AND p.id=v.property_id
                 WHERE v.document_id=$1 AND v.property_id=$2 AND p.source_id=$4 AND p.target_id=$5
                 AND (v.row_id=ANY($3) OR v.related_id=ANY($3)))",
            )
            .bind(doc)
            .bind(property_id)
            .bind(inactive)
            .bind(source)
            .bind(target)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
            if blocked {
                return Err(DomainError::Conflict {
                    code: "PROPERTY_PROTECTED",
                    message: "연결된 행을 먼저 복원하거나 잠금 해제해 주세요.".into(),
                });
            }
            let result=sqlx::query(
                "DELETE FROM docs_properties WHERE document_id=$1 AND source_id=$2 AND id=$3 AND target_id=$4"
            ).bind(doc).bind(source).bind(property_id).bind(target).execute(&mut **tx).await.map_err(db_error)?;
            if result.rows_affected() != 1 {
                return Err(invalid());
            }
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

struct Cell {
    doc: Uuid,
    source: Uuid,
    property: Uuid,
    row: Uuid,
    target: Uuid,
    inverse: Uuid,
}

impl Cell {
    // 전체 목록을 교체하지 않는다. 요청에 명시되지 않은 연결(숨긴 행 포함)은 그대로 남긴다.
    async fn change(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        add: &[Uuid],
        remove: &[Uuid],
        seq: i64,
    ) -> Result<(), DomainError> {
        let deleted = sqlx::query(
            "DELETE FROM docs_relation_edges WHERE document_id=$1 AND
             ((property_id=$2 AND row_id=$3 AND related_id=ANY($4)) OR
              (inverse_id=$2 AND related_id=$3 AND row_id=ANY($4)))",
        )
        .bind(self.doc)
        .bind(self.property)
        .bind(self.row)
        .bind(remove)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        let inserted=sqlx::query(
            "INSERT INTO docs_relation_edges(document_id,source_id,property_id,row_id,target_id,inverse_id,related_id)
             SELECT $1::uuid,$2::uuid,$3::uuid,$4::uuid,$5::uuid,$6::uuid,id FROM unnest($7::uuid[]) id WHERE $3::uuid<$6::uuid
             UNION ALL SELECT $1,$5,$6,id,$2,$3,$4 FROM unnest($7::uuid[]) id WHERE $6::uuid<$3::uuid
             ON CONFLICT DO NOTHING"
        ).bind(self.doc).bind(self.source).bind(self.property).bind(self.row).bind(self.target).bind(self.inverse).bind(add)
            .execute(&mut **tx).await.map_err(db_error)?;
        if deleted.rows_affected() != remove.len() as u64
            || inserted.rows_affected() != add.len() as u64
        {
            return Err(invalid());
        }
        sqlx::query(
            "UPDATE docs_rows SET edited_seq=$2,edited_property_id=CASE WHEN id=$3 THEN $4::uuid ELSE $5::uuid END
             WHERE document_id=$1 AND (id=$3 OR id=ANY($6) OR id=ANY($7))"
        ).bind(self.doc).bind(seq).bind(self.row).bind(self.property).bind(self.inverse).bind(add).bind(remove)
            .execute(&mut **tx).await.map_err(db_error)?;
        Ok(())
    }
}
