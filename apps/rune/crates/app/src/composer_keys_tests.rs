use client::ws::Command;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::view::QueueAct;

use crate::State;
use crate::composer::Host;

const FIELD: &str = "composer-chat-chat-1-field";
const HINT: &str = "composer-chat-chat-1-history";

fn host() -> Host {
    Host::Chat("chat-1".into())
}

fn calls(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

/// A chat tab showing chat-1, at `size` (a phone below 768 points).
fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        // The field stays disabled until a host is set. A quiet host starts no socket thread.
        if s.session.host.is_none() {
            s.session.host = Some(crate::host::Host::quiet());
        }
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

fn desktop() -> Runtime<State> {
    chat_at((1280.0, 800.0))
}

fn message(id: &str, role: &str, text: &str) -> model::acp::types::ChatMessage {
    serde_json::from_value(json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 0 }))
        .expect("a message")
}

/// The chat's transcript: two prompts and a reply.
fn with_history(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let messages = vec![message("1", "user", "first"), message("2", "agent", "reply"), message("3", "user", "second")];
        s.session.chat.acp.messages.insert("chat-1".into(), messages);
        true
    });
    rt.frame(0.06);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.1);
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    rt.frame(0.1);
}

fn field_focused(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key) && e.focused)
}

/// Focus the field without a click, so the caret stays where the text left it.
fn focus_field(rt: &mut Runtime<State>, key: &str) {
    if field_focused(rt, key) {
        return;
    }
    let key = key.to_owned();
    rt.update_if(move |_, tx| {
        tx.focus(key.clone(), true);
        true
    });
    rt.frame(0.02);
}

fn history_hits(rt: &Runtime<State>, host: &Host) -> u32 {
    rt.state.draft(host).map(|d| d.history_hits).unwrap_or(0)
}

/// ArrowUp or ArrowDown through the focused field's live key path.
fn recall(rt: &mut Runtime<State>, key: Key) -> bool {
    focus_field(rt, FIELD);
    let before = history_hits(rt, &host());
    press(rt, key);
    history_hits(rt, &host()) != before
}

fn caret_at(rt: &Runtime<State>) -> usize {
    rt.state.draft(&host()).map(|d| d.edit.range().1).unwrap_or(0)
}

fn draft(rt: &Runtime<State>) -> String {
    rt.state.draft(&host()).map(|d| d.edit.text.clone()).unwrap_or_default()
}

fn send(rt: &mut Runtime<State>, text: &str) {
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit.insert(text);
        s.composer_send(&host());
        true
    });
    rt.frame(0.07);
}

#[test]
fn escape_in_the_field_stops_a_running_turn() {
    let mut rt = desktop();
    send(&mut rt, "first");
    assert!(rt.state.chat_busy("chat-1"), "the send runs a turn");
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    let cancels = calls(&rt.state, WsRequestType::CancelPrompt);
    assert_eq!(cancels.len(), 1, "Escape stops the turn as Stop does");
    assert_eq!(cancels[0]["sessionId"], "chat-1");
}

#[test]
fn escape_in_an_idle_chat_or_an_open_menu_stops_nothing() {
    let mut rt = desktop();
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    assert!(calls(&rt.state, WsRequestType::CancelPrompt).is_empty(), "no turn runs");

    send(&mut rt, "first");
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "@");
    assert!(rt.state.menu_view(&host()).is_some(), "the mention menu is open");
    press(&mut rt, Key::Escape);
    assert!(calls(&rt.state, WsRequestType::CancelPrompt).is_empty(), "the menu takes the first Escape");
    assert!(rt.state.menu_view(&host()).is_none());
    press(&mut rt, Key::Escape);
    assert_eq!(calls(&rt.state, WsRequestType::CancelPrompt).len(), 1, "the next one stops the turn");
}

#[test]
fn arrows_recall_earlier_prompts_and_give_back_the_draft() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "dr");
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second", "the newest prompt first");
    assert_eq!(rt.state.history_position(&host()), Some((1, 2)));
    assert!(crate::tests::present(&rt, HINT), "History 1/2 shows");
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "first");
    assert_eq!(rt.state.history_position(&host()), Some((2, 2)));
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "first", "the oldest stays");
    assert!(recall(&mut rt, Key::Down));
    assert_eq!(draft(&rt), "second");
    assert!(recall(&mut rt, Key::Down));
    assert_eq!(draft(&rt), "dr", "past the newest the unsent draft comes back");
    assert_eq!(rt.state.history_position(&host()), None);
    assert!(!crate::tests::present(&rt, HINT));
}

