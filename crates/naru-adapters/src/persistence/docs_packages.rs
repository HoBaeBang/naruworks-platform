//! 승인된 문단을 한 시점에 읽고 검증한 ZIP만 드라이브 버전으로 공개한다.
use super::sharing_repo::PgSharingRepository;
use bytes::Bytes;
use naru_core::application::docs::{Page, PageStyle};
use naru_core::application::ports::ObjectStore;
use naru_core::domain::{
    error::DomainError,
    sharing::{FILE_REVISION_RETENTION_DAYS, MAX_FILE_REVISIONS},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::collections::HashSet;
use std::io::{Cursor, Write};
use uuid::Uuid;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[path = "docs_package_integrity.rs"]
mod integrity;

fn failed<T>(_: T) -> DomainError {
    DomainError::Internal("나루닥스 복원 파일 처리 실패".into())
}
fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Block {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    synced_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachment_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<naru_core::application::docs::ImageDescription>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media: Option<naru_core::application::docs::Media>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cells: Option<naru_core::application::docs::TableCells>,
    #[serde(default)]
    checked: bool,
    #[serde(default)]
    marks: Vec<naru_core::application::docs::inline::InlineMark>,
    parent_id: Option<Uuid>,
    kind: String,
    id: Uuid,
    position: i32,
    last_seq: i64,
    text: String,
}
// 루트는 pageId: null이다. 누락된 키를 루트로 오인하지 않는다.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PackagedStyle {
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) page_id: Option<Uuid>,
    pub(crate) style: PageStyle,
}

// 잠금·보관·휴지통 상태여도 복원 대상인 일반 페이지의 꾸미기는 유지한다.
pub(crate) fn valid_styles(styles: &[PackagedStyle], pages: &[Page]) -> bool {
    if styles.is_empty() {
        return true;
    }
    let mut targets: HashSet<_> = pages
        .iter()
        .filter(|p| p.source_id.is_none() && p.row_id.is_none() && p.title_property_id.is_none())
        .map(|p| Some(p.id))
        .collect();
    targets.insert(None);
    styles
        .iter()
        .all(|entry| targets.remove(&entry.page_id) && entry.style.is_valid())
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: i32,
    document_id: Uuid,
    drive_file_id: Uuid,
    title: String,
    snapshot_seq: i64,
    #[serde(default)]
    thread_seq: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    threads: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    suggestions: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pages: Vec<Page>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    page_styles: Vec<PackagedStyle>,
    blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<naru_core::application::docs::Attachment>,
}

pub struct Candidate {
    keys: Vec<String>,
    doc: Document,
    previous: Option<Uuid>,
    published: Option<integrity::Published>,
}

fn markdown_table(out: &mut String, indent: &str, cells: &[Vec<String>]) {
    for (i, row) in cells.iter().enumerate() {
        out.push_str(indent);
        out.push('|');
        for cell in row {
            out.push(' ');
            for ch in cell.chars() {
                if ch.is_ascii_punctuation() {
                    out.push('\\');
                }
                out.push(ch);
            }
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push_str(indent);
            out.push('|');
            out.push_str(&" --- |".repeat(row.len()));
            out.push('\n');
        }
    }
}

fn csv_guard(text: &str) -> &'static str {
    if text
        .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .starts_with(['=', '+', '-', '@'])
        || text.starts_with(['\t', '\r', '\n'])
    {
        "'"
    } else {
        ""
    }
}

