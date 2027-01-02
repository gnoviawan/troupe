//! Why a teammate's chat didn't open or their answer didn't come: in words, with the way to where
//! it can be put right. The error as it came is under Details (`chat_notices`).

use model::acp::types::SessionStatus;
use model::crew::CrewMemberView;
use model::crew_trouble::{trouble, Trouble};
use serde_json::Value;
use ui::chat::notice::{format_agent_error, RATE_LIMIT_MESSAGE, STREAM_INTERRUPT_MESSAGE};

#[path = "in_circles.rs"]
pub(crate) mod in_circles;
#[path = "circle_scenes.rs"]
pub(crate) mod circle_scenes;

use super::about::brain_agent;
use super::works_card::when;
use crate::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    TooMany,
    /// The AI's plan is used up, and `limits` has no notice for it.
    AiLimit,
    /// Not signed in, and Settings has the sign-in.
    SignedOut,
    /// Not signed in to an AI whose sign-in Troupe does not have.
    SignedOutElsewhere,
    /// Not signed in when the message went, and signed in again since.
    SignedInAgain,
    ModelGone,
    Dropped,
    Other,
}

impl Failure {
    /// What happened and what to do. `retry` says that the notice has "Try again". The words for
    /// [`Failure::AiLimit`] need more than the name: [`State::member_failure_words`].
    pub(crate) fn words(self, name: &str, closed: bool, retry: bool) -> String {
        let next = if retry { "Try again" } else { "Write to go on" };
        let then = if retry { "try again" } else { "write to go on" };
        match self {
            Failure::TooMany => {
                format!("{name}'s AI is getting too many messages. Wait a moment. {next}.")
            }
            Failure::SignedOut => format!("{name}'s AI is not signed in. Sign in, then {then}."),
            Failure::SignedOutElsewhere => {
                format!("{name}'s AI is not signed in. Sign in to it on your computer or pick another AI, then {then}.")
            }
            Failure::SignedInAgain => {
                format!("{name}'s AI was signed out and is signed in again. {next}.")
            }
            Failure::ModelGone => {
                format!("The model {name} thinks with is not there any more. Pick another one, then {then}.")
            }
            Failure::Dropped => format!("The connection to {name}'s AI dropped. {next}."),
            Failure::AiLimit => limit_reached(None),
            Failure::Other if closed => format!("Everything you two wrote is still here. {next}."),
            Failure::Other => format!("Something went wrong while {name} was working. {next}."),
        }
    }

    /// The button that leads to where it can be put right.
    pub(crate) fn fix(self) -> Option<&'static str> {
        match self {
            Failure::SignedOut => Some("Sign in"),
            Failure::SignedOutElsewhere | Failure::AiLimit => Some("Pick another AI"),
            Failure::ModelGone => Some("Pick a model"),
            Failure::TooMany | Failure::SignedInAgain | Failure::Dropped | Failure::Other => None,
        }
    }
}

/// "Claude's limit is reached."
pub(crate) fn limit_reached(ai: Option<&str>) -> String {
    format!("{} limit is reached.", ai.map_or_else(|| "The AI's".to_owned(), |ai| format!("{ai}'s")))
}

/// "Leo can go on at 13:00." `at` is in epoch ms.
pub(crate) fn can_go_on(name: &str, at: f64) -> String {
    let now = crate::ids::now_ms();
    if at <= now {
        return format!("{name} can go on now.");
    }
    format!("{name} can go on {}.", when(at as i64, now as i64))
}

/// "Leo goes on at 13:00", once that is settled.
pub(crate) fn goes_on(name: &str, at: f64) -> String {
    format!("{name} goes on {}", when(at as i64, crate::ids::now_ms() as i64))
}

impl State {
    /// The AI a chat runs on, by the name its user knows. It can be another one than the teammate
    /// thinks with now.
    pub(crate) fn chat_ai(&self, session: &str) -> Option<String> {
        let id = self.chat_config_id(session)?;
        let listed = self.session.composer.agents.iter().find(|agent| agent.id == id);
        let name = model::setup::agents::crew_name(&id, listed.map_or("", |agent| agent.name.as_str()));
        (!name.is_empty()).then_some(name)
    }

