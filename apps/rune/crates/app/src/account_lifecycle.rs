//! What happens around a chat's Account besides a pick: a reopen waits for the account list
//! before its first spawn (`readReuseScope`), and a chat whose new Account cannot find its
//! session continues in a new session from a summary (`continueInNewSession`).

use std::collections::{BTreeMap, BTreeSet};

use model::acp::types::SessionStatus;
use model::settings::account_chip as chip;
use model::settings::accounts::Provider;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;

use super::{ChipCall, Phase, REOPEN_TIMEOUT_S, set_chat};
use crate::State;
use crate::settings_accounts::AccountsCall;
use crate::sync::Pending;

/// How long a reopen waits for an account list before it starts without one.
const LIST_WAIT_S: f64 = 10.0;

#[derive(Default)]
pub(crate) struct Lifecycle {
    /// Since when reopens wait for a provider's list, by config.
    waits: BTreeMap<String, f64>,
    /// Configs whose list did not come in time: later reopens do not wait again.
    gave_up: BTreeSet<String>,
    /// Chats continuing in a new session.
    handoffs: BTreeMap<String, Handoff>,
    pub(crate) removal: Option<super::removal::Removal>,
    /// Chats waiting to restart off a removed Account, with the agent they ran on.
    pub(crate) retired: BTreeMap<String, String>,
    pub(crate) sign_in: super::sign_in::SignIn,
    pub(crate) env: super::spawn_env::Sent,
}

struct Handoff {
    provider: Provider,
    project: String,
    own: Option<String>,
}

impl State {
    fn list_in_flight(&self, provider: Provider) -> bool {
        self.session.sync.pending.values().any(|p| matches!(p, Pending::Accounts(AccountsCall::List(of, _)) if *of == provider))
    }

    /// Reads `provider`'s list unless a read is out.
    pub(super) fn ensure_account_list(&mut self, provider: Provider) {
        if self.list_in_flight(provider) {
            return;
        }
        self.account_group_mut(provider).list_retry = None;
        self.accounts_reload(provider);
        if self.session.composer.account_chips.asked.insert(provider.id()) {
            self.accounts_usage(provider, false);
        }
    }

    fn list_unknown(&self, provider: Provider) -> bool {
        let group = self.account_group(provider);
        group.snapshot.is_none()
            && group.list_failures == 0
            && !self.session.composer.account_chips.lifecycle.gave_up.contains(chip::config_for(provider))
    }

    /// Before a model step: reopens of a provider whose list is unread wait for it.
    pub(crate) fn before_acp_step(&mut self) {
        let unread = Provider::ALL.into_iter().filter(|p| self.list_unknown(*p)).map(|p| chip::config_for(p).to_owned()).collect();
        let unreadable = Provider::ALL
            .into_iter()
            .filter(|p| self.account_group(*p).snapshot.is_none() && !self.list_unknown(*p))
            .map(|p| chip::config_for(p).to_owned())
            .collect();
        self.session.chat.acp.await_account_lists(unread);
        self.session.chat.acp.unreadable_account_lists(unreadable);
        self.sync_project_envs();
    }

    /// After a model step: ask for the lists reopens wait for.
    pub(crate) fn after_acp_step(&mut self) {
        for config in self.session.chat.acp.awaited_account_lists() {
            let Some(provider) = chip::provider_for_config(&config) else { continue };
            let now = self.now;
            self.session.composer.account_chips.lifecycle.waits.entry(config).or_insert(now);
            self.ensure_account_list(provider);
        }
    }

    /// A list read answered: the reopens that waited for it start their agents.
    pub(crate) fn account_list_settled(&mut self, provider: Provider) {
        let config = chip::config_for(provider);
        let lifecycle = &mut self.session.composer.account_chips.lifecycle;
        lifecycle.waits.remove(config);
        lifecycle.gave_up.remove(config);
        self.release_reopens(config);
        if provider == Provider::Claude {
            self.claude_sign_in_listed();
        }
    }

    fn release_reopens(&mut self, config: &str) {
        for event in self.session.chat.acp.release_account_wait(config) {
            self.acp_step(event);
        }
    }

    pub(super) fn account_wait_tick(&mut self, now: f64) -> Option<f64> {
        let mut wake: Option<f64> = None;
        let waits = self.session.composer.account_chips.lifecycle.waits.clone();
        for (config, since) in waits {
            let due = since + LIST_WAIT_S;
            if now < due {
                wake = Some(wake.map_or(due, |w| w.min(due)));
                continue;
            }
            let of = chip::provider_for_config(&config).map_or("an agent", Provider::id);
            log::warn!("[composer.accounts] the account list of {of} did not come in time; reopening without it");
            let lifecycle = &mut self.session.composer.account_chips.lifecycle;
            lifecycle.waits.remove(&config);
            lifecycle.gave_up.insert(config.clone());
            self.release_reopens(&config);
        }
        wake
    }