#[test]
fn an_edit_to_a_recalled_prompt_ends_the_browse() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second");
    typed(&mut rt, "!");
    assert_eq!(draft(&rt), "second!");
    assert_eq!(rt.state.history_position(&host()), None, "the edited text is the new draft");
    assert!(!recall(&mut rt, Key::Down), "ArrowDown no longer walks");
    assert_eq!(draft(&rt), "second!");
}

#[test]
fn a_send_or_a_queue_edit_ends_the_browse_for_good() {
    let mut rt = desktop();
    send(&mut rt, "running");
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "dr");
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second");
    rt.update_if(|s, _| {
        s.composer_send(&host());
        true
    });
    let rows = rt.state.queue_rows(&host());
    assert_eq!(rows.len(), 1, "the recalled prompt queues behind the running turn");
    let mut tx = rune::Tx::default();
    rt.state.composer_queue(&host(), QueueAct::Edit(rows[0].id.clone()), &mut tx);
    assert_eq!(draft(&rt), "second", "Edit takes it back");
    assert_eq!(rt.state.history_position(&host()), None, "the sent browse does not come back");
    assert!(!recall(&mut rt, Key::Down), "so ArrowDown does not swap it for the old draft");
    assert_eq!(draft(&rt), "second");
}

#[test]
fn a_menu_pick_on_a_recalled_prompt_ends_the_browse() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.insert("chat-1".into(), vec![message("1", "user", "see @")]);
        true
    });
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(rt.state.history_position(&host()), Some((1, 1)));
    let chat = ui::composer::menu::Item {
        label: "Other".into(),
        description: None,
        row: ui::composer::menu::Row::Chat(ui::composer::menu::ChatRef { title: "Other".into(), session_id: "chat-2".into(), agent: None, age: "now".into() }),
    };
    let mut tx = rune::Tx::default();
    rt.state.composer_pick(&host(), &chat, &mut tx);
    assert_eq!(rt.state.history_position(&host()), None);
    assert!(rt.state.draft(&host()).is_some_and(|d| d.history.nav.index.is_none()), "nothing for an undo to revive");
}

#[test]
fn a_prompt_that_lands_mid_browse_does_not_shift_it() {
    let mut rt = desktop();
    with_history(&mut rt);
    assert!(recall(&mut rt, Key::Up));
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message("4", "user", "third"));
        true
    });
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "first", "the next older one, not the same again");
    assert_eq!(rt.state.history_position(&host()), Some((2, 2)));
    assert!(recall(&mut rt, Key::Down) && recall(&mut rt, Key::Down));
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "third", "a new browse has it");
}

#[test]
fn two_arrows_in_one_frame_read_the_recalled_prompts_own_lines() {
    let mut rt = desktop();
    let long = wrapped_prompt();
    rt.update_if(|s, _| {
        let messages = vec![message("1", "user", "first"), message("2", "user", &long)];
        s.session.chat.acp.messages.insert("chat-1".into(), messages);
        true
    });
    rt.frame(1.0);
    focus_field(&mut rt, FIELD);
    for _ in 0..2 {
        rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
    }
    rt.frame(0.1);
    assert_eq!(rt.state.history_position(&host()), Some((1, 2)), "the second Up goes up a line of the long prompt");
    assert!(caret_at(&rt) < draft(&rt).len(), "and it did move the caret");
}

