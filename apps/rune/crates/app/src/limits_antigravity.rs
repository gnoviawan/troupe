//! What only an Antigravity limit does: the account list is read again when one arrives, so
//! the notice skips the Accounts the host saw reach a limit, and a limit with no reset time
//! can be dismissed and gives way to a newer turn's error.

use model::acp::queries::last_own_user_prompt_id;
use model::acp::types::SessionStatus;
use model::settings::account_chip as chip;
use model::settings::accounts::Provider;
use model::settings::limits::{self as lim, RateLimit};
use serde_json::Value;

use crate::State;

/// The mark on a live limit this client has seen. Each rejected turn writes a new limit
/// without it, also when its words and times are the same.
const SEEN: &str = "seenByClient";

/// The turn and the error an Antigravity limit arrived with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arrival {
    turn: (Option<String>, Option<String>),
    error: Option<String>,
}

/// Whether no reset ends this limit by itself.
pub(super) fn open_ended(provider: Provider, limit: &RateLimit) -> bool {
    provider == Provider::Antigravity && limit.resets_at.is_none()
}

impl State {
    fn limit_arrival(&self, session: &str) -> Arrival {
        let acp = &self.session.chat.acp;
        let chat = acp.sessions.get(session);
        let sent = chat.and_then(|c| c.rest.get("latestPromptTurnId")).and_then(Value::as_str).map(str::to_owned);
        let prompt = acp.messages.get(session).and_then(|m| last_own_user_prompt_id(m)).map(str::to_owned);
        Arrival { turn: (sent, prompt), error: chat.and_then(|c| c.last_error.clone().flatten()).filter(|e| !e.is_empty()) }
    }

    /// Whether the chat shows an error of another kind than its limit.
    fn limit_outlived(&self, session: &str, arrived: &Arrival) -> bool {
        let Some(chat) = self.session.chat.acp.sessions.get(session) else { return false };
        let ui = &self.session.composer.limits;
        if chat.status != SessionStatus::Active || ui.switching.contains_key(session) || ui.saved.contains_key(session) {
            return false;
        }
        if lim::is_antigravity_limit_error(chat.last_error_data.as_ref().and_then(Option::as_ref)) {
            return false;
        }
        let now = self.limit_arrival(session);
        now.error.as_deref().is_some_and(|error| error != crate::chat_snapshot::DEGRADED_RECOVERY) && arrived != &now
    }

    fn drop_limit(&mut self, session: &str) {
        if let Some(usage) = self.session.chat.acp.session_usage.get_mut(session) {
            usage.rate_limit = None;
        }
        let ui = &mut self.session.composer.limits;
        ui.arrivals.remove(session);
        if ui.menu.as_deref() == Some(session) {
            ui.menu = None;
        }
    }

    /// Dismiss on a limit with no reset time. The error of the same turn goes with it, and a
    /// later limit shows again.
    pub(super) fn dismiss_open_limit(&mut self, session: &str) {
        log::info!("[limits] an antigravity limit with no reset time was dismissed");
        let arrived = self.session.composer.limits.arrivals.get(session).cloned().unwrap_or_else(|| self.limit_arrival(session));
        if let Some(error) = self.limit_arrival(session).error
            && arrived.error.as_ref() == Some(&error)
        {
            self.session.chat.reader.dismissed_error.insert(session.to_owned(), error);
        }
        self.drop_limit(session);
    }

    /// Takes in the Antigravity limits that arrived and drops the open-ended ones a newer
    /// error replaced. Returns whether one went, and when a limited Account has room again.
    pub(super) fn antigravity_limits_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let usage = &self.session.chat.acp.session_usage;
        self.session.composer.limits.arrivals.retain(|id, _| usage.get(id).is_some_and(|u| u.rate_limit.is_some()));
        let limited: Vec<(String, RateLimit, bool)> = usage
            .iter()
            .filter_map(|(id, u)| {
                let live = u.rate_limit.as_ref()?;
                let limit = RateLimit::from_value(live).filter(|l| lim::is_at_limit(Provider::Antigravity, l))?;
                Some((id.clone(), limit, live.get(SEEN).is_some()))
            })
            .collect();
        let (mut arrived, mut dropped, mut held) = (false, false, false);
        for (session, limit, seen) in limited {
            if self.chat_config_id(&session).as_deref().and_then(chip::provider_for_config) != Some(Provider::Antigravity) {
                continue;
            }
            if !seen || !self.session.composer.limits.arrivals.contains_key(&session) {
                if let Some(live) = self.session.chat.acp.session_usage.get_mut(&session).and_then(|u| u.rate_limit.as_mut()) {
                    live[SEEN] = Value::Bool(true);
                }
                let arrival = self.limit_arrival(&session);
                self.session.composer.limits.arrivals.insert(session, arrival);
                arrived = true;
                held = true;
            } else if open_ended(Provider::Antigravity, &limit)
                && self.session.composer.limits.arrivals.get(&session).is_some_and(|a| self.limit_outlived(&session, a))
            {
                log::info!("[limits] a newer turn error replaced an antigravity limit with no reset time");
                self.drop_limit(&session);
                dropped = true;
            } else {
                held = true;
            }
        }
        if arrived {
            log::info!("[limits] an antigravity limit arrived; reading the account list again");
            self.accounts_reload(Provider::Antigravity);
        }
        let now_ms = crate::ids::now_ms();
        let room = self.account_group(Provider::Antigravity).snapshot.as_ref().filter(|_| held).and_then(|s| lim::next_room(s, now_ms));
        (dropped, room.map(|at| now + (at - now_ms) / 1000.0))
    }
}

#[cfg(test)]
#[path = "limits_antigravity_tests.rs"]
mod tests;
