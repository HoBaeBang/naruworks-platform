use super::{
    DomainError, TextRange, Uuid,
    inline::{self, InlineMark},
    threads::Selection,
};

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Format {
    pub kind: String,
    pub remove: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl Format {
    pub fn mark(&self, range: TextRange) -> InlineMark {
        InlineMark {
            start: range.start,
            end: range.end,
            kind: self.kind.clone(),
            value: self.value.clone(),
        }
    }

    pub fn check(
        &self,
        text: &str,
        marks: Vec<InlineMark>,
        range: TextRange,
    ) -> Result<(), DomainError> {
        let next = inline::format(text, marks.clone(), self.mark(range), self.remove)?;
        if next == marks {
            return Err(DomainError::Conflict {
                code: "SUGGESTION_NO_CHANGE",
                message: "선택 영역에 같은 서식이 적용되어 있습니다. 현재 서식을 확인하세요."
                    .into(),
            });
        }
        Ok(())
    }
}

#[derive(serde::Serialize)]
pub enum Action {
    Insert {
        anchor: Selection,
        text: String,
    },
    Delete {
        anchor: Selection,
    },
    Format {
        anchor: Selection,
        format: Format,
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
            Self::Format { anchor, format } => {
                anchor.validate().is_ok()
                    && matches!(
                        format.kind.as_str(),
                        "bold" | "italic" | "underline" | "strike" | "code" | "color" | "highlight"
                    )
            }
            Self::Decide { base_seq, .. } => *base_seq >= 0,
        };
        if valid {
            Ok(())
        } else {
            Err(DomainError::Unprocessable {
                code: "INVALID_SUGGESTION",
                message:
                    "제안의 서식과 글자 범위를 확인하고 삽입할 내용은 2,000자 이내로 입력하세요."
                        .into(),
            })
        }
    }
}

pub struct Suggestion {
    pub id: Uuid,
    pub state: String,
    pub insertion: bool,
    pub format: Option<Format>,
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
