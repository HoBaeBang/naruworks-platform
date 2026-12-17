use crate::domain::error::DomainError;
use uuid::Uuid;

#[derive(serde::Serialize)]
pub enum Action {
    Create {
        text: String,
    },
    Reply {
        thread: Uuid,
        text: String,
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
        let valid = match self {
            Self::Create { text } | Self::Reply { text, .. } => {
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
    pub can_write: bool,
    pub threads: Vec<Thread>,
}
pub struct Thread {
    pub id: Uuid,
    pub resolved: bool,
    pub version: i64,
    pub can_resolve: bool,
    pub comments: Vec<Comment>,
}
pub struct Comment {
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