#[test]
fn undoing_a_note_pill_does_not_revive_the_browse() {
    let mut rt = desktop();
    with_history(&mut rt);
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second");
    rt.update_if(|s, tx| {
        s.session.chat.notes.by_chat.insert(
            "chat-1".into(),
            vec![model::notes::ThreadNote { id: "n1".into(), comment: "Remember this".into(), ..Default::default() }],
        );
        s.mention_note("chat-1", "n1", tx);
        true
    });
    assert_ne!(draft(&rt), "second", "the note pill is in the field");
    rt.update_if(|s, _| {
        let mods = Mods { cmd: true, ..Mods::default() };
        s.draft_mut(&host()).edit.key(&KeyEvent { key: Key::Command('z'), mods }, None);
        // The field reports the undo as a change, as a keystroke does.
        s.composer_changed(&host());
        true
    });
    assert_eq!(draft(&rt), "second", "undo puts the recalled prompt back");
    assert_eq!(rt.state.history_position(&host()), None, "the browse stays ended");
    assert!(!recall(&mut rt, Key::Down), "ArrowDown does not walk the old browse");
    assert_eq!(draft(&rt), "second");
}

#[test]
fn undoing_a_selection_pill_does_not_revive_the_browse() {
    let mut rt = desktop();
    with_history(&mut rt);
    assert!(recall(&mut rt, Key::Up));
    rt.update_if(|s, tx| {
        s.session.chat.selection.held = Some(crate::chat_selection::Held {
            session: "chat-1".into(),
            context: ui::composer::Context { text: "selected line".into(), language: None },
            source: None,
            dragging: false,
            cleared: false,
        });
        s.session.chat.selection.laid_out.replace(Some("chat-1".into()));
        assert!(s.add_selection_context(tx), "the selection becomes a pill");
        true
    });
    rt.update_if(|s, _| {
        let mods = Mods { cmd: true, ..Mods::default() };
        s.draft_mut(&host()).edit.key(&KeyEvent { key: Key::Command('z'), mods }, None);
        s.composer_changed(&host());
        true
    });
    assert_eq!(draft(&rt), "second", "undo puts the recalled prompt back");
    assert_eq!(rt.state.history_position(&host()), None, "the browse stays ended");
}

#[test]
fn arrow_up_off_the_first_line_moves_the_caret_instead() {
    let mut rt = desktop();
    with_history(&mut rt);
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit.insert("one\ntwo");
        true
    });
    assert!(!recall(&mut rt, Key::Up), "the caret is on the second line");
    assert!(!recall(&mut rt, Key::Down), "no browse runs");
    assert_eq!(draft(&rt), "one\ntwo");
}

/// Long enough to wrap in the desktop composer, which is wide.
fn wrapped_prompt() -> String {
    "alpha bravo charlie delta echo foxtrot ".repeat(40)
}

#[test]
fn arrow_up_on_a_wrapped_line_with_a_pill_moves_by_the_visual_line_first() {
    let mut rt = desktop();
    with_history(&mut rt);
    rt.update_if(|s, tx| {
        s.draft_mut(&host()).edit.insert(&wrapped_prompt());
        let note = model::notes::ThreadNote { id: "n1".into(), comment: "Remember this".into(), ..Default::default() };
        s.session.chat.notes.by_chat.insert("chat-1".into(), vec![note]);
        s.mention_note("chat-1", "n1", tx);
        true
    });
    rt.frame(1.0);
    let (text, end) = (draft(&rt), caret_at(&rt));
    assert!(!recall(&mut rt, Key::Up), "the caret is on the last line, not the first");
    assert_eq!(draft(&rt), text);
    assert!(caret_at(&rt) < end, "it goes up a line");
}

#[test]
fn arrow_up_in_a_link_longer_than_the_line_moves_by_the_visual_line_first() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    let link = "https://example.com/".to_owned() + &"ordersofthisweek".repeat(60);
    typed(&mut rt, &link);
    let (line, lines) = rt.input_visual_line(FIELD).expect("the field is laid out");
    assert!(lines > 1 && line + 1 == lines, "the link breaks, and the caret is on its last line");
    let end = caret_at(&rt);
    assert!(!recall(&mut rt, Key::Up), "ArrowUp moves up a visual line");
    assert_eq!(draft(&rt), link, "history stays put");
    assert!(caret_at(&rt) < end, "the caret left the last visual line");
}

