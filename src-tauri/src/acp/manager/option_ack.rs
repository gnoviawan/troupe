//! The options of a session whose agent took a new value for one of them and
//! answered without its options, as Factory Droid does. Clients and the record
//! of the chat only learn an option from the whole list, so the host tells
//! them the list it knows with the new value in it.

use super::*;

/// The whole list after the agent of `session_id` took `value` for `option`.
/// The list the agent sent last counts, else the one in the record of the
/// chat: an agent that reopened it may have named none. `None` when neither is
/// a list a client can read, or when the session closed before the answer: the
/// chat may be open elsewhere by now, with options of its own.
pub(super) async fn options_after_ack(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
    option: &str,
    value: &Value,
) -> Option<Vec<SessionConfigOption>> {
    let reported = state.lock().mode_switches().controls_of(session_id)?;
    if let Some(options) = readable(reported) {
        return Some(options);
    }
    let persistence = persistence?;
    let _ = persistence.flush_session(session_id).await;
    let recorded = persistence.last_controls_async(session_id).await.ok()??;
    let mut controls = ReportedControls {
        modes: None,
        options: recorded.config_options,
    };
    controls.set_option(option, value);
    readable(controls)
}

fn readable(controls: ReportedControls) -> Option<Vec<SessionConfigOption>> {
    serde_json::from_value(controls.options?).ok()
}

#[cfg(test)]
#[path = "option_ack_tests.rs"]
mod tests;
