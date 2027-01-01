//! The chat's agents tray, wired (`AgentsTray.tsx`, `AgentsSheet.tsx`): it replaces the status
//! rail, so a chat shows no rail and no inline subagent cards; the strip above the composer toggles
//! its rows; a row opens the subagent's panel or scrolls to the command's card; the live region;
//! a tray that emptied or a chat that is hidden collapses it; and the phone's sheet and Stop.

use rune::Runtime;
use serde_json::json;
use ui::chat::subagents::FixedClock;

use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, tap, tap_settled};

const CHAT: &str = "chat-1";

fn element(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// Gives `rt`'s chat a user turn that launched subagent `a` (running) and `b` (failed), and a
/// background command left running.
pub(crate) fn launch_agents(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let user = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "go" }], "streaming": false, "timestamp": 1000.0, "seq": 1.0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(user).expect("message"));
        let record = |id: &str, activity: &str, end: serde_json::Value| {
            json!({ "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd", "activity": activity, "end": end,
                "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false } })
        };
        for (n, (id, activity, end)) in [("a", "running", json!(null)), ("b", "idle", json!({ "reason": "failed" }))].into_iter().enumerate() {
            let tool = json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "seq": 2.0 + n as f64, "timestamp": 2000.0 + n as f64, "subagent": record(id, activity, end) });
            s.session.chat.acp.tool_calls.entry(CHAT.into()).or_default().push(serde_json::from_value(tool).expect("tool"));
        }
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.active_turn = true;
        session.background_commands = Some(json!({ "agentId": "agent-1", "revision": 1, "commands": [
            { "toolCallId": "tc-1", "title": "Dev server", "command": "bun dev", "startedAtMs": 0, "state": "running" },
        ] }));
        true
    });
    // The launcher's morph into the chat runs for a few frames more.
    for _ in 0..3 {
        settle(rt);
    }
}

pub(crate) fn busy_chat() -> Runtime<State> {
    let mut rt = claude_chat();
    launch_agents(&mut rt);
    rt
}

const TOGGLE: &str = "agents-tray-chat-1-toggle";

#[test]
fn the_tray_sits_above_the_composer_and_the_status_rail_is_gone() {
    let rt = busy_chat();
    let strip = element(&rt, TOGGLE).expect("the tray's strip");
    assert_eq!(strip.label.as_deref(), Some("1 agent working · 1 failed · 1 command running"), "agents and commands in one summary");
    assert_eq!(strip.rect[3], 32.0);
    let composer = element(&rt, "composer-chat-chat-1-tray").expect("the composer");
    let gap = composer.rect[1] - (strip.rect[1] + strip.rect[3]);
    assert!((gap - 6.0).abs() < 1.0, "the strip is 6 points over the composer: {:?} {:?}", strip.rect, composer.rect);
    assert_eq!(strip.rect[2], composer.rect[2], "as wide as the composer");
    for gone in ["chat-status-rail-chat-1", "chat-subagents-chat-1-segment", "chat-background-chat-1-segment", "chat-changes-chat-1-segment"] {
        assert!(element(&rt, gone).is_none(), "{gone} is gone");
    }
    assert!(!texts(&rt).iter().any(|t| t == "1 subagent" || t == "2 subagents"), "no inline subagent group");
    let live = element(&rt, "agents-tray-chat-1-live").expect("the live region");
    assert_eq!(live.label.as_deref(), Some("Subagents: 1 working, 1 failed. 1 command running in the background"));
}

