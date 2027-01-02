//! After an account is removed, the chats that ran on it restart on the account they
//! resolve to now (`applyRemovedAntigravityAccount` and its twins).

use std::collections::BTreeSet;

use model::acp::Event;
use model::settings::account_chip::config_for;
use serde_json::Value;

use super::Target;
use crate::State;

fn ids(reply: Option<&Value>, field: &str) -> Vec<String> {
    reply
        .and_then(|r| r.get(field))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

impl State {
    /// The projects that follow the default, when `target` is the default. Read before the
    /// removal goes out.
    pub(super) fn followers_of_removed(&self, target: &Target) -> Vec<String> {
        let default = self
            .account_group(target.provider)
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot["defaultAccountId"].as_str());
        if default != Some(target.id.as_str()) {
            return Vec::new();
        }
        // No account has an empty id, so this names every follower.
        self.follower_projects(target.provider, "")
    }

    /// Restart the chats of the projects and the single chats the removal moved.
    pub(super) fn accounts_removed(&mut self, target: &Target, followers: Vec<String>, reply: Option<&Value>) {
        let p = target.provider;
        let moved = ids(reply, "movedProjectIds");
        let chats = ids(reply, "movedChatIds");
        log::info!(
            "[settings.Accounts] {} account removed; {} projects and {} chats moved, {} projects followed it as the default",
            p.id(),
            moved.len(),
            chats.len(),
            followers.len()
        );
        let projects: BTreeSet<String> = moved.into_iter().chain(followers).collect();
        // These chats follow their project again, so their next agent is the project's.
        for chat in &chats {
            self.account_group_mut(p).ack_chat(chat, None);
        }
        if !chats.is_empty() {
            let mut own = self.session.chat.acp.book.own_account_chats.clone();
            for chat in &chats {
                own.remove(chat);
            }
            self.acp_step(Event::SetOwnAccountChats(own.into_iter().collect()));
        }
        for project in &projects {
            self.acp_step(Event::RenewAgentCredentials(config_for(p).to_owned(), project.clone()));
            self.apply_project_account(p, project);
        }
        for chat in &chats {
            // A restart the project pass queued already covers this chat.
            let queued = self.session.composer.account_chips.restarts.contains_key(chat)
                && self
                    .session
                    .chat
                    .acp
                    .sessions
                    .get(chat)
                    .and_then(|s| s.rest.get("projectId"))
                    .and_then(Value::as_str)
                    .is_some_and(|id| projects.contains(id));
            if !queued && self.session.chat.acp.sessions.contains_key(chat) {
                self.restart_chat(chat, None);
            }
        }
    }
}