#[test]
fn arrow_up_on_a_soft_wrapped_line_moves_by_the_visual_line_first() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    let long = wrapped_prompt();
    typed(&mut rt, &long);
    let (line, lines) = rt.input_visual_line(FIELD).expect("the field is laid out");
    assert!(lines > 1 && line + 1 == lines, "the prompt wraps, and the caret is on its last line");
    let end = caret_at(&rt);
    assert!(!recall(&mut rt, Key::Up), "ArrowUp moves up a visual line");
    assert_eq!(draft(&rt), long, "history stays put");
    assert_eq!(rt.state.history_position(&host()), None);
    assert!(caret_at(&rt) < end, "the caret left the last visual line");
    let mut recalled = false;
    for _ in 0..48 {
        if recall(&mut rt, Key::Up) {
            recalled = true;
            break;
        }
    }
    assert!(recalled, "ArrowUp on the first visual line recalls");
    assert_eq!(draft(&rt), "second");
    assert_eq!(rt.state.history_position(&host()), Some((1, 2)));
}

#[test]
fn arrow_down_on_a_soft_wrapped_line_moves_by_the_visual_line_first() {
    let mut rt = desktop();
    let long = wrapped_prompt();
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.insert("chat-1".into(), vec![message("1", "user", &long)]);
        true
    });
    rt.frame(0.06);
    crate::tests::tap(&mut rt, FIELD);
    assert!(recall(&mut rt, Key::Up), "ArrowUp on the empty field recalls the long prompt");
    assert_eq!(draft(&rt), long);
    assert_eq!(rt.state.history_position(&host()), Some((1, 1)));
    assert!(!recall(&mut rt, Key::Up), "ArrowUp moves up a visual line inside the prompt");
    assert_eq!(draft(&rt), long);
    let at = caret_at(&rt);
    assert!(!recall(&mut rt, Key::Down), "ArrowDown moves down a visual line");
    assert_eq!(draft(&rt), long);
    assert!(caret_at(&rt) > at, "the caret moved down");
    assert_eq!(rt.state.history_position(&host()), Some((1, 1)));
    assert!(recall(&mut rt, Key::Down), "ArrowDown on the last visual line restores the draft");
    assert_eq!(draft(&rt), "");
    assert_eq!(rt.state.history_position(&host()), None);
}

#[test]
fn the_phone_neither_recalls_nor_sends_on_return() {
    let mut rt = chat_at((390.0, 844.0));
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "", "no prompt recall on the phone");
    typed(&mut rt, "a");
    press(&mut rt, Key::Enter);
    typed(&mut rt, "b");
    assert_eq!(draft(&rt), "a\nb", "Return adds a new line");
    assert!(calls(&rt.state, WsRequestType::SendPrompt).is_empty(), "only Send sends");
    crate::tests::tap(&mut rt, "composer-chat-chat-1-send");
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), 1);
}

#[test]
fn return_still_sends_on_the_desktop() {
    let mut rt = desktop();
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "a");
    press(&mut rt, Key::Enter);
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), 1);
}

fn queue_ids(s: &State) -> Vec<String> {
    s.queue_rows(&host()).into_iter().map(|r| r.summary).collect()
}

/// A running turn with "second" and "third" queued behind it.
fn queued() -> Runtime<State> {
    let mut rt = desktop();
    for text in ["first", "second", "third"] {
        send(&mut rt, text);
    }
    assert_eq!(queue_ids(&rt.state), ["second", "third"]);
    rt
}

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element keyed {key}")).opacity
}

/// Issue 3335: an agent that steers mid-turn shows Steer without a hover; Edit and Remove, and
/// Steer on an agent it would stop, still wait for one.
#[test]
fn steer_shows_at_rest_when_the_agent_joins_the_running_turn() {
    let steer = "composer-chat-chat-1-queue-steer-0";
    let remove = "composer-chat-chat-1-queue-remove-0";
    let mut rt = queued();
    rt.pointer_move(1.0, 1.0);
    rt.settle_all();
    assert_eq!((opacity(&rt, steer), opacity(&rt, remove)), (0.0, 0.0), "a Steer that stops the turn waits for a hover");

    rt.update_if(|s, _| {
        let agent = s.session.chat.acp.sessions["chat-1"].agent_id.clone();
        s.session.chat.acp.agents.insert(agent.clone(), json!({ "id": agent, "capabilities": { "_meta": { "steering": { "supported": true } } } }));
        true
    });
    rt.frame(0.2);
    rt.settle_all();
    assert!(rt.state.session.chat.acp.session_can_steer("chat-1"));
    assert_eq!((opacity(&rt, steer), opacity(&rt, remove)), (1.0, 0.0));

    let (x, y) = rt.find(steer).expect("Steer");
    rt.pointer_move(x, y);
    rt.frame(0.25);
    rt.settle_all();
    assert_eq!((opacity(&rt, steer), opacity(&rt, remove)), (1.0, 1.0), "the row's hover shows the rest");
}

