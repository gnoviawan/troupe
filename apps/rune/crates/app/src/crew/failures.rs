//! Why a teammate's chat didn't open or their answer didn't come: in words, with the way to where
//! it can be put right. The error as it came is under Details (`chat_notices`).

use model::crew::CrewMemberView;
use model::crew_trouble::{trouble, Trouble};
use serde_json::Value;
use ui::chat::notice::{format_agent_error, RATE_LIMIT_MESSAGE, STREAM_INTERRUPT_MESSAGE};

use super::about::brain_agent;
use crate::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    TooMany,
    /// Not signed in, and Settings has the sign-in.
    SignedOut,
    /// Not signed in to an AI whose sign-in Troupe does not have.
    SignedOutElsewhere,
    ModelGone,
    Dropped,
    Other,
}

impl Failure {
    /// What happened and what to do. `retry` says that the notice has "Try again".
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
            Failure::ModelGone => {
                format!("The model {name} thinks with is not there any more. Pick another one, then {then}.")
            }
            Failure::Dropped => format!("The connection to {name}'s AI dropped. {next}."),
            Failure::Other if closed => format!("Everything you two wrote is still here. {next}."),
            Failure::Other => format!("Something went wrong while {name} was working. {next}."),
        }
    }

    /// The button that leads to where it can be put right.
    pub(crate) fn fix(self) -> Option<&'static str> {
        match self {
            Failure::SignedOut => Some("Sign in"),
            Failure::SignedOutElsewhere => Some("Pick another AI"),
            Failure::ModelGone => Some("Pick a model"),
            Failure::TooMany | Failure::Dropped | Failure::Other => None,
        }
    }
}

impl State {
    pub(crate) fn member_failure(
        &self,
        member: &CrewMemberView,
        raw: &str,
        code: Option<f64>,
        data: Option<&Value>,
    ) -> Failure {
        let known = format_agent_error(raw);
        if known == RATE_LIMIT_MESSAGE {
            return Failure::TooMany;
        }
        match trouble(raw, code, data) {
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

    /// The failure's own button: the accounts in Settings, or what the teammate thinks with.
    pub(crate) fn fix_member_failure(&mut self, member: &str, failure: Failure) {
        match failure {
            Failure::SignedOut => self.open_settings(Some(crate::settings_accounts::PAGE)),
            _ => self.open_member_brain(member),
        }
    }
}