#[test]
fn the_strip_opens_the_rows_and_a_row_opens_its_panel_or_shows_its_card() {
    let mut rt = busy_chat();
    assert!(!present(&rt, "subagent-row-a"), "collapsed: no rows");
    tap(&mut rt, TOGGLE);
    settle(&mut rt);
    assert!(rt.state.session.chat.reader.is_tray_open(CHAT));
    assert!(present(&rt, "subagent-row-a") && present(&rt, "subagent-row-b") && present(&rt, "agents-tray-command-tc-1"));
    tap(&mut rt, "agents-tray-command-tc-1");
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "a command row collapses the tray as the scroll starts");
    settle(&mut rt);
    tap(&mut rt, TOGGLE);
    settle(&mut rt);
    tap(&mut rt, "subagent-row-a");
    assert_eq!(rt.state.session.chat.reader.subagent_panel(CHAT), Some("a"), "a subagent row opens its panel");
    assert!(rt.state.session.chat.reader.is_tray_open(CHAT), "and leaves the tray open under it, so Back returns to the row");
}

#[test]
fn a_command_row_opens_scrolls_to_and_rings_its_card_until_the_ring_ends() {
    let clock = FixedClock::at(1_000_000.0);
    let mut rt = busy_chat();
    rt.update_if(|s, _| {
        let card = json!({ "toolCallId": "tc-1", "kind": "execute", "title": "Dev server", "status": "in_progress", "seq": 5.0, "timestamp": 5000.0, "rawInput": { "command": "bun dev" } });
        s.session.chat.acp.tool_calls.entry(CHAT.into()).or_default().push(serde_json::from_value(card).expect("tool"));
        true
    });
    settle(&mut rt);
    assert!(element(&rt, "tool-tc-1-ring-1").is_none(), "no ring before a reveal");
    tap(&mut rt, TOGGLE);
    settle(&mut rt);
    tap(&mut rt, "agents-tray-command-tc-1");
    settle(&mut rt);
    assert!(rt.state.session.chat.reader.is_tool_open("tool-tc-1"), "the card opens");
    let ring = element(&rt, "tool-tc-1-ring-1").expect("the card wears the reveal ring");
    let card = element(&rt, "tool-tc-1").expect("the card");
    assert_eq!(ring.rect, card.rect, "over the card's bounds");
    // The poll wakes for the end of the ring and takes it away.
    let now = rt.state.now;
    clock.pass(1_749.0);
    let (_, wake) = rt.state.subagent_clock_tick(now, true);
    assert!(wake.is_some_and(|at| at < now + 0.01), "a wake for the end of the ring: {wake:?}");
    settle(&mut rt);
    assert!(element(&rt, "tool-tc-1-ring-1").is_some(), "it lasts until then");
    clock.pass(1.0);
    assert!(rt.state.subagent_clock_tick(now, true).0, "that wake changes the view");
    assert!(!rt.state.subagent_clock_tick(now, true).0, "once: an ended ring repaints nothing more");
    settle(&mut rt);
    assert!(element(&rt, "tool-tc-1-ring-1").is_none(), "the ring leaves when it ends");
}

