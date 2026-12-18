use super::*;
use std::collections::HashMap;

// 세션은 서버의 현재 연결에서만 수집한다. 중복 세션은 탭마다 한 건으로 센다.
pub(super) async fn members(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    file: Uuid,
    peers: &[LivePeer],
    head_seq: i64,
    clock: &dyn Clock,
) -> Result<Vec<LiveMember>, DomainError> {
    let sessions: Vec<_> = peers.iter().map(|peer| peer.session_id).collect();
    let rows=sqlx::query(
        "SELECT peer.slot,m.id,s.id AS sid,s.login_started_at,s.last_activity_at,
            btrim(COALESCE(ms.display_name,m.google_name)) AS label
        FROM unnest($1::uuid[]) WITH ORDINALITY peer(id,slot)
        JOIN sessions s ON s.id=peer.id
        JOIN members m ON m.id=s.member_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
        LEFT JOIN member_settings ms ON ms.member_id=m.id
        JOIN drive_items i ON i.id=$2
        WHERE (m.id=i.owner_id OR EXISTS (
            SELECT 1 FROM member_file_shares g WHERE g.file_id=i.id AND g.grantee_member_id=m.id
                AND (g.role='edit' OR g.download_allowed)))
        AND ($4::uuid IS NULL OR EXISTS(SELECT 1 FROM docs_pages WHERE document_id=$3 AND id=$4))
        AND docs_comment_page_visible($3,$4,m.id)")
        .bind(sessions).bind(file).bind(access.document_id).bind(access.page_id)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    let now = clock.now();
    let mut allowed = false;
    let mut people = HashMap::new();
    let mut cursor_count = 0;
    for row in rows {
        if is_session_expired(
            row.get("login_started_at"),
            row.get("last_activity_at"),
            now,
        ) {
            continue;
        }
        allowed |= row.get::<Uuid, _>("sid") == access.session_id;
        let id: Uuid = row.get("id");
        let person = people.entry(id).or_insert_with(|| LiveMember {
            name: row.get::<Option<String>, _>("label").filter(|name| {
                properties::assignees::valid_name(name)
                    && name.chars().filter(char::is_ascii_digit).count() < 7
                    && !name
                        .as_bytes()
                        .windows(36)
                        .any(|part| Uuid::try_parse_ascii(part).is_ok())
            }),
            cursors: Vec::new(),
            connections: 0,
            mine: id == access.member_id,
        });
        person.connections += 1;
        // 탭별 세션이 중복돼도 해당 연결이 보낸 위치만 연결한다. 본인의 모든 탭은 제외한다.
        let index = row.get::<i64, _>("slot") as usize - 1;
        if cursor_count < 16
            && !person.mine
            && let Some(cursor) = &peers[index].cursor
            && cursor.base_seq == head_seq
            && (1..=8).contains(&cursor.spans.len())
        {
            cursor_count += 1;
            person.cursors.push(cursor.clone());
        }
    }
    // 비활성 페이지·숨긴 상위 행은 명단과 인원수 모두 비운다.
    if !allowed {
        return Ok(Vec::new());
    }
    if cursor_count > 0 {
        // 문서 공유 잠금 아래 현재 페이지의 본문만 검증한다. DB 속성과 동기화 참조는 포함하지 않는다.
        let ids: Vec<_> = people
            .values()
            .flat_map(|m| &m.cursors)
            .flat_map(|c| &c.spans)
            .map(|s| s.block_id)
            .collect();
        let rows = sqlx::query(
            "SELECT id,body,last_seq,position FROM docs_blocks
            WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND id=ANY($3)
              AND NOT EXISTS(SELECT 1 FROM docs_databases WHERE document_id=$1 AND page_id=$2)
              AND kind IN ('paragraph','heading1','heading2','heading3','heading4','bullet','quote',
                           'numbered','checklist','toggle','callout')",
        )
        .bind(access.document_id)
        .bind(access.page_id)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let blocks: HashMap<Uuid, _> = rows.into_iter().map(|r| (r.get("id"), r)).collect();
        for member in people.values_mut() {
            member.cursors.retain(|cursor| {
                let mut previous = None;
                cursor.spans.iter().all(|s| {
                    let Some(row) = blocks.get(&s.block_id) else {
                        return false;
                    };
                    let position = row.get::<i32, _>("position");
                    let ordered = previous
                        .replace(position)
                        .is_none_or(|last| last < position);
                    ordered
                        && s.block_seq == row.get::<i64, _>("last_seq")
                        && valid_range(row.get::<&str, _>("body"), s.start, s.end)
                        && (cursor.spans.len() == 1 || s.start < s.end)
                })
            });
        }
    }
    let mut people = people.into_values().collect::<Vec<_>>();
    people.sort_by(|a, b| {
        b.mine
            .cmp(&a.mine)
            .then(a.name.cmp(&b.name))
            .then(a.connections.cmp(&b.connections))
    });
    Ok(people)
}

// ProseMirror가 세는 UTF-16 단위다. 보조 평면 글자 안쪽과 본문 바깥은 사용할 수 없다.
fn valid_range(text: &str, start: u32, end: u32) -> bool {
    let mut offset = 0;
    let mut found = start == 0;
    for c in text.chars() {
        if offset >= end {
            break;
        }
        offset += c.len_utf16() as u32;
        found |= offset == start;
    }
    found && start <= end && offset == end
}