fn archive(doc: &Document, originals: Vec<Bytes>) -> Result<Bytes, DomainError> {
    let json = serde_json::to_vec(doc).map_err(failed)?;
    // 현재 지원하는 일반 텍스트는 실행 가능한 HTML과 링크로 해석하지 않는다.
    let mut markdown = format!(
        "# {}\n\n",
        doc.title
            .chars()
            .flat_map(|c| if c.is_ascii_punctuation() {
                vec!['\\', c]
            } else {
                vec![c]
            })
            .collect::<String>()
    );
    let mut csv = String::new();
    let mut current = None;
    let pages: std::collections::HashMap<_, _> = doc.pages.iter().map(|p| (p.id, p)).collect();
    let sources: HashSet<_> = doc
        .blocks
        .iter()
        .filter(|b| {
            b.kind == "paragraph"
                && b.page_id.is_none_or(|id| {
                    pages.get(&id).is_some_and(|page| {
                        page.effective == naru_core::application::docs::PageState::Active
                            && page.title_property_id.is_none()
                    })
                })
        })
        .map(|b| b.id)
        .collect();
    let mut unavailable = 0;
    let mut unsupported = 0;
    let mut guarded = 0;
    if !pages.is_empty() {
        csv.push_str("pageId,pageParentId,pagePosition,pageTitle,");
    }
    csv.push_str("position,blockId,lastSeq,kind,parentId,checked,text\r\n");
    let mut levels = std::collections::HashMap::<Uuid, usize>::new();
    let mut counters = std::collections::HashMap::<Option<Uuid>, usize>::new();
    for b in &doc.blocks {
        if let Some(id) = b.page_id {
            let page = pages.get(&id).ok_or_else(|| failed(()))?;
            // 복원용 JSON·첨부는 모두 유지하고 읽기용 Markdown·CSV에서만 비활성 가지를 뺀다.
            if page.effective.inactive() {
                continue;
            }
            let parent = page.parent_id.unwrap_or(doc.document_id);
            if current != Some(id) {
                current = Some(id);
                levels.clear();
                counters.clear();
                markdown.push_str("# ");
                for ch in page.title.chars() {
                    if ch.is_ascii_punctuation() {
                        markdown.push('\\');
                    }
                    markdown.push(ch);
                }
                markdown.push_str(&format!(
                    "\n\n<!-- page {id} parent {parent} position {} -->\n\n",
                    page.position
                ));
            }
            let guard = csv_guard(&page.title);
            guarded += usize::from(!guard.is_empty());
            csv.push_str(&format!(
                "{id},{parent},{},\"{guard}{}\",",
                page.position,
                page.title.replace('"', "\"\"")
            ));
        } else if !pages.is_empty() {
            csv.push_str(&format!("{},,,,", doc.document_id));
        }
        let level = match b.parent_id {
            Some(parent) => levels.get(&parent).copied().ok_or_else(|| failed(()))? + 1,
            None => 0,
        };
        levels.insert(b.id, level);
        // 읽기용 들여쓰기를 제한하고 실제 부모 관계는 JSON·CSV에 보존한다.
        let indent = "  ".repeat(level.min(16));
        let number = counters.entry(b.parent_id).or_default();
        *number = if b.kind == "numbered" { *number + 1 } else { 0 };
        let numbered;
        let mut kind = b.kind.as_str();
        let mut placeholder = None;
        let marker = match kind {
            "numbered" => {
                numbered = format!("{number}. ");
                &numbered
            }
            "checklist" if b.checked => "- [x] ",
            "checklist" => "- [ ] ",
            "toggle" => "▾ ",
            "callout" => {
                markdown.push_str(&indent);
                markdown.push_str("> [!NOTE]\n");
                "> "
            }
            "divider" => "---",
            "columns" => "[다단]",
            "tabs" => "[탭 묶음]",
            "column" => "단 · ",
            "tab" => "탭 · ",
            "synced" if !b.synced_source_id.is_some_and(|id| sources.contains(&id)) => {
                unavailable += 1;
                placeholder = Some("동기화 원본을 열 수 없음");
                ""
            }
            "synced" => "[동기화 참조] ",
            "toc" => "[TOC]",
            "heading1" => "# ",
            "heading2" => "## ",
            "heading3" => "### ",
            "heading4" => "#### ",
            "bullet" => "- ",
            "quote" => "> ",
            "paragraph" | "table" | "bookmark" | "attachment" | "code" | "math" | "mermaid" => {
                "    "
            }
            _ => {
                unsupported += 1;
                kind = "unsupported";
                placeholder = Some("미지원 블록 · 원문은 document.json 참고");
                ""
            }
        };
        let encoded;
        let csv_text = if let Some(message) = placeholder {
            markdown.push_str(&indent);
            markdown.push_str(message);
            markdown.push('\n');
            message
        } else if let Some(id) = b.attachment_id {
            let file = doc
                .attachments
                .iter()
                .find(|f| f.id == id)
                .ok_or_else(|| failed(()))?;
            markdown.push_str(&indent);
            let label = if let Some(image) = &b.image {
                markdown.push('!');
                &image.alt
            } else if let Some(media) = &b.media
                && !media.description.is_empty()
            {
                &media.description
            } else {
                &file.name
            };
            markdown.push('[');
            for ch in label.chars() {
                if ch.is_ascii_punctuation() {
                    markdown.push('\\');
                }
                markdown.push(ch);
            }
            markdown.push_str(&format!("](attachments/{id})\n"));
            if let Some(image) = &b.image {
                if !image.caption.is_empty() {
                    markdown.push_str(&indent);
                    for ch in image.caption.chars() {
                        if ch.is_ascii_punctuation() {
                            markdown.push('\\');
                        }
                        markdown.push(ch);
                    }
                    markdown.push('\n');
                }
                encoded = serde_json::to_string(image).map_err(failed)?;
                &encoded
            } else if let Some(media) = &b.media {
                encoded =
                    serde_json::to_string(&serde_json::json!({"name":file.name,"media":media}))
                        .map_err(failed)?;
                &encoded
            } else {
                &file.name
            }
        } else if b.kind == "bookmark" {
            let url = b
                .marks
                .first()
                .and_then(|m| m.value.as_deref())
                .ok_or_else(|| failed(()))?;
            markdown.push_str(&indent);
            markdown.push('[');
            for ch in b.text.chars() {
                if ch.is_ascii_punctuation() {
                    markdown.push('\\');
                }
                markdown.push(ch);
            }
            // 꺾쇠로 감싸 주소의 괄호를 보존하고 엔티티가 주소를 바꾸지 않도록 한다.
            markdown.push_str(&format!("](<{}>)\n", url.replace('&', "&amp;")));
            encoded = serde_json::to_string(&serde_json::json!({"title":b.text,"url":url}))
                .map_err(failed)?;
            &encoded
        } else if naru_core::application::docs::is_source(&b.kind) {
            let lang = b.language.as_deref().unwrap_or(&b.kind);
            // 원문 안의 백틱으로 내보낸 코드 울타리가 닫히지 않도록 한 글자 더 길게 만든다.
            let longest = b
                .text
                .split(|ch| ch != '`')
                .map(str::len)
                .max()
                .unwrap_or(0);
            let fence = "`".repeat(3.max(longest + 1));
            markdown.push_str(&format!("{indent}{fence}{lang}\n"));
            for line in b.text.split('\n') {
                markdown.push_str(&indent);
                markdown.push_str(line);
                markdown.push('\n');
            }
            markdown.push_str(&format!("{indent}{fence}\n"));
            &b.text
        } else if let Some(cells) = &b.cells {
            markdown_table(&mut markdown, &indent, cells);
            encoded = serde_json::to_string(cells).map_err(failed)?;
            &encoded
        } else {
            for (i, line) in b.text.split('\n').enumerate() {
                let prefix = if i == 0 || marker == "> " {
                    marker
                } else {
                    "    "
                };
                markdown.push_str(&indent);
                markdown.push_str(prefix);
                if prefix == "    " {
                    markdown.push_str(line)
                } else {
                    for c in line.chars() {
                        if c.is_ascii_punctuation() {
                            markdown.push('\\')
                        }
                        markdown.push(c)
                    }
                }
                markdown.push('\n');
            }
            &b.text
        };
        markdown.push('\n');
        // 스프레드시트 수식 실행을 막고 원문은 문서 JSON에 보존한다.
        let prefix = csv_guard(csv_text);
        guarded += usize::from(!prefix.is_empty());
        csv.push_str(&format!(
            "{},{},{},{},{},{},\"{}{}\"\r\n",
            b.position,
            b.id,
            b.last_seq,
            kind,
            b.parent_id.map(|id| id.to_string()).unwrap_or_default(),
            b.checked,
            prefix,
            csv_text.replace('"', "\"\"")
        ));
    }
    // 읽기용 파일에서 생략한 항목과 ZIP 전체에서 제외한 설정을 구분한다. 민감한 원문과 계정 정보는 요약하지 않는다.
    let conversion = serde_json::json!({
        "readingCopies": ["document.md", "blocks.csv"],
        "notice": "Markdown과 CSV는 읽기용입니다. 구조·서식·표 속성·댓글·제안과 첨부 참조는 document.json을 확인하세요.",
        "excluded": "공유 대상과 행·열별 접근 권한, 개인 보기, 행 반응, 자동화 규칙과 해당 실행 이력은 이 ZIP으로 복원할 수 없습니다. 공유와 자동 실행을 중지한 상태에서 원본을 대조하세요.",
        "inactivePages": doc.pages.iter().filter(|page| page.effective.inactive()).count(),
        "databaseRows": doc.pages.iter().filter(|page| page.row_id.is_some()).count(),
        "threads": doc.threads.len(),
        "suggestions": doc.suggestions.len(),
        "unavailableSyncedBlocks": unavailable,
        "unsupportedBlocks": unsupported,
        "escapedCsvCells": guarded,
    });
    markdown.push_str("> 읽기용 사본입니다. 변환 범위와 누락 항목은 `manifest.json`의 `conversion`을 확인하세요.\n");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut files = serde_json::Map::new();
    for (name, content) in [
        ("document.json", json.as_slice()),
        ("document.md", markdown.as_bytes()),
        ("blocks.csv", csv.as_bytes()),
    ] {
        zip.start_file(name, opts).map_err(failed)?;
        zip.write_all(content).map_err(failed)?;
        files.insert(
            name.to_owned(),
            serde_json::json!({"sha256":hash(content),"size":content.len()}),
        );
    }
    for (file, data) in doc.attachments.iter().zip(originals) {
        let path = format!("attachments/{}", file.id);
        zip.start_file(&path, opts).map_err(failed)?;
        zip.write_all(&data).map_err(failed)?;
        files.insert(
            path,
            serde_json::json!({"size":file.size,"sha256":file.sha256}),
        );
    }
    zip.start_file("manifest.json", opts).map_err(failed)?;
    serde_json::to_writer(
        &mut zip,
        &serde_json::json!({
            "formatVersion": 1,
            "documentId": doc.document_id,
            "snapshotSeq": doc.snapshot_seq,
            "threadSeq": doc.thread_seq,
            "files": files,
            "conversion": conversion,
        }),
    )
    .map_err(failed)?;
    Ok(zip.finish().map_err(failed)?.into_inner().into())
}

