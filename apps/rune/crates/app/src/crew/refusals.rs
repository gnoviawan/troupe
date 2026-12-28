//! What the host's refusals that no second try can cure say, in first run and in the form alike.

use model::crew_requests::APPROVE_NOT_ALLOWED;
use troupe_protocol::ws::WsError;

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

#[cfg(test)]
#[path = "refusals_tests.rs"]
mod tests;