#[test]
fn a_reveal_opens_the_folded_turn_and_work_run_around_the_card() {
    let _clock = FixedClock::at(1_000_000.0);
    let mut rt = busy_chat();
    rt.update_if(|s, _| {
        let card = json!({ "toolCallId": "tc-1", "kind": "execute", "title": "Dev server", "status": "completed", "seq": 5.0, "timestamp": 5000.0, "rawInput": { "command": "bun dev" } });
        s.session.chat.acp.tool_calls.entry(CHAT.into()).or_default().push(serde_json::from_value(card).expect("tool"));
        // The turn ended with a reply: its activity folds.
        let reply = json!({ "id": "r-1", "role": "agent", "blocks": [{ "type": "text", "text": "Done." }], "streaming": false, "timestamp": 6000.0, "seq": 6.0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(reply).expect("message"));
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = false;
        true
    });
    for _ in 0..3 {
        settle(&mut rt);
    }
    assert!(element(&rt, "tool-tc-1").is_none(), "the folded turn draws no card");
    tap(&mut rt, TOGGLE);
    settle(&mut rt);
    tap(&mut rt, "agents-tray-command-tc-1");
    for _ in 0..3 {
        settle(&mut rt);
    }
    assert!(element(&rt, "tool-tc-1").is_some(), "the turn and the run opened around the card");
    assert!(element(&rt, "tool-tc-1-ring-1").is_some(), "and it wears the ring");
}

#[test]
fn a_new_turn_without_subagents_empties_the_tray_and_it_does_not_reopen_when_they_come_back() {
    let mut rt = busy_chat();
    tap(&mut rt, TOGGLE);
    assert!(rt.state.session.chat.reader.is_tray_open(CHAT));
    rt.update_if(|s, _| {
        let user = json!({ "id": "u-2", "role": "user", "blocks": [{ "type": "text", "text": "next" }], "streaming": false, "timestamp": 9000.0, "seq": 9.0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(user).expect("message"));
        // The host drops the ended commands when the next prompt starts.
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").background_commands = None;
        true
    });
    settle(&mut rt);
    assert!(element(&rt, TOGGLE).is_none(), "the tray leaves");
    // The app's poll (`subagent_clock_tick`) settles the stale open state.
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "its rows do not open again when subagents come back");
}

#[test]
fn a_hidden_chat_collapses_its_tray_and_it_stays_collapsed_when_the_chat_shows_again() {
    let mut rt = busy_chat();
    tap(&mut rt, TOGGLE);
    assert!(rt.state.session.chat.reader.is_tray_open(CHAT));
    rt.state.session.chat.subagent_stop_ask = Some(ui::chat::agents_tray::StopAsk { session: CHAT.into(), subagent_id: "sub-a".into() });
    // Another page replaces the chat without a close gesture.
    rt.update_if(|s, _| {
        s.open_snapshots();
        true
    });
    settle(&mut rt);
    assert!(rt.state.drawn_chats().is_empty(), "Snapshots draws no chat");
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "the hidden chat's tray collapses");
    assert_eq!(rt.state.session.chat.subagent_stop_ask, None, "and its Stop confirm goes");
    rt.update_if(|s, _| {
        s.route = crate::Route::Workspace;
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.drawn_chats(), [CHAT], "the chat shows again");
    assert!(!present(&rt, "subagent-row-a"), "its tray does not reopen");
}

#[test]
fn settings_over_the_chat_collapses_its_tray() {
    let mut rt = busy_chat();
    tap(&mut rt, TOGGLE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "Settings covers the chat, so its tray collapses");
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, "subagent-row-a"), "and it does not reopen with Settings closed");
}

#[test]
fn the_transcript_draws_no_inline_subagent_cards() {
    let mut rt = busy_chat();
    rt.update_if(|s, _| {
        let reply = json!({ "id": "r-1", "role": "agent", "blocks": [{ "type": "text", "text": "Started two agents." }], "streaming": false, "timestamp": 3000.0, "seq": 9.0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(reply).expect("message"));
        s.session.chat.loaded.insert(CHAT.into());
        true
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t.contains("Started two agents")), "the reply shows");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("subagent-group-") || k.starts_with("turn-subagents-"))), "no group in the transcript");
    assert!(!present(&rt, "subagent-row-a"), "and no row in it while the tray is collapsed");
}

// The phone.

pub(crate) fn phone_chat(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        if s.session.host.is_none() {
            s.session.host = Some(crate::host::Host::quiet());
        }
        s.install_new_chat(CHAT, "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        true
    });
    rt.frame(0.05);
    rt.update_if(|s, _| {
        let user = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "go" }], "streaming": false, "timestamp": 1000.0, "seq": 1.0 });
        s.session.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(user).expect("message"));
        let record = json!({ "id": "sub-a", "title": "Task a", "background": false, "source": "acp-rfd", "activity": "running",
            "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false } });
        let tool = json!({ "toolCallId": "a", "title": "Task", "status": "in_progress", "seq": 2.0, "timestamp": 2000.0, "subagent": record });
        s.session.chat.acp.tool_calls.entry(CHAT.into()).or_default().push(serde_json::from_value(tool).expect("tool"));
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = true;
        true
    });
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt
}

