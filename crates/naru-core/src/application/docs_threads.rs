use crate::domain::error::DomainError;
use uuid::Uuid;

#[derive(serde::Serialize)]
pub struct Selection {
    pub block_id: Uuid,
    pub base_seq: i64,
    pub start: i32,
    pub end: i32,
    pub quote: String,
}

impl Selection {
    pub fn range(&self) -> super::TextRange {
        super::TextRange {
            start: self.start,
            end: self.end,
        }
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.base_seq < 0
            || self.start < 0
            || self.end <= self.start
            || self.end > 65536
            || self.quote.trim().is_empty()
            || self.quote.encode_utf16().count() != (self.end - self.start) as usize
        {
            return Err(DomainError::Unprocessable {
                code: "INVALID_THREAD_SELECTION",
                message: "한 문단 안에서 댓글을 남길 내용을 선택하세요.".into(),
            });
        }
        Ok(())
    }
}

pub enum Anchor {
    Property(Uuid),
    DeletedProperty,
    Active(Selection),
    Changed,
    Deleted,
}

#[derive(serde::Serialize)]
pub enum Action {
    Create {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mention: Option<String>,
        // 이전 페이지 댓글의 재전송 해시를 보존한다.
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor: Option<Selection>,
        #[serde(skip_serializing_if = "Option::is_none")]
        property_id: Option<Uuid>,
    },
    Reply {
        thread: Uuid,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mention: Option<String>,
    },
    React {
        comment: Uuid,
        kind: String,
        active: bool,
    },
    Resolve {
        thread: Uuid,
        resolved: bool,
        version: i64,
    },
}

impl Action {
    pub fn validate(&self) -> Result<(), DomainError> {
        if let Self::Create {
            anchor: Some(selection),
            ..
        } = self
        {
            selection.validate()?
        }
        if let Self::Create {
            mention: Some(choice),
            ..
        }
        | Self::Reply {
            mention: Some(choice),
            ..
        } = self
            && {
                let value = choice.strip_prefix("editors:").unwrap_or(choice);
                value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit())
            }
        {
            return Err(DomainError::Unprocessable {
                code: "INVALID_MENTION",
                message: "멘션할 회원을 다시 선택하세요.".into(),
            });
        }
        let valid = match self {
            Self::Create {
                anchor: Some(_),
                property_id: Some(_),
                ..
            } => {
                return Err(DomainError::Unprocessable {
                    code: "INVALID_THREAD_TARGET",
                    message: "본문과 속성 중 한 곳에 댓글을 작성하세요.".into(),
                });
            }
            Self::Create { text, .. } | Self::Reply { text, .. } => {
                !text.trim().is_empty() && !text.contains('\0') && text.chars().count() <= 2000
            }
            Self::React { kind, .. } => matches!(kind.as_str(), "like" | "heart" | "celebrate"),
            Self::Resolve { version, .. } => *version > 0,
        };
        if valid {
            Ok(())
        } else {
            Err(DomainError::Unprocessable{code:"INVALID_COMMENT",message:"댓글은 공백을 제외한 내용이 있는 2,000자 이내 글로 입력하고 반응 종류와 버전을 확인하세요.".into()})
        }
    }
}

pub struct ThreadPage {
    pub can_mention_editors: bool,
    pub writable_properties: Vec<Uuid>,
    pub head_seq: i64,
    pub can_write: bool,
    pub threads: Vec<Thread>,
}
pub struct Thread {
    pub can_write: bool,
    pub anchor: Option<Anchor>,
    pub id: Uuid,
    pub resolved: bool,
    pub version: i64,
    pub can_resolve: bool,
    pub comments: Vec<Comment>,
}
pub struct Comment {
    pub editor_mention: bool,
    pub mentioned: bool,
    pub mentioned_me: bool,
    pub id: Uuid,
    pub author: Option<String>,
    pub mine: bool,
    pub text: String,
    pub created_at: i64,
    pub reactions: Vec<Reaction>,
}
#[derive(serde::Deserialize)]
pub struct Reaction {
    pub kind: String,
    pub count: i64,
    pub mine: bool,
}
