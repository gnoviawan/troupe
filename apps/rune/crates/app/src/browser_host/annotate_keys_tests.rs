//! Annotate-mode letter shortcuts stay out of the way while the page or the
//! overlay's comment field takes text, and an outbox reply is applied only
//! to the document its poll was sent on.

use client::ws::{Command, Output};
use model::browser::AnnotateTool;
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use ui::browser::KeyDisposition;

use super::controls_tests::{live_tab, push_view};
use crate::State;

fn letter(c: &str) -> KeyEvent {
    KeyEvent {
        key: Key::Text(c.into()),
        mods: Mods::default(),
    }
}

/// The call id of the latest `kind` request.
fn last_call(s: &State, kind: &str) -> u64 {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::RawCall { call, kind: k, .. } if k == kind => Some(*call),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {kind} sent"))
}

fn count(s: &State, kind: &str) -> usize {
    s.session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::RawCall { kind: k, .. } if k == kind))
        .count()
}

/// Sends one outbox poll now and returns its call id.
fn poll(s: &mut State, tab: &str) -> u64 {
    s.browser
        .panes
        .get_mut(tab)
        .unwrap()
        .annotation_next_poll_ms = 0;
    s.browser_poll_annotation_outbox(tab);
    last_call(s, "browser_tab_annotation_outbox")
}

fn reply(s: &mut State, call: u64, value: Value) {
    s.apply(Output::Reply {
        call,
        result: Ok(Some(value)),
    });
}

/// A live tab in annotate mode with the comment tool and the overlay injected.
fn annotating_tab() -> (State, String) {
    let (mut s, tab) = live_tab();
    s.browser_enter_annotate(&tab, AnnotateTool::Comment, false);
    let inject = last_call(&s, "browser_tab_annotation_inject");
    reply(&mut s, inject, json!({}));
    assert!(s.browser.panes[&tab].annotation_injected);
    s.session.sync.sent.clear();
    (s, tab)
}

fn tool(s: &State, tab: &str) -> AnnotateTool {
    s.browser.session.tabs[tab].annotate_tool
}

fn pins_and_pause(s: &State, tab: &str) -> (bool, bool) {
    let t = &s.browser.session.tabs[tab];
    (t.pins_hidden, t.animations_paused)
}

#[test]
fn typing_champ_into_a_focused_editable_reaches_the_page_and_changes_no_tool() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    let before = pins_and_pause(&s, &tab);

    // No focus report yet: letters go to the page.
    assert_eq!(
        s.browser_key_event(&tab, &letter("r"), true, &mut tx),
        KeyDisposition::Forward
    );

    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": true }));
    assert_eq!(s.browser.panes[&tab].page_takes_text, Some(true));
    for c in ["c", "h", "a", "m", "p"] {
        assert_eq!(
            s.browser_key_event(&tab, &letter(c), true, &mut tx),
            KeyDisposition::Forward,
            "{c} reaches the page"
        );
    }
    assert_eq!(tool(&s, &tab), AnnotateTool::Comment);
    assert_eq!(pins_and_pause(&s, &tab), before);
    assert_eq!(
        count(&s, "browser_tab_annotation_cmd"),
        0,
        "no overlay command"
    );
}

#[test]
fn with_nothing_editable_focused_r_switches_to_rectangle() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": false }));
    assert_eq!(
        s.browser_key_event(&tab, &letter("r"), true, &mut tx),
        KeyDisposition::Handled
    );
    assert_eq!(tool(&s, &tab), AnnotateTool::Rectangle);
    assert_eq!(count(&s, "browser_tab_annotation_cmd"), 1);

    // A modifier keeps the letter off the toolbar, as in React.
    let alt_m = KeyEvent {
        key: Key::Text("m".into()),
        mods: Mods {
            alt: true,
            ..Default::default()
        },
    };
    assert_eq!(
        s.browser_key_event(&tab, &alt_m, true, &mut tx),
        KeyDisposition::Forward
    );
    assert_eq!(tool(&s, &tab), AnnotateTool::Rectangle);
}

#[test]
fn a_click_forgets_the_focus_report_until_a_later_poll_answers() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": false }));

    // A poll goes out, then the user clicks into a page input.
    let before_click = poll(&mut s, &tab);
    s.browser_send_input(
        &tab,
        ui::browser::input::pointer_event("down", 40.0, 30.0, "left", 1, 1, 0),
    );
    assert_eq!(s.browser.panes[&tab].page_takes_text, None);
    // The poll sent before the click says "not editable"; it is not trusted.
    reply(
        &mut s,
        before_click,
        json!({ "items": [], "editable": false }),
    );
    assert_eq!(s.browser.panes[&tab].page_takes_text, None);
    assert_eq!(
        s.browser_key_event(&tab, &letter("c"), true, &mut tx),
        KeyDisposition::Forward
    );

    // Typed letters do not move focus; the next poll's report holds.
    let after = poll(&mut s, &tab);
    s.browser_send_input(
        &tab,
        json!({ "kind": "key", "action": "down", "key": "c", "text": "c" }),
    );
    reply(&mut s, after, json!({ "items": [], "editable": true }));
    assert_eq!(s.browser.panes[&tab].page_takes_text, Some(true));

    // Tab moves focus; Enter and Space can activate controls.
    for key in [
        json!({ "kind": "key", "action": "down", "key": "Tab" }),
        json!({ "kind": "key", "action": "down", "key": "Enter", "text": "\r" }),
        json!({ "kind": "key", "action": "down", "key": " ", "text": " " }),
        json!({ "kind": "touch", "action": "start", "points": [] }),
    ] {
        s.browser.panes.get_mut(&tab).unwrap().page_takes_text = Some(false);
        s.browser_send_input(&tab, key.clone());
        assert_eq!(s.browser.panes[&tab].page_takes_text, None, "{key}");
    }
}