// 제목과 본문, 댓글 버전이 모두 같은 리비전만 완료 상태다. 실패한 항목이 다른 문서를 가로막지 않게 순환한다.
pub async fn pending(pool: &PgPool) -> Result<Vec<Uuid>, DomainError> {
    sqlx::query_scalar("WITH selected AS (
        SELECT d.id FROM docs_documents d
        JOIN drive_items i ON i.id=d.file_id
        JOIN drive_files f ON f.item_id=i.id
        LEFT JOIN docs_packages p ON p.revision_id=f.current_revision_id
        WHERE d.schema_version=1 AND i.trashed_at IS NULL
          AND (p.snapshot_seq IS DISTINCT FROM d.head_seq OR p.title IS DISTINCT FROM i.name
               OR (to_jsonb(p)->>'thread_seq') IS DISTINCT FROM (to_jsonb(d)->>'thread_seq'))
        ORDER BY d.package_attempt_at NULLS FIRST,d.id LIMIT 32 FOR UPDATE OF d SKIP LOCKED
    ) UPDATE docs_documents d SET package_attempt_at=now() FROM selected s WHERE s.id=d.id RETURNING d.id")
        .fetch_all(pool).await.map_err(failed)
}

pub async fn capture(pool: &PgPool, id: Uuid) -> Result<Option<Candidate>, DomainError> {
    let mut tx = pool.begin().await.map_err(failed)?;
    let Some(row) = sqlx::query(
        "SELECT d.file_id,d.head_seq,i.name,f.current_revision_id,
            to_regclass('docs_page_styles') IS NOT NULL AS has_styles,
            COALESCE((to_jsonb(d)->>'thread_seq')::bigint,0) AS thread_seq FROM docs_documents d
        JOIN drive_items i ON i.id=d.file_id JOIN drive_files f ON f.item_id=i.id
        LEFT JOIN docs_packages p ON p.revision_id=f.current_revision_id
        WHERE d.id=$1 AND d.schema_version=1 AND i.trashed_at IS NULL
          AND (p.snapshot_seq IS DISTINCT FROM d.head_seq OR p.title IS DISTINCT FROM i.name
               OR (to_jsonb(p)->>'thread_seq') IS DISTINCT FROM (to_jsonb(d)->>'thread_seq'))
        FOR SHARE OF d,i,f",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    else {
        return Ok(None);
    };
    let file = row.get("file_id");
    if !PgSharingRepository::is_item_active_chain_tx(&mut tx, file).await? {
        return Ok(None);
    }
    let previous = row.get("current_revision_id");
    let published = integrity::latest(&mut tx, file, id, previous).await?;
    let mut pages = super::docs_repo::pages::list(&mut tx, id, &[], &Default::default()).await?;
    super::docs_repo::properties::load(
        &mut tx,
        id,
        &mut pages,
        super::docs_repo::properties::Scope::Package,
    )
    .await?;
    // 이전 스키마에서도 ZIP을 발행할 수 있다. 새 스키마에서는 문서 잠금 안에서 한 번에 읽는다.
    let mut page_styles = Vec::new();
    if row.get::<bool, _>("has_styles") {
        for (page_id, sqlx::types::Json(style)) in
            sqlx::query_as::<_, (Option<Uuid>, sqlx::types::Json<PageStyle>)>(
                "SELECT page_id,style FROM docs_page_styles WHERE document_id=$1 ORDER BY page_id NULLS FIRST",
            )
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(failed)?
        {
            page_styles.push(PackagedStyle { page_id, style });
        }
        if !valid_styles(&page_styles, &pages) {
            return Err(failed(()));
        }
        page_styles.retain(|entry| !entry.style.is_default());
    }
    let thread_seq = row.get("thread_seq");
    let threads = if thread_seq > 0 {
        // 계정 ID와 이름을 내보내지 않고 문서 안에서 작성자와 반응자를 구별한다.
        sqlx::query_scalar::<_,serde_json::Value>(
            "SELECT jsonb_build_object(
                'id',t.id,'pageId',t.page_id,'version',t.version,'resolved',t.resolved,
                'comments',(
                    SELECT jsonb_agg(jsonb_build_object(
                        'id',c.id,'text',c.body,'createdAt',c.created_at,
                        'authorKey',encode(sha256(uuid_send(t.document_id)||uuid_send(c.author_id)),'hex'),
                        'reactions',COALESCE((
                            SELECT jsonb_agg(jsonb_build_object(
                                'kind',r.kind,'actorKey',encode(sha256(uuid_send(t.document_id)||uuid_send(r.member_id)),'hex')
                            ) ORDER BY r.kind,r.member_id)
                            FROM docs_thread_reactions r WHERE r.document_id=c.document_id AND r.comment_id=c.id
                        ),'[]'::jsonb)
                    ) || CASE WHEN to_jsonb(c)->>'editor_mention'='true' THEN jsonb_build_object('mentioned',true,'editorMention',true)
                        WHEN to_jsonb(c)->>'mentioned'='true' THEN jsonb_build_object('mentioned',true)
                        ELSE '{}'::jsonb END ORDER BY c.id<>t.id,c.created_at,c.id)
                    FROM docs_thread_comments c WHERE c.document_id=t.document_id AND c.thread_id=t.id
                )
             ) || CASE
                WHEN to_jsonb(t)->>'property_deleted'='true'
                  THEN jsonb_build_object('anchor',jsonb_build_object('state','deletedProperty'))
                WHEN to_jsonb(t)->>'property_id' IS NOT NULL
                  THEN jsonb_build_object('anchor',jsonb_build_object('state','property','propertyId',to_jsonb(t)->'property_id'))
                WHEN to_jsonb(t)->>'anchor_state' IS NULL THEN '{}'::jsonb
                ELSE jsonb_build_object('anchor',jsonb_strip_nulls(jsonb_build_object(
                    'blockId',to_jsonb(t)->'anchor_block_id','baseSeq',to_jsonb(t)->'anchor_base_seq',
                    'state',to_jsonb(t)->'anchor_state','start',to_jsonb(t)->'anchor_start',
                    'end',to_jsonb(t)->'anchor_end'))) END
             FROM docs_threads t WHERE t.document_id=$1 ORDER BY t.created_at,t.id"
        ).bind(id).fetch_all(&mut *tx).await.map_err(failed)?
    } else {
        Vec::new()
    };
    // 댓글만 있던 스키마에서도 기존 ZIP을 계속 만들 수 있어야 한다.
    let suggestions = if thread_seq > 0
        && sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_suggestions') IS NOT NULL")
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?
    {
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT jsonb_strip_nulls(jsonb_build_object(
                'id',id,'pageId',page_id,'blockId',block_id,'baseSeq',base_seq,
                'state',state,'start',anchor_start,'end',anchor_end,'insertion',insertion,
                'createdAt',created_at,'acceptedSeq',accepted_seq,'format',to_jsonb(s)->'format',
                'authorKey',encode(sha256(uuid_send(document_id)||uuid_send(author_id)),'hex')))
             FROM docs_suggestions s WHERE document_id=$1 ORDER BY created_at,id",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?
    } else {
        Vec::new()
    };
    let blocks = sqlx::query(
        "SELECT page_id,id,attachment_id,image,media,parent_id,kind,language,checked,marks,cells,position,last_seq,body FROM docs_blocks
         LEFT JOIN unnest($2::uuid[]) WITH ORDINALITY AS tree(page,rank) ON page_id=tree.page
         WHERE document_id=$1 ORDER BY tree.rank NULLS FIRST,position",
    )
    .bind(id)
    .bind(pages.iter().map(|p|p.id).collect::<Vec<_>>())
    .fetch_all(&mut *tx)
    .await
    .map_err(failed)?
    .into_iter()
    .map(|r| Block {
        synced_source_id:if r.get::<&str,_>("kind")=="synced"{r.get::<&str,_>("body").parse().ok()}else{None},
        page_id:r.get("page_id"),
        attachment_id:r.get("attachment_id"),
        media:r.get::<Option<sqlx::types::Json<naru_core::application::docs::Media>>,_>("media").map(|j|j.0),
        image:r.get::<Option<sqlx::types::Json<naru_core::application::docs::ImageDescription>>,_>("image").map(|j|j.0),
        language:r.get("language"),cells:r.get::<Option<sqlx::types::Json<_>>,_>("cells").map(|j|j.0),marks:r.get::<sqlx::types::Json<_>,_>("marks").0,checked:r.get("checked"),kind:r.get("kind"),id: r.get("id"),parent_id:r.get("parent_id"),
        position: r.get("position"),
        last_seq: r.get("last_seq"),
        text: r.get("body"),
    })
    .collect();
    let (attachments,keys)=sqlx::query("SELECT id,name,mime,sha256,size_bytes,object_key,pdf FROM docs_attachments WHERE document_id=$1
      AND id IN (SELECT attachment_id FROM docs_blocks WHERE document_id=$1
                 UNION SELECT attachment_id FROM docs_property_files WHERE document_id=$1) ORDER BY id")
        .bind(id).fetch_all(&mut *tx).await.map_err(failed)?.into_iter()
        .map(|r|(naru_core::application::docs::Attachment{pdf:r.get("pdf"),id:r.get("id"),name:r.get("name"),mime:r.get("mime"),sha256:r.get("sha256"),size:r.get("size_bytes")},r.get("object_key"))).unzip();
    tx.commit().await.map_err(failed)?;
    Ok(Some(Candidate {
        keys,
        previous,
        published,
        doc: Document {
            schema_version: 1,
            document_id: id,
            drive_file_id: file,
            title: row.get("name"),
            snapshot_seq: row.get("head_seq"),
            thread_seq,
            threads,
            suggestions,
            pages,
            page_styles,
            blocks,
            attachments,
        },
    }))
}

