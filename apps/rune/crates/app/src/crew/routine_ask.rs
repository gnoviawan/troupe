//! The sentence box: a person says when and what, and a member sets the routine up. The member's
//! Routines tab has one, and so does Schedule, where a picker says who gets the sentence.

use model::crew::CrewMemberView;
use model::crew_routines::{MAX_ASK_BYTES, clip_bytes};
use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::WsError;
use ui::overlay::FieldMenu;
use ui::paint::shadows;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use super::routine_commands::words;
use super::routines::Act;
use crate::State;
use crate::ids::now_ms;

/// What the sentence box says under itself after a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AskNote {
    Sending,
    Sent,
    Failed(String),
}

impl State {
    /// The sentence box belongs to one member: another member starts with an empty one.
    pub(crate) fn hold_ask_for(&mut self, member: &str) {
        let ui = &mut self.crew_ui.routines;
        if ui.ask_member.as_deref() != Some(member) {
            ui.ask_member = Some(member.to_owned());
            ui.ask = TextEdit::default();
            ui.ask_note = None;
            ui.asking = None;
        }
    }

    pub(crate) fn ask_for_routine(&mut self, member: &str) {
        let text = self.crew_ui.routines.ask.text.trim().to_owned();
        if text.is_empty() || self.routines_locked() || self.crew_ui.routines.ask_note == Some(AskNote::Sending) {
            return;
        }
        self.crew_ui.routines.ask_member = Some(member.to_owned());
        self.crew.last_member = Some(member.to_owned());
        self.persist_crew();
        self.crew_ui.routines.ask_note = Some(AskNote::Sending);
        let sent = self.routine_command(
            "crew_routine_ask",
            json!({"memberId": member, "text": text}),
            Act::Ask(member.to_owned()),
        );
        self.crew_ui.routines.asking = Some(sent);
    }

    /// Who the box on Schedule sends to: the one picked there, else the member last used on
    /// this device, else the first.
    pub(crate) fn schedule_ask_member(&self) -> Option<&CrewMemberView> {
        let held = self.crew_ui.routines.ask_member.as_ref();
        held.and_then(|id| self.crew.members.iter().find(|m| m.id == *id)).or_else(|| self.crew.ask_target())
    }

    /// Schedule came on screen: its box starts on the member last used, without words that were
    /// typed for another.
    pub(crate) fn enter_schedule(&mut self) {
        if let Some(id) = self.crew.ask_target().map(|m| m.id.clone()) {
            self.hold_ask_for(&id);
        }
    }

    /// Another member on Schedule gets the sentence as it stands.
    pub(crate) fn ask_someone_else(&mut self, member: &str) {
        let ui = &mut self.crew_ui.routines;
        if ui.ask_note != Some(AskNote::Sending) {
            ui.ask_member = Some(member.to_owned());
            ui.ask_note = None;
        }
    }

    pub(super) fn asked(&mut self, member: &str, tag: u64, result: Result<Option<Value>, WsError>) {
        let name = self.crew.members.iter().find(|m| m.id == member).map_or(member, |m| m.name.as_str());
        let note = match &result {
            Ok(_) => AskNote::Sent,
            Err(e) if e.code == "CREW_MEMBER_BUSY" => {
                AskNote::Failed(format!("{name} is busy. Try again in a minute."))
            }
            Err(e) => AskNote::Failed(words(e)),
        };
        let ui = &mut self.crew_ui.routines;
        if ui.asking != Some(tag) {
            return;
        }
        ui.asking = None;
        if result.is_ok() {
            let sentence = ui.ask.text.trim().to_owned();
            ui.ask.clear();
            ui.asked.insert(member.to_owned(), (sentence, now_ms()));
        }
        ui.ask_note = Some(note);
    }
}

