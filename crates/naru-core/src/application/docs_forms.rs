use super::{PropertyOption, Uuid};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: Uuid,
    pub label: String,
    pub kind: String,
    pub required: bool,
    pub options: Vec<PropertyOption>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub title: String,
    pub description: String,
    pub questions: Vec<Question>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configure {
    pub version: Option<Uuid>,
    pub publish: bool,
    // 생략 시 마지막 저장본 그대로 접수만 중지한다.
    pub definition: Option<Definition>,
}

#[derive(Serialize)]
pub struct Settings {
    #[serde(rename = "linkVersion")]
    pub link_version: Uuid,
    #[serde(rename = "linkEnabled")]
    pub link_enabled: bool,
    pub version: Uuid,
    pub publication: Option<Uuid>,
    pub definition: Definition,
}

// 제출자는 질문과 선택지의 순번만 사용한다.
#[derive(Serialize)]
pub struct Prompt {
    pub label: String,
    pub kind: String,
    pub required: bool,
    pub options: Vec<String>,
}

#[derive(Serialize)]
pub struct Form {
    pub version: Uuid,
    pub title: String,
    pub description: String,
    pub questions: Vec<Prompt>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    Text(String),
    Checked(bool),
    Choices(Vec<usize>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Submission {
    pub version: Uuid,
    pub request_id: Uuid,
    pub answers: Vec<Option<Answer>>,
}

pub enum LinkAction {
    Issue { digest: [u8; 32], sealed: Vec<u8> },
    Copy,
    Revoke,
}
pub struct LinkChange {
    pub version: Uuid,
    pub link_version: Uuid,
    pub action: LinkAction,
}
pub struct LinkState {
    pub link_version: Uuid,
    pub sealed: Option<Vec<u8>>,
}
pub enum SubmissionResult {
    Accepted,
    Limited,
}
