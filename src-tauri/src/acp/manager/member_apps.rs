//! Which apps (MCP servers) the live chats of crew members were opened with.
//!
//! An agent reads the list of a session when it opens it, so a live chat keeps
//! an app that was taken away from its member. The host therefore remembers what
//! it opened each one with, and before the next turn opens the session again
//! when the member has others ([`crate::crew::picks`]). Kept in memory only: no
//! agent outlives the host, and a chat that is opened anew gets the list of
//! that moment.

use std::collections::HashSet;

use agent_client_protocol::schema::v1::McpServer;

use super::*;

/// What the agent of a live chat was given; `None` while the host opens the
/// session there again, and after that failed or was left: nobody knows then
/// which list the agent goes by.
pub(super) type OpenedApps = Option<Vec<String>>;

/// What a live chat has of the apps of its member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppsNow {
    /// The same, or the host did not open the chat for a member.
    Same,
    /// It lacks one the member got since.
    Added,
    /// It has one that was taken away, or may have.
    Taken,
}

/// A session that is being opened with `apps`.
pub(super) struct OpeningApps {
    apps: Vec<String>,
    before: Option<OpenedApps>,
}

impl AcpManager {
    /// The registry ids of the apps a member may use, when `chat` is a chat it
    /// works in.
    pub(super) fn member_apps(&self, chat: &str) -> Option<Vec<String>> {
        let member = crate::crew::installed()?.member_working_in(chat)?;
        Some(member.mcp_servers)
    }

    /// The configs of a member's `apps` for `chat`, whose record gets the same
    /// ids.
    pub(super) async fn servers_of_apps(
        &self,
        chat: &str,
        apps: &[String],
        agent: Option<&AgentId>,
    ) -> Vec<McpServer> {
        if let Some(persistence) = self.persistence.as_deref() {
            let saved = persistence.set_chat_mcp_server_ids(chat, Some(apps.to_vec()));
            if saved.await.is_err() {
                log::warn!("[crew] could not refresh a member chat's saved apps");
            }
        }
        self.resolve_chat_mcp_ids(chat, apps, agent)
    }

    /// `agent` is about to be asked to open `chat` with `apps`; `None` for a
    /// chat that is no member's. Tell [`Self::end_opening`] how it went.
    pub(super) fn begin_opening(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        apps: Option<Vec<String>>,
    ) -> Option<OpeningApps> {
        let apps = apps?;
        let before = self.put_opened_apps(agent, chat, None);
        Some(OpeningApps { apps, before })
    }

    pub(super) fn end_opening(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        opening: Option<OpeningApps>,
        outcome: &Result<SessionReopenOutcome, String>,
    ) {
        let Some(OpeningApps { apps, before }) = opening else {
            return;
        };
        let never_asked = match outcome {
            Ok(outcome) => outcome.answered_by_host,
            Err(error) => [
                ACP_SESSION_WORKING,
                "ACP_SESSION_CLOSING",
                "ACP_REOPEN_TURN_ACTIVE",
            ]
            .iter()
            .any(|refusal| error.starts_with(refusal)),
        };
        match (outcome, before) {
            (Ok(_), _) if !never_asked => {
                self.put_opened_apps(agent, chat, Some(apps));
            }
            (_, Some(before)) if never_asked => {
                self.put_opened_apps(agent, chat, before);
            }
            _ => {}
        }
    }

    /// `agent` opened `chat` for a member with `apps`.
    pub(crate) fn note_opened_apps(&self, agent: &AgentId, chat: &SessionId, apps: &[String]) {
        self.put_opened_apps(agent, chat, Some(apps.to_vec()));
    }

    /// Another opening of `chat` on `agent` may have ended after the last one.
    pub(super) fn doubt_opened_apps(&self, agent: &AgentId, chat: &SessionId) {
        let mut all = self.opened_apps.lock();
        if let Some(apps) = all.get_mut(&(agent.clone(), chat.clone())) {
            *apps = None;
        }
    }

    fn put_opened_apps(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        apps: OpenedApps,
    ) -> Option<OpenedApps> {
        let agents = self.agents.lock();
        let mut all = self.opened_apps.lock();
        all.retain(|(held_by, _), _| agents.contains_key(held_by));
        all.insert((agent.clone(), chat.clone()), apps)
    }

    /// Whether `chat` on `agent` has the apps its member has now.
    pub(crate) fn apps_now(&self, agent: &AgentId, chat: &SessionId) -> AppsNow {
        let opened = {
            let all = self.opened_apps.lock();
            all.get(&(agent.clone(), chat.clone())).cloned()
        };
        let (Some(opened), Some(wanted)) = (opened, self.member_apps(&chat.0)) else {
            return AppsNow::Same;
        };
        let Some(opened) = opened else {
            return AppsNow::Taken;
        };
        let opened: HashSet<&str> = opened.iter().map(String::as_str).collect();
        let wanted: HashSet<&str> = wanted.iter().map(String::as_str).collect();
        if !opened.is_subset(&wanted) {
            AppsNow::Taken
        } else if opened.len() < wanted.len() {
            AppsNow::Added
        } else {
            AppsNow::Same
        }
    }

    /// The live agents that hold `chat` with other apps than its member has
    /// now. Claude is not among them: it starts a session it has anew when the
    /// list differs ([`Self::reopen_with_member_apps`]). What others do then is
    /// not known, so they are closed and started again.
    pub(crate) fn agents_to_close_for_apps(&self, chat: &SessionId) -> Vec<AgentId> {
        let holders: Vec<AgentId> = {
            let all = self.opened_apps.lock();
            let held = all.keys().filter(|(_, held)| held == chat);
            held.map(|(agent, _)| agent.clone()).collect()
        };
        let is_stale =
            |agent: &AgentId| self.apps_now(agent, chat) != AppsNow::Same && !self.is_claude(agent);
        holders.into_iter().filter(is_stale).collect()
    }

    /// Open the live session of `chat` again on the agent that has it, with the
    /// apps its member has now and the model and options it had. Call it with
    /// the turn claimed, before the agent gets it, and set [`Self::lost_mode`]
    /// after that.
    pub(crate) async fn reopen_with_member_apps(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<(), NoAskRules> {
        let rules = crate::crew::asking::ask_rules_of(&chat.0);
        let started = std::time::Instant::now();
        let options = match self.reopen_in_place(agent, chat, rules).await {
            Ok(options) => options,
            Err(error) if error.starts_with(ACP_SESSION_WORKING) => {
                let work = self.background_work_of(agent, chat).await;
                return Err(NoAskRules::Working(work));
            }
            Err(error) => return Err(error.into()),
        };
        if self.apps_now(agent, chat) != AppsNow::Same {
            return Err(NoAskRules::Reopening);
        }
        log::info!(
            "[acp] session {} reopened in {} ms with other apps",
            crate::logging::redact_session_id(&chat.0),
            started.elapsed().as_millis()
        );
        self.set_lost_options(agent, chat, options).await;
        Ok(())
    }
}