/// The handle waits with Edit and Remove: for the row's hover, or for keyboard focus.
#[test]
fn a_queue_handle_shows_on_the_rows_hover_or_its_own_focus() {
    let mut rt = queued();
    let grip = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with("composer-chat-chat-1-queue-grip-")).expect("a handle");
    rt.pointer_move(1.0, 1.0);
    rt.settle_all();
    assert_eq!(opacity(&rt, &grip), 0.0);

    let (x, y) = rt.find("composer-chat-chat-1-queue-steer-0").expect("the row");
    rt.pointer_move(x, y);
    rt.frame(0.25);
    rt.settle_all();
    assert_eq!(opacity(&rt, &grip), 1.0);

    rt.pointer_move(1.0, 1.0);
    let to = grip.clone();
    rt.update_if(|_, tx| {
        tx.focus(to, true);
        true
    });
    rt.frame(0.25);
    rt.settle_all();
    assert_eq!(opacity(&rt, &grip), 1.0, "keyboard focus shows it too");
}

#[test]
fn a_queue_move_reorders_the_prompts_and_ignores_no_ops() {
    let mut rt = queued();
    let rows = rt.state.queue_rows(&host());
    let mut tx = rune::Tx::default();
    rt.state.composer_queue(&host(), QueueAct::Move(rows[1].id.clone(), 0), &mut tx);
    assert_eq!(queue_ids(&rt.state), ["third", "second"]);
    rt.state.composer_queue(&host(), QueueAct::Move(rows[1].id.clone(), 0), &mut tx);
    rt.state.composer_queue(&host(), QueueAct::Move(rows[1].id.clone(), 7), &mut tx);
    assert_eq!(queue_ids(&rt.state), ["third", "second"], "its own place or past the end does nothing");
}

#[test]
fn the_handle_moves_a_prompt_by_arrow_keys_and_by_drag() {
    let mut rt = queued();
    rt.frame(0.2);
    let rows = rt.state.queue_rows(&host());
    let grip = |id: &str| format!("composer-chat-chat-1-queue-grip-{id}");
    assert!(crate::tests::present(&rt, &grip(&rows[0].id)), "two or more prompts have handles");
    crate::tests::tap(&mut rt, &grip(&rows[1].id));
    press(&mut rt, Key::Up);
    assert_eq!(queue_ids(&rt.state), ["third", "second"], "ArrowUp moves it up a place");
    press(&mut rt, Key::Up);
    assert_eq!(queue_ids(&rt.state), ["third", "second"], "the first stays first");

    let (x, y) = rt.find(&grip(&rows[1].id)).expect("the moved row's handle");
    rt.pointer_down(x, y);
    rt.frame(0.25);
    rt.pointer_move(x, y + 31.0);
    rt.frame(0.27);
    rt.pointer_up(x, y + 31.0);
    rt.frame(0.3);
    assert_eq!(queue_ids(&rt.state), ["second", "third"], "a drag a row down moves it back");
}



#[test]
fn escape_stops_the_agents_own_work_outside_a_turn() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.agent_working = Some(true);
        session.active_turn = false;
        session.open_turn_id = None;
        true
    });
    rt.frame(0.1);
    assert!(rt.state.chat_busy("chat-1"), "an agent working on its own is busy (`sessionTurnBusy`)");
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    let cancels = calls(&rt.state, WsRequestType::CancelPrompt);
    assert_eq!(cancels.len(), 1, "Escape stops the agent's own work, as Stop does");
}

