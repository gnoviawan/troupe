//! The subagent detail in place of the chat (Wonder S11 to S14, M1): a tray row opens it over the
//! chat column and the composer goes with the chat; Back, Escape and Back to chat return to the
//! row and the scroll the chat left; the chat leaves and the detail comes in on M1's motion;
//! Stop shows only for `session-cancel` and the footer line only while it runs.

use rune::{ElementInfo, Key, Runtime};
use serde_json::json;

use crate::State;
use crate::subagent_panel_tests::{FIRST, SECOND, dispatch, key, panel_open, step, tap_row, working_first};
use crate::tests::{present, tap};

const CHAT_COLUMN: &str = "chat-column-chat-1";
const SURFACE: &str = "subagent-surface-chat-1";
const BACK: &str = "subagent-back-chat-1";

fn live(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn leaving(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.exiting && e.key.as_deref() == Some(key))
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

/// Lets every motion finish (M1's longest leg ends 310 ms in; the avatar's spring a little later).
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.1);
    }
}

fn two_subagents() -> Runtime<State> {
    let mut rt = working_first();
    step(&mut rt, dispatch(SECOND, "Review the router", json!({}), 30));
    settle(&mut rt);
    rt
}

fn open_first(rt: &mut Runtime<State>) {
    tap_row(rt, &format!("subagent-row-{FIRST}"));
}

/// Opens the first row and stops at the commit that opened it, to watch the motion.
fn open_first_at_once(rt: &mut Runtime<State>) {
    if !present(rt, &format!("subagent-row-{FIRST}")) {
        tap(rt, "agents-tray-chat-1-toggle");
        settle(rt);
    }
    tap(rt, &format!("subagent-row-{FIRST}"));
}

fn pane(rt: &Runtime<State>) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-body-"))).map(|e| e.rect).expect("the tab body")
}

#[test]
fn a_tray_row_opens_the_detail_over_the_chat_and_the_composer_is_out_of_reach() {
    let mut rt = two_subagents();
    assert!(live(&rt, CHAT_COLUMN).is_some_and(|c| !c.inert), "the chat column");
    assert!(live(&rt, "composer-chat-chat-1-tray").is_some_and(|c| !c.inert), "with its composer");
    open_first(&mut rt);
    settle(&mut rt);
    // The chat stays mounted but inert and clear, so Back returns to it as it was.
    let chat = live(&rt, CHAT_COLUMN).expect("the chat stays mounted");
    assert!(chat.inert && chat.opacity == 0.0, "inert and faded out: {chat:?}");
    assert!(live(&rt, "composer-chat-chat-1-tray").is_some_and(|c| c.inert && c.opacity == 0.0), "the composer is hidden while the detail is open");
    let surface = live(&rt, SURFACE).expect("the detail");
    assert_eq!(surface.rect, pane(&rt), "it takes the chat column's place, not a docked share");
    assert_eq!(focused(&rt).as_deref(), Some(BACK), "focus moves to Back (M1: Open detail)");
    assert!(rt.state.session.chat.reader.is_tray_open("chat-1"), "the tray stays open under the detail, so Back can return to its row");
}

#[test]
fn the_chat_leaves_for_150ms_and_the_detail_lands_60ms_later_over_250ms() {
    let mut rt = two_subagents();
    let before = pane(&rt);
    open_first_at_once(&mut rt);
    let detail = live(&rt, SURFACE).expect("the detail mounts at once");
    assert_eq!(detail.rect[1], before[1], "over the chat's own room, not beside it");
    assert_eq!(detail.rect[2], before[2]);
    assert_eq!(detail.opacity, 0.0, "it waits 60 ms before it fades in");
    for _ in 0..4 {
        rt.frame(0.02);
    }
    let (chat, detail) = (live(&rt, CHAT_COLUMN).expect("chat"), live(&rt, SURFACE).expect("detail"));
    assert!(chat.opacity < 1.0, "the chat is leaving: {}", chat.opacity);
    assert!(detail.opacity < 1.0, "the detail is coming in: {}", detail.opacity);
    for _ in 0..5 {
        rt.frame(0.1);
    }
    assert_eq!(live(&rt, CHAT_COLUMN).map(|c| c.opacity), Some(0.0));
    assert!(live(&rt, SURFACE).is_some_and(|d| d.opacity > 0.99), "landed");
}

