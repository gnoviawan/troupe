//! The Account of a forked chat.

use super::ClaudeAgentService;

impl ClaudeAgentService {
    /// Give the chat `fork` the Account that `source` in `project_id` runs
    /// on. `ran_on` is the Account its agent was started with, when that is
    /// known. A chat that follows its Project gets a fork that does too.
    pub(crate) fn fork_chat_profile(
        &self,
        project_id: &str,
        source: &str,
        fork: &str,
        ran_on: Option<&str>,
    ) -> Result<(), String> {
        let Some(store) = &self.profile_store else {
            return Ok(());
        };
        let snapshot = store.snapshot()?;
        let own = snapshot.chat_profiles.get(source).map(String::as_str);
        let wanted = ran_on.or(own);
        let Some(wanted) = wanted else {
            return Ok(());
        };
        if own.is_none() && wanted == snapshot.account_for(Some(project_id), None) {
            return Ok(());
        }
        store.set_chat_account(project_id, fork, Some(wanted), None)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "fork_tests.rs"]
mod tests;
