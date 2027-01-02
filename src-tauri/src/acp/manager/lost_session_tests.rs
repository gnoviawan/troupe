use serde_json::json;

use super::*;

fn error(code: i32, message: &str) -> events::AcpErrorDetail {
    events::AcpErrorDetail::from(agent_client_protocol::Error::new(code, message))
}

#[test]
fn the_adapters_answers_for_a_lost_session_are_known() {
    let gone = agent_client_protocol::Error::new(-32002, "Resource not found")
        .data(json!({ "sessionId": "s" }));
    assert_eq!(loss_of(&gone.into()), Some(Loss::Before));
    let ended = "Internal error: The Claude Agent session has ended. Please start a new session.";
    assert_eq!(loss_of(&error(-32603, ended)), Some(Loss::Before));
    assert_eq!(
        loss_of(&error(-32603, "Session not found")),
        Some(Loss::Before)
    );
    let died =
        "Internal error: The Claude Agent process exited unexpectedly. Please start a new session.";
    assert_eq!(loss_of(&error(-32603, died)), Some(Loss::During));
}

#[test]
fn other_failures_keep_the_session() {
    assert_eq!(loss_of(&error(-32603, "Internal error: overloaded")), None);
    assert_eq!(loss_of(&error(-32000, "Authentication required")), None);
    assert_eq!(
        loss_of(&events::AcpErrorDetail::from(DIED.to_string())),
        None
    );
    let mut closed = error(-32002, "Resource not found");
    closed.connection_closed = true;
    assert_eq!(loss_of(&closed), None);
}

#[test]
fn only_a_tagged_reply_is_stripped() {
    assert_eq!(strip_lost_tag("ACP_SESSION_LOST: gone"), Some("gone"));
    assert_eq!(strip_lost_tag("ACP_SESSION_LOSTLY: gone"), None);
    assert_eq!(strip_lost_tag("Resource not found"), None);
}

fn held(claude: bool) -> (Arc<Mutex<DriverState>>, u64) {
    let mut state = DriverState::new();
    state.claude().set_agent(claude, false);
    state.set_session_root("s".to_string(), PathBuf::from("/w"));
    let turn = state.try_begin_turn("s").expect("a turn").number;
    (Arc::new(Mutex::new(state)), turn)
}

#[test]
fn only_a_held_durable_claude_session_is_reserved() {
    let (state, turn) = held(true);
    assert!(DriverState::reserve_lost_session(&state, "s", turn + 1).is_none());
    let reserved = DriverState::reserve_lost_session(&state, "s", turn).expect("reserved");
    assert!(DriverState::reserve_lost_session(&state, "s", turn).is_none());
    state.lock().finish_turn("s").cancel_now();
    assert!(
        state.lock().try_begin_turn("s").is_none(),
        "no turn starts meanwhile"
    );
    drop(reserved);

    let (state, turn) = held(false);
    assert!(DriverState::reserve_lost_session(&state, "s", turn).is_none());
    let (state, turn) = held(true);
    state.lock().mark_ephemeral("s".to_string());
    assert!(DriverState::reserve_lost_session(&state, "s", turn).is_none());
}
