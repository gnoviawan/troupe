//! The phone's message actions sheet and select-text mode, the desktop selection bar's
//! Add to context and Save to Notes, and dragging Save to Notes onto the Notes panel.

use rune::Runtime;
use serde_json::json;

use super::{MESSAGE_SELECT, MESSAGE_SHEET};
use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, runtime_with, showing_alpha, tap};
use ui::chat::MessageSheet;

const PHONE: (f32, f32) = (390.0, 844.0);
const CHAT: &str = "chat-1";

fn sheet(edit: bool) -> MessageSheet {
    MessageSheet {
        session: "c1".into(),
        message_id: "m1".into(),
        reply: !edit,
        text: "hello".into(),
        excerpt: ui::markdown::Rendered { text: "hello".into(), is_code: false },
        edit: edit.then(|| "hello".into()),
        retry: !edit,
    }
}

#[test]
fn the_sheet_lists_copy_select_text_and_edit_and_select_text_starts_the_mode() {
    let mut rt = runtime_with(showing_alpha(), PHONE);
    rt.update_if(|s, _| {
        s.open_message_sheet(sheet(true));
        true
    });
    settle(&mut rt);
    for key in ["message-sheet-copy", "message-sheet-select", "message-sheet-edit"] {
        assert!(present(&rt, key), "{key} row");
    }
    assert!(!present(&rt, "message-sheet-retry"), "the user's message has no Retry");
    tap(&mut rt, "message-sheet-select");
    assert_eq!(rt.state.session.chat.reader.selecting(), Some("m1"));
    assert!(!rt.state.overlays.is_open(MESSAGE_SHEET), "the sheet closes");
    assert!(rt.state.overlays.is_open(MESSAGE_SELECT), "the mode is on the overlay stack");
    assert!(rt.state.close_top(), "Escape and back close it");
    assert_eq!(rt.state.session.chat.reader.selecting(), None);
    assert!(rt.state.session.chat.selection.sheet.is_none());
}


#[test]
fn the_sheet_copy_shows_copied_then_closes_after_its_tick() {
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime_with(showing_alpha(), PHONE);
    rt.use_clipboard(&clipboard);
    rt.update_if(|s, _| {
        s.open_message_sheet(sheet(true));
        true
    });
    settle(&mut rt);
    tap(&mut rt, "message-sheet-copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("hello"));
    assert!(rt.state.overlays.is_open(MESSAGE_SHEET), "the sheet stays open for the tick");
    let copy = rt.state.session.chat.selection.sheet_copy.expect("the tick is timed");
    assert!(copy.copied);
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("message-sheet-copy")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Copied"));
    assert!(!rt.update_if(|s, _| s.message_sheet_tick(copy.close - 0.01)), "not yet due");
    assert!(rt.state.overlays.is_open(MESSAGE_SHEET));
    assert!(rt.update_if(|s, _| s.message_sheet_tick(copy.close)), "the tick closes the sheet");
    assert!(!rt.state.overlays.is_open(MESSAGE_SHEET));
    assert!(rt.state.session.chat.selection.sheet.is_none());
}

#[test]
fn a_reply_sheet_offers_retry_instead_of_edit() {
    let mut rt = runtime_with(showing_alpha(), PHONE);
    rt.update_if(|s, _| {
        s.open_message_sheet(sheet(false));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "message-sheet-retry"));
    assert!(!present(&rt, "message-sheet-edit"));
}

/// The chat on desktop with its Notes panel open, two notes in it and its reply selected.
fn noted_chat() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.layout.status = model::shell_layout::Status::Ready;
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.rest.insert("projectId".into(), json!("p-a"));
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "Dragged into the notes." }] });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.session.chat.loaded.insert(CHAT.into());
        s.save_message_note(CHAT, "older", false, None);
        s.save_message_note(CHAT, "newer", false, None);
        true
    });
    settle(&mut rt);
    // A double-click selects a word of the reply, as a reader does.
    let (x, y) = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Dragged")))
        .map(|e| (e.rect[0] + 20.0, e.rect[1] + e.rect[3] / 2.0))
        .expect("the reply shows");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    rt
}