#[test]
fn a_chat_switch_ends_the_browse_and_keeps_the_recalled_text() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "dr");
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second");
    let tab = |s: &State| {
        let leaf = model::workspace::leaves(s.session.workspace.root()).into_iter().next().expect("a pane");
        (leaf.id.clone(), leaf.active_tab_id.clone().expect("a tab"))
    };
    let (pane, chat_tab) = tab(&rt.state);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-2", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        s.end_unseen_history();
        true
    });
    rt.frame(0.2);
    assert_ne!(tab(&rt.state).1, chat_tab, "chat-2 shows");
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::SetActiveTab(pane.clone(), chat_tab.clone()));
        s.end_unseen_history();
        true
    });
    rt.frame(0.3);
    assert!(rt.state.viewing().contains("chat-1"), "back on chat-1");
    assert_eq!(draft(&rt), "second", "the recalled prompt stays as an ordinary draft");
    assert_eq!(rt.state.history_position(&host()), None, "the browse ended");
    assert!(!crate::tests::present(&rt, HINT), "no History hint");
    assert!(!recall(&mut rt, Key::Down), "ArrowDown no longer walks back to the old draft");
    assert_eq!(draft(&rt), "second");
}

#[test]
fn switching_quick_chats_ends_the_hidden_quick_chats_browse() {
    let mut rt = desktop();
    let a = Host::Chat("quick-a".into());
    let field = "composer-chat-quick-a-field";
    let hint = "composer-chat-quick-a-history";
    let show = |rt: &mut Runtime<State>, id: &str, t: f64| {
        let id = id.to_string();
        rt.update_if(move |s, _| {
            if !s.session.chat.acp.sessions.contains_key(&id) {
                s.install_new_chat(&id, "agent-1");
            }
            s.new_chat.quick = Some(crate::new_chat::QuickView::Chat(id.clone()));
            true
        });
        rt.frame(t);
        // The tick's pass, after the view drew the shown quick chat.
        rt.update_if(|s, _| {
            s.end_unseen_history();
            true
        });
        rt.frame(t + 0.01);
    };
    show(&mut rt, "quick-a", 0.1);
    rt.update_if(|s, _| {
        let messages = vec![message("1", "user", "first"), message("2", "agent", "reply"), message("3", "user", "second")];
        s.session.chat.acp.messages.insert("quick-a".into(), messages);
        true
    });
    rt.frame(0.15);
    crate::tests::tap(&mut rt, field);
    typed(&mut rt, "dr");
    let before = history_hits(&rt, &a);
    press(&mut rt, Key::Up);
    assert!(history_hits(&rt, &a) > before, "ArrowUp recalls in the quick chat");
    let text = |rt: &Runtime<State>| rt.state.draft(&a).map(|d| d.edit.text.clone()).unwrap_or_default();
    assert_eq!(text(&rt), "second");
    assert!(crate::tests::present(&rt, hint), "the History hint shows while browsing");

    show(&mut rt, "quick-b", 0.3);
    show(&mut rt, "quick-a", 0.4);
    assert_eq!(text(&rt), "second", "the recalled prompt stays as an ordinary draft");
    assert_eq!(rt.state.history_position(&a), None, "the browse ended");
    assert!(!crate::tests::present(&rt, hint), "no History hint");
    focus_field(&mut rt, field);
    let before = history_hits(&rt, &a);
    press(&mut rt, Key::Down);
    assert_eq!(history_hits(&rt, &a), before, "ArrowDown no longer walks back to the old draft");
    assert_eq!(text(&rt), "second");
}

#[test]
fn a_quick_view_over_a_browsing_workspace_chat_ends_its_browse() {
    let mut rt = desktop();
    with_history(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "dr");
    assert!(recall(&mut rt, Key::Up));
    assert_eq!(draft(&rt), "second");
    assert!(crate::tests::present(&rt, HINT), "the History hint shows while browsing");
    // `WorkspaceMain` renders `QuickChatMain` in place of the panes: the workspace composer
    // unmounts while the quick view is open.
    rt.update_if(|s, _| {
        s.install_new_chat("quick-x", "agent-1");
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("quick-x".into()));
        true
    });
    rt.frame(0.3);
    rt.update_if(|s, _| {
        s.end_unseen_history();
        true
    });
    rt.frame(0.31);
    rt.update_if(|s, _| {
        s.new_chat.quick = None;
        true
    });
    rt.frame(0.4);
    rt.update_if(|s, _| {
        s.end_unseen_history();
        true
    });
    rt.frame(0.41);
    assert!(rt.state.viewing().contains("chat-1"), "back on the workspace chat");
    assert_eq!(draft(&rt), "second", "the recalled prompt stays as an ordinary draft");
    assert_eq!(rt.state.history_position(&host()), None, "the browse ended");
    assert!(!crate::tests::present(&rt, HINT), "no History hint");
    assert!(!recall(&mut rt, Key::Down), "ArrowDown no longer walks back to the old draft");
    assert_eq!(draft(&rt), "second");
}

