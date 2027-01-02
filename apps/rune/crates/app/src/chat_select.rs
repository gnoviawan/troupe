//! The transcript selection's floating bar (`SelectionContextLayer`) with its drag onto the
//! Notes panel, and the phone's message actions sheet (`MessageActionsContextMenu`) with its
//! "Select text" mode (`message-select-mode.ts`).

use rune::{Drag, El, Phase, Tx};
use theme::Tokens;
use ui::chat::MessageSheet;
use ui::{icon_swap, mobile};

use crate::State;

/// The phone actions sheet of one message.
pub const MESSAGE_SHEET: &str = "message-actions";
/// Select-text mode, on the overlay stack so Escape and system back leave it.
pub const MESSAGE_SELECT: &str = "message-select";
/// The sheet Copy row holds its tick this long before the sheet closes (`SHEET_COPY_TICK_MS`).
const SHEET_COPY_TICK: f64 = 0.4;

/// The sheet Copy row's tick: `copied` while it shows, closing at this frame-clock second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetCopy {
    pub close: f64,
    pub copied: bool,
}

/// Where the visible chat's Notes list and its cards were laid out (`[x, y, w, h]`).
#[derive(Clone, Debug, PartialEq)]
pub struct NoteZone {
    pub chat: String,
    pub list: [f32; 4],
    pub cards: Vec<[f32; 4]>,
}

/// The Save to Notes chip in flight: whether it left the press slop, and the drop slot under
/// the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteDrag {
    pub moved: bool,
    pub index: Option<usize>,
}