fn excerpts(s: &State) -> Vec<String> {
    s.notes_of(CHAT).iter().map(|n| n.excerpt.clone().unwrap_or_default()).collect()
}

#[test]
fn dragging_save_to_notes_onto_the_panel_drops_the_excerpt_where_it_lands() {
    let mut rt = noted_chat();
    drag_to_the_end(&mut rt, 2);
    assert_eq!(excerpts(&rt.state), ["newer", "older", "Dragged"], "the double-clicked word lands last");
}

/// A new note belongs to the chat that goes on, above the notes from before an agent switch. The line shows it there.
#[test]
fn a_drop_under_the_notes_from_before_a_switch_lands_above_them() {
    let mut rt = noted_chat();
    rt.update_if(|s, _| {
        let rows = json!([{ "sessionId": "before", "projectId": "p-a", "createdAt": 1 }, { "sessionId": CHAT, "projectId": "p-a", "createdAt": 2, "continuedFrom": "before" }]);
        s.rail.listed = rows.as_array().unwrap().iter().filter_map(model::acp::index_entry_from_summary).collect::<Vec<_>>().into();
        s.save_message_note("before", "oldest", false, None);
        s.focus_chat_pane(CHAT);
        true
    });
    settle(&mut rt);
    assert_eq!(excerpts(&rt.state), ["newer", "older", "oldest"]);
    drag_to_the_end(&mut rt, 2);
    assert_eq!(excerpts(&rt.state), ["newer", "older", "Dragged", "oldest"]);
}

/// Drags the selected word to the bottom of the Notes list. The line shows at `slot`.
fn drag_to_the_end(rt: &mut Runtime<State>, slot: usize) {
    assert!(rt.state.session.chat.selection.held.is_some(), "the reply is selected");
    let (cx, cy) = rt.find("chat-selection-save-note").expect("the floating bar's Save to Notes");
    let list = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("notes-list-{CHAT}"))).expect("the Notes list").rect;
    let (tx, ty) = (list[0] + list[2] / 2.0, list[1] + list[3] - 20.0);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    for n in 1..=10 {
        let f = n as f32 / 10.0;
        rt.pointer_move(cx + (tx - cx) * f, cy + (ty - cy) * f);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.note_drop_slot(CHAT), Some(slot));
    assert!(present(rt, &format!("notes-drop-line-{slot}")), "the drop line shows where it lands");
    rt.pointer_up(tx, ty);
    settle(rt);
    assert!(rt.state.session.chat.selection.held.is_none());
}

