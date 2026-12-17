use crate::domain::{
    error::DomainError,
    sharing::{MemberGrant, ShareRole},
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    View,
    Comment,
    Suggestion,
    Edit,
}

impl Permission {
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value {
            "view" => Ok(Self::View),
            "comment" => Ok(Self::Comment),
            "suggestion" => Ok(Self::Suggestion),
            "edit" => Ok(Self::Edit),
            _ => Err(DomainError::Unprocessable {
                code: "INVALID_PERMISSION",
                message: "요청할 권한을 선택하세요.".into(),
            }),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Comment => "comment",
            Self::Suggestion => "suggestion",
            Self::Edit => "edit",
        }
    }

    // 보기는 원문 접근을 처음 열 때만, 나머지는 이미 원문을 여는 보기 회원에게만 가능하다.
    pub fn grant(self, current: Option<MemberGrant>) -> Option<MemberGrant> {
        let mut grant = current.unwrap_or(MemberGrant {
            role: ShareRole::View,
            download_allowed: false,
            review: Default::default(),
        });
        if grant.role != ShareRole::View {
            return None;
        }
        if !grant.download_allowed {
            grant.download_allowed = true;
            return (self == Self::View).then_some(grant);
        }
        match self {
            Self::Comment if !grant.review.comment => grant.review.comment = true,
            Self::Suggestion if !grant.review.suggestion => grant.review.suggestion = true,
            Self::Edit => {
                grant.role = ShareRole::Edit;
                grant.review = Default::default();
            }
            _ => return None,
        }
        Some(grant)
    }
}

pub struct RequestStatus {
    pub id: Uuid,
    pub expires_at: i64,
    pub kind: Permission,
    pub state: String,
}
pub struct PendingRequest {
    pub id: Uuid,
    pub expires_at: i64,
    pub kind: Permission,
    pub name: String,
}
pub enum ApplicantAction {
    Read,
    Submit(Permission, Option<Uuid>),
    Cancel(Uuid),
}
