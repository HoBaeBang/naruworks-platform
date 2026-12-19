//! 파일로 풀거나 주소를 열지 않고, 발행기가 쓰는 무압축 항목만 검사한다.
use super::*;
use naru_core::application::docs::PageState;
use serde::Deserialize;
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

const MAX_DOCUMENT: usize = 8 * 1024 * 1024;
const MAX_MANIFEST: usize = 256 * 1024;

#[derive(Deserialize)]
struct File {
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    document_id: Uuid,
    snapshot_seq: i64,
    #[serde(default)]
    thread_seq: i64,
    files: HashMap<String, File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: u32,
    document_id: Uuid,
    drive_file_id: Uuid,
    title: String,
    snapshot_seq: i64,
    #[serde(default)]
    thread_seq: i64,
    #[serde(default)]
    pages: Vec<Page>,
    blocks: Vec<Block>,
    #[serde(default)]
    threads: Vec<ThreadRef>,
    #[serde(default)]
    suggestions: Vec<BlockRef>,
    #[serde(default)]
    attachments: Vec<Attachment>,
}

#[derive(Deserialize)]
struct ThreadRef {
    anchor: Option<BlockRef>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockRef {
    block_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct Attachment {
    id: Uuid,
    #[serde(flatten)]
    file: File,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    position: Option<i32>,
    source_id: Option<Uuid>,
    row_id: Option<Uuid>,
    id: Uuid,
    parent_id: Option<Uuid>,
    title: String,
    #[serde(default)]
    state: PageState,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Block {
    parent_id: Option<Uuid>,
    synced_source_id: Option<Uuid>,
    position: Option<i32>,
    marks: Option<Vec<serde::de::IgnoredAny>>,
    language: Option<serde::de::IgnoredAny>,
    cells: Option<serde::de::IgnoredAny>,
    image: Option<serde::de::IgnoredAny>,
    media: Option<serde::de::IgnoredAny>,
    id: Uuid,
    page_id: Option<Uuid>,
    attachment_id: Option<Uuid>,
    kind: String,
    text: String,
    #[serde(default)]
    checked: bool,
    last_seq: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Slot {
    pub page: Option<Uuid>,
    pub page_position: Option<i32>,
    pub position: i32,
}

pub(super) struct Text {
    plain: HashMap<Uuid, (Slot, i64)>,
    pub(super) lines: Vec<VersionLine>,
    index: HashMap<(bool, Uuid), usize>,
}

impl Text {
    pub(super) fn paragraph(&self, id: Uuid) -> Option<(Slot, i64, &str)> {
        let (slot, seq) = self.plain.get(&id)?;
        Some((
            *slot,
            *seq,
            &self.lines[*self.index.get(&(false, id))?].text,
        ))
    }

    pub(super) fn compare(&mut self, old: Self, previous: Uuid) -> VersionCounts {
        let mut added = 0;
        let mut edited = 0;
        let mut removed = old.index.len();
        for (key, index) in &self.index {
            if let Some(prior) = old.index.get(key) {
                removed -= 1;
                if self.lines[*index].text != old.lines[*prior].text {
                    self.lines[*index].change = Some("edited");
                    edited += 1;
                }
            } else {
                self.lines[*index].change = Some("added");
                added += 1;
            }
        }
        VersionCounts {
            previous,
            added,
            edited,
            removed,
        }
    }

    fn push(&mut self, id: Uuid, page: bool, depth: usize, text: String) {
        self.index.insert((page, id), self.lines.len());
        self.lines.push(VersionLine {
            page,
            depth,
            change: None,
            paragraph: (!page && !text.trim().is_empty())
                .then(|| self.plain.get(&id).map(|(slot, _)| (id, slot.page)))
                .flatten(),
            text,
        });
    }
}

fn project(doc: Document) -> Option<Text> {
    if doc.blocks.is_empty() || doc.blocks.len() + doc.pages.len() > 30_000 {
        return None;
    }
    let mut result = Text {
        plain: HashMap::new(),
        lines: Vec::new(),
        index: HashMap::new(),
    };
    // 첫 범위는 루트와 바로 아래의 일반 페이지에 놓인 독립 문단이다.
    let mut regular = HashMap::new();
    let mut used = HashSet::new();
    used.extend(
        doc.threads
            .iter()
            .filter_map(|t| t.anchor.as_ref()?.block_id),
    );
    used.extend(doc.suggestions.iter().filter_map(|s| s.block_id));
    for block in &doc.blocks {
        used.extend(block.parent_id);
        used.extend(block.synced_source_id);
        if block.kind == "synced" {
            used.extend(block.text.parse::<Uuid>().ok());
        }
    }
    let mut depths = HashMap::new();
    let mut hidden = HashSet::new();
    let mut page_order = Vec::new();
    for page in doc.pages {
        if page.state == PageState::Active
            && page.parent_id.is_none()
            && page.row_id.is_none()
            && page.source_id.is_none()
            && let Some(position) = page.position
        {
            regular.insert(page.id, position);
        }
        let depth = match page.parent_id {
            Some(parent) => *depths.get(&parent)? + 1,
            None => 1,
        };
        if depths.insert(page.id, depth).is_some() {
            return None;
        }
        if page.state.inactive() || page.parent_id.is_some_and(|id| hidden.contains(&id)) {
            hidden.insert(page.id);
        } else {
            page_order.push((page, depth));
        }
    }
    let mut seen = HashSet::new();
    let mut groups: HashMap<Option<Uuid>, Vec<_>> = HashMap::new();
    for block in doc.blocks {
        if !seen.insert(block.id)
            || !(0..=doc.snapshot_seq).contains(&block.last_seq)
            || block.page_id.is_some_and(|id| !depths.contains_key(&id))
        {
            return None;
        }
        // 동기화 참조·북마크·첨부·구조 블록의 body에는 주소나 내부 ID가 들어갈 수 있다.
        if block.attachment_id.is_some()
            || !matches!(
                block.kind.as_str(),
                "paragraph"
                    | "heading1"
                    | "heading2"
                    | "heading3"
                    | "heading4"
                    | "quote"
                    | "bullet"
                    | "numbered"
                    | "checklist"
                    | "toggle"
                    | "callout"
                    | "code"
            )
        {
            continue;
        }
        let page_position = block.page_id.and_then(|id| regular.get(&id).copied());
        if block.kind == "paragraph"
            && !block.checked
            && block.parent_id.is_none()
            && (block.page_id.is_none() || page_position.is_some())
            && block.synced_source_id.is_none()
            && !used.contains(&block.id)
            && block.marks.as_ref().is_some_and(Vec::is_empty)
            && block.language.is_none()
            && block.cells.is_none()
            && block.media.is_none()
            && block.image.is_none()
            && let Some(position) = block.position
        {
            result.plain.insert(
                block.id,
                (
                    Slot {
                        page: block.page_id,
                        page_position,
                        position,
                    },
                    block.last_seq,
                ),
            );
        }
        let text = if block.kind == "checklist" {
            format!("{} {}", if block.checked { "☑" } else { "☐" }, block.text)
        } else {
            block.text
        };
        groups
            .entry(block.page_id)
            .or_default()
            .push((block.id, text));
    }
    for (id, body) in groups.remove(&None).unwrap_or_default() {
        result.push(id, false, 0, body);
    }
    for (page, depth) in page_order {
        result.push(page.id, true, depth, page.title);
        for (id, body) in groups.remove(&Some(page.id)).unwrap_or_default() {
            result.push(id, false, depth, body);
        }
    }
    Some(result)
}

fn read(zip: &mut ZipArchive<Cursor<&[u8]>>, name: &str, max: usize) -> Option<Vec<u8>> {
    let file = zip.by_name(name).ok()?;
    if file.compression() != CompressionMethod::Stored
        || file.size() > max as u64
        || file.size() != file.compressed_size()
    {
        return None;
    }
    let expected = file.size() as usize;
    let mut data = Vec::with_capacity(expected);
    file.take(max as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() == expected).then_some(data)
}

pub(super) fn verify(data: &[u8], stored: &Stored) -> Option<(Text, Vec<u8>)> {
    if data.len() as i64 != stored.size || hex::encode(Sha256::digest(data)) != stored.digest {
        return None;
    }
    // 발행기는 ZIP 주석과 ZIP64를 쓰지 않는다. 디렉터리 파싱 전 항목 수부터 제한한다.
    let end = data.get(data.len().checked_sub(22)?..)?;
    let count = u16::from_le_bytes([end[10], end[11]]) as usize;
    if !end.starts_with(b"PK\x05\x06") || end[20..] != [0, 0] || !(4..=1024).contains(&count) {
        return None;
    }
    let mut zip = ZipArchive::new(Cursor::new(data)).ok()?;
    // 중앙 목록과 실제 엔트리의 이름·저장 방식·길이도 일치해야 한다.
    let mut total = 0_u64;
    for index in 0..count {
        let file = zip.by_index(index).ok()?;
        let local = data.get(file.header_start() as usize..file.data_start() as usize)?;
        let header = local.get(..30)?;
        let length = u16::from_le_bytes([header[26], header[27]]) as usize;
        total = total.checked_add(file.size())?;
        if total > stored.size as u64
            || file.compression() != CompressionMethod::Stored
            || file.size() != file.compressed_size()
            || !file.is_file()
            || header[8..10] != [0, 0]
            || header[14..18] != file.crc32().to_le_bytes()
            || header[18..22] != (file.size() as u32).to_le_bytes()
            || header[22..26] != (file.size() as u32).to_le_bytes()
            || local.get(30..30 + length)? != file.name_raw()
        {
            return None;
        }
    }
    let manifest: Manifest =
        serde_json::from_slice(&read(&mut zip, "manifest.json", MAX_MANIFEST)?).ok()?;
    let info = &stored.info;
    if manifest.format_version != 1
        || manifest.document_id != stored.document
        || manifest.snapshot_seq != info.snapshot_seq
        || manifest.thread_seq != info.thread_seq
        || zip.len() != count
        || manifest.files.len() + 1 != count
    {
        return None;
    }
    for (name, expected) in &manifest.files {
        let file = zip.by_name(name).ok()?;
        if file.size() != expected.size {
            return None;
        }
        let mut hash = Sha256::new();
        let len = std::io::copy(&mut file.take(expected.size + 1), &mut hash).ok()?;
        if len != expected.size || hex::encode(hash.finalize()) != expected.sha256 {
            return None;
        }
    }
    let json = read(&mut zip, "document.json", MAX_DOCUMENT)?;
    let doc: Document = serde_json::from_slice(&json).ok()?;
    if doc.schema_version != 1
        || doc.document_id != stored.document
        || doc.drive_file_id != stored.file
        || doc.title != info.title
        || doc.snapshot_seq != info.snapshot_seq
        || doc.thread_seq != info.thread_seq
        || doc.attachments.len() + 3 != manifest.files.len()
        || !["document.json", "document.md", "blocks.csv"]
            .iter()
            .all(|name| manifest.files.contains_key(*name))
    {
        return None;
    }
    let mut attachments = HashSet::new();
    for attachment in &doc.attachments {
        let file = manifest
            .files
            .get(&format!("attachments/{}", attachment.id))?;
        if !attachments.insert(attachment.id)
            || file.sha256 != attachment.file.sha256
            || file.size != attachment.file.size
        {
            return None;
        }
    }
    if doc
        .blocks
        .iter()
        .any(|b| b.attachment_id.is_some_and(|id| !attachments.contains(&id)))
    {
        return None;
    }
    Some((project(doc)?, json))
}
