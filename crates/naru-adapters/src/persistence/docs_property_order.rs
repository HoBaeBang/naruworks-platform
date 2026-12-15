use super::*;

// 현재 페이지와 상위 경로의 상태, 문서·행·열 권한은 호출자가 확인한다.
// 행 상세에서는 해당 원본 순서만 변경할 수 있다. 재전송도 현재 권한으로 검사한다.
pub(crate) async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    page: Uuid,
    owner: bool,
) -> Result<(), DomainError> {
    let (locked, shared): (bool, bool) = sqlx::query_as(
        "SELECT d.structure_locked,d.shared_structure_editable
         FROM docs_databases d WHERE d.document_id=$1 AND d.id=$2
         AND (d.page_id=$3 OR EXISTS (
            SELECT 1 FROM docs_rows r JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
            WHERE r.document_id=d.document_id AND r.source_id=d.id AND r.page_id=$3
            AND r.source_page_id=d.page_id AND p.parent_id=d.page_id))",
    )
    .bind(doc)
    .bind(source)
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    if !owner && !shared {
        return Err(pages::structure_forbidden());
    }
    if locked {
        return Err(DomainError::Conflict {
            code: "DATABASE_STRUCTURE_LOCKED",
            message: "데이터베이스 구조 잠금을 해제한 뒤 다시 시도해 주세요.".into(),
        });
    }
    Ok(())
}

pub(super) async fn move_property(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    property: Uuid,
    position: i32,
) -> Result<(), DomainError> {
    // 문서 잠금 안에서 제목을 뺀 목록의 최종 위치를 해석한다.
    let slots: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id,position FROM docs_properties
         WHERE document_id=$1 AND source_id=$2 AND kind<>'title' ORDER BY position",
    )
    .bind(doc)
    .bind(source)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let from = slots
        .iter()
        .position(|(id, _)| *id == property)
        .ok_or_else(invalid)?;
    let to = usize::try_from(position).map_err(|_| invalid())?;
    if to >= slots.len() || from == to {
        return Err(invalid());
    }
    let affected = &slots[from.min(to)..=from.max(to)];
    let (mut ids, positions): (Vec<_>, Vec<_>) = affected.iter().copied().unzip();
    if from < to {
        ids.rotate_left(1);
    } else {
        ids.rotate_right(1);
    }
    let result = sqlx::query(
        "UPDATE docs_properties p SET position=s.pos FROM unnest($3::uuid[], $4::bigint[]) AS s(id,pos)
         WHERE p.document_id=$1 AND p.source_id=$2 AND p.id=s.id AND p.kind<>'title'",
    )
    .bind(doc)
    .bind(source)
    .bind(ids)
    .bind(positions)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if result.rows_affected() != affected.len() as u64 {
        return Err(invalid());
    }
    Ok(())
}