#[test]
fn on_the_phone_the_strip_opens_the_sheet_and_stop_asks_before_it_stops() {
    let mut rt = phone_chat((390.0, 844.0));
    assert!(element(&rt, TOGGLE).is_some(), "the phone shows the strip too");
    tap_settled(&mut rt, TOGGLE);
    assert_eq!(rt.state.session.chat.agents_sheet.as_deref(), Some(CHAT));
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "the phone's strip never expands the rows");
    let row = element(&rt, "agents-sheet-row-a").expect("the sheet lists the subagent");
    assert_eq!(row.label.as_deref(), Some("Task a, Working"), "a screen reader hears the state the mark draws");
    let title = element(&rt, "title").expect("the sheet's title");
    assert_eq!(title.text.as_deref(), Some("1 working"));
    assert!((title.rect[0] + title.rect[2] / 2.0 - 195.0).abs() < 1.0, "a root sheet's title is centred in its header: {:?}", title.rect);
    let stop = element(&rt, "agents-sheet-stop-a").expect("a running row's Stop");
    assert_eq!((stop.rect[2], stop.rect[3]), (44.0, 44.0), "a 44-point target around the 36-point ring");
    tap_settled(&mut rt, "agents-sheet-stop-a");
    assert_eq!(rt.state.session.chat.subagent_stop_ask, Some(ui::chat::agents_tray::StopAsk { session: CHAT.into(), subagent_id: "sub-a".into() }));
    assert!(texts(&rt).iter().any(|t| t == "Stop agent?") && texts(&rt).iter().any(|t| t == "Its work so far is kept."));
    tap_settled(&mut rt, "cancel");
    assert_eq!(rt.state.session.chat.subagent_stop_ask, None);
    tap(&mut rt, "agents-sheet-row-a");
    assert_eq!(rt.state.session.chat.reader.subagent_panel(CHAT), Some("a"), "a row opens the subagent");
    assert!(!rt.state.overlays.is_open(ui::chat::agents_tray_sheet::KEY), "and closes the sheet");
}

#[test]
fn a_stop_confirm_for_a_subagent_that_settled_goes_away() {
    let mut rt = phone_chat((390.0, 844.0));
    tap_settled(&mut rt, TOGGLE);
    tap_settled(&mut rt, "agents-sheet-stop-a");
    assert!(rt.state.session.chat.subagent_stop_ask.is_some());
    rt.update_if(|s, _| {
        let tools = s.session.chat.acp.tool_calls.get_mut(CHAT).unwrap();
        tools[0].insert("subagent".into(), json!({ "id": "sub-a", "title": "Task a", "background": false, "source": "acp-rfd", "activity": "idle", "end": { "reason": "completed" },
            "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false } }));
        true
    });
    settle(&mut rt);
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert_eq!(rt.state.session.chat.subagent_stop_ask, None, "no Stop for a finished subagent");
}

#[test]
fn escape_with_focus_in_the_open_tray_collapses_it_and_focuses_its_strip() {
    let mut rt = busy_chat();
    tap(&mut rt, TOGGLE);
    settle(&mut rt);
    assert!(rt.state.session.chat.reader.is_tray_open(CHAT));
    rt.update_if(|_, tx| {
        tx.focus("subagent-row-a".to_owned(), true);
        true
    });
    settle(&mut rt);
    rt.update_if(|s, tx| crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() }, tx));
    settle(&mut rt);
    assert!(!rt.state.session.chat.reader.is_tray_open(CHAT), "Escape collapses it");
    assert_eq!(rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).as_deref(), Some(TOGGLE), "and returns focus to the strip");
    let handled = rt.update_if(|s, tx| crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() }, tx));
    assert!(!handled, "with the tray closed Escape passes on");
}