#[test]
fn back_to_chat_escape_and_back_all_return_to_the_chat_and_the_row_that_opened_it() {
    for how in ["back", "escape", "back-to-chat"] {
        let mut rt = two_subagents();
        open_first(&mut rt);
        settle(&mut rt);
        assert_eq!(panel_open(&rt).as_deref(), Some(FIRST));
        match how {
            "back" => tap(&mut rt, BACK),
            "escape" => {
                rt.update_if(|_, tx| {
                    tx.focus("subagent-back-to-chat-chat-1", false);
                    true
                });
                key(&mut rt, Key::Escape);
            }
            _ => tap(&mut rt, "subagent-back-to-chat-chat-1"),
        }
        assert_eq!(panel_open(&rt), None, "{how}: the detail closes");
        settle(&mut rt);
        assert!(live(&rt, SURFACE).is_none(), "{how}: the detail is gone");
        assert!(live(&rt, CHAT_COLUMN).is_some_and(|c| !c.inert && c.opacity == 1.0), "{how}: the chat is back");
        assert!(live(&rt, "composer-chat-chat-1-tray").is_some_and(|c| !c.inert), "{how}: with its composer");
        assert!(rt.state.session.chat.reader.is_tray_open("chat-1") && present(&rt, &format!("subagent-row-{FIRST}")), "{how}: the tray is as it was");
        assert_eq!(focused(&rt).as_deref(), Some(format!("subagent-row-{FIRST}").as_str()), "{how}: focus returns to the row");
    }
}

