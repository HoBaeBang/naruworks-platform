//! 표시용 블록을 클라이언트에서 돌려받지 않고 같은 내장 원본에서 새 ID로 구성한다.
use super::{Paragraph, inline::InlineMark};
use crate::domain::{auth::Language, error::DomainError};
use uuid::Uuid;

pub struct Template {
    pub id: &'static str,
    pub language: Language,
    pub title: &'static str,
    pub description: &'static str,
    pub blocks: Vec<Paragraph>,
}

fn block(kind: &str, text: &str) -> Paragraph {
    Paragraph {
        synced: None,
        id: Uuid::new_v4(),
        kind: kind.to_owned(),
        text: text.to_owned(),
        parent_id: None,
        last_seq: 0,
        checked: false,
        marks: vec![],
        language: None,
        cells: None,
        image: None,
        media: None,
        attachment: None,
    }
}

fn field(label: &str, prompt: &str) -> Paragraph {
    let mut row = block("paragraph", &format!("{label}  {prompt}"));
    row.marks.push(InlineMark {
        kind: "bold".into(),
        value: None,
        start: 0,
        end: label.encode_utf16().count() as i32,
    });
    row
}

// 언어와 버전까지 식별자에 포함한다. 내용을 바꾸면 버전을 올려 오래된 미리보기의 복제를 막는다.
fn localized(language: Language) -> [Template; 3] {
    let t = |ko, en| if language == Language::Ko { ko } else { en };
    let topic = block("bullet", t("논의할 안건", "Topic for discussion"));
    let mut notes = block("bullet", t("주요 의견과 근거", "Key points and evidence"));
    notes.parent_id = Some(topic.id);
    [
        Template {
            id: t("meeting-ko-v1", "meeting-en-v1"),
            language,
            title: t("회의록", "Meeting notes"),
            description: t(
                "안건과 결정 사항, 후속 작업을 기록합니다.",
                "Capture discussion, decisions and follow-up tasks.",
            ),
            blocks: vec![
                field(t("일시", "When"), t("날짜와 시간", "Date and time")),
                field(
                    t("참석자", "Attendees"),
                    t("이름 또는 팀", "Names or teams"),
                ),
                block("heading2", t("논의 내용", "Discussion")),
                topic,
                notes,
                block("heading2", t("결정 사항", "Decisions")),
                block(
                    "callout",
                    t(
                        "결정한 내용과 이유를 적어 주세요.",
                        "Record what was decided and why.",
                    ),
                ),
                block("heading2", t("후속 작업", "Action items")),
                block(
                    "checklist",
                    t("담당자와 기한 정하기", "Assign owners and due dates"),
                ),
                block(
                    "checklist",
                    t("참석자에게 회의록 공유하기", "Share notes with attendees"),
                ),
            ],
        },
        Template {
            id: t("weekly-ko-v1", "weekly-en-v1"),
            language,
            title: t("주간 계획", "Weekly plan"),
            description: t(
                "이번 주의 목표와 우선순위를 정하고 돌아봅니다.",
                "Set priorities and review the week.",
            ),
            blocks: vec![
                field(
                    t("기간", "Week"),
                    t("시작일 ~ 종료일", "Start and end dates"),
                ),
                block("heading2", t("이번 주 목표", "Goal for the week")),
                block(
                    "callout",
                    t(
                        "금요일까지 어떤 결과를 만들까요?",
                        "What should be ready by Friday?",
                    ),
                ),
                block("heading2", t("우선순위", "Priorities")),
                block(
                    "checklist",
                    t("가장 중요한 작업 마치기", "Finish the most important task"),
                ),
                block(
                    "checklist",
                    t("팀에 검토 요청하기", "Ask the team for feedback"),
                ),
                block("divider", ""),
                block("heading2", t("주간 회고", "Weekly review")),
                field(
                    t("성과", "Highlights"),
                    t("이번 주에 해낸 일", "What went well"),
                ),
                field(
                    t("다음 주", "Next week"),
                    t(
                        "이어갈 작업과 필요한 도움",
                        "Carryover tasks and support needed",
                    ),
                ),
            ],
        },
        Template {
            id: t("project-ko-v1", "project-en-v1"),
            language,
            title: t("프로젝트 개요", "Project brief"),
            description: t(
                "목표와 범위, 주요 일정과 역할을 공유합니다.",
                "Align on goals, scope, milestones and roles.",
            ),
            blocks: vec![
                field(t("담당자", "Lead"), t("프로젝트 책임자", "Project owner")),
                field(
                    t("목표일", "Target date"),
                    t("완료 예정일", "Expected delivery"),
                ),
                block("heading2", t("배경과 목표", "Background and goals")),
                block(
                    "paragraph",
                    t(
                        "누구의 어떤 문제를 해결하나요?",
                        "Whose problem are we solving?",
                    ),
                ),
                field(
                    t("성공 기준", "Success criteria"),
                    t("확인할 지표와 목표치", "Metrics and targets"),
                ),
                block("heading2", t("작업 범위", "Scope")),
                block("bullet", t("이번에 포함할 일", "In scope")),
                block("bullet", t("이후로 미룰 일", "Out of scope")),
                block("heading2", t("주요 일정", "Milestones")),
                block("numbered", t("요구사항 확정", "Confirm requirements")),
                block("numbered", t("시안 검토", "Review the draft")),
                block("numbered", t("결과물 전달", "Deliver the final work")),
                block(
                    "checklist",
                    t(
                        "단계별 담당자와 일정 합의하기",
                        "Agree on owners and dates for each milestone",
                    ),
                ),
            ],
        },
    ]
}

pub fn catalog() -> impl Iterator<Item = Template> {
    [Language::Ko, Language::En].into_iter().flat_map(localized)
}

pub fn initial_blocks(template_id: Option<&str>) -> Result<Vec<Paragraph>, DomainError> {
    let Some(id) = template_id else {
        return Ok(vec![block("paragraph", "")]);
    };
    catalog()
        .find(|template| template.id == id)
        .map(|template| template.blocks)
        .ok_or(DomainError::Unprocessable {
            code: "INVALID_DOCUMENT_TEMPLATE",
            message: "템플릿을 다시 선택해 주세요.".into(),
        })
}

#[path = "docs_guide.rs"]
mod getting_started;
pub use getting_started::{Guide, guide};