/// The sheet's message as a note's source (`SelectionSource`).
fn sheet_source(sheet: &MessageSheet) -> ui::chat::SelectionSource {
    ui::chat::SelectionSource {
        message_id: sheet.message_id.clone(),
        sender: if sheet.reply { "agent" } else { "user" }.to_owned(),
        label: if sheet.reply { "Agent" } else { "You" }.to_owned(),
        turn_id: None,
    }
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

impl State {
    /// Whether the chat saves excerpts (`useKeepsNotes`): a chat in a project, or one the host
    /// files under no project (a quick or older chat). A chat nothing is known of yet does not.
    pub(crate) fn keeps_notes(&self, session_id: &str) -> bool {
        let rest = self.session.chat.acp.sessions.get(session_id).map(|s| &s.rest);
        let text = |key: &str| rest.and_then(|r| r.get(key)).and_then(serde_json::Value::as_str);
        self.quick_notes_chat(session_id)
            || text("kind") == Some("quick")
            || text("projectId") == Some(model::chats::UNASSIGNED_PROJECT)
            || self.notes_project(session_id).is_some()
    }

    /// Whether the quick chat view shows this chat.
    pub(crate) fn quick_notes_chat(&self, session_id: &str) -> bool {
        matches!(&self.new_chat.quick, Some(crate::new_chat::QuickView::Chat(id)) if id == session_id)
    }

    /// The project whose Notes panel shows the chat's notes. A project id on the live record
    /// decides, the unassigned sentinel of a quick chat included. A record without one (a
    /// `session_created` stub has an empty id) takes it from the session index, else the chat list.
    pub(crate) fn notes_project(&self, session_id: &str) -> Option<String> {
        let acp = &self.session.chat.acp;
        let live = acp.sessions.get(session_id).and_then(|s| s.rest.get("projectId")).and_then(serde_json::Value::as_str);
        let listed = || self.session.chats.get(session_id).filter(|_| live.is_none_or(str::is_empty)).and_then(|c| c.project());
        acp.session_project_id(session_id).or_else(listed).map(str::to_owned)
    }

    /// A long press or `⋯` on a message with actions.
    pub(crate) fn open_message_sheet(&mut self, sheet: MessageSheet) {
        log::info!("[chat] message actions sheet opened");
        self.session.chat.selection.sheet = Some(sheet);
        self.session.chat.selection.sheet_copy = None;
        self.overlays.open(MESSAGE_SHEET);
    }

    /// Each frame: the sheet Copy row shows its tick for `SHEET_COPY_TICK`, then the sheet
    /// closes (`handleCopy`); a sheet closed another way lets the timer go.
    pub(crate) fn message_sheet_tick(&mut self, now: f64) -> bool {
        let Some(copy) = self.session.chat.selection.sheet_copy else { return false };
        if !self.overlays.is_open(MESSAGE_SHEET) {
            self.session.chat.selection.sheet_copy = None;
            return true;
        }
        if now < copy.close {
            return false;
        }
        self.session.chat.selection.sheet_copy = None;
        self.close(MESSAGE_SHEET);
        true
    }

    /// The sheet's "Select text": select mode on its message, with all its text selected so
    /// Copy and Save to Notes have something to take (touch cannot drag a selection in Rune).
    pub(crate) fn start_message_select(&mut self, sheet: &MessageSheet, tx: &mut Tx) {
        self.close(MESSAGE_SHEET);
        if self.session.chat.reader.enter_select(&sheet.message_id) {
            self.overlays.open(MESSAGE_SELECT);
            self.session.chat.selection.selecting_in = Some(sheet.session.clone());
        }
        tx.select_all_text(sheet.text_key());
        // Hold the whole message as the selection now, so Save to Notes has it before any
        // selection change arrives; a later drag replaces it.
        let language = sheet.excerpt.is_code.then_some("");
        if let Some(context) = ui::composer::create_context(&sheet.excerpt.text, language) {
            let selected = ui::chat::Selected { context, dragging: false, source: Some(sheet_source(sheet)) };
            self.transcript_selected(&sheet.session, Some(selected));
        }
    }

    /// Select mode ends (Done, Escape, back, or its overlay closing under it).
    pub(crate) fn message_select_closed(&mut self) {
        self.session.chat.reader.exit_select(None);
        self.session.chat.selection.selecting_in = None;
    }

    /// Select mode ends when its chat leaves the screen. Left on, it would hide the message's
    /// actions there and take the next Back press here.
    pub(crate) fn message_select_tick(&mut self) -> bool {
        let gone = self.session.chat.selection.selecting_in.as_ref().is_some_and(|chat| !self.drawn_chats().contains(chat));
        if gone {
            log::info!("[chat] select mode ends: its chat left the screen");
            self.close(MESSAGE_SELECT);
            self.message_select_closed();
        }
        gone
    }

    /// The sheet's Save to Notes: the whole message.
    fn save_sheet_message(&mut self, sheet: &MessageSheet) {
        self.close(MESSAGE_SHEET);
        self.save_message_note(&sheet.session, &sheet.excerpt.text, sheet.excerpt.is_code, Some(&sheet_source(sheet)));
    }

    /// One phase of the Save to Notes chip's drag toward the Notes panel. A release over the
    /// list saves the selection at the slot under the pointer (`NotesPanel.onDrop`); anywhere
    /// else, or cancelled, it does nothing and the selection stays.
    pub(crate) fn selection_note_drag(&mut self, d: &Drag, tx: &mut Tx) {
        let point = d.window_point();
        match d.phase {
            Phase::Down => {
                // As a press in its pane would: the Notes panel shows that chat's notes, so the
                // drop lands among the cards of the chat the selection came from.
                if let Some(session) = self.session.chat.selection.held.as_ref().map(|h| h.session.clone()) {
                    self.focus_chat_pane(&session);
                }
                self.session.chat.selection.note_drag = Some(NoteDrag::default());
            }
            Phase::Move => {
                let zone = self.session.chat.selection.note_zone.borrow().clone();
                let Some(drag) = self.session.chat.selection.note_drag.as_mut() else { return };
                drag.moved |= d.dx.hypot(d.dy) > ui::chat::selection::NOTE_DRAG_SLOP;
                drag.index = zone.filter(|_| drag.moved).and_then(|z| ui::chat::selection::drop_index(point, z.list, &z.cards));
            }
            Phase::Up => {
                let Some(drag) = self.session.chat.selection.note_drag.take() else { return };
                // The slot under the release point, from the cards as laid out now: a notes
                // read can add cards after the last move, and with no Notes list on screen
                // there is nowhere to drop.
                let zone = self.session.chat.selection.note_zone.borrow().clone();
                let index = zone.and_then(|z| ui::chat::selection::drop_index(point, z.list, &z.cards));
                let dropped = index.filter(|_| drag.moved && !d.cancelled());
                let Some(index) = dropped else {
                    // Nowhere to drop: a selection the press cleared goes now, as a plain
                    // pointer exit from the chip lets it go.
                    if !self.session.chat.selection.hover && self.session.chat.selection.held.as_ref().is_some_and(|h| h.cleared) {
                        self.session.chat.selection.drop_held();
                    }
                    return;
                };
                let same_chat = self.session.chat.selection.note_zone.borrow().as_ref().map(|z| z.chat.clone()) == self.session.chat.selection.held.as_ref().map(|h| h.session.clone());
                let saved = self.save_selection_note_at(if same_chat { index } else { 0 }, tx) == crate::notes::Saved::Written;
                log::info!("[notes] excerpt dropped on the Notes panel ({})", if saved { "saved" } else { "rejected" });
            }
        }
    }

    /// The drop slot the Notes panel of `chat` shows while the chip is over it.
    pub(crate) fn note_drop_slot(&self, chat: &str) -> Option<usize> {
        let zone = self.session.chat.selection.note_zone.borrow();
        self.session.chat.selection.note_drag.and_then(|d| d.index).filter(|_| zone.as_ref().is_some_and(|z| z.chat == chat))
    }
}

/// The phone actions sheet: Copy, Select text, Save to Notes, then Edit or Retry.
pub fn message_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(sheet) = s.session.chat.selection.sheet.clone() else { return };
    let lenses = crate::chat_view::lenses();
    let copy = sheet.clone();
    let copied = s.session.chat.selection.sheet_copy.is_some_and(|copy| copy.copied);
    let (copy_glyph, copy_state, copy_ink) = if copied { (glyph("Check"), "copied", t.colors.success) } else { (glyph("Copy"), "copy", t.colors.foreground) };
    let copy_label = if copied { "Copied" } else { "Copy" };
    let copy_icon = icon_swap(copy_glyph, copy_state, 16.0, copy_ink).a11y_hidden();
    let mut rows = vec![mobile::sheet_row_icon(t, copy_icon, copy_label, false).key("message-sheet-copy").on_press(move |s: &mut State, tx: &mut Tx| {
        if !copy.text.is_empty() {
            tx.copy(copy.text.clone());
        }
        let close = tx.clock() + SHEET_COPY_TICK;
        s.session.chat.selection.sheet_copy = Some(SheetCopy { close, copied: !copy.text.is_empty() });
        tx.wake_at(close);
    })];
    let reply = crate::crew::reply::sheet_row(s, t, &sheet.session, &sheet.message_id);
    // Over "Reply to Raka" the title says what it is about and not what one can do.
    let title = if reply.is_some() { "Message" } else { sheet.title() };
    rows.extend(reply);
    rows.extend(crate::crew::skill_press::sheet_row(s, t, &sheet.session, &sheet.message_id));
    // A talk of the crew has no more, and leaves the excerpt out.
    if !sheet.excerpt.text.is_empty() {
        let select = sheet.clone();
        rows.push(mobile::sheet_row(t, glyph("Type"), "Select text", false).key("message-sheet-select").on_press(move |s: &mut State, tx: &mut Tx| s.start_message_select(&select, tx)));
    }
    if s.keeps_notes(&sheet.session) && !sheet.excerpt.text.is_empty() {
        let save = sheet.clone();
        rows.push(mobile::sheet_row(t, glyph("Note"), "Save to Notes", false).key("message-sheet-save-note").on_press(move |s: &mut State| s.save_sheet_message(&save)));
    }
    if let Some(typed) = sheet.edit.clone() {
        let session = sheet.session.clone();
        rows.push(mobile::sheet_row(t, glyph("Edit"), "Edit", false).key("message-sheet-edit").on_press(move |s: &mut State, tx: &mut Tx| {
            s.close(MESSAGE_SHEET);
            (lenses.edit_message)(s, &session, typed.clone(), tx);
        }));
        rows.extend(crate::chat_fork::message_row(s, t, &sheet.session, &sheet.message_id));
    }
    if sheet.retry {
        let session = sheet.session.clone();
        rows.push(mobile::sheet_row(t, glyph("RotateCcw"), "Retry", false).key("message-sheet-retry").on_press(move |s: &mut State| {
            s.close(MESSAGE_SHEET);
            (lenses.retry)(s, &session);
        }));
    }
    crate::phone::sheet(MESSAGE_SHEET, title.to_owned(), s)
        .child(rune::col().w_full().items_stretch().children(rows))
        .build(t, window, layer);
}

