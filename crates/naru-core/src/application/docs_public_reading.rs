use super::forms::LinkAction;
use uuid::Uuid;

#[derive(serde::Serialize)]
pub struct Text {
    pub title: String,
    pub lines: Vec<String>,
}

pub enum ViewMode {
    NoDownload,
    Retained,
}

pub struct MemberView {
    pub text: Option<Text>,
    pub revision: String,
    pub remaining_ms: Option<i64>,
}

pub struct Preview {
    pub text: Option<Text>,
    pub approved: bool,
    pub issued: bool,
    pub version: Uuid,
    pub head_seq: i64,
    pub review: String,
}

pub struct Change {
    pub action: LinkAction,
    pub version: Uuid,
    pub review: String,
}

// 링크·경로·식별자를 포함할 수 있는 문단은 통째로 제외한다.
// 허용된 형식에 들어 있는 개인정보까지 판정할 수 없으므로 소유자의 원문 확인도 필요하다.
pub fn plain(text: &str) -> bool {
    if text.trim().is_empty()
        || text.contains([
            '@', '/', '\\', ':', '#', '<', '>', '[', ']', '＠', '／', '：',
        ])
    {
        return false;
    }
    let mut prev = false;
    let mut dot = false;
    let mut hex = 0;
    let mut word = 0;
    for ch in text.chars() {
        if (ch.is_control() && ch != '\n')
            || matches!(ch,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{fffc}')
        {
            return false;
        }
        if dot && ch.is_alphanumeric() {
            return false;
        }
        dot = prev && matches!(ch, '.' | '。' | '．');
        prev = ch.is_alphanumeric();
        hex = if ch.is_ascii_hexdigit() { hex + 1 } else { 0 };
        word = if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            word + 1
        } else {
            0
        };
        if hex >= 8 || word >= 32 {
            return false;
        }
    }
    true
}