#[test]
fn a_drag_released_off_the_panel_saves_nothing() {
    let mut rt = noted_chat();
    let (cx, cy) = rt.find("chat-selection-save-note").expect("Save to Notes");
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    for n in 1..=5 {
        rt.pointer_move(cx - 20.0 * n as f32, cy - 30.0 * n as f32);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(cx - 100.0, cy - 150.0);
    settle(&mut rt);
    assert_eq!(excerpts(&rt.state), ["newer", "older"]);
    assert_eq!(rt.state.note_drop_slot(CHAT), None);
}

#[test]
fn select_text_holds_the_whole_message_so_save_to_notes_has_it() {
    let mut rt = noted_chat();
    let excerpt = ui::markdown::Rendered { text: "Dragged into the notes.".into(), is_code: false };
    let sheet = MessageSheet { session: CHAT.into(), message_id: "m1".into(), reply: true, text: "Dragged into the notes.".into(), excerpt, edit: None, retry: false };
    rt.update_if(|s, tx| {
        s.open_message_sheet(sheet.clone());
        s.start_message_select(&sheet, tx);
        true
    });
    let held = rt.state.session.chat.selection.held.clone().expect("the message is held");
    assert_eq!(held.context.text, "Dragged into the notes.");
    assert_eq!(held.source.map(|s| s.message_id).as_deref(), Some("m1"));
}

#[test]
fn save_to_notes_takes_the_shown_text_and_marks_a_lone_code_block_as_code() {
    let mut rt = noted_chat();
    let raw = "```rust\nfn main() {}\n```\n";
    let sheet = MessageSheet {
        session: CHAT.into(),
        message_id: "m1".into(),
        reply: true,
        text: raw.into(),
        excerpt: ui::markdown::rendered_text(raw),
        edit: None,
        retry: false,
    };
    rt.update_if(|s, _| {
        s.open_message_sheet(sheet.clone());
        true
    });
    settle(&mut rt);
    tap(&mut rt, "message-sheet-save-note");
    let note = rt.state.notes_of(CHAT).first().cloned().expect("the note");
    assert_eq!((note.excerpt.as_deref(), note.is_code), (Some("fn main() {}"), true));
    rt.update_if(|s, tx| {
        s.start_message_select(&sheet, tx);
        true
    });
    let held = rt.state.session.chat.selection.held.clone().expect("the message is held");
    assert_eq!((held.context.text.as_str(), held.context.language.is_some()), ("fn main() {}", true));
}

#[test]
fn a_quick_chat_offers_save_to_notes_in_its_sheet() {
    let mut rt = noted_chat();
    assert!(rt.state.keeps_notes(CHAT), "a project chat keeps notes");
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.rest.insert("projectId".into(), json!(model::chats::UNASSIGNED_PROJECT));
        s.open_message_sheet(MessageSheet { session: CHAT.into(), ..sheet(false) });
        true
    });
    settle(&mut rt);
    assert!(rt.state.keeps_notes(CHAT), "a quick chat keeps notes too");
    assert!(present(&rt, "message-sheet-save-note"), "Save to Notes in its sheet");
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").rest.remove("projectId");
        s.session.chat.acp.session_index.clear();
        true
    });
    assert!(rt.state.session.chats.get(CHAT).is_none_or(|c| c.project().is_none()), "the chat list names no project");
    assert!(!rt.state.keeps_notes(CHAT), "nor without any project id");
}

/// A `session_created` stub has an empty project id until its chat's metadata arrives.
#[test]
fn a_project_chat_whose_live_record_names_no_project_still_saves_to_notes() {
    let mut rt = noted_chat();
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").rest.insert("projectId".into(), json!(""));
        true
    });
    settle(&mut rt);
    click_chip(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["Dragged", "newer", "older"]);
    assert_eq!(rt.state.layout.tab("p-a"), model::shell_layout::Tab::Notes, "its project's Notes panel opens");
}

#[test]
fn the_floating_bar_chips_light_up_under_the_pointer() {
    let mut rt = noted_chat();
    for key in ["chat-selection-add", "chat-selection-save-note"] {
        let fill = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("the chip").effective_fill;
        rt.pointer_move(1.0, 1.0);
        settle(&mut rt);
        let rest = fill(&rt);
        let (x, y) = rt.find(key).expect("the chip shows");
        rt.pointer_move(x, y);
        settle(&mut rt);
        let hovered = fill(&rt);
        assert!(hovered.is_some() && hovered != rest, "{key} washes under the pointer: {rest:?} -> {hovered:?}");
    }
}

/// A mouse click on a floating bar chip, as a reader makes it: the pointer moves there, a
/// frame passes, then it presses and lets go with frames between.
fn click_chip(rt: &mut Runtime<State>, key: &str) {
    // The app's per-frame poll runs between the selection and the click, as it does live.
    rt.update_if(|s, _| s.selection_tick().0);
    assert!(rt.state.session.chat.selection.held.is_some(), "the poll keeps a selection of a chat on screen");
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} shows"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn clicking_save_to_notes_on_the_floating_bar_saves_the_selection() {
    let mut rt = noted_chat();
    click_chip(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["Dragged", "newer", "older"]);
    assert!(rt.state.session.chat.selection.held.is_none());
}

