use super::*;
use std::collections::HashSet;

// 문서 잠금과 기준 순번 검사는 단일 블록 변경과 공유한다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    document: Uuid,
    seq: i64,
    ids: Vec<Uuid>,
    command: BatchAction,
) -> Result<(), DomainError> {
    let mut order = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM docs_blocks WHERE document_id=$1 ORDER BY position",
    )
    .bind(document)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let selected: HashSet<Uuid> = ids.iter().copied().collect();
    // 중복, 다른 문서의 ID, 삭제된 대상과 잘못된 순서를 모두 쓰기 전에 거부한다.
    if ids.is_empty() || !order.iter().filter(|id| selected.contains(*id)).eq(&ids) {
        return Err(invalid());
    }
    match command {
        BatchAction::Duplicate => {
            let last = order
                .iter()
                .rposition(|id| selected.contains(id))
                .ok_or_else(invalid)? as i32;
            sqlx::query(
                "UPDATE docs_blocks SET position=position+$3 WHERE document_id=$1 AND position>$2",
            )
            .bind(document)
            .bind(last)
            .bind(ids.len() as i32)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            sqlx::query(
                "INSERT INTO docs_blocks(document_id,id,position,body,kind,last_seq)
                 SELECT document_id,gen_random_uuid(),$3::int+(row_number() OVER (ORDER BY position))::int,body,kind,$4
                 FROM docs_blocks WHERE document_id=$1 AND id=ANY($2)"
            ).bind(document).bind(&ids).bind(last).bind(seq)
             .execute(&mut **tx).await.map_err(db_error)?;
            return Ok(());
        }
        BatchAction::Delete => {
            if ids.len() == order.len() {
                return Err(invalid());
            }
            sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND id=ANY($2)")
                .bind(document)
                .bind(&ids)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
            order.retain(|id| !selected.contains(id));
        }
        // 선택한 묶음마다 이웃한 미선택 블록 하나를 넘는다. 아래로 갈 때는 끝에서 시작한다.
        BatchAction::Up => {
            if order.first() == ids.first() {
                return Err(invalid());
            }
            for i in 1..order.len() {
                if selected.contains(&order[i]) {
                    order.swap(i, i - 1);
                }
            }
        }
        BatchAction::Down => {
            if order.last() == ids.last() {
                return Err(invalid());
            }
            for i in (0..order.len() - 1).rev() {
                if selected.contains(&order[i]) {
                    order.swap(i, i + 1);
                }
            }
        }
    }
    sqlx::query(
        "UPDATE docs_blocks b SET position=pos.n::int-1
         FROM unnest($2::uuid[]) WITH ORDINALITY pos(id,n)
         WHERE b.document_id=$1 AND b.id=pos.id AND b.position<>pos.n::int-1",
    )
    .bind(document)
    .bind(&order)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}