    /// Whether a refusal of the reopen of a restarting chat stays quiet: the chat goes on in a
    /// new session.
    pub(crate) fn handoff_covers_refusal(&self) -> bool {
        let reopening: Vec<String> = self
            .session
            .composer
            .account_chips
            .restarts
            .iter()
            .filter(|(_, r)| matches!(r.phase, Phase::Reopening(_)))
            .map(|(id, _)| id.clone())
            .collect();
        reopening.iter().any(|id| self.session.chat.acp.missed_session(id))
    }

    /// The reopen of a restart failed. When the new Account lacks the session, the chat
    /// continues in a new one. True when that handoff started.
    pub(super) fn start_account_handoff(&mut self, session: &str, now: f64) -> bool {
        let acp = &mut self.session.chat.acp;
        if !acp.take_missed_session(session) || acp.sessions.get(session).map(|s| s.status) != Some(SessionStatus::Closed) {
            return false;
        }
        let Some(config) = self.chat_config_id(session) else { return false };
        let Some(provider) = chip::provider_for_config(&config) else { return false };
        let project = self.session.chat.acp.session_project_id(session).unwrap_or_default().to_owned();
        let snapshot = self.account_group(provider).snapshot.as_ref();
        let unread = snapshot.is_none();
        let own = snapshot.and_then(|s| chip::own_chat_account(s, session));
        let notice = self.session.composer.account_chips.restarts.get(session).and_then(|r| r.notice.clone());
        log::warn!("[composer.accounts] the account cannot resume a chat; continuing in a new session (notice={})", notice.is_some());
        self.toasts.push(now, ToastKind::Info, "This account could not resume the chat", Some("The chat continues in a new session that starts from a summary."));
        let keyed = unread || own.is_some() || self.session.chat.acp.book.own_account_chats.contains(session);
        let event = self.session.chat.acp.account_handoff(session, &config, keyed, notice.as_deref());
        self.session.composer.account_chips.lifecycle.handoffs.insert(session.to_owned(), Handoff { provider, project, own });
        self.set_phase(session, Phase::HandingOff(now));
        self.acp_step(event);
        true
    }

    pub(super) fn handoff_step(&mut self, session: &str, since: f64, now: f64) -> Option<f64> {
        if self.session.chat.acp.switch_in_flight(session) && now - since < REOPEN_TIMEOUT_S {
            return Some(since + REOPEN_TIMEOUT_S);
        }
        let next = self.session.chat.acp.end_account_handoff(session);
        let handoff = self.session.composer.account_chips.lifecycle.handoffs.remove(session);
        let Some(next) = next else {
            log::warn!("[composer.accounts] a chat could not continue in a new session");
            self.finish_restart(session, false);
            return None;
        };
        log::info!("[composer.accounts] a chat continues in a new session on its account");
        if let Some(Handoff { provider, project, own: Some(account) }) = handoff
            && !project.is_empty()
        {
            self.account_group_mut(provider).ack_chat(&next, Some(account.clone()));
            self.session.chat.acp.move_chat_agent_key(chip::config_for(provider), session, &next);
            self.call(
                set_chat(provider),
                json!({ "projectId": project, "sessionId": next, "accountId": account }),
                Pending::AccountChip(Box::new(ChipCall::Kept { provider, session: next.clone() })),
            );
        }
        let ok = self.session.chat.acp.sessions.get(&next).is_some_and(|s| s.status == SessionStatus::Active);
        // The notice went out with the summary, and the old chat is over.
        if let Some(r) = self.session.composer.account_chips.restarts.get_mut(session) {
            r.again = false;
            r.own_checked = true;
            if r.notice.take().is_some() {
                self.limit_switch_done(session);
                self.limit_switch_settled(session, ok);
            }
        }
        self.finish_restart(session, ok);
        None
    }

    pub(super) fn handoff_account_kept(&mut self, provider: Provider, session: &str, result: Result<Option<Value>, WsError>) {
        let kept = match result {
            Ok(reply) => reply.as_ref().and_then(|v| v.get("applied")).and_then(Value::as_bool) != Some(false),
            Err(e) => {
                log::warn!("[composer.accounts] the new session could not keep its account: {}", e.code);
                false
            }
        };
        if !kept {
            log::warn!("[composer.accounts] the new session follows its project's account");
            let group = self.account_group_mut(provider);
            group.ack_chat(session, None);
            group.acked_chats.retain(|(_, s, _)| s != session);
            self.note_own_account(session, false);
        }
        self.accounts_reload(provider);
    }
}