fn queue_live(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-chat-chat-1-queue-live")).and_then(|e| e.label)
}

#[test]
fn a_reorder_says_its_new_place_in_a_polite_live_region() {
    let mut rt = queued();
    rt.frame(0.2);
    assert_eq!(queue_live(&rt).unwrap_or_default(), "", "nothing said before a move");
    let rows = rt.state.queue_rows(&host());
    let grip = |id: &str| format!("composer-chat-chat-1-queue-grip-{id}");
    crate::tests::tap(&mut rt, &grip(&rows[1].id));
    press(&mut rt, Key::Up);
    assert_eq!(queue_live(&rt).as_deref(), Some("Moved to place 1 of 2"), "a keyboard move says React's words");
    press(&mut rt, Key::Up);
    assert_eq!(queue_live(&rt).as_deref(), Some("Moved to place 1 of 2"), "a no-op move says nothing new");

    let (x, y) = rt.find(&grip(&rows[1].id)).expect("the moved row's handle");
    rt.pointer_down(x, y);
    rt.frame(0.25);
    rt.pointer_move(x, y + 31.0);
    rt.frame(0.27);
    rt.pointer_up(x, y + 31.0);
    rt.frame(0.3);
    assert_eq!(queue_ids(&rt.state), ["second", "third"]);
    assert_eq!(queue_live(&rt).as_deref(), Some("Moved to place 2 of 2"), "a drag says them too");
}

/// An empty chat of a git project shows the launcher's strip under its composer; on the phone
/// Return still adds a line there, as in any chat.
#[test]
fn the_phone_adds_a_line_on_return_under_the_start_screen_strip() {
    let mut rt = chat_at((390.0, 844.0));
    rt.update_if(|s, _| {
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
        project.client.is_git_repo = Some(true);
        let cwd = project.path.clone().unwrap_or_default();
        s.session.composer.launched.insert("chat-1".into(), crate::composer::Launched { project_id: "p-a".into(), cwd });
        true
    });
    rt.frame(0.06);
    assert!(matches!(rt.state.foot(&host()), ui::composer::view::Foot::Launcher { workspace: Some(_), .. }), "the strip shows");
    crate::tests::tap(&mut rt, FIELD);
    typed(&mut rt, "a");
    press(&mut rt, Key::Enter);
    typed(&mut rt, "b");
    assert_eq!(draft(&rt), "a\nb", "Return adds a new line");
    assert!(calls(&rt.state, WsRequestType::SendPrompt).is_empty(), "nothing is sent");
}

#[path = "composer_keys_props_tests.rs"]
mod props;

/// The link drops, so that what is sent from now on waits for the next one.
fn offline(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Status(client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 }));
        true
    });
    rt.frame(0.1);
}

/// The Stops that were sent, and whether each goes out again after a lost connection.
fn stops(s: &State) -> Vec<(Value, bool)> {
    let stop = |c: &Command| match c {
        Command::Call { kind: WsRequestType::CancelPrompt, payload, ledgered, .. } => Some((payload["turnId"].clone(), *ledgered)),
        _ => None,
    };
    s.session.sync.sent.iter().filter_map(stop).collect()
}

fn told(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|toast| toast.title.clone()).collect()
}