#[test]
fn clicking_add_to_context_on_the_floating_bar_adds_a_context_pill() {
    let mut rt = noted_chat();
    click_chip(&mut rt, "chat-selection-add");
    assert!(draft_text(&mut rt).starts_with("Dragged"), "the composer holds the selection as a context");
    assert!(rt.state.session.chat.selection.held.is_none());
}

/// The chat with a multi-paragraph reply, a drag selecting across it as a reader does.
fn drag_selected_chat() -> Runtime<State> {
    drag_selected_chat_with(|_| {})
}

fn drag_selected_chat_with(before: impl Fn(&mut Runtime<State>)) -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.layout.status = model::shell_layout::Status::Ready;
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.rest.insert("projectId".into(), json!("p-a"));
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "First paragraph of the reply.\n\nSecond paragraph with **bold** text.\n\n- a list item\n- another item" }] });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.session.chat.loaded.insert(CHAT.into());
        true
    });
    settle(&mut rt);
    before(&mut rt);
    let find = |rt: &Runtime<State>, p: &str| rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(p))).map(|e| e.rect).unwrap_or_else(|| panic!("{p} shows"));
    let a = find(&rt, "First");
    let b = find(&rt, "Second");
    let (x0, y0) = (a[0] + 2.0, a[1] + a[3] / 2.0);
    let (x1, y1) = (b[0] + 60.0, b[1] + b[3] / 2.0);
    rt.pointer_move(x0, y0);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x0, y0);
    rt.frame(1.0 / 60.0);
    for n in 1..=8 {
        let f = n as f32 / 8.0;
        rt.pointer_move(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x1, y1);
    settle(&mut rt);
    rt
}

/// The chat in the left pane with another pane, the active one, beside it.
fn split_beside(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let first = s.session.workspace.tree().active_pane_id.clone();
        let tab = model::workspace::Tab::AgentChat { id: "chat-other".into(), session_id: "other".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(first, model::workspace::Direction::Horizontal, tab, None, None));
        true
    });
    settle(rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some("other"), "the other pane is the active one");
}

fn draft_text(rt: &mut Runtime<State>) -> String {
    rt.state.draft_mut(&crate::composer::Host::Chat(CHAT.into())).edit.text.clone()
}

#[test]
fn a_drag_selection_saves_to_notes_and_adds_to_context_from_the_bar() {
    let mut rt = drag_selected_chat();
    click_chip(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["First paragraph of the reply.\n\nSecond p"]);
    let mut rt = drag_selected_chat();
    click_chip(&mut rt, "chat-selection-add");
    assert!(draft_text(&mut rt).starts_with("First paragraph of the reply. Second p"), "the context pill is in the composer");
}

#[test]
fn the_bar_acts_on_a_chat_in_a_pane_that_is_not_the_active_one() {
    let mut rt = drag_selected_chat_with(split_beside);
    assert!(present(&rt, "chat-selection-save-note"), "the bar shows over the selection");
    click_chip(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["First paragraph of the reply.\n\nSecond p"], "Save to Notes saved it");
    assert!(rt.state.session.chat.selection.held.is_none());
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "its pane becomes the active one, so the Notes panel shows the new note");
    assert!(present(&rt, &format!("notes-list-{CHAT}")), "the Notes panel lists this chat's notes");

    let mut rt = drag_selected_chat_with(split_beside);
    click_chip(&mut rt, "chat-selection-add");
    assert!(draft_text(&mut rt).starts_with("First paragraph of the reply. Second p"), "Add to context put the pill in this chat's composer");
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "its pane becomes the active one, the composer having the keyboard");
}

/// The chat as the quick chat view shows it: outside the pane workspace, so no pane's tab is it.
fn quick_selected_chat() -> Runtime<State> {
    drag_selected_chat_with(|rt| {
        rt.update_if(|s, _| {
            s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").rest.insert("projectId".into(), json!(model::chats::UNASSIGNED_PROJECT));
            s.new_chat.quick = Some(crate::new_chat::QuickView::Chat(CHAT.into()));
            s.session.workspace.close(&format!("chat-{CHAT}"));
            true
        });
        settle(rt);
        assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "no pane holds the quick chat");
    })
}