#[test]
fn focus_returns_to_the_row_of_the_subagent_the_detail_ended_on_and_to_the_tray_header_when_it_is_gone() {
    let mut rt = two_subagents();
    open_first(&mut rt);
    settle(&mut rt);
    rt.update_if(|_, tx| {
        tx.focus(BACK, false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    tap(&mut rt, BACK);
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(format!("subagent-row-{SECOND}").as_str()), "the row it ended on, not the one it opened from");
    // With the tray shut there is no row to return to: the tray's header takes focus.
    let mut rt = two_subagents();
    open_first(&mut rt);
    settle(&mut rt);
    rt.update_if(|s, _| {
        s.session.chat.reader.set_tray_open("chat-1", false);
        true
    });
    settle(&mut rt);
    tap(&mut rt, BACK);
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("agents-tray-chat-1-toggle"));
}

#[test]
fn the_chat_returns_at_the_scroll_position_it_left() {
    let mut rt = two_subagents();
    rt.update_if(|s, _| {
        for n in 0..60 {
            let text = format!("Message {n}: a line the transcript keeps so that the chat scrolls past one screen.");
            let message = json!({ "id": format!("m-{n}"), "role": "agent", "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 100.0 + n as f64, "seq": 100.0 + n as f64 });
            s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(message).expect("message"));
        }
        true
    });
    settle(&mut rt);
    let scroll = ui::chat::scroll_key("chat-1");
    rt.update_if(|_, tx| {
        tx.scroll_to_instant(scroll.clone(), 0.0, 700.0);
        true
    });
    settle(&mut rt);
    let at = rt.scroll_offset_f64(&scroll).expect("the transcript scrolls").1;
    assert!(at > 100.0, "scrolled up from the end: {at}");
    rt.update_if(|s, _| {
        s.session.chat.reader.set_tray_open("chat-1", true);
        true
    });
    settle(&mut rt);
    open_first(&mut rt);
    settle(&mut rt);
    tap(&mut rt, BACK);
    settle(&mut rt);
    let back = rt.scroll_offset_f64(&scroll).expect("the transcript is back").1;
    assert!((back - at).abs() < 2.0, "back at {back}, left at {at}");
}

#[test]
fn stop_shows_only_for_session_cancel_and_the_footer_line_only_while_it_runs() {
    let mut rt = two_subagents();
    open_first(&mut rt);
    settle(&mut rt);
    assert!(live(&rt, "subagent-stop-chat-1").is_some(), "a session-cancel subagent can be stopped");
    assert!(crate::subagent_panel_tests::has_text(&rt, "You can't message it. It reports back to this chat when it finishes."), "running: it says where its result goes");
    rt.update_if(|s, _| {
        let calls = s.session.chat.acp.tool_calls.get_mut("chat-1").expect("calls");
        for call in calls.iter_mut().filter(|c| c.get("toolCallId").and_then(serde_json::Value::as_str) == Some(FIRST)) {
            call["subagent"]["caps"]["stop"] = json!(null);
        }
        true
    });
    settle(&mut rt);
    assert!(live(&rt, "subagent-stop-chat-1").is_none(), "no Stop where the agent offers none");
    assert!(crate::subagent_panel_tests::has_text(&rt, "You can't message it."), "the footer still says so");
    rt.update_if(|s, _| {
        let calls = s.session.chat.acp.tool_calls.get_mut("chat-1").expect("calls");
        for call in calls.iter_mut().filter(|c| c.get("toolCallId").and_then(serde_json::Value::as_str) == Some(FIRST)) {
            call["subagent"]["activity"] = json!("idle");
            call["subagent"]["end"] = json!({ "reason": "completed" });
        }
        true
    });
    settle(&mut rt);
    assert!(!crate::subagent_panel_tests::has_text(&rt, "It reports back to this chat when it finishes."), "settled: the line goes");
    assert!(crate::subagent_panel_tests::has_text(&rt, "Done"), "and the status reads Done");
}

#[test]
fn stepping_to_a_sibling_slides_the_body_the_way_it_travels() {
    let mut rt = two_subagents();
    open_first(&mut rt);
    settle(&mut rt);
    rt.update_if(|_, tx| {
        tx.focus(BACK, false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    assert_eq!(panel_open(&rt).as_deref(), Some(SECOND));
    assert_eq!(rt.state.session.chat.reader.subagent_step("chat-1"), ui::chat::tray_motion::Dir::Next);
    for (part, what) in [("subagent-panel", "body"), ("subagent-lines", "agent and workspace lines"), ("subagent-crumb-title", "title")] {
        let old = leaving(&rt, &format!("{part}-{FIRST}")).unwrap_or_else(|| panic!("the old {what} plays its exit"));
        let new = live(&rt, &format!("{part}-{SECOND}")).unwrap_or_else(|| panic!("the new {what} comes in"));
        assert_eq!(old.target[1], new.target[1], "{what}: both over the same room, the old one does not push the new one");
    }
    assert!(live(&rt, "subagent-header-chat-1").is_some() && live(&rt, "subagent-footer-chat-1").is_some(), "the header frame and the footer stay");
    key(&mut rt, Key::Up);
    assert_eq!(rt.state.session.chat.reader.subagent_step("chat-1"), ui::chat::tray_motion::Dir::Prev);
}

#[test]
fn the_avatar_flies_from_its_tray_row_to_the_header_icon_and_back() {
    let mut rt = two_subagents();
    tap(&mut rt, "agents-tray-chat-1-toggle");
    settle(&mut rt);
    let row_key = format!("subagent-{FIRST}-avatar");
    let icon_key = format!("subagent-detail-icon-{FIRST}");
    let row = live(&rt, &row_key).expect("the row's avatar well").rect;
    assert_eq!((row[2], row[3]), (32.0, 32.0), "the tray's 32 point well");
    open_first_at_once(&mut rt);
    // The header icon takes off from the row's well and shrinks into its own 20 point well.
    let start = live(&rt, &icon_key).expect("the header icon mounts at once").rect;
    assert!(start[1] > row[1] - 200.0 && start[3] > 22.0, "it starts near the row, still large: {start:?} from {row:?}");
    settle(&mut rt);
    let icon = live(&rt, &icon_key).expect("the header icon").rect;
    assert_eq!((icon[2], icon[3]), (20.0, 20.0), "S11 Meta Agent Icon: size-5");
    assert!(icon[1] < row[1] - 200.0, "and lands in the header: {icon:?}");
    tap(&mut rt, BACK);
    // Back: the row's avatar takes off from the header icon and lands in its well.
    let back = live(&rt, &row_key).expect("the row's avatar mounts at once").rect;
    assert!(back[1] < row[1] - 50.0 && back[3] < 31.0, "it starts at the header icon: {back:?}");
    settle(&mut rt);
    let landed = live(&rt, &row_key).expect("the row's avatar").rect;
    assert_eq!((landed[2], landed[3]), (32.0, 32.0));
    assert!((landed[1] - row[1]).abs() < 1.0, "back in its row: {landed:?} {row:?}");
}

/// The December 2026 UI audit on the tray and the detail, on the real root (`pointer_look`): the
/// tray's header and row, the detail's Back, Stop and Back to chat show the hand under the
/// pointer, wash under it, and wash deeper while pressed.
#[test]
fn the_tray_and_the_detail_buttons_show_the_hand_and_wash_for_hover_and_press() {
    let mut rt = two_subagents();
    let centre = |rt: &Runtime<State>, key: &str| {
        let e = live(rt, key).unwrap_or_else(|| panic!("no {key}"));
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    };
    let look = |rt: &mut Runtime<State>, key: &str, shows: &str, down: bool| {
        rt.pointer_move(1.0, 1.0);
        settle(rt);
        let (x, y) = centre(rt, key);
        rt.pointer_move(x, y);
        if down {
            rt.pointer_down(x, y);
        }
        settle(rt);
        let seen = (rt.cursor(), live(rt, shows).and_then(|e| e.effective_fill));
        // Let go away from the control: a press that ends elsewhere does nothing.
        rt.pointer_move(1.0, 1.0);
        if down {
            rt.pointer_up(1.0, 1.0);
        }
        settle(rt);
        seen
    };
    // A tray row's hover wash is the whole row's (`hovered`); a press lands on its open part (`key`).
    let washes = |rt: &mut Runtime<State>, key: &str, hovered: &str| {
        let rest = live(rt, hovered).and_then(|e| e.effective_fill);
        let (cursor, hover) = look(rt, key, hovered, false);
        let (_, held) = look(rt, key, key, false);
        let (_, pressed) = look(rt, key, key, true);
        assert_eq!(cursor, rune::Cursor::Pointer, "{key} shows the hand");
        assert!(hover.is_some_and(|h| Some(h) != rest), "{key} washes under the pointer: {rest:?} -> {hover:?}");
        assert!(pressed.is_some_and(|p| Some(p) != held), "{key} washes deeper while pressed: {held:?} -> {pressed:?}");
    };
    tap(&mut rt, "agents-tray-chat-1-toggle");
    settle(&mut rt);
    washes(&mut rt, "agents-tray-chat-1-toggle", "agents-tray-chat-1-toggle");
    washes(&mut rt, &format!("subagent-row-{FIRST}"), &format!("subagent-row-{FIRST}-item"));
    open_first(&mut rt);
    settle(&mut rt);
    for key in [BACK, "subagent-stop-chat-1", "subagent-back-to-chat-chat-1"] {
        washes(&mut rt, key, key);
    }
}

/// S17: a nested run's detail reads chat / the subagent that started it / itself, takes its place
/// from the tray's own order, and does not claim to report to this chat.
#[test]
fn a_nested_detail_names_its_parent_and_takes_the_trays_order() {
    let mut rt = working_first();
    step(&mut rt, dispatch(SECOND, "Review the router", json!({}), 30));
    let nested = "termul-subagent:child-nested";
    step(&mut rt, dispatch(nested, "Read the tests", json!({ "parent": FIRST }), 31));
    settle(&mut rt);
    let crumb = |rt: &Runtime<State>| live(rt, "subagent-crumb-parent").and_then(|e| e.text);
    let position = |rt: &Runtime<State>| live(rt, "subagent-position").and_then(|e| e.text).unwrap_or_default();
    let reports = |rt: &Runtime<State>| crate::subagent_panel_tests::has_text(rt, "It reports back to this chat");

    open_first(&mut rt);
    assert_eq!(crumb(&rt), None, "the chat's own subagent has no parent");
    assert!(position(&rt).starts_with("1 of 3"), "{}", position(&rt));
    assert!(reports(&rt));
    rt.update_if(|_, tx| {
        tx.focus(BACK, false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    settle(&mut rt);
    assert_eq!(panel_open(&rt).as_deref(), Some(nested), "Down goes to the row under it, not to the next launch");
    assert_eq!(crumb(&rt).as_deref(), Some("Explore the router"));
    assert!(position(&rt).starts_with("2 of 3"), "{}", position(&rt));
    assert!(!reports(&rt), "it reports to its parent");
    key(&mut rt, Key::Down);
    settle(&mut rt);
    assert_eq!(panel_open(&rt).as_deref(), Some(SECOND));
}

/// The phone's detail says whose subagent it is in its top line.
#[test]
fn the_phone_detail_names_the_parent_too() {
    let mut rt = crate::subagent_panel_tests::working_first_at((390.0, 844.0));
    let nested = "termul-subagent:child-nested";
    step(&mut rt, dispatch(nested, "Read the tests", json!({ "parent": FIRST }), 31));
    rt.update_if(|s, _| {
        s.session.chat.reader.open_subagent("chat-1", nested, &[FIRST.to_owned(), nested.to_owned()]);
        true
    });
    settle(&mut rt);
    let texts = crate::subagent_panel_tests::texts(&rt);
    assert!(texts.iter().any(|t| t == "Subagent of Explore the router · 2 of 2"), "{texts:?}");
}

#[test]
fn the_breadcrumb_is_whole_while_there_is_room() {
    let mut rt = working_first();
    let parent = "Explore the router";
    step(&mut rt, dispatch("termul-subagent:child-nested", "Read the tests", json!({ "parent": FIRST }), 31));
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").title = Some("Clean up the composer toolbar".into());
        true
    });
    open_first(&mut rt);
    rt.update_if(|_, tx| {
        tx.focus(BACK, false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    settle(&mut rt);
    let (chat, from) = (live(&rt, "subagent-crumb-chat").expect("the chat"), live(&rt, "subagent-crumb-parent").expect("the parent"));
    assert_eq!(from.text.as_deref(), Some(parent));
    assert!(!chat.text_cut && !from.text_cut, "{:?} {:?}", chat.rect, from.rect);
}

/// The phone's sheet.
#[test]
fn stop_and_back_to_chat_are_large_enough_for_a_finger() {
    for touch in [false, true] {
        let mut rt = crate::subagent_panel_tests::working_first_at((390.0, 844.0));
        rt.update_if(|s, _| {
            s.session.chat.reader.open_subagent("chat-1", FIRST, &[FIRST.to_owned()]);
            true
        });
        // Last, because a press of the test's mouse ends touch mode.
        rt.set_touch_controls(touch);
        settle(&mut rt);
        for key in ["subagent-stop-chat-1", "subagent-back-to-chat-chat-1"] {
            let height = live(&rt, key).expect(key).rect[3];
            assert_eq!(height >= 44.0, touch, "{key}: {height}");
        }
    }
}
