//! What the host's refusals that no second try can cure say, in first run and in the form alike, and
//! the notice of a change that has no form.

use model::crew_requests::APPROVE_NOT_ALLOWED;
use troupe_protocol::ws::WsError;

use super::members::Call;
use crate::State;

const PAUSE_REFUSED: &str = "Could not pause the crew";
const RESUME_REFUSED: &str = "Could not resume the crew";

/// Why the host will not `verb` ("hire" or "change") `name`, when trying again would end the
/// same way. None for a refusal that may pass.
pub(super) fn lasting(refused: &WsError, verb: &str, name: &str) -> Option<String> {
    Some(match refused.code.as_str() {
        APPROVE_NOT_ALLOWED => format!("This device can't approve, so {verb} {name} from one that can."),
        "CREW_WRITE_FAILED" => {
            "Your computer can't save your crew: its disk is full, or the crew's file is read-only.".to_owned()
        }
        "CREW_READ_ONLY" => model::crew::read_only_words(Some(&refused.message)).to_owned(),
        // The host has one code for every value it does not take.
        "VALIDATION_ERROR" if refused.message.contains("the crew (members)") => {
            format!("Your crew is full, so let someone go before you {verb} {name}.")
        }
        _ => return None,
    })
}

impl State {
    /// A change that no form is open for was refused: a toast names who it was about. `hired` is
    /// the name on a hire whose page was left.
    pub(super) fn crew_change_refused(&mut self, call: &Call, hired: Option<String>, refused: &WsError) {
        let name = |id: &str| {
            let member = self.crew.members.iter().find(|m| m.id == id);
            member.map_or_else(|| "Your teammate".to_owned(), |m| m.name.clone())
        };
        let next = match (call, &hired) {
            (Call::Save { .. }, Some(name)) => lasting(refused, "hire", name),
            (Call::Save { id, .. }, None) => lasting(refused, "change", &name(id)),
            _ => None,
        };
        let title = match call {
            Call::Pause(true) => PAUSE_REFUSED.to_owned(),
            Call::Pause(false) => RESUME_REFUSED.to_owned(),
            Call::Save { id, .. } => match hired {
                Some(name) => format!("{name} couldn't be hired"),
                None => format!("{} wasn't changed", name(id)),
            },
            Call::LetGo(id) => format!("{} wasn't let go", name(id)),
            _ => "That didn't work".to_owned(),
        };
        self.toast_error(&title, next.as_deref().unwrap_or("Try again."));
    }
}

#[cfg(test)]
#[path = "refusals_tests.rs"]
mod tests;