#[test]
fn save_to_notes_in_a_quick_chat_opens_its_notes_beside_it() {
    let mut rt = quick_selected_chat();
    assert!(!present(&rt, "side-panel"));
    click_chip(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["First paragraph of the reply.\n\nSecond p"]);
    assert!(present(&rt, "side-panel") && present(&rt, &format!("notes-list-{CHAT}")), "the panel lists the quick chat's notes");
    assert!(present(&rt, "quick-chat-main"), "and the quick chat stays");
    tap(&mut rt, "tool-strip-notes");
    assert!(!present(&rt, "side-panel"), "the strip's Notes hides it");
}

#[test]
fn a_quick_chat_has_its_notes_panel_with_no_project() {
    let mut rt = quick_selected_chat();
    rt.update_if(|s, _| {
        s.session.projects.store.active_project_id = String::new();
        true
    });
    settle(&mut rt);
    tap(&mut rt, "tool-strip-notes");
    settle(&mut rt);
    assert!(present(&rt, &format!("notes-list-{CHAT}")), "Notes opens");
    assert_eq!(rt.state.side_panel_tab(), Some(model::shell_layout::Tab::Notes));
}

#[test]
fn add_to_context_works_in_a_quick_chat() {
    let mut rt = quick_selected_chat();
    click_chip(&mut rt, "chat-selection-add");
    assert!(draft_text(&mut rt).starts_with("First paragraph of the reply. Second p"), "Add to context put the pill in the composer");
}

/// Cmd+L (Ctrl+L elsewhere), with Shift for Save to Notes, through the app's key handler.
fn selection_key(rt: &mut Runtime<State>, shift: bool) -> bool {
    rt.update_if(|s, _| s.selection_tick().0);
    let mac = rt.state.shortcuts.platform.mac;
    let mods = rune::Mods { cmd: true, ctrl: !mac, shift, ..rune::Mods::default() };
    let mut handled = false;
    rt.update_if(|s, tx| {
        handled = crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Command('l'), mods }, tx);
        handled
    });
    settle(rt);
    handled
}

#[test]
fn the_shortcuts_act_on_a_chat_in_a_pane_that_is_not_the_active_one() {
    let mut rt = drag_selected_chat_with(split_beside);
    assert!(selection_key(&mut rt, true), "Cmd/Ctrl+Shift+L is taken");
    assert_eq!(excerpts(&rt.state), ["First paragraph of the reply.\n\nSecond p"], "and saved the selection");
    settle(&mut rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "its pane is the active one now");
    assert!(present(&rt, &format!("notes-list-{CHAT}")), "so its notes show");
    let mut rt = drag_selected_chat_with(split_beside);
    assert!(selection_key(&mut rt, false), "Cmd/Ctrl+L is taken");
    assert!(draft_text(&mut rt).starts_with("First paragraph of the reply. Second p"), "and added the selection");
}

#[test]
fn cmd_c_copies_a_drag_selection_even_with_the_composer_focused() {
    for focus_composer in [false, true] {
        let clipboard = rune::clipboard::memory();
        let mut rt = drag_selected_chat_with(|rt| {
            rt.use_clipboard(&clipboard);
            if focus_composer {
                let key = format!("{}-field", crate::composer::Host::Chat(CHAT.into()).key());
                rt.update_if(|_, tx| {
                    tx.focus(key.clone(), true);
                    true
                });
                settle(rt);
            }
        });
        let mods = rune::Mods { cmd: true, ctrl: !rt.state.shortcuts.platform.mac, ..rune::Mods::default() };
        rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods });
        settle(&mut rt);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("First paragraph of the reply.\n\nSecond p"), "composer focused: {focus_composer}");
    }
}