impl Candidate {
    // 늦게 완료되었거나 중복 실행된 작업은 현재 버전을 바꾸지 않는다.
    pub async fn publish(
        self,
        pool: &PgPool,
        store: &dyn ObjectStore,
    ) -> Result<bool, DomainError> {
        let doc = self.doc;
        if let Some(saved) = &self.published {
            saved.verify(store).await?;
        }
        let originals = integrity::originals(store, &doc, self.keys).await?;
        let data = archive(&doc, originals)?;
        let digest = hash(&data);
        let rev = Uuid::new_v4();
        let key = format!("docs-packages/{}/{rev}.naru-meta.zip", doc.document_id);
        sqlx::query("INSERT INTO docs_package_cleanup(object_key,due_at) VALUES ($1,now()+interval '1 hour')")
            .bind(&key).execute(pool).await.map_err(failed)?;
        if store.put_bytes(&key, data.clone()).await? != digest
            || store.get_bytes(&key).await? != data
        {
            return Err(failed(()));
        }
        let mut tx = pool.begin().await.map_err(failed)?;
        let claimed =
            sqlx::query("DELETE FROM docs_package_cleanup WHERE object_key=$1 AND due_at>now()")
                .bind(&key)
                .execute(&mut *tx)
                .await
                .map_err(failed)?
                .rows_affected();
        let current=sqlx::query("SELECT 1 FROM docs_documents d JOIN drive_items i ON i.id=d.file_id JOIN drive_files f ON f.item_id=i.id
         WHERE d.id=$1 AND d.file_id=$2 AND d.head_seq=$3 AND i.name=$4 AND i.trashed_at IS NULL AND d.schema_version=1
         AND f.current_revision_id IS NOT DISTINCT FROM $5
         AND COALESCE((to_jsonb(d)->>'thread_seq')::bigint,0)=$6 FOR UPDATE OF d,i,f")
         .bind(doc.document_id).bind(doc.drive_file_id).bind(doc.snapshot_seq).bind(&doc.title).bind(self.previous).bind(doc.thread_seq)
         .fetch_optional(&mut *tx).await.map_err(failed)?;
        if claimed != 1
            || current.is_none()
            || !PgSharingRepository::is_item_active_chain_tx(&mut tx, doc.drive_file_id).await?
        {
            tx.rollback().await.map_err(failed)?;
            return Ok(false);
        }
        // 읽는 중 같은 리비전의 메타데이터만 바뀐 경우도 새 ZIP으로 교체하지 않는다.
        if integrity::latest(&mut tx, doc.drive_file_id, doc.document_id, self.previous).await?
            != self.published
        {
            return Ok(false);
        }
        sqlx::query("INSERT INTO file_revisions(id,file_id,revision_no,object_key,size_bytes,sha256)
           SELECT $1,$2,COALESCE(MAX(revision_no),0)+1,$3,$4,$5 FROM file_revisions WHERE file_id=$2")
           .bind(rev).bind(doc.drive_file_id).bind(key).bind(data.len() as i64).bind(digest).execute(&mut *tx).await.map_err(failed)?;
        sqlx::query("INSERT INTO docs_packages(revision_id,document_id,snapshot_seq,title) VALUES ($1,$2,$3,$4)")
           .bind(rev).bind(doc.document_id).bind(doc.snapshot_seq).bind(doc.title).execute(&mut *tx).await.map_err(failed)?;
        if doc.thread_seq > 0 {
            sqlx::query("UPDATE docs_packages SET thread_seq=$2 WHERE revision_id=$1")
                .bind(rev)
                .bind(doc.thread_seq)
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
        }
        sqlx::query("UPDATE drive_files SET current_revision_id=$1 WHERE item_id=$2")
            .bind(rev)
            .bind(doc.drive_file_id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        sqlx::query("WITH ranked AS (SELECT r.id,r.created_at,ROW_NUMBER() OVER(ORDER BY r.revision_no DESC) AS rn
           FROM file_revisions r JOIN docs_packages p ON p.revision_id=r.id WHERE r.file_id=$1)
           DELETE FROM file_revisions r USING ranked k WHERE r.id=k.id AND r.id<>$2
           AND (k.rn>$3 OR k.created_at<now()-make_interval(days=>$4))")
           .bind(doc.drive_file_id).bind(rev).bind(MAX_FILE_REVISIONS as i64).bind(FILE_REVISION_RETENTION_DAYS as i32)
           .execute(&mut *tx).await.map_err(failed)?;
        tx.commit().await.map_err(failed)?;
        Ok(true)
    }
}

pub async fn cleanup(pool: &PgPool, store: &dyn ObjectStore) -> Result<(), DomainError> {
    // 보존 중인 ZIP은 자체 원본을 가진다. 현재 블록·첨부 셀과 실행 취소·다시 실행에서 모두 빠진 원본만 정리한다.
    sqlx::query("DELETE FROM docs_attachments a WHERE (document_id,id) IN (
        SELECT f.document_id,f.id FROM docs_attachments f
        WHERE NOT EXISTS(SELECT 1 FROM docs_blocks b WHERE b.document_id=f.document_id AND b.attachment_id=f.id)
        AND NOT EXISTS(SELECT 1 FROM docs_property_files v WHERE v.document_id=f.document_id AND v.attachment_id=f.id)
        AND NOT EXISTS(SELECT 1 FROM docs_edit_history h WHERE h.document_id=f.document_id AND
          (h.before_blocks @> jsonb_build_array(jsonb_build_object('attachment_id',f.id))
          OR h.after_blocks @> jsonb_build_array(jsonb_build_object('attachment_id',f.id))))
        LIMIT 64)")
        .execute(pool).await.map_err(failed)?;
    super::expiry_objects::drain(pool, store, true).await
}
pub async fn tick(pool: &PgPool, store: &dyn ObjectStore) -> Result<(), DomainError> {
    cleanup(pool, store).await?;
    for id in pending(pool).await? {
        match capture(pool, id).await {
            Ok(Some(job)) => {
                if job.publish(pool, store).await.is_err() {
                    tracing::warn!("나루닥스 복원 파일 발행 재시도 예정");
                }
            }
            Ok(None) => {}
            Err(_) => tracing::warn!("나루닥스 문서 조회 재시도 예정"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod style_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_document_and_style_contract() {
        let old = json!({
            "schemaVersion":1,"documentId":Uuid::new_v4(),"driveFileId":Uuid::new_v4(),
            "title":"이전 문서","snapshotSeq":0,"blocks":[]
        });
        let doc: Document = serde_json::from_value(old).unwrap();
        assert!(doc.page_styles.is_empty());
        assert!(
            serde_json::to_value(doc)
                .unwrap()
                .get("pageStyles")
                .is_none()
        );

        let style = json!({"icon":"flag","cover":"sunset","font":"mono","width":"narrow"});
        assert!(serde_json::from_value::<PackagedStyle>(json!({"style":style})).is_err());
        let entry = json!({"pageId":null,"style":style});
        let root: PackagedStyle = serde_json::from_value(entry.clone()).unwrap();
        assert!(valid_styles(std::slice::from_ref(&root), &[]));
        let duplicate = serde_json::from_value(entry.clone()).unwrap();
        assert!(!valid_styles(&[root, duplicate], &[]));
        let mut bad = entry.clone();
        bad["pageId"] = json!(Uuid::new_v4());
        assert!(!valid_styles(&[serde_json::from_value(bad).unwrap()], &[]));
        let mut bad = entry;
        bad["style"]["cover"] = json!("unknown");
        assert!(!valid_styles(
            &[serde_json::from_value(bad.clone()).unwrap()],
            &[]
        ));
        bad["style"]["extra"] = json!(true);
        assert!(serde_json::from_value::<PackagedStyle>(bad).is_err());
    }
}
