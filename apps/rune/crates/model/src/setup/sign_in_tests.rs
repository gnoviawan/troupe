use super::{COULD_NOT_REACH_CONNECT, error_line};

#[test]
fn a_recorded_message_shows_as_it_is() {
    let blocked = "This browser blocked session storage, so sign-in to https://connect.example could not finish. Allow site storage and try again.";
    assert_eq!(error_line(true, Some(blocked)).as_deref(), Some(blocked));
}

#[test]
fn a_failure_without_a_message_is_the_catch_all() {
    assert_eq!(error_line(true, Some("  ")).as_deref(), Some(COULD_NOT_REACH_CONNECT));
    assert_eq!(COULD_NOT_REACH_CONNECT, "Could not reach Troupe Connect. Try again.");
}

#[test]
fn nothing_shows_before_sign_in_was_pressed_or_without_an_error() {
    assert_eq!(error_line(false, Some("left over from Settings")), None);
    assert_eq!(error_line(true, None), None);
}