#[test]
fn dragging_save_to_notes_from_an_inactive_pane_drops_into_that_chats_notes() {
    let mut rt = drag_selected_chat_with(|rt| {
        split_beside(rt);
        rt.update_if(|s, _| {
            s.save_message_note(CHAT, "older", false, None);
            true
        });
        settle(rt);
    });
    let (cx, cy) = rt.find("chat-selection-save-note").expect("Save to Notes");
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    let list = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("notes-list-{CHAT}"))).expect("the press shows this chat's Notes").rect;
    let (tx, ty) = (list[0] + list[2] / 2.0, list[1] + list[3] - 20.0);
    for n in 1..=10 {
        let f = n as f32 / 10.0;
        rt.pointer_move(cx + (tx - cx) * f, cy + (ty - cy) * f);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    assert_eq!(excerpts(&rt.state), ["older", "First paragraph of the reply.\n\nSecond p"], "the excerpt lands under the existing card");
}

/// A click as the live window delivers it: the pointer's leave of the chip arrives between the
/// press and the release. The bar keeps the text selection on press, so that leave lets go
/// of nothing and the release still acts.
fn click_chip_with_live_leave(rt: &mut Runtime<State>, key: &str) {
    rt.update_if(|s, _| s.selection_tick().0);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} shows"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    let held = rt.state.session.chat.selection.held.as_ref().expect("the press keeps the selection");
    assert!(!held.cleared, "a press on the bar leaves the text selection as it is");
    rt.update_if(|s, _| {
        s.selection_button_hover(false);
        true
    });
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn a_press_on_the_bar_keeps_the_selection_so_save_to_notes_lands() {
    let mut rt = drag_selected_chat();
    click_chip_with_live_leave(&mut rt, "chat-selection-save-note");
    assert_eq!(excerpts(&rt.state), ["First paragraph of the reply.\n\nSecond p"]);
}

#[test]
fn a_press_on_the_bar_keeps_the_selection_so_add_to_context_lands() {
    let mut rt = drag_selected_chat();
    click_chip_with_live_leave(&mut rt, "chat-selection-add");
    assert!(draft_text(&mut rt).starts_with("First paragraph of the reply. Second p"), "the context pill is in the composer");
}

/// Another chat comes on screen while a message is in select mode.
#[test]
fn select_mode_ends_when_its_chat_leaves_the_screen() {
    let mut rt = claude_chat();
    settle(&mut rt);
    assert_eq!(rt.state.drawn_chats(), [CHAT]);
    rt.update(|s, tx| s.start_message_select(&MessageSheet { session: CHAT.into(), ..sheet(false) }, tx));
    settle(&mut rt);
    crate::tests::polled(&mut rt);
    assert_eq!(rt.state.session.chat.reader.selecting(), Some("m1"), "it stays while its chat shows");
    rt.update_if(|s, _| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("other".into(), Some(pane)));
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.drawn_chats(), ["other"]);
    crate::tests::polled(&mut rt);
    assert_eq!(rt.state.session.chat.reader.selecting(), None);
    assert!(!rt.state.overlays.is_open(MESSAGE_SELECT), "and takes no Back press");
}

/// The bar floats over the reply it was made from: the selected text must never show through it, also under the pointer.
#[test]
fn the_floating_bar_hides_the_text_under_it_also_while_hovered() {
    let mut rt = noted_chat();
    let bar = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("chat-selection-actions")).expect("the bar");
    let edge = bar(&rt).rect;
    let chip = |key: &str| rt.find(key).unwrap_or_else(|| panic!("{key} shows"));
    let places = [("its edge", (edge[0] + 2.5, edge[1] + edge[3] / 2.0)), ("Add", chip("chat-selection-add")), ("Save", chip("chat-selection-save-note"))];
    for (place, (x, y)) in places {
        rt.pointer_move(x, y);
        settle(&mut rt);
        let bar = bar(&rt);
        let solid = bar.effective_fill.expect("the bar has a ground").a * bar.opacity * bar.layer_opacity;
        assert!(solid > 0.999, "solid with the pointer on {place}, not {solid}");
    }
}
