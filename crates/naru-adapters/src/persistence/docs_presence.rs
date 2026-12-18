use super::*;
use std::collections::HashMap;

// 세션은 서버의 현재 연결에서만 수집한다. 중복 세션은 탭마다 한 건으로 센다.
pub(super) async fn members(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    file: Uuid,
    sessions: &[Uuid],
    clock: &dyn Clock,
) -> Result<Vec<LiveMember>, DomainError> {
    let rows=sqlx::query(
        "SELECT m.id,s.id AS sid,s.login_started_at,s.last_activity_at,
            btrim(COALESCE(ms.display_name,m.google_name)) AS label
        FROM unnest($1::uuid[]) peer(id)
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
            connections: 0,
            mine: id == access.member_id,
        });
        person.connections += 1;
    }
    // 비활성 페이지·숨긴 상위 행은 명단과 인원수 모두 비운다.
    if !allowed {
        return Ok(Vec::new());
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