/// The sentence box: a raised one-line field over a foot that says what happens to it. `whom`
/// is the picker in front of the field on a page that is not about one member.
pub(super) fn ask(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, whom: Option<El>) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let sending = ui.ask_note == Some(AskNote::Sending);
    let locked = s.routines_locked() || sending;
    let size = if phone { 15.0 } else { 14.0 };
    let (hint, rest) = if whom.is_some() {
        (
            format!("Every Friday at 17:00, {} sends me the week's sales", m.name),
            format!("Say who, when and what. {} sets it up and shows you first.", m.name),
        )
    } else {
        (
            "Every Friday at 17:00, send me a summary of the week".to_owned(),
            format!("Say when and what. {} sets it up and shows it to you first.", m.name),
        )
    };
    // The design draws the face of whoever sets it up beside the words.
    let face = whom.is_some().then(|| super::member_view::avatar(s, m, 16.0, ui::crew_face::Motion::Still));
    let (submit, send, new) = (m.id.clone(), m.id.clone(), m.id.clone());
    let field = Input::new(&ui.ask)
        .label(format!("Tell {} what to do and when", m.name))
        .placeholder(hint)
        .coarse(phone)
        .disabled(locked)
        .build(t)
        .key("crew-routine-ask")
        .grow(1.0)
        .min_w(0.0)
        .px(0.0)
        .fill(c.popover.alpha(0.0))
        .border(0.0, c.border)
        .hover_border(c.popover.alpha(0.0))
        .focus_within_ring(0.0, 0.0, c.focus_ring)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.routines.ask)
        .on_input_change(|s: &mut State, _| {
            let ask = &mut s.crew_ui.routines.ask;
            let clipped = clip_bytes(&ask.text, MAX_ASK_BYTES);
            if clipped.len() != ask.text.len() {
                let clipped = clipped.to_owned();
                ask.amend_text(clipped);
            }
        })
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| s.ask_for_routine(&submit));
    let card = shadows(
        row()
            .key("crew-routine-ask-card")
            .w_full()
            .pl(16.0)
            .pr(10.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .radius(20.0)
            .fill(c.popover)
            .children(whom)
            .child(field)
            .child(
                Button::icon_only(&i::ARROW_UP, format!("Send to {}", m.name), ButtonSize::IconSm)
                    .variant(ButtonVariant::Composer)
                    .disabled(locked || ui.ask.text.trim().is_empty())
                    .build(t)
                    .key("crew-routine-ask-send")
                    .on_press(move |s: &mut State| s.ask_for_routine(&send)),
            ),
        &t.shadows.shadow_control,
    );
    let (foot, ink) = match &ui.ask_note {
        None => (rest, c.muted_foreground),
        Some(AskNote::Sending) => (format!("Sending to {}…", m.name), c.muted_foreground),
        Some(AskNote::Sent) => {
            (format!("Sent to {}. You'll check it here before it's on.", m.name), c.muted_foreground)
        }
        Some(AskNote::Failed(why)) => (why.clone(), c.destructive),
    };
    // The member may answer with a question instead of a routine: that is in the chat.
    let chat = (ui.ask_note == Some(AskNote::Sent)).then(|| {
        let member = m.id.clone();
        Button::new("Open chat")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .build(t)
            .key("crew-routine-ask-open")
            .min_h(if phone { 44.0 } else { 28.0 })
            .on_press(move |s: &mut State| s.open_crew_member(&member))
    });
    let foot = row()
        .w_full()
        .min_h(36.0)
        .pl(16.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .children(face)
        .child(
            text(foot)
                .key("crew-routine-ask-note")
                .role("status")
                .font(sans(size - 2.0, 400.0, 18.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(180.0),
        )
        .children(chat)
        .child(
            Button::new("Set it up yourself")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .disabled(s.routines_locked())
                .build(t)
                .key("crew-routine-new")
                .min_h(if phone { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.new_routine(&new)),
        );
    col()
        .key("crew-routine-ask-box")
        .w_full()
        .radius(20.0)
        .border(0.5, c.border)
        .fill(c.muted)
        .child(card)
        .child(foot)
}
