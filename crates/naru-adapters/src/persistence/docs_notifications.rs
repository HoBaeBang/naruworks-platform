use super::*;
use chrono::{DateTime, Utc};
use naru_core::application::docs::{Notice, NoticePage};
use sqlx::postgres::PgRow;

// 등록자와 원본의 구조 권한은 규칙 실행기가 검사했다. 회원 ID는 요청에서 받지 않는다.
pub(super) async fn deliver(
    tx: &mut Transaction<'_, Postgres>,
    rule: &PgRow,
    row: Uuid,
    actor: Option<Uuid>,
    event: i64,
    seq: i64,
) -> Result<(), DomainError> {
    let doc = rule.get("document_id");
    let page = rule.get("page_id");
    let source: Uuid = rule.get("source_id");
    let member = rule.get("member_id");
    let watch: Option<Uuid> = rule.get("watch_id");
    let assignee: Option<Uuid> = rule.get("assignee_id");
    if let Some(actor) = actor.filter(|id| *id != member) {
        let (_, editor, _) = docs_repeat::execution_access(tx, doc, page, actor).await?;
        if editor.rows.read_only.contains(&page) || editor.rows.hidden.contains(&page) {
            return Err(unavailable());
        }
        if let Some(property_id) = watch {
            columns::authorize(
                tx,
                doc,
                source,
                actor,
                &naru_core::application::docs::DatabaseChange::ClearValue {
                    row_id: row,
                    property_id,
                },
                &editor,
            )
            .await?;
        }
        if !sqlx::query_scalar::<_, bool>(
            "SELECT docs_can_receive($1,$2,$3,$4,$5,NULL)
            AND NOT EXISTS(SELECT 1 FROM docs_row_limits WHERE document_id=$1 AND source_id=$2
                AND member_id=$4 AND row_id=$3)
            AND NOT EXISTS(SELECT 1 FROM docs_column_limits WHERE document_id=$1 AND source_id=$2
                AND member_id=$4 AND property_id=$6 AND mode='hidden')",
        )
        .bind(doc)
        .bind(source)
        .bind(row)
        .bind(actor)
        .bind(watch)
        .bind(assignee)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?
        {
            return Err(unavailable());
        }
    }
    let recipient: Uuid = if let Some(prop) = assignee {
        sqlx::query_scalar("SELECT member_id FROM docs_assignees WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND property_id=$4 AND member_id IS NOT NULL")
            .bind(doc).bind(source).bind(row).bind(prop).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?
    } else {
        member
    };
    let (file, owner): (Uuid, Uuid) = sqlx::query_as(
        "SELECT i.id,i.owner_id FROM docs_documents d
        JOIN drive_items i ON i.id=d.file_id JOIN members m ON m.id=$4
        WHERE d.id=$1 AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
        AND docs_can_receive($1,$2,$3,$4,$5,$6) FOR SHARE OF m",
    )
    .bind(doc)
    .bind(source)
    .bind(row)
    .bind(recipient)
    .bind(watch)
    .bind(assignee)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)?;
    let shared: Option<DateTime<Utc>> = if owner == recipient {
        None
    } else {
        Some(sqlx::query_scalar("SELECT created_at FROM member_file_shares WHERE file_id=$1 AND grantee_member_id=$2
            AND (role='edit' OR download_allowed) FOR SHARE")
            .bind(file).bind(recipient).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?)
    };
    let kind = if rule.get::<Option<i32>, _>("due_minute").is_some() {
        "dateReached"
    } else if watch.is_some() {
        "valueChanged"
    } else {
        "rowAdded"
    };
    sqlx::query("INSERT INTO docs_notifications(document_id,source_id,row_id,rule_id,event_seq,attempt_seq,recipient_id,shared_at,watch_id,assignee_id,kind)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
        .bind(doc).bind(source).bind(row).bind(rule.get::<Uuid,_>("id")).bind(event).bind(seq)
        .bind(recipient).bind(shared).bind(watch).bind(assignee).bind(kind)
        .execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

// 본인에게 보이는 항목만 집계하고 페이지를 나눈다. 셀과 이름은 응답에 복사하지 않는다.
pub(super) async fn list(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &mut DocumentHead,
    offset: u32,
) -> Result<NoticePage, DomainError> {
    let fields = subscriptions::visible_fields(tx, access, head, None).await?;
    let rows = sqlx::query(
        "SELECT id,page_id,comment_id,kind,created_at,time_zone,read_at IS NOT NULL AS seen,
        count(*) FILTER(WHERE read_at IS NULL) OVER() AS unread
        FROM docs_inbox WHERE document_id=$1 AND recipient_id=$2 AND (property_id IS NULL OR property_id=ANY($4))
        ORDER BY created_at DESC,id LIMIT 51 OFFSET $3",
    )
    .bind(access.document_id)
    .bind(access.member_id)
    .bind(i64::from(offset)).bind(&fields)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    // 다른 기기에서 마지막 페이지의 항목을 지워도 이전 페이지의 미확인 수를 보존한다.
    let unread = match rows.first() {
        Some(row) => row.get("unread"),
        None if offset > 0 => sqlx::query_scalar(
            "SELECT count(*) FROM docs_inbox WHERE document_id=$1 AND recipient_id=$2 AND read_at IS NULL AND (property_id IS NULL OR property_id=ANY($3))"
        ).bind(access.document_id).bind(access.member_id).bind(&fields).fetch_one(&mut **tx).await.map_err(db_error)?,
        None => 0,
    };
    Ok(NoticePage {
        unread,
        more: rows.len() > 50,
        items: rows
            .iter()
            .take(50)
            .map(|r| Notice {
                time_zone: r.get("time_zone"),
                id: r.get("id"),
                target: NoticeTarget {
                    page_id: r.get("page_id"),
                    comment_id: r.get("comment_id"),
                },
                kind: r.get("kind"),
                read: r.get("seen"),
                at: r.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
            })
            .collect(),
    })
}

pub(super) async fn read(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &mut DocumentHead,
    id: Uuid,
) -> Result<NoticeTarget, DomainError> {
    let fields = subscriptions::visible_fields(tx, access, head, Some(id)).await?;
    let row=sqlx::query("SELECT page_id,comment_id,kind FROM docs_inbox
        WHERE document_id=$1 AND recipient_id=$2 AND id=$3 AND (property_id IS NULL OR property_id=ANY($4))")
        .bind(access.document_id).bind(access.member_id).bind(id).bind(fields)
        .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
    let target = NoticeTarget {
        page_id: row.get("page_id"),
        comment_id: row.get("comment_id"),
    };
    let kind = row.get::<&str, _>("kind");
    let update = if kind == "reminder" {
        "UPDATE docs_page_reminders SET read_at=COALESCE(read_at,clock_timestamp()) WHERE document_id=$1 AND version=$2"
    } else if matches!(kind, "mention" | "editorMention") {
        "UPDATE docs_comment_mentions SET read_at=COALESCE(read_at,clock_timestamp()) WHERE document_id=$1 AND id=$2"
    } else if target.comment_id.is_some() {
        "UPDATE docs_comment_notifications SET read_at=COALESCE(read_at,clock_timestamp()) WHERE document_id=$1 AND id=$2"
    } else {
        "UPDATE docs_notifications SET read_at=COALESCE(read_at,clock_timestamp()) WHERE document_id=$1 AND id=$2"
    };
    if sqlx::query(update)
        .bind(access.document_id)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?
        .rows_affected()
        != 1
    {
        return Err(unavailable());
    }
    Ok(target)
}
