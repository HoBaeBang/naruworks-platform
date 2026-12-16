use super::*;
#[path = "docs_layout.rs"]
mod layout;
use std::collections::{HashMap, HashSet};

type RowId = (Uuid, Option<Uuid>);
type Children = HashMap<Option<Uuid>, Vec<Uuid>>;

fn group(rows: &[RowId]) -> Children {
    let mut children = Children::new();
    for &(id, parent) in rows {
        children.entry(parent).or_default().push(id);
    }
    children
}

// 부모가 먼저 나오는 순서로 평탄화한다. 순환이나 유실된 부모가 있으면 저장하지 않는다.
fn flatten(mut children: Children) -> Result<Vec<RowId>, DomainError> {
    let count: usize = children.values().map(Vec::len).sum();
    let mut stack = vec![(None, children.remove(&None).unwrap_or_default().into_iter())];
    let mut rows = Vec::with_capacity(count);
    while let Some((parent, items)) = stack.last_mut() {
        if let Some(id) = items.next() {
            rows.push((id, *parent));
            if let Some(nested) = children.remove(&Some(id)) {
                stack.push((Some(id), nested.into_iter()));
            }
        } else {
            stack.pop();
        }
    }
    if count != rows.len() {
        return Err(invalid());
    }
    Ok(rows)
}

// 부모와 자식을 함께 선택해도 이동과 복제는 한 번만 한다.
fn roots(rows: &[RowId], selected: &HashSet<Uuid>) -> HashSet<Uuid> {
    let mut covered = HashSet::new();
    let mut roots = HashSet::new();
    for &(id, parent) in rows {
        if parent.is_some_and(|p| covered.contains(&p)) {
            covered.insert(id);
        } else if selected.contains(&id) {
            covered.insert(id);
            roots.insert(id);
        }
    }
    roots
}

fn remove(rows: &[RowId], selected: &HashSet<Uuid>) -> Result<Children, DomainError> {
    if selected.len() == rows.len() {
        return Err(invalid());
    }
    // 삭제 대상만 제거하고 남은 자식은 가장 가까운 생존 조상 아래로 올린다.
    let mut promoted = HashMap::new();
    let mut children = Children::new();
    for &(id, parent) in rows {
        let parent = parent.and_then(|p| promoted.get(&p).copied().unwrap_or(Some(p)));
        if selected.contains(&id) {
            promoted.insert(id, parent);
        } else {
            children.entry(parent).or_default().push(id);
        }
    }
    Ok(children)
}

fn duplicate(
    rows: &[RowId],
    children: &mut Children,
    roots: &HashSet<Uuid>,
) -> Result<HashMap<Uuid, Uuid>, DomainError> {
    let mut copies = HashMap::new();
    let mut groups = Children::new();
    for &(id, parent) in rows {
        let copied_parent = parent.and_then(|p| copies.get(&p).copied());
        if copied_parent.is_some() || roots.contains(&id) {
            let new_id = Uuid::new_v4();
            copies.insert(id, new_id);
            if copied_parent.is_some() {
                children.entry(copied_parent).or_default().push(new_id);
            } else {
                groups.entry(parent).or_default().push(new_id);
            }
        }
    }
    for (parent, ids) in groups {
        let siblings = children.get_mut(&parent).ok_or_else(invalid)?;
        let last = siblings
            .iter()
            .rposition(|id| roots.contains(id))
            .ok_or_else(invalid)?;
        siblings.splice(last + 1..last + 1, ids);
    }
    Ok(copies)
}

fn nudge(children: &mut Children, roots: &HashSet<Uuid>, down: bool) -> Result<(), DomainError> {
    for siblings in children.values_mut() {
        if down {
            siblings.reverse();
        }
        if siblings.first().is_some_and(|id| roots.contains(id)) {
            return Err(invalid());
        }
        for i in 1..siblings.len() {
            if roots.contains(&siblings[i]) {
                siblings.swap(i, i - 1);
            }
        }
        if down {
            siblings.reverse();
        }
    }
    Ok(())
}

fn relocate(
    rows: &[RowId],
    children: &mut Children,
    id: Uuid,
    operation: BlockOperation,
) -> Result<Option<Uuid>, DomainError> {
    let parent = rows.iter().find(|r| r.0 == id).ok_or_else(invalid)?.1;
    let siblings = children.get_mut(&parent).ok_or_else(invalid)?;
    let index = siblings.iter().position(|x| *x == id).ok_or_else(invalid)?;
    match operation {
        BlockOperation::Indent => {
            let prior = siblings[index.checked_sub(1).ok_or_else(invalid)?];
            siblings.remove(index);
            children.entry(Some(prior)).or_default().push(id);
            return Ok(Some(prior));
        }
        BlockOperation::Outdent => {
            let p = parent.ok_or_else(invalid)?;
            let grandparent = rows.iter().find(|r| r.0 == p).ok_or_else(invalid)?.1;
            siblings.remove(index);
            let outer = children.get_mut(&grandparent).ok_or_else(invalid)?;
            let after = outer.iter().position(|x| *x == p).ok_or_else(invalid)? + 1;
            outer.insert(after, id);
        }
        BlockOperation::Move { position } => {
            let target = rows.get(position as usize).ok_or_else(invalid)?.0;
            let to = siblings
                .iter()
                .position(|x| *x == target)
                .ok_or_else(invalid)?;
            siblings.remove(index);
            siblings.insert(to, id);
        }
        _ => return Err(invalid()),
    }
    Ok(None)
}