fn annotation(id: &str, comment: &str) -> Value {
    json!({ "kind": "annotation", "annotation": {
        "id": id, "element": "button", "elementPath": "main > button", "comment": comment,
        "kind": "feedback"
    }})
}

#[test]
fn a_late_outbox_reply_from_the_previous_document_is_dropped() {
    let (mut s, tab) = annotating_tab();
    let view = |epoch: u64, loading: bool| {
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/b", "title": "B",
                "loading": loading, "agentControlled": false, "epoch": epoch })
    };
    // Poll A on epoch 1.
    assert_eq!(s.browser.session.tabs[&tab].epoch, Some(1));
    let poll_a = poll(&mut s, &tab);
    // Navigate to B (epoch 2); loading frees the in-flight slot.
    push_view(&mut s, view(2, true));
    assert!(!s.browser.panes[&tab].annotation_outbox_inflight);
    push_view(&mut s, view(2, false));
    // Poll B on epoch 2.
    let poll_b = poll(&mut s, &tab);
    assert_ne!(poll_a, poll_b);

    // A's delayed reply arrives: nothing from document A lands on B, its
    // focus report is ignored, and B's poll stays in flight.
    reply(
        &mut s,
        poll_a,
        json!({ "items": [annotation("ann-a", "from A")], "editable": false }),
    );
    assert!(s.browser.session.tabs[&tab].pending_annotations.is_empty());
    assert_eq!(s.browser.panes[&tab].page_takes_text, None);
    assert!(s.browser.panes[&tab].annotation_outbox_inflight);

    // B's own reply applies.
    reply(
        &mut s,
        poll_b,
        json!({ "items": [annotation("ann-b", "from B")], "editable": false }),
    );
    let pending = &s.browser.session.tabs[&tab].pending_annotations;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, "ann-b");
    assert_eq!(pending[0].comment, "from B");
    assert_eq!(s.browser.panes[&tab].page_takes_text, Some(false));
    assert!(!s.browser.panes[&tab].annotation_outbox_inflight);
}

#[test]
fn a_new_epoch_without_loading_forgets_the_old_documents_focus_report() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    // Epoch 1 reports nothing editable, with a poll still in flight.
    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": false }));
    let _inflight = poll(&mut s, &tab);
    assert_eq!(s.browser.panes[&tab].page_takes_text, Some(false));
    assert!(s.browser.panes[&tab].annotation_outbox_inflight);

    // The replacement document arrives as epoch 2 with no loading phase.
    push_view(
        &mut s,
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/test", "title": "Test",
                "loading": false, "agentControlled": false, "epoch": 2 }),
    );
    assert_eq!(s.browser.session.tabs[&tab].epoch, Some(2));
    assert_eq!(s.browser.panes[&tab].page_takes_text, None);
    assert!(!s.browser.panes[&tab].annotation_outbox_inflight);
    assert_eq!(
        count(&s, "browser_tab_annotation_inject"),
        1,
        "the overlay is injected into the new document"
    );

    // Typing "c" into the new document's autofocus input reaches the page.
    assert_eq!(
        s.browser_key_event(&tab, &letter("c"), true, &mut tx),
        KeyDisposition::Forward
    );
    assert_eq!(tool(&s, &tab), AnnotateTool::Comment);
    assert_eq!(count(&s, "browser_tab_annotation_cmd"), 0);
}

#[test]
fn in_ruler_mode_h_and_v_reach_the_overlay_and_pins_stay_visible() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": false }));
    assert_eq!(
        s.browser_key_event(&tab, &letter("m"), true, &mut tx),
        KeyDisposition::Handled
    );
    assert_eq!(tool(&s, &tab), AnnotateTool::Ruler);
    s.session.sync.sent.clear();

    // The overlay's own keydown adds the guide (H horizontal, V vertical).
    for c in ["h", "H", "v", "V"] {
        assert_eq!(
            s.browser_key_event(&tab, &letter(c), true, &mut tx),
            KeyDisposition::Forward,
            "{c} reaches the page overlay"
        );
    }
    assert_eq!(pins_and_pause(&s, &tab), (false, false));
    assert_eq!(count(&s, "browser_tab_annotation_cmd"), 0);
    assert_eq!(tool(&s, &tab), AnnotateTool::Ruler);
}

#[test]
fn in_comment_mode_h_toggles_hide_pins() {
    let (mut s, tab) = annotating_tab();
    let mut tx = rune::Tx::default();
    let call = poll(&mut s, &tab);
    reply(&mut s, call, json!({ "items": [], "editable": false }));
    assert_eq!(tool(&s, &tab), AnnotateTool::Comment);
    assert_eq!(
        s.browser_key_event(&tab, &letter("h"), true, &mut tx),
        KeyDisposition::Handled
    );
    assert_eq!(pins_and_pause(&s, &tab), (true, false));
    assert_eq!(count(&s, "browser_tab_annotation_cmd"), 1);
    // V is no shortcut outside ruler mode.
    assert_eq!(
        s.browser_key_event(&tab, &letter("v"), true, &mut tx),
        KeyDisposition::Forward
    );
    assert_eq!(pins_and_pause(&s, &tab), (true, false));
}
