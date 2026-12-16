//! A chat's transcript selection, wired: "Add to context" (or Ctrl+L) puts the selection into the
//! chat's composer, a selection of a chat no longer shown goes, and Save to Notes keeps the
//! excerpt with its source.

use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::present;
use ui::composer::{Context, Pill};

const CHAT: &str = "chat-1";

/// A loaded chat in `/work` whose agent said one thing.
fn changed_chat() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.rest.insert("cwd".into(), json!("/work"));
        session.rest.insert("projectId".into(), json!("p-a"));
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "I changed two files for you." }] });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.session.chat.loaded.insert(CHAT.into());
        true
    });
    settle(&mut rt);
    rt
}

fn select(rt: &mut Runtime<State>, text: &str) {
    let context = Context { text: text.into(), language: Some("rust".into()) };
    rt.update_if(|s, _| {
        s.transcript_selected(CHAT, Some(ui::chat::Selected { context: context.clone(), dragging: false, source: None }));
        true
    });
    settle(rt);
}

fn contexts(s: &State) -> Vec<Pill> {
    let Some(draft) = s.draft(&Host::Chat(CHAT.into())) else { return Vec::new() };
    ui::composer::field::doc_of(&draft.edit).pills().filter(|p| matches!(p, Pill::Context { .. })).cloned().collect()
}

#[test]
fn ctrl_l_adds_the_selection_to_the_chats_composer() {
    let mut rt = changed_chat();
    select(&mut rt, "fn main() {}");
    assert!(rt.state.can_add_selection(None));
    let mac = rt.state.shortcuts.platform.mac;
    let mods = if mac { rune::Mods { cmd: true, ..rune::Mods::default() } } else { rune::Mods { ctrl: true, cmd: true, ..rune::Mods::default() } };
    rt.update_if(|s, tx| crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Command('l'), mods }, tx));
    assert_eq!(contexts(&rt.state), [Pill::Context { text: "fn main() {}".into(), language: Some("rust".into()) }]);
    assert!(rt.state.session.chat.selection.held.is_none());
}

#[test]
fn a_cleared_selection_is_dropped_unless_the_pointer_is_on_the_button() {
    let mut rt = changed_chat();
    select(&mut rt, "one");
    rt.state.transcript_selected(CHAT, None);
    assert!(rt.state.session.chat.selection.held.is_none());
    select(&mut rt, "two");
    rt.state.selection_button_hover(true);
    rt.state.transcript_selected(CHAT, None);
    assert!(rt.state.session.chat.selection.held.as_ref().is_some_and(|h| h.cleared), "the press on the button keeps it");
    assert!(!rt.state.can_add_selection(None), "the shortcut needs a live selection");
    rt.state.selection_button_hover(false);
    assert!(rt.state.session.chat.selection.held.is_none(), "leaving the button lets it go");
}

fn ctrl_l(rt: &mut Runtime<State>) -> bool {
    let mac = rt.state.shortcuts.platform.mac;
    let mods = if mac { rune::Mods { cmd: true, ..rune::Mods::default() } } else { rune::Mods { ctrl: true, cmd: true, ..rune::Mods::default() } };
    let mut handled = false;
    rt.update_if(|s, tx| {
        handled = crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Command('l'), mods }, tx);
        handled
    });
    handled
}

#[test]
fn switching_to_another_chat_lets_the_selection_go() {
    let mut rt = changed_chat();
    select(&mut rt, "from chat one");
    assert!(rt.state.session.chat.selection.held.is_some());
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    settle(&mut rt);
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "chat-2 shows now");
    rt.state.selection_tick();
    assert!(rt.state.session.chat.selection.held.is_none(), "the hidden chat's selection is let go");
    assert!(!ctrl_l(&mut rt), "Ctrl+L passes on: nothing is swallowed");
    assert!(contexts(&rt.state).is_empty(), "nothing lands in the hidden chat's draft");
}

#[test]
fn the_shortcut_only_reads_the_transcript_or_its_composer_focus() {
    let mut rt = changed_chat();
    select(&mut rt, "quoted");
    let field = format!("{}-field", Host::Chat(CHAT.into()).key());
    assert!(rt.state.can_add_selection(None));
    assert!(rt.state.can_add_selection(Some(&field)), "the chat's own composer");
    assert!(rt.state.can_add_selection(Some("chat-scroll-chat-1")), "its transcript");
    assert!(!rt.state.can_add_selection(Some("editor-pane-1")), "an editor keeps its Ctrl+L");
    assert!(!rt.state.can_add_selection(Some("composer-chat-other-field")), "another chat's composer");
    assert!(!rt.state.can_add_selection(Some("tool-strip-changes")), "the tool strip is not the transcript");
}

#[test]
fn save_to_notes_keeps_the_excerpt_and_its_source_and_shows_the_notes_panel() {
    let mut rt = changed_chat();
    let source = ui::chat::SelectionSource { message_id: "m1".into(), sender: "agent".into(), label: "Agent".into(), turn_id: None };
    let context = Context { text: "two files".into(), language: None };
    rt.update_if(|s, _| {
        // The layout record has loaded, so the panel switch is kept.
        s.layout.status = model::shell_layout::Status::Ready;
        s.transcript_selected(CHAT, Some(ui::chat::Selected { context: context.clone(), dragging: false, source: Some(source.clone()) }));
        true
    });
    settle(&mut rt);
    assert!(rt.update_if(|s, tx| s.save_selection_note(tx)));
    let notes = rt.state.notes_of(CHAT).to_vec();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].excerpt.as_deref(), Some("two files"));
    assert_eq!(notes[0].source_message_id.as_deref(), Some("m1"));
    assert_eq!(notes[0].source_author.as_deref(), Some("Agent"));
    assert!(rt.state.session.chat.selection.held.is_none());
    let layout = &rt.state.layout.record;
    assert_eq!(layout.last_column_tab_by_project.get("p-a"), Some(&model::shell_layout::Tab::Notes));
    assert!(layout.side_panel_visible, "the desktop shell opens the Notes panel");
    settle(&mut rt);
    assert!(present(&rt, &format!("note-rail-dot-{}", notes[0].id)), "a live excerpt gets a minimap dot");
}

#[test]
fn a_checklist_item_toggles_in_the_note_body() {
    let mut rt = changed_chat();
    rt.update_if(|s, _| {
        *s.session.chat.notes.draft_mut(CHAT) = rune::TextEdit::new("todo\n- [ ] ship it");
        s.submit_note(CHAT);
        true
    });
    let id = rt.state.notes_of(CHAT)[0].id.clone();
    rt.update_if(|s, _| {
        s.note_toggle_item(CHAT, &id, 1);
        true
    });
    assert_eq!(rt.state.notes_of(CHAT)[0].comment, "todo\n- [x] ship it");
    rt.update_if(|s, _| {
        s.note_toggle_item(CHAT, &id, 0);
        true
    });
    assert_eq!(rt.state.notes_of(CHAT)[0].comment, "todo\n- [x] ship it", "a prose line is left alone");
}