/// Records where the visible chat's Notes list and cards stand, for the chip's drop. Only its own
/// cards: a new note goes into its record, so above the notes of the sessions before a switch.
fn note_zone(s: &State, cx: &rune::Cx<State>, chat: &str) -> Option<NoteZone> {
    let list = cx.layout(&format!("notes-list-{chat}"))?;
    let cards = s.own_notes(chat).iter().filter_map(|note| cx.layout(&format!("note-card-{}", note.id))).collect();
    Some(NoteZone { chat: chat.to_owned(), list, cards })
}

/// "Add to context" over the chat's text selection, once the press making it lets go.
pub(crate) fn selection_layer(s: &State, t: &'static Tokens, cx: &rune::Cx<State>, phone: bool, layer: &mut Vec<El>) {
    // Recorded with or without a selection: the phone sheet's Save to Notes reads it too.
    s.session.chat.selection.phone.set(phone);
    let Some(held) = s.session.chat.selection.held.as_ref() else {
        s.session.chat.selection.note_zone.replace(None);
        return;
    };
    let transcript = cx.layout(&format!("chat-transcript-{}", held.session));
    s.session.chat.selection.laid_out.replace(transcript.map(|_| held.session.clone()));
    // The phone has no Notes panel beside the chat, so nothing to drop on.
    s.session.chat.selection.note_zone.replace(if phone { None } else { note_zone(s, cx, &held.session) });
    // Shown once the press making the selection lets go; after a clear only for the press
    // on the button that cleared it.
    if held.dragging || (held.cleared && !s.session.chat.selection.hover && s.session.chat.selection.note_drag.is_none()) || !crate::chat_view::composer_shown(s, &held.session) {
        return;
    }
    let Some(transcript) = transcript else { return };
    let height = if phone { 44.0 } else { ui::chat::selection::BUTTON_HEIGHT };
    let at = if held.cleared {
        s.session.chat.selection.anchor.get()
    } else {
        let at = ui::chat::selection::anchor(&cx.selection_rects(), transcript, height);
        s.session.chat.selection.anchor.set(at);
        at
    };
    let Some(at) = at else { return };
    let mac = s.shortcuts.platform.mac;
    let notes = s.keeps_notes(&held.session);
    let drag = (!phone && notes).then_some(|s: &mut State, d: &Drag, tx: &mut Tx| s.selection_note_drag(d, tx));
    crate::view::push_floating(layer, ui::chat::selection::button(
        t,
        at,
        phone,
        mac,
        notes,
        |s: &mut State, tx: &mut Tx| {
            s.add_selection_context(tx);
        },
        |s: &mut State, tx: &mut Tx| {
            s.save_selection_note(tx);
        },
        |s: &mut State, on| s.selection_button_hover(on),
        drag,
    ));
}

#[cfg(test)]
#[path = "chat_select_tests.rs"]
mod tests;
