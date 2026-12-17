use super::{DomainError, Uuid, threads::Selection};

#[derive(serde::Serialize)]
pub enum Action {
    Insert {
        anchor: Selection,
        text: String,
    },
    Delete {
        anchor: Selection,
    },
    Decide {
        suggestion: Uuid,
        base_seq: i64,
        accept: bool,
    },
}

impl Action {
    pub fn validate(&self) -> Result<(), DomainError> {
        let valid = match self {
            Self::Insert { anchor, text } => {
                anchor.base_seq >= 0
                    && anchor.start >= 0
                    && anchor.start == anchor.end
                    && anchor.end <= 65536
                    && anchor.quote.is_empty()
                    && !text.trim().is_empty()
                    && !text.contains('\0')
                    && text.chars().count() <= 2000
            }
            Self::Delete { anchor } => anchor.validate().is_ok(),
            Self::Decide { base_seq, .. } => *base_seq >= 0,
        };
        if valid {
            Ok(())
        } else {
            Err(DomainError::Unprocessable {
                code: "INVALID_SUGGESTION",
                message: "삽입할 내용은 2,000자 이내로 입력하고 문단과 글자 범위를 확인하세요."
                    .into(),
            })
        }
    }
}

pub struct Suggestion {
    pub id: Uuid,
    pub state: String,
    pub insertion: bool,
    pub text: Option<String>,
    pub anchor: Option<Selection>,
    pub author: Option<String>,
    pub mine: bool,
    pub created_at: i64,
}
pub struct Page {
    pub head_seq: i64,
    pub can_propose: bool,
    pub can_decide: bool,
    pub suggestions: Vec<Suggestion>,
}