    /// What the failure notice of a teammate's chat says.
    pub(crate) fn member_failure_words(
        &self,
        failure: Failure,
        name: &str,
        session: &str,
        retry: bool,
    ) -> String {
        let chat = self.session.chat.acp.sessions.get(session);
        if failure != Failure::AiLimit {
            let closed = chat.is_some_and(|chat| chat.status == SessionStatus::Closed);
            return failure.words(name, closed, retry);
        }
        let reached = limit_reached(self.chat_ai(session).as_deref());
        let at = self.error_resets_at(session);
        let on = at.map_or_else(|| format!("{name} can go on when it is over."), |at| can_go_on(name, at));
        format!("{reached} {on}")
    }

    /// When the limit is over that the last error of this chat is about, in epoch ms. Only Antigravity's
    /// error says it, and the host's verdict on OpenCode's.
    fn error_resets_at(&self, session: &str) -> Option<f64> {
        if let Some(failure) = self.session.chat.acp.opencode_failure(session) {
            return failure.resets_at;
        }
        let data = self.session.chat.acp.sessions.get(session)?.last_error_data.as_ref()?.as_ref()?;
        if data["agent"] != "antigravity" {
            return None;
        }
        data.get("resetsAt")?.as_f64()
    }

    /// When the teammate `name` goes on after the limit that stopped this chat, as far as the host said:
    /// by itself, or when the limit is over. Without a full stop, for a line under a title.
    pub(super) fn goes_on_words(&self, name: &str, session: &str) -> String {
        if let Some(resume) = self.session.composer.limits.resume.get(session) {
            return goes_on(name, resume.at);
        }
        let account = self.limit_ctx(session).and_then(|ctx| ctx.limit.resets_at).map(|at| at * 1000.0);
        let on = account.or_else(|| self.error_resets_at(session)).map(|at| can_go_on(name, at));
        on.map_or_else(|| format!("{name} can go on when it is over"), |on| on.trim_end_matches('.').to_owned())
    }

    pub(crate) fn member_failure(
        &self,
        member: &CrewMemberView,
        raw: &str,
        code: Option<f64>,
        data: Option<&Value>,
    ) -> Failure {
        let known = format_agent_error(raw);
        match trouble(raw, code, data) {
            Some(Trouble::Limit) => Failure::AiLimit,
            Some(Trouble::SignedInAgain) => Failure::SignedInAgain,
            _ if known == RATE_LIMIT_MESSAGE => Failure::TooMany,
            Some(Trouble::ModelGone) => Failure::ModelGone,
            Some(Trouble::SignedOut)
                if crate::first_run_agents::has_accounts(brain_agent(member)) =>
            {
                Failure::SignedOut
            }
            Some(Trouble::SignedOut) => Failure::SignedOutElsewhere,
            None if known == STREAM_INTERRUPT_MESSAGE => Failure::Dropped,
            None => Failure::Other,
        }
    }

    /// The failure's own button, which has the key `button`: the accounts in Settings, another AI
    /// for this chat, or what the teammate thinks with.
    pub(crate) fn fix_member_failure(&mut self, member: &str, chat: &str, failure: Failure, button: String) {
        match failure {
            Failure::SignedOut => self.open_settings(Some(crate::settings_accounts::PAGE)),
            Failure::AiLimit | Failure::SignedOutElsewhere => self.ask_which_ai(chat, button),
            _ => self.open_member_brain(member),
        }
    }

    /// Whether this device offers that button. One that only looks picks no AI.
    pub(crate) fn offers_fix(&self, failure: Failure) -> bool {
        !matches!(failure, Failure::AiLimit | Failure::SignedOutElsewhere) || self.groups_locked().is_none()
    }
}

#[cfg(test)]
#[path = "failures_tests.rs"]
mod tests;
