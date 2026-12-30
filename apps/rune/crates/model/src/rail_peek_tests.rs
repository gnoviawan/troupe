use super::*;

fn chats(id: &str) -> Target {
    Target::Chats(id.to_owned())
}

/// Focus on the element keyed `key` inside project `id`'s chat peek trigger.
fn on(id: &str, key: &str) -> Option<(Target, String)> {
    Some((chats(id), key.to_owned()))
}

#[test]
fn a_panel_opens_after_the_hover_intent_and_not_before() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 1.0);
    assert!(!p.tick(1.3, false));
    assert_eq!(p.shown(), None);
    assert_eq!(p.next(), Some(1.0 + OPEN_DELAY));
    assert!(p.tick(1.4, false));
    assert_eq!(p.shown(), Some(&chats("a")));
}

#[test]
fn leaving_before_the_delay_never_opens_it() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 1.0);
    p.hover(chats("a"), false, 1.2);
    assert!(!p.tick(2.0, false));
    assert_eq!(p.shown(), None);
    assert_eq!(p.next(), None);
}

#[test]
fn crossing_from_the_trigger_into_the_panel_keeps_it_open() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 0.0);
    p.tick(0.4, false);
    p.hover(chats("a"), false, 1.0);
    p.panel_hover(true, 1.05);
    assert!(!p.tick(1.5, false));
    assert_eq!(p.shown(), Some(&chats("a")));
    p.panel_hover(false, 2.0);
    assert!(!p.tick(2.05, false));
    assert!(p.tick(2.0 + CLOSE_DELAY, false));
    assert_eq!(p.shown(), None);
}

#[test]
fn an_open_row_menu_holds_the_peek_until_it_closes() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 0.0);
    p.tick(0.4, false);
    p.panel_hover(false, 1.0);
    assert!(!p.tick(2.0, true));
    assert_eq!(p.shown(), Some(&chats("a")));
    assert!(p.tick(2.1, false));
}

#[test]
fn another_trigger_swaps_the_panel_after_its_own_delay() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 0.0);
    p.tick(0.4, false);
    p.hover(chats("a"), false, 1.0);
    p.hover(Target::Card("b".into()), true, 1.0);
    p.tick(1.1, false);
    assert_eq!(p.shown(), None);
    p.tick(1.4, false);
    assert_eq!(p.shown(), Some(&Target::Card("b".into())));
    p.close();
    assert_eq!(p.shown(), None);
    assert_eq!(p.next(), None);
}

#[test]
fn a_held_close_that_is_already_due_asks_for_no_wake() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 0.0);
    p.tick(0.4, false);
    p.panel_hover(false, 1.0);
    assert!(!p.tick(2.0, true));
    assert_eq!(p.next_wake(2.0, true), None);
    assert_eq!(p.next_wake(2.0, false), Some(1.0 + CLOSE_DELAY));
    p.hover(chats("b"), true, 2.0);
    assert_eq!(p.next_wake(2.0, true), Some(2.0 + OPEN_DELAY));
}

#[test]
fn retain_drops_a_rejected_shown_or_pending_target() {
    let mut p = Peek::default();
    p.hover(Target::Card("a".into()), true, 0.0);
    p.tick(OPEN_DELAY, false);
    p.hover(Target::Card("b".into()), true, 1.0);
    assert!(!p.retain(|_| true));
    assert!(p.retain(|t| *t != Target::Card("a".into())));
    assert_eq!(p.shown(), None);
    assert_eq!(p.next(), Some(1.0 + OPEN_DELAY));
    assert!(p.retain(|_| false));
    assert_eq!(p.next(), None);
}

