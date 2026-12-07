use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{AccountRepository, Clock, ProfileData, UpdateProfileCommand};
use crate::domain::error::DomainError;
use crate::domain::member::validate_display_name;

pub struct AccountService {
    account_repo: Arc<dyn AccountRepository>,
    clock: Arc<dyn Clock>,
}

impl AccountService {
    pub fn new(account_repo: Arc<dyn AccountRepository>, clock: Arc<dyn Clock>) -> Self {
        Self {
            account_repo,
            clock,
        }
    }

    pub async fn get_profile(
        &self,
        member_id: Uuid,
        is_admin: bool,
    ) -> Result<ProfileData, DomainError> {
        self.account_repo.get_profile(member_id, is_admin).await
    }

    pub async fn update_profile(
        &self,
        member_id: Uuid,
        cmd: UpdateProfileCommand,
        is_admin: bool,
    ) -> Result<ProfileData, DomainError> {
        if let Some(ref name) = cmd.display_name {
            validate_display_name(name)?;
        }
        let now = self.clock.now();
        self.account_repo
            .update_profile(member_id, cmd, is_admin, now)
            .await
    }

    pub async fn withdraw_account(&self, member_id: Uuid) -> Result<(), DomainError> {
        let now = self.clock.now();
        self.account_repo.withdraw_member(member_id, now).await
    }
}