// 단일·다중 명령 모두 같은 문서 잠금 안에서 부모와 순서를 함께 갱신한다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    first: Uuid,
    operation: BlockOperation,
) -> Result<Option<Uuid>, DomainError> {
    let document = access.document_id;
    let records = sqlx::query_as::<_, (Uuid,Option<Uuid>,String)>(
        "SELECT id,parent_id,kind FROM docs_blocks WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 ORDER BY position",
    )
    .bind(document).bind(access.page_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut layouts = HashMap::new();
    let rows: Vec<RowId> = records
        .into_iter()
        .map(|(id, parent, kind)| {
            if matches!(kind.as_str(), "tabs" | "columns" | "tab" | "column") {
                layouts.insert(id, kind);
            }
            (id, parent)
        })
        .collect();
    let mut children = group(&rows);
    let mut created = None;
    let single = matches!(operation, BlockOperation::Duplicate);
    let batch = match operation {
        op @ (BlockOperation::WrapColumns
        | BlockOperation::WrapTabs
        | BlockOperation::AddPanel { .. }
        | BlockOperation::RenamePanel { .. }
        | BlockOperation::RemovePanel
        | BlockOperation::UnwrapLayout
        | BlockOperation::AfterLayout
        | BlockOperation::MoveIntoPanel { .. }) => {
            created = layout::edit(tx, access, seq, first, op, &mut layouts, &mut children).await?;
            None
        }
        BlockOperation::Batch { ids, command } => Some((ids, command)),
        BlockOperation::Duplicate => Some((vec![first], BatchAction::Duplicate)),
        BlockOperation::Delete => Some((vec![first], BatchAction::Delete)),
        op => {
            if let Some(parent) = relocate(&rows, &mut children, first, op)? {
                let leaf: bool = sqlx::query_scalar(
                    "SELECT kind IN ('divider','synced','toc','table','code','math','mermaid','attachment','bookmark') FROM docs_blocks WHERE document_id=$1 AND id=$2",
                )
                .bind(document)
                .bind(parent)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_error)?;
                if leaf {
                    return Err(invalid());
                }
            }
            None
        }
    };
    if let Some((ids, command)) = batch {
        let selected: HashSet<_> = ids.iter().copied().collect();
        if ids.first() != Some(&first)
            || !rows
                .iter()
                .map(|r| r.0)
                .filter(|id| selected.contains(id))
                .eq(ids.iter().copied())
        {
            return Err(invalid());
        }
        let roots = roots(&rows, &selected);
        match command {
            BatchAction::Up | BatchAction::Down => {
                nudge(&mut children, &roots, matches!(command, BatchAction::Down))?
            }
            BatchAction::Delete => {
                if ids.iter().any(|id| layouts.contains_key(id)) {
                    return Err(invalid());
                }
                children = remove(&rows, &selected)?;
                sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND id=ANY($2)")
                    .bind(document)
                    .bind(&ids)
                    .execute(&mut **tx)
                    .await
                    .map_err(db_error)?;
            }
            BatchAction::Duplicate => {
                let copies = duplicate(&rows, &mut children, &roots)?;
                for (source, target) in &copies {
                    if let Some(kind) = layouts.get(source) {
                        layouts.insert(*target, kind.clone());
                    }
                }
                if single {
                    created = copies.get(&first).copied();
                }
                let (sources, targets): (Vec<_>, Vec<_>) = copies.into_iter().unzip();
                sqlx::query(
                    "INSERT INTO docs_blocks(document_id,id,position,body,kind,language,checked,marks,cells,attachment_id,image,media,last_seq,page_id)
                     SELECT b.document_id,c.target,b.position+$4,b.body,b.kind,b.language,b.checked,b.marks,b.cells,b.attachment_id,b.image,b.media,$5,b.page_id
                     FROM docs_blocks b JOIN unnest($2::uuid[],$3::uuid[]) c(source,target) ON b.id=c.source
                     WHERE b.document_id=$1"
                ).bind(document).bind(sources).bind(targets).bind(rows.len() as i32).bind(seq)
                 .execute(&mut **tx).await.map_err(db_error)?;
            }
        }
    }
    if !layouts.is_empty() {
        layout::validate(&layouts, &children)?;
    }
    let (order, parents): (Vec<_>, Vec<_>) = flatten(children)?.into_iter().unzip();
    sqlx::query(
        "UPDATE docs_blocks b SET position=pos.n::int-1,parent_id=pos.parent
         FROM unnest($2::uuid[],$3::uuid[]) WITH ORDINALITY pos(id,parent,n)
         WHERE b.document_id=$1 AND b.id=pos.id
           AND (b.position<>pos.n::int-1 OR b.parent_id IS DISTINCT FROM pos.parent)",
    )
    .bind(document)
    .bind(order)
    .bind(parents)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_unreachable_or_cyclic_blocks() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        assert!(flatten(group(&[(a, None), (b, Some(c))])).is_err());
        assert!(flatten(group(&[(a, None), (b, Some(c)), (c, Some(b))])).is_err());
    }
}