#[test]
fn focus_on_a_trigger_opens_after_the_delay_and_moving_it_off_closes() {
    let mut p = Peek::default();
    p.focus(on("a", "c1"), 0.0);
    assert!(!p.tick(OPEN_DELAY - 0.01, false));
    assert!(p.tick(OPEN_DELAY, false));
    assert_eq!(p.shown(), Some(&chats("a")));
    // The same element again is no change.
    p.focus(on("a", "c1"), 1.0);
    assert_eq!(p.next(), None);
    // Another element of the same trigger keeps the shown panel up.
    p.focus(on("a", "c2"), 1.0);
    assert!(!p.tick(1.0 + CLOSE_DELAY, false));
    assert_eq!(p.shown(), Some(&chats("a")));
    p.focus(None, 1.0);
    assert!(p.tick(1.0 + CLOSE_DELAY, false));
    assert_eq!(p.shown(), None);
}

#[test]
fn escape_closes_a_focused_panel_and_it_stays_closed_while_focus_rests() {
    let mut p = Peek::default();
    p.focus(on("a", "c1"), 0.0);
    p.tick(OPEN_DELAY, false);
    p.close();
    assert_eq!(p.shown(), None);
    p.focus(on("a", "c1"), 1.0);
    assert_eq!(p.next(), None);
    assert!(!p.tick(1.0 + OPEN_DELAY, false), "focus resting on the same element does not reopen it");
    // Focus leaving and coming back opens it again.
    p.focus(None, 2.0);
    p.focus(on("a", "c1"), 2.0);
    assert_eq!(p.next(), Some(2.0 + OPEN_DELAY));
}

#[test]
fn after_escape_focus_moving_to_a_sibling_element_reopens_the_peek() {
    let mut p = Peek::default();
    p.focus(on("a", "c1"), 0.0);
    p.tick(OPEN_DELAY, false);
    p.close();
    // Tab to the project's next chat icon: a blur then a focus on the same trigger.
    p.focus(on("a", "c2"), 1.0);
    assert_eq!(p.next(), Some(1.0 + OPEN_DELAY));
    assert!(!p.tick(1.0 + OPEN_DELAY - 0.01, false));
    assert!(p.tick(1.0 + OPEN_DELAY, false));
    assert_eq!(p.shown(), Some(&chats("a")));
}

#[test]
fn focus_moving_between_sibling_elements_restarts_the_open_delay() {
    let mut p = Peek::default();
    p.focus(on("a", "c1"), 0.0);
    p.focus(on("a", "c2"), 0.2);
    assert!(!p.tick(OPEN_DELAY, false), "not at the first element's deadline");
    assert_eq!(p.shown(), None);
    assert!(!p.tick(0.2 + OPEN_DELAY - 0.01, false));
    assert!(p.tick(0.2 + OPEN_DELAY, false));
    assert_eq!(p.shown(), Some(&chats("a")));
}

#[test]
fn the_peeks_show_more_resets_when_the_peek_closes() {
    let mut p = Peek::default();
    p.hover(chats("a"), true, 0.0);
    p.tick(OPEN_DELAY, false);
    p.toggle_shown_all();
    assert!(p.shown_all());
    p.hover(chats("a"), false, 1.0);
    p.tick(1.0 + CLOSE_DELAY, false);
    assert!(!p.shown_all());
    p.hover(chats("a"), true, 2.0);
    p.tick(2.0 + OPEN_DELAY, false);
    assert!(!p.shown_all());
    p.toggle_shown_all();
    p.close();
    assert!(!p.shown_all());
}

#[test]
fn a_held_panel_is_not_replaced_by_a_pending_one() {
    let mut peek = Peek::default();
    peek.open_now(chats("a"));
    peek.hover(Target::Card("b".into()), true, 10.0);
    assert!(!peek.tick(10.0 + OPEN_DELAY, true), "held: the open rename keeps project a's peek");
    assert_eq!(peek.shown(), Some(&chats("a")));
    assert_eq!(peek.next_wake(10.0 + OPEN_DELAY, true), None, "no busy wake while held");
    assert!(peek.tick(10.0 + OPEN_DELAY + 0.1, false), "the hold ends: b's card opens");
    assert_eq!(peek.shown(), Some(&Target::Card("b".into())));
}
