//! A chat made from another one runs on the same Account.

use super::{CodexAgentService, CodexLaunchAuth};

impl CodexAgentService {
    /// Let `to` run on the Account `from` runs on. `launched` is the Account
    /// of the agent that made `to`. Returns whether `to` got a choice of its
    /// own; without one it follows its Project, as `from` does.
    pub(crate) fn inherit_chat_account(
        &self,
        project_id: Option<&str>,
        from: &str,
        to: &str,
        launched: Option<&CodexLaunchAuth>,
    ) -> Result<bool, String> {
        let Some(store) = &self.profile_store else {
            return Ok(false);
        };
        let snapshot = store.snapshot()?;
        let own = snapshot.chat_profiles.get(from.trim());
        let account = match launched {
            Some(CodexLaunchAuth::Account(id)) => id.as_str(),
            _ => snapshot.account_for(project_id, Some(from)),
        };
        if own.is_none() && account == snapshot.account_for(project_id, None) {
            return Ok(false);
        }
        store.set_chat_account(project_id.unwrap_or_default(), to, Some(account), None)?;
        log::info!("[codex-accounts] a new chat keeps the profile of the chat it comes from");
        Ok(true)
    }
}
