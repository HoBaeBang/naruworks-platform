use super::*;

type Layouts = HashMap<Uuid, String>;

// 이동·복제·들여쓰기·일괄 삭제도 같은 제약을 적용한다. 완성된 트리만 저장한다.
pub(super) fn validate(layouts: &Layouts, children: &Children) -> Result<(), DomainError> {
    for (parent, ids) in children {
        let container = parent.and_then(|p| layouts.get(&p)).map(String::as_str);
        for id in ids {
            let kind = layouts.get(id).map(String::as_str);
            let count = children.get(&Some(*id)).map_or(0, Vec::len);
            let valid = match (container, kind) {
                (Some("tabs"), Some("tab")) | (Some("columns"), Some("column")) => count > 0,
                (Some("tabs" | "columns"), _) => false,
                (_, Some("columns")) => parent.is_none() && (2..=4).contains(&count),
                (_, Some("tabs")) => parent.is_none() && (1..=12).contains(&count),
                (_, None) => true,
                _ => false,
            };
            if !valid {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

fn title(name: &str) -> Result<&str, DomainError> {
    let name = name.trim();
    if !(1..=80).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(name)
}

pub(super) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    first: Uuid,
    op: BlockOperation,
    layouts: &mut Layouts,
    children: &mut Children,
) -> Result<Option<Uuid>, DomainError> {
    use BlockOperation::*;
    let doc = access.document_id;
    let count = children.values().map(Vec::len).sum::<usize>();
    let kind = layouts.get(&first).map(String::as_str);
    let parent = children
        .iter()
        .find(|(_, ids)| ids.contains(&first))
        .ok_or_else(invalid)?
        .0
        .to_owned();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut insert = |kind: &str, name: &str| {
        let id = Uuid::new_v4();
        added.push((id, kind.to_owned(), name.to_owned()));
        id
    };
    let root_index = |children: &Children| {
        children
            .get(&None)
            .and_then(|list| list.iter().position(|id| *id == first))
            .ok_or_else(invalid)
    };
    let mut created = None;
    match op {
        WrapColumns | WrapTabs if kind.is_none() => {
            let index = root_index(children)?;
            let (group, panel) = if matches!(op, WrapColumns) {
                ("columns", "column")
            } else {
                ("tabs", "tab")
            };
            let root = insert(group, "");
            let a = insert(panel, "1");
            let b = insert(panel, "2");
            let text = insert("paragraph", "");
            children.get_mut(&None).unwrap()[index] = root;
            children.insert(Some(root), vec![a, b]);
            children.insert(Some(a), vec![first]);
            children.insert(Some(b), vec![text]);
            created = Some(root);
        }
        AddPanel { name } if matches!(kind, Some("tabs" | "columns")) => {
            let panel = insert(
                if kind == Some("tabs") {
                    "tab"
                } else {
                    "column"
                },
                title(&name)?,
            );
            let text = insert("paragraph", "");
            children.entry(Some(first)).or_default().push(panel);
            children.insert(Some(panel), vec![text]);
            created = Some(panel);
        }
        RenamePanel { name } if matches!(kind, Some("tab" | "column")) => {
            sqlx::query(
                "UPDATE docs_blocks SET body=$3,last_seq=$4 WHERE document_id=$1 AND id=$2",
            )
            .bind(doc)
            .bind(first)
            .bind(title(&name)?)
            .bind(seq)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        RemovePanel if matches!(kind, Some("tab" | "column")) => {
            let items = children.remove(&Some(first)).ok_or_else(invalid)?;
            let siblings = children.get_mut(&parent).ok_or_else(invalid)?;
            let pos = siblings
                .iter()
                .position(|id| *id == first)
                .ok_or_else(invalid)?;
            siblings.remove(pos);
            let to = *siblings.get(pos.saturating_sub(1)).ok_or_else(invalid)?;
            let dest = children.get_mut(&Some(to)).ok_or_else(invalid)?;
            let at = if pos == 0 { 0 } else { dest.len() };
            dest.splice(at..at, items);
            removed.push(first);
        }
        UnwrapLayout if matches!(kind, Some("tabs" | "columns")) => {
            let index = root_index(children)?;
            let panels = children.remove(&Some(first)).ok_or_else(invalid)?;
            let mut bodies = Vec::new();
            for panel in panels {
                bodies.extend(children.remove(&Some(panel)).ok_or_else(invalid)?);
                removed.push(panel);
            }
            removed.push(first);
            children
                .get_mut(&None)
                .unwrap()
                .splice(index..=index, bodies);
        }
        AfterLayout if matches!(kind, Some("tabs" | "columns")) => {
            let index = root_index(children)?;
            let text = insert("paragraph", "");
            children.get_mut(&None).unwrap().insert(index + 1, text);
            created = Some(text);
        }
        MoveIntoPanel { panel }
            if kind.is_none()
                && parent != Some(panel)
                && matches!(
                    layouts.get(&panel).map(String::as_str),
                    Some("tab" | "column")
                ) =>
        {
            children
                .get_mut(&parent)
                .ok_or_else(invalid)?
                .retain(|id| *id != first);
            children.entry(Some(panel)).or_default().push(first);
        }
        _ => return Err(invalid()),
    }
    for (id, kind, _) in &added {
        if kind != "paragraph" {
            layouts.insert(*id, kind.clone());
        }
    }
    for (offset, (id, kind, body)) in added.into_iter().enumerate() {
        sqlx::query("INSERT INTO docs_blocks(document_id,page_id,id,position,kind,body,last_seq) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(doc).bind(access.page_id).bind(id).bind((count+offset) as i32).bind(kind).bind(body).bind(seq)
            .execute(&mut **tx).await.map_err(db_error)?;
    }
    if !removed.is_empty() {
        sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND id=ANY($2)")
            .bind(doc)
            .bind(removed)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
    }
    Ok(created)
}
