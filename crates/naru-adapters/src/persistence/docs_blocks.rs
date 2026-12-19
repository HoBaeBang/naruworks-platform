use super::*;
use naru_core::application::docs::{BatchAction, DatabaseChange, PropertyValue};
#[path = "docs_replace.rs"]
mod replace;
#[path = "docs_selection.rs"]
mod selection;

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_BLOCK",
        message: "블록 종류 또는 위치를 확인해 주세요. 마지막 블록은 삭제할 수 없습니다.".into(),
    }
}

impl PgDocsRepository {
    // 텍스트 편집과 같은 문서 잠금 및 변경 ID 공간을 사용한다.
    pub(super) async fn apply_structure(
        &self,
        access: DocumentAccess,
        change: BlockChange,
    ) -> Result<BlockApproval, DomainError> {
        let tx = self.pool.begin().await.map_err(db_error)?;
        self.apply_structure_tx(tx, access, change).await
    }

    // 제안 수락 시에는 바깥 트랜잭션의 저장점을 사용해 서식과 제안 상태를 함께 확정한다.
    pub(super) async fn apply_structure_tx(
        &self,
        mut tx: Transaction<'_, Postgres>,
        access: DocumentAccess,
        change: BlockChange,
    ) -> Result<BlockApproval, DomainError> {
        let (file, mut head) = self.authorize(&mut tx, access, true).await?;
        if !head.is_owner
            && matches!(
                change.operation,
                BlockOperation::Database { .. }
                    | BlockOperation::CreateRow { .. }
                    | BlockOperation::DuplicatePage { .. }
                    | BlockOperation::MovePage { .. }
                    | BlockOperation::RenamePage { .. }
                    | BlockOperation::SetPageState { .. }
            )
        {
            properties::calculations::restrictions(&mut tx, access, &mut head).await?;
        }
        let id = access.document_id;
        let operation = serde_json::to_string(&change.operation).map_err(|_| invalid())?;
        // 셀 원문을 변경 이력에 중복 저장하지 않는다. 기존 이력의 재전송도 허용한다.
        let wiki = wiki::handles(&change.operation);
        let source = synced::authorize(&mut tx, access, &head, &change.operation).await?;
        let fingerprint = (source.is_some() || wiki || matches!(
            &change.operation,
            BlockOperation::Database {
                change: DatabaseChange::SaveView { .. }
                    | DatabaseChange::DeleteView { .. }
                    | DatabaseChange::RunButton { .. }
                    | DatabaseChange::SaveAutomation { .. } | DatabaseChange::ChangeAutomation { .. } | DatabaseChange::SetRowRepeat { .. }
                    | DatabaseChange::ChangeRowRepeat { .. }
                    | DatabaseChange::SaveRowTemplate { .. }
                    | DatabaseChange::DeleteRowTemplate { .. }
                    | DatabaseChange::ApplyRowTemplate { .. }
                    | DatabaseChange::SaveSprint { .. }
                    | DatabaseChange::ChangeSprint { .. }
                    | DatabaseChange::AssignSprint { .. }
                    | DatabaseChange::SetTaskLink { .. }
                    | DatabaseChange::SetReaction { .. }
                    | DatabaseChange::VerifyRow { .. }
                    | DatabaseChange::CancelVerification { .. }
                    | DatabaseChange::SaveButton { .. }
                    | DatabaseChange::SaveCalculation { .. }
                    | DatabaseChange::DeleteCalculation { .. }
                    | DatabaseChange::ChangeRelations { .. }
                    | DatabaseChange::CreateRelation { .. }
                    | DatabaseChange::EditRelation { .. }
                    | DatabaseChange::DeleteRelation { .. }
                    | DatabaseChange::SetValue {
                        value: PropertyValue::Text(_) | PropertyValue::File { .. },
                        ..
                    },
                ..
            }
        ))
        .then(|| {
            let digest = Sha256::new()
                .chain_update(change.change_id.as_bytes())
                .chain_update(operation.as_bytes())
                .finalize();
            serde_json::json!({"action": if source.is_some() {"synced"} else if wiki {"wiki"} else {"database"},"sha256":hex::encode(digest)}).to_string()
        });
        let recorded = fingerprint.as_deref().unwrap_or(&operation);
        if let Some(row) = sqlx::query(
            "SELECT seq,page_id,block_id,base_seq,block_operation,created_block_id FROM docs_changes
             WHERE document_id=$1 AND actor_id=$2 AND change_id=$3",
        )
        .bind(id)
        .bind(access.member_id)
        .bind(change.change_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        {
            let stored = row.get::<Option<&str>, _>("block_operation");
            if row.get::<Option<Uuid>, _>("page_id") != access.page_id
                || row.get::<Uuid, _>("block_id") != change.block_id
                || row.get::<i64, _>("base_seq") != change.base_seq
                || (stored != Some(recorded) && stored != Some(operation.as_str()))
            {
                return Err(DomainError::Conflict {
                    code: "CHANGE_ID_REUSED",
                    message: "다른 요청에 사용한 변경 ID입니다.".into(),
                });
            }
            // 승인 응답이 유실된 사이 권한이 줄어들었을 수 있다.
            if matches!(
                change.operation,
                BlockOperation::SetPageStyle { .. }
                    | BlockOperation::WrapColumns
                    | BlockOperation::WrapTabs
                    | BlockOperation::AddPanel { .. }
                    | BlockOperation::RenamePanel { .. }
                    | BlockOperation::RemovePanel
                    | BlockOperation::UnwrapLayout
                    | BlockOperation::AfterLayout
                    | BlockOperation::MoveIntoPanel { .. }
            ) {
                pages::ensure_body_editable(&mut tx, id, access.page_id).await?;
            }
            if wiki {
                pages::ensure_active(&mut tx, id, access.page_id).await?;
            }
            check_database_replay(&mut tx, access, &head, &change.operation,row.get("seq")).await?;
            if head.rows.seq>0 {
                rows::check_replay(&mut tx,access,&head,&change.operation).await?;
            }
            tx.commit().await.map_err(db_error)?;
            return Ok(BlockApproval {
                seq: row.get("seq"),
                created_block_id: row.get("created_block_id"),
            });
        }
        if change.base_seq != head.head_seq {
            return Err(resync());
        }

        let seq = head.head_seq + 1;
        let created_block_id;
        let mut history_access = access;
        let mut previous = None;
        let body: String;
        let page_command = wiki
            || matches!(
                change.operation,
                BlockOperation::Database { .. }
                    | BlockOperation::CreateDatabase { .. }
                    | BlockOperation::CreateRow { .. }
                    | BlockOperation::CreatePage { .. }
                    | BlockOperation::SetPageStyle { .. }
                    | BlockOperation::SetPageState { .. }
                    | BlockOperation::DuplicatePage { .. }
                    | BlockOperation::RenamePage { .. }
                    | BlockOperation::MovePage { .. }
            );
        if !page_command {
            pages::ensure_body_editable(&mut tx, id, access.page_id).await?;
        } else if !matches!(change.operation, BlockOperation::SetPageState { .. }) {
            pages::ensure_active(&mut tx, id, access.page_id).await?;
        }
        if page_command {
            pages::apply(&mut tx, access, &head, &change).await?;
            use DatabaseChange::*;
            let event = match &change.operation {
                BlockOperation::CreateRow { source_id, .. }
                | BlockOperation::Database {
                    source_id,
                    change: ApplyRowTemplate { .. },
                    ..
                } => Some((*source_id, None)),
                BlockOperation::Database {
                    source_id,
                    change:
                        RunButton { row_id, .. } | SetValue { row_id, .. } | ClearValue { row_id, .. },
                    ..
                } => Some((*source_id, Some(*row_id))),
                _ => None,
            };
            if let Some((source, row)) = event {
                properties::automations::fire(
                    &mut tx,
                    id,
                    source,
                    seq,
                    Some(access.member_id),
                    row,
                )
                .await?;
            }
            if properties::calculations::affects_inputs(&change.operation) {
                properties::calculations::refresh(&mut tx, id, &change.operation).await?;
            }
            created_block_id = None;
            body = String::new();
        } else if let BlockOperation::Undo { target_seq } | BlockOperation::Redo { target_seq } =
            &change.operation
        {
            created_block_id = None;
            let target = naru_core::application::docs::HistoryTarget {
                seq: *target_seq,
                block_id: change.block_id,
            };
            history::restore(
                &mut tx,
                access,
                seq,
                target,
                matches!(change.operation, BlockOperation::Redo { .. }),
            )
            .await?;
            // 이력에만 남았던 첨부를 되살릴 때도 현재 셀까지 합산한다.
            attachments::ensure_capacity(&mut tx, id, None, 0).await?;
            body =
                sqlx::query_scalar("SELECT body FROM docs_blocks WHERE document_id=$1 AND id=$2")
                    .bind(id)
                    .bind(change.block_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?
                    .unwrap_or_default();
        } else if let Some(target) = source {
            let edited = matches!(change.operation, BlockOperation::EditSynced { .. });
            if edited {
                history_access.page_id = target.page;
            }
            let original = if edited { target.id } else { change.block_id };
            previous =
                Some(history::capture(&mut tx, history_access, &[original], seq, None).await?);
            synced::apply(
                &mut tx,
                access,
                seq,
                change.block_id,
                target,
                &change.operation,
            )
            .await?;
            created_block_id = None;
            body = String::new();
        } else if let BlockOperation::Replace(request) = &change.operation {
            created_block_id = None;
            let (text, before) =
                replace::apply(&mut tx, access, seq, change.block_id, request).await?;
            previous = Some(before);
            body = text;
        } else {
            if let BlockOperation::Mention {
                kind, value, label, ..
            } = &change.operation
                && kind == "page"
            {
                let target = Uuid::parse_str(value).map_err(|_| invalid())?;
                if !mentions::targets(&mut tx, access, "", Some(target))
                    .await?
                    .iter()
                    .any(|t| t.title == *label)
                {
                    return Err(DomainError::Unprocessable {
                        code: "MENTION_UNAVAILABLE",
                        message: "연결할 페이지를 다시 선택해 주세요.".into(),
                    });
                }
            }
            let formatted;
            let copy_text = match &change.operation {
                BlockOperation::FormatRanges { ranges, .. } => {
                    if ranges.len() < 2 || ranges[0].block_id != change.block_id {
                        return Err(invalid());
                    }
                    formatted = ranges.iter().map(|r| r.block_id).collect::<Vec<_>>();
                    &formatted[..]
                }
                BlockOperation::Paste { .. }
                | BlockOperation::Markdown { .. }
                | BlockOperation::SetBookmark { .. }
                | BlockOperation::SetSource { .. }
                | BlockOperation::SetTable { .. }
                | BlockOperation::Mention { .. }
                | BlockOperation::Format { .. }
                | BlockOperation::Split { .. }
                | BlockOperation::Delete => std::slice::from_ref(&change.block_id),
                BlockOperation::Batch {
                    ids,
                    command: BatchAction::Delete,
                } => ids.as_slice(),
                _ => &[],
            };
            let converting = matches!(change.operation, BlockOperation::Convert { .. })
                .then_some(change.block_id);
            previous = Some(history::capture(&mut tx, access, copy_text, seq, converting).await?);
            (body, created_block_id) =
                apply_command(&mut tx, access, seq, change.block_id, change.operation).await?;
        }
        sqlx::query("UPDATE docs_documents SET head_seq=$2,structure_seq=$2 WHERE id=$1")
            .bind(id)
            .bind(seq)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query("INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation,created_block_id,page_id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
            .bind(id).bind(seq).bind(access.member_id).bind(change.change_id).bind(change.block_id)
            .bind(change.base_seq).bind(&body).bind(Sha256::digest(body.as_bytes()).to_vec())
            .bind(recorded).bind(created_block_id).bind(access.page_id).execute(&mut *tx).await.map_err(db_error)?;
        if let Some(before) = previous {
            let after = history::capture(&mut tx, history_access, &[], seq, None).await?;
            history::record(&mut tx, history_access, seq, before, after).await?;
        }
        sqlx::query("UPDATE drive_items SET updated_at=now() WHERE id=$1")
            .bind(file)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(BlockApproval {
            seq,
            created_block_id,
        })
    }
}

pub(super) async fn check_database_replay(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    operation: &BlockOperation,
    approved: i64,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let target = pages::database_target(tx, access, operation, head, true).await?;
    match operation {
        BlockOperation::CreateRow {
            inline: true, id, ..
        }
        | BlockOperation::CreateRow {
            linked: true, id, ..
        } => {
            pages::ensure_active(tx, doc, Some(*id)).await?;
        }
        BlockOperation::Database {
            source_id,
            change,
            inline,
            linked,
        } => {
            if matches!(
                change,
                DatabaseChange::SaveView { .. } | DatabaseChange::DeleteView { .. }
            ) {
                return properties::views::edit(
                    tx,
                    access,
                    head,
                    target.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    true,
                )
                .await;
            }
            if links::is_link_change(change) {
                return links::edit(tx, access, head, *source_id, change, true).await;
            }
            if properties::actions::handles(change) {
                pages::ensure_active(tx, doc, access.page_id).await?;
                return properties::actions::edit(
                    tx,
                    access,
                    head,
                    target.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    Some(approved),
                )
                .await;
            }
            columns::authorize(tx, doc, *source_id, access.member_id, change, head).await?;
            if properties::relations::handles(change) {
                return properties::relations::edit(
                    tx,
                    access,
                    head,
                    target.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    true,
                )
                .await;
            }
            use DatabaseChange::*;
            match change {
                SaveCalculation { .. } | DeleteCalculation { .. } => {
                    pages::ensure_active(tx, doc, target).await?;
                    properties::order::authorize(
                        tx,
                        doc,
                        *source_id,
                        target.ok_or_else(invalid)?,
                        head.is_owner,
                    )
                    .await?;
                    properties::calculations::define(tx, doc, *source_id, change, head, true)
                        .await?;
                }
                MoveProperty { .. }
                | SetInline { .. }
                | CreateProperty { .. }
                | SaveButton { .. }
                | RenameProperty { .. }
                | DeleteProperty { .. } => {
                    pages::ensure_active(tx, doc, target).await?;
                    properties::order::authorize(
                        tx,
                        doc,
                        *source_id,
                        target.ok_or_else(invalid)?,
                        head.is_owner,
                    )
                    .await?;
                }
                SetValue {
                    row_id,
                    property_id,
                    value: PropertyValue::File { .. } | PropertyValue::Text(_),
                }
                | ClearValue {
                    row_id,
                    property_id,
                } => {
                    pages::ensure_active(tx, doc, target).await?;
                    let kind = properties::cell_kind(
                        tx,
                        doc,
                        target.ok_or_else(invalid)?,
                        *source_id,
                        *row_id,
                        *property_id,
                    )
                    .await?;
                    if matches!(
                        change,
                        SetValue {
                            value: PropertyValue::File { .. },
                            ..
                        }
                    ) && kind != "file"
                    {
                        return Err(attachments::invalid());
                    }
                    if matches!(kind.as_str(), "date" | "dateRange") {
                        properties::tasks::schedule(
                            tx,
                            doc,
                            head,
                            *row_id,
                            *property_id,
                            properties::tasks::Trigger::Replay,
                        )
                        .await?;
                    }
                }
                SetValue { row_id, .. } if *inline || *linked => {
                    let page = sqlx::query_scalar("SELECT page_id FROM docs_rows WHERE document_id=$1 AND source_id=$2 AND id=$3")
                        .bind(doc).bind(source_id).bind(row_id).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
                    pages::ensure_active(tx, doc, Some(page)).await?;
                }
                _ => {}
            }
        }
        _ => {}
    }
    Ok(())
}

async fn apply_command(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    block_id: Uuid,
    operation: BlockOperation,
) -> Result<(String, Option<Uuid>), DomainError> {
    let id = access.document_id;
    let mut created_block_id = None;
    let row = sqlx::query(
            "SELECT position,body,kind,checked,marks,cells,parent_id,
                    EXISTS(SELECT 1 FROM docs_blocks WHERE document_id=$1 AND parent_id=$2) AS has_children
             FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3",
        )
        .bind(id)
        .bind(block_id).bind(access.page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(resync)?;
    let position: i32 = row.get("position");
    let mut body: String = row.get("body");
    let kind: String = row.get("kind");

    if kind == "synced"
        && !matches!(
            operation,
            BlockOperation::Duplicate
                | BlockOperation::Move { .. }
                | BlockOperation::Delete
                | BlockOperation::Batch { .. }
                | BlockOperation::Add
        )
    {
        return Err(synced::invalid());
    }
    if matches!(kind.as_str(), "columns" | "tabs" | "column" | "tab")
        && !matches!(
            operation,
            BlockOperation::AddPanel { .. }
                | BlockOperation::RenamePanel { .. }
                | BlockOperation::RemovePanel
                | BlockOperation::UnwrapLayout
                | BlockOperation::AfterLayout
                | BlockOperation::Move { .. }
                | BlockOperation::Duplicate
                | BlockOperation::Batch { .. }
        )
    {
        return Err(invalid());
    }
    let marks = row.get::<Json<Vec<InlineMark>>, _>("marks").0;
    if matches!(kind.as_str(), "attachment" | "bookmark")
        && !matches!(
            operation,
            BlockOperation::Add
                | BlockOperation::MoveIntoPanel { .. }
                | BlockOperation::WrapTabs
                | BlockOperation::WrapColumns
                | BlockOperation::Attach { .. }
                | BlockOperation::SetBookmark { .. }
                | BlockOperation::SetMediaDescription { .. }
                | BlockOperation::SetImage(_)
                | BlockOperation::Indent
                | BlockOperation::Outdent
                | BlockOperation::Move { .. }
                | BlockOperation::Duplicate
                | BlockOperation::Batch { .. }
                | BlockOperation::Delete
        )
    {
        return Err(if kind == "bookmark" {
            invalid()
        } else {
            attachments::invalid()
        });
    }
    // 원문 블록은 한 번에 저장하며 인라인 서식·멘션·분할 명령으로 덮어쓸 수 없다.
    if is_source(&kind)
        && matches!(
            operation,
            BlockOperation::Format { .. }
                | BlockOperation::Mention { .. }
                | BlockOperation::Split { .. }
        )
    {
        return Err(invalid());
    }
    match operation {
        BlockOperation::SetBookmark { title, url } => {
            if !(kind == "bookmark" || (kind == "paragraph" && body.is_empty()))
                || row.get::<bool, _>("has_children")
            {
                return Err(invalid());
            }
            let (title, links) = inline::bookmark(title, url)?;
            body = title;
            sqlx::query("UPDATE docs_blocks SET kind='bookmark',body=$3,marks=$4,last_seq=$5 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(&body).bind(Json(links)).bind(seq)
                .execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::SetMediaDescription { description } => {
            if description.chars().count() > 1000 || description.chars().any(char::is_control) {
                return Err(invalid());
            }
            let update = sqlx::query("UPDATE docs_blocks SET media=jsonb_set(media,'{description}',to_jsonb($3::text)),last_seq=$4
                WHERE document_id=$1 AND id=$2 AND media IS NOT NULL")
                .bind(id).bind(block_id).bind(description).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
            if update.rows_affected() != 1 {
                return Err(invalid());
            }
        }
        BlockOperation::SetImage(image) => {
            if image.alt.chars().count() > 500
                || image.caption.chars().count() > 1000
                || image
                    .alt
                    .chars()
                    .chain(image.caption.chars())
                    .any(char::is_control)
            {
                return Err(invalid());
            }
            let update = sqlx::query("UPDATE docs_blocks SET image=$3,last_seq=$4 WHERE document_id=$1 AND id=$2 AND image IS NOT NULL")
                .bind(id).bind(block_id).bind(Json(image)).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
            if update.rows_affected() != 1 {
                return Err(invalid());
            }
        }
        BlockOperation::SetSource {
            kind: next,
            language,
            text,
        } => {
            validate_source(&next, language.as_deref(), &text)?;
            if (kind != next && !(kind == "paragraph" && body.is_empty()))
                || row.get::<bool, _>("has_children")
            {
                return Err(invalid());
            }
            body = text;
            sqlx::query("UPDATE docs_blocks SET kind=$3,language=$4,body=$5,last_seq=$6 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(next).bind(language).bind(&body).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::SetTable { cells } => {
            if !matches!(kind.as_str(), "paragraph" | "table")
                || !body.is_empty()
                || row.get::<bool, _>("has_children")
            {
                return Err(invalid());
            }
            validate_table(&cells)?;
            sqlx::query("UPDATE docs_blocks SET kind='table',cells=$3,last_seq=$4 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(Json(cells)).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::Mention {
            start,
            end,
            kind: mention_kind,
            value,
            label,
        } => {
            if matches!(kind.as_str(), "divider" | "toc" | "table") {
                return Err(invalid());
            }
            let next;
            (body, next) = inline::mention(
                body,
                marks,
                TextRange { start, end },
                mention_kind,
                value,
                &label,
            )?;
            sqlx::query("UPDATE docs_blocks SET body=$3,marks=$4,last_seq=$5 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(&body).bind(Json(next)).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::Paste {
            start,
            end,
            text,
            marks: incoming,
        } => {
            if is_source(&kind) || matches!(kind.as_str(), "divider" | "toc" | "table") {
                return Err(invalid());
            }
            let next;
            (body, next) = inline::paste(body, marks, TextRange { start, end }, &text, incoming)?;
            sqlx::query("UPDATE docs_blocks SET body=$3,marks=$4,last_seq=$5 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(&body).bind(Json(next)).bind(seq)
                .execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::Markdown { marker, start, end } => {
            let next = naru_core::application::docs::markdown::convert(
                &kind,
                row.get("checked"),
                body,
                marks,
                &marker,
                TextRange { start, end },
            )?;
            body = next.text;
            sqlx::query("UPDATE docs_blocks SET kind=$3,checked=$4,body=$5,marks=$6,last_seq=$7 WHERE document_id=$1 AND id=$2")
                .bind(id).bind(block_id).bind(next.kind).bind(next.checked).bind(&body).bind(Json(next.marks)).bind(seq)
                .execute(&mut **tx).await.map_err(db_error)?;
        }
        BlockOperation::FormatRanges {
            ranges,
            kind,
            value,
            remove,
        } => {
            // 같은 문서의 서로 다른 블록을 문서 순서대로 한 번씩만 허용한다.
            let ids: Vec<_> = ranges.iter().map(|r| r.block_id).collect();
            let rows=sqlx::query("SELECT id,kind,body,marks FROM docs_blocks WHERE document_id=$1 AND id=ANY($2) AND page_id IS NOT DISTINCT FROM $3 ORDER BY position")
                .bind(id).bind(&ids).bind(access.page_id).fetch_all(&mut **tx).await.map_err(db_error)?;
            if rows.len() != ranges.len() || matches!(kind.as_str(), "date" | "page") {
                return Err(invalid());
            }
            let mut updates = Vec::with_capacity(ranges.len());
            for (row, range) in rows.into_iter().zip(ranges) {
                let block_kind: &str = row.get("kind");
                if row.get::<Uuid, _>("id") != range.block_id
                    || is_source(block_kind)
                    || matches!(
                        block_kind,
                        "divider"
                            | "toc"
                            | "table"
                            | "attachment"
                            | "bookmark"
                            | "synced"
                            | "columns"
                            | "tabs"
                            | "column"
                            | "tab"
                    )
                {
                    return Err(invalid());
                }
                let mark = InlineMark {
                    start: range.start,
                    end: range.end,
                    kind: kind.clone(),
                    value: value.clone(),
                };
                let next = inline::format(
                    row.get("body"),
                    row.get::<Json<Vec<InlineMark>>, _>("marks").0,
                    mark,
                    remove,
                )?;
                updates.push(serde_json::json!({"id":range.block_id,"marks":next}));
            }
            // 모든 UTF-16 경계와 서식을 확인한 뒤 하나의 승인 순번으로 반영한다.
            sqlx::query(
                "UPDATE docs_blocks b SET marks=u.marks,last_seq=$3
              FROM jsonb_to_recordset($2::jsonb) AS u(id uuid,marks jsonb)
              WHERE b.document_id=$1 AND b.id=u.id",
            )
            .bind(id)
            .bind(Json(updates))
            .bind(seq)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        BlockOperation::Format { mark, remove } => {
            let next = inline::format(&body, marks, mark, remove)?;
            sqlx::query(
                "UPDATE docs_blocks SET marks=$3,last_seq=$4 WHERE document_id=$1 AND id=$2",
            )
            .bind(id)
            .bind(block_id)
            .bind(Json(next))
            .bind(seq)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        BlockOperation::Add | BlockOperation::Attach { .. } | BlockOperation::Split { .. } => {
            // 바로 다음 줄은 하위 블록이 있으면 첫 자식, 없으면 다음 형제다.
            let parent: Option<Uuid> = if kind == "toggle" || row.get::<bool, _>("has_children") {
                Some(block_id)
            } else {
                row.get("parent_id")
            };
            let mut attachment_id = None;
            let mut description = None;
            let mut media_info = None;
            let (new_kind, text, next_marks) = match operation {
                BlockOperation::Attach {
                    id: file_id,
                    image,
                    media,
                    pdf,
                    name,
                    mime,
                    size,
                    sha256,
                } => {
                    attachments::claim(
                        tx,
                        id,
                        Attachment {
                            id: file_id,
                            pdf,
                            name,
                            mime,
                            size,
                            sha256,
                        },
                    )
                    .await?;
                    attachment_id = Some(file_id);
                    media_info = media.map(Json);
                    description = image.then(|| Json(ImageDescription::default()));
                    ("attachment", String::new(), Vec::new())
                }
                BlockOperation::Split { offset } => {
                    if matches!(kind.as_str(), "divider" | "toc" | "table") {
                        return Err(invalid());
                    }
                    let left = TextRange {
                        start: offset,
                        end: body.encode_utf16().count() as i32,
                    }
                    .splice(body.clone(), "")?;
                    let right = TextRange {
                        start: 0,
                        end: offset,
                    }
                    .splice(body.clone(), "")?;
                    let (first, second) = inline::split(marks, offset);
                    sqlx::query(
                        "UPDATE docs_blocks SET body=$3,last_seq=$4,marks=$5 WHERE document_id=$1 AND id=$2",
                    )
                    .bind(id)
                    .bind(block_id)
                    .bind(left)
                    .bind(seq).bind(Json(first))
                    .execute(&mut **tx)
                    .await
                    .map_err(db_error)?;
                    (
                        match kind.as_str() {
                            "bullet" | "numbered" | "checklist" => kind.as_str(),
                            _ => "paragraph",
                        },
                        right,
                        second,
                    )
                }
                _ => ("paragraph", String::new(), Vec::new()),
            };
            let new_id = Uuid::new_v4();
            sqlx::query(
                "UPDATE docs_blocks SET position=position+1 WHERE document_id=$1 AND position>$2 AND page_id IS NOT DISTINCT FROM $3",
            )
            .bind(id)
            .bind(position).bind(access.page_id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            sqlx::query("INSERT INTO docs_blocks(document_id,id,position,body,kind,last_seq,parent_id,marks,attachment_id,image,media,page_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
                    .bind(id).bind(new_id).bind(position+1).bind(text).bind(new_kind).bind(seq).bind(parent).bind(Json(next_marks)).bind(attachment_id).bind(description).bind(media_info).bind(access.page_id)
                    .execute(&mut **tx).await.map_err(db_error)?;
            created_block_id = Some(new_id);
        }
        BlockOperation::SetChecked { checked } => {
            if kind != "checklist" {
                return Err(invalid());
            }
            sqlx::query("UPDATE docs_blocks SET checked=$3 WHERE document_id=$1 AND id=$2")
                .bind(id)
                .bind(block_id)
                .bind(checked)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
        }
        BlockOperation::Convert { kind: next } => {
            if is_source(&kind) && next != "paragraph" {
                return Err(invalid());
            }
            if kind == "table"
                && row
                    .get::<Json<TableCells>, _>("cells")
                    .0
                    .iter()
                    .flatten()
                    .any(|v| !v.is_empty())
            {
                return Err(invalid());
            }
            if next == "toc" && kind != "paragraph" {
                return Err(invalid());
            }
            if matches!(next.as_str(), "divider" | "toc")
                && (!body.is_empty() || row.get::<bool, _>("has_children"))
            {
                return Err(invalid());
            }
            if !matches!(
                next.as_str(),
                "paragraph"
                    | "heading1"
                    | "heading2"
                    | "heading3"
                    | "heading4"
                    | "bullet"
                    | "quote"
                    | "numbered"
                    | "checklist"
                    | "toggle"
                    | "callout"
                    | "divider"
                    | "toc"
            ) {
                return Err(invalid());
            }
            sqlx::query("UPDATE docs_blocks SET kind=$3,language=NULL,cells=NULL,checked=(checked AND $3='checklist') WHERE document_id=$1 AND id=$2")
                .bind(id)
                .bind(block_id)
                .bind(next)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
        }
        op => {
            created_block_id = selection::apply(tx, access, seq, block_id, op).await?;
        }
    }

    Ok((body, created_block_id))
}
