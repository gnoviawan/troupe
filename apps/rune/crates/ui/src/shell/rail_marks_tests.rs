use model::chat_activity::LiveState;

use super::*;

#[test]
fn the_dots_follow_reacts_fills() {
    let t = theme::tokens("termul", true);
    assert_eq!(status_dot_fill(t, LiveState::NeedsYou), Some(t.colors.warning));
    assert_eq!(status_dot_fill(t, LiveState::Done), Some(t.colors.primary));
    assert_eq!(status_dot_fill(t, LiveState::Running), None);
    assert_eq!(status_dot_fill(t, LiveState::Idle), None);
}

#[test]
fn no_request_draws_no_pill_and_an_idle_phone_row_has_no_status() {
    let t = theme::tokens("termul", true);
    assert!(needs_you_pill(t, 0).is_none());
    assert!(needs_you_pill(t, 2).is_some());
    assert!(phone_chat_status(t, LiveState::Idle).is_none());
    assert!(phone_chat_status(t, LiveState::NeedsYou).is_some());
}

#[test]
fn the_collapsed_status_dot_shows_for_live_states_and_idle_has_none() {
    let t = theme::tokens("termul", true);
    for state in [LiveState::Running, LiveState::NeedsYou, LiveState::Done] {
        assert!(chat_status_dot(t, state, false).is_some(), "{state:?}");
    }
    assert!(chat_status_dot(t, LiveState::Idle, false).is_none());
}