/// The turn ends while the link is down, and another device starts one. The Stop goes out on the
/// next link, and the host leaves the new turn alone, as it isn't the one it names.
#[test]
fn a_stop_pressed_while_offline_names_the_turn_that_was_on_screen() {
    let mut rt = desktop();
    send(&mut rt, "first");
    let turn = calls(&rt.state, WsRequestType::SendPrompt)[0]["turnId"].clone();
    assert!(turn.is_string());
    offline(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    assert_eq!(stops(&rt.state), [(turn.clone(), true)]);

    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Status(client::link::Status::Live));
        let end = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": turn, "stopReason": "end_turn" }, null] });
        s.acp_step(serde_json::from_value(end).expect("an event"));
        let theirs = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "theirs", "content": [{ "type": "text", "text": "theirs" }] }, null] });
        s.acp_step(serde_json::from_value(theirs).expect("an event"));
        true
    });
    rt.frame(0.1);
    assert_eq!(stops(&rt.state), [(turn, true)], "nothing stops the new turn");
    assert!(told(&rt.state).is_empty(), "{:?}", told(&rt.state));
}

/// The agent works on its own: no turn to name.
fn own_work(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").agent_working = Some(true);
        true
    });
    rt.frame(0.1);
}

/// It would stop whatever runs when it arrives, so it goes now or not at all.
#[test]
fn a_stop_that_names_no_turn_does_not_go_out_again() {
    let mut rt = desktop();
    own_work(&mut rt);
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    assert_eq!(stops(&rt.state), [(Value::Null, false)]);
    assert!(told(&rt.state).is_empty());

    let lost = troupe_protocol::ws::WsError { code: "closed".into(), message: "The connection closed".into(), details: None };
    rt.update_if(|s, _| {
        let sent = s.session.sync.sent.iter().find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::CancelPrompt, .. } => Some(*call),
            _ => None,
        });
        s.apply(client::ws::Output::Reply { call: sent.expect("a Stop"), result: Err(lost.clone()) });
        true
    });
    assert_eq!(told(&rt.state), ["Could not stop the turn"]);
}

#[test]
fn a_stop_that_names_no_turn_is_not_kept_for_the_next_link() {
    use client::link::Status;
    let halted = Status::Halted { code: "x".into(), message: "x".into() };
    for status in [Status::HostOffline, Status::Connecting, halted, Status::Stopped] {
        let mut rt = desktop();
        own_work(&mut rt);
        rt.update_if(|s, _| {
            s.session.status = status.clone();
            true
        });
        rt.frame(0.1);
        rt.update_if(|s, _| {
            s.stop_turn("agent-1", "chat-1", None);
            true
        });
        assert!(stops(&rt.state).is_empty(), "{status:?}: {:?}", stops(&rt.state));
        assert_eq!(told(&rt.state), ["Could not stop the turn"], "{status:?}");
    }
}

/// The host can run another turn than the one on screen: the Stop by name was answered, and
/// nothing stopped. Pressed again, it ends whatever runs.
#[test]
fn a_second_stop_after_the_answer_names_no_turn() {
    let mut rt = desktop();
    send(&mut rt, "first");
    let turn = calls(&rt.state, WsRequestType::SendPrompt)[0]["turnId"].clone();
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    rt.update_if(|s, _| {
        let sent = s.session.sync.sent.iter().find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::CancelPrompt, .. } => Some(*call),
            _ => None,
        });
        s.apply(client::ws::Output::Reply { call: sent.expect("a Stop"), result: Ok(Some(json!({}))) });
        true
    });
    assert!(rt.state.chat_busy("chat-1"), "the turn is still open here");
    press(&mut rt, Key::Escape);
    assert_eq!(stops(&rt.state), [(turn, true), (Value::Null, false)]);
    assert!(told(&rt.state).is_empty(), "{:?}", told(&rt.state));
}

#[test]
fn a_refused_stop_says_so() {
    let mut rt = desktop();
    send(&mut rt, "first");
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    let refused = troupe_protocol::ws::WsError { code: "agent_crashed".into(), message: "The agent is gone".into(), details: None };
    rt.update_if(|s, _| {
        let sent = s.session.sync.sent.iter().find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::CancelPrompt, .. } => Some(*call),
            _ => None,
        });
        s.apply(client::ws::Output::Reply { call: sent.expect("a Stop"), result: Err(refused.clone()) });
        true
    });
    assert_eq!(told(&rt.state), ["Could not stop the turn"]);
}
