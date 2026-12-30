//! The sentence box: a person says when and what, and a member sets the routine up. The member's
//! Routines tab has one, and so does Schedule, where the foot picks who gets the sentence.

use model::crew_routines::{MAX_ASK_BYTES, Whose, clip_bytes};
use rune::{El, TextEdit, TextStyle, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::WsError;
use ui::overlay::FieldMenu;
use ui::paint::shadows;
use ui::pointer::TOUCH_TARGET;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use super::page::{is_small_phone, window_width};
use super::routine_commands::words;
use super::routines::who::{self, AskTo};
use super::routines::{Act, RoutinesUi};
use super::schedule::small;
use crate::State;
use crate::ids::now_ms;

/// What the sentence box says under itself after a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AskNote {
    Sending,
    Sent,
    Failed(String),
}

/// Whose sentence box it is. Each keeps its own words while another one is on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AskOf {
    /// Schedule's, whose foot picks a teammate or a group.
    #[default]
    Schedule,
    /// The one on this member's Routines tab.
    Member(String),
}

/// A sentence on its way: the request, and the words it was sent with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asking {
    tag: u64,
    sentence: String,
}

/// A box that is not on screen, with its words.
pub(crate) struct KeptAsk {
    whose: Option<Whose>,
    text: TextEdit,
    note: Option<AskNote>,
    asking: Option<Asking>,
}

impl RoutinesUi {
    /// Put the box of `of` on screen and keep the words of the one that was.
    fn hold_ask(&mut self, of: AskOf) {
        if self.ask_of == of {
            return;
        }
        let was = std::mem::replace(&mut self.ask_of, of);
        let left = KeptAsk {
            whose: self.ask_whose.take(),
            text: std::mem::take(&mut self.ask),
            // Its answer comes while another box is on screen, so this one is not held up by it.
            note: self.ask_note.take().filter(|note| *note != AskNote::Sending),
            asking: self.asking.take(),
        };
        if !left.text.text.trim().is_empty() {
            self.asks.insert(was, left);
        }
        if let Some(kept) = self.asks.remove(&self.ask_of) {
            (self.ask_whose, self.ask, self.ask_note, self.asking) = (kept.whose, kept.text, kept.note, kept.asking);
        }
    }
}

impl State {
    /// The sentence box of a member's Routines tab, with what was typed there before.
    pub(crate) fn hold_ask_for(&mut self, member: &str) {
        let ui = &mut self.crew_ui.routines;
        ui.hold_ask(AskOf::Member(member.to_owned()));
        ui.ask_whose = Some(Whose::Member(member.to_owned()));
    }

    /// Send the sentence to the teammate `by`, for a routine of theirs or of a group.
    pub(crate) fn send_ask(&mut self, by: &str, whose: Whose) {
        let text = self.crew_ui.routines.ask.text.trim().to_owned();
        if text.is_empty() || self.routines_locked() || self.crew_ui.routines.ask_note == Some(AskNote::Sending) {
            return;
        }
        self.crew_ui.routines.ask_whose = Some(whose.clone());
        if whose.member().is_some() {
            self.crew.last_member = Some(by.to_owned());
            self.persist_crew();
        }
        self.crew_ui.routines.ask_note = Some(AskNote::Sending);
        let mut payload = json!({"memberId": by, "text": &text});
        if let Whose::Group(group) = &whose {
            payload["forGroup"] = json!(group);
        }
        let sent = self.routine_command("crew_routine_ask", payload, Act::Ask { by: by.to_owned(), whose });
        self.crew_ui.routines.asking = Some(Asking { tag: sent, sentence: text });
    }

    /// Who the box on Schedule sends to: the one picked there, else the member last used on
    /// this device, else the first.
    pub(crate) fn schedule_ask(&self) -> Option<AskTo<'_>> {
        let held = match self.crew_ui.routines.ask_whose.as_ref() {
            None => None,
            Some(Whose::Member(id)) => self.crew.members.iter().find(|m| m.id == *id).map(AskTo::member),
            Some(Whose::Group(id)) => {
                who::groups_to_ask(self).into_iter().find(|group| group.id == *id).and_then(|group| AskTo::group(self, group))
            }
        };
        held.or_else(|| self.crew.ask_target().map(AskTo::member))
    }

    /// Schedule came on screen: its box has the words that were typed there, for the member picked
    /// there. An empty one starts on the member last used.
    pub(crate) fn enter_schedule(&mut self) {
        let last = self.crew.ask_target().map(|m| Whose::Member(m.id.clone()));
        let ui = &mut self.crew_ui.routines;
        ui.hold_ask(AskOf::Schedule);
        if ui.ask.text.trim().is_empty() && ui.ask_whose != last {
            ui.ask_whose = last;
            ui.ask_note = None;
        }
    }

    /// The sentence on Schedule is for somebody else, as it stands.
    pub(crate) fn ask_someone_else(&mut self, whose: Whose) {
        let ui = &mut self.crew_ui.routines;
        if ui.ask_note != Some(AskNote::Sending) {
            ui.ask_whose = Some(whose);
            ui.ask_note = None;
        }
    }

    pub(super) fn asked(&mut self, by: &str, whose: Whose, tag: u64, result: Result<Option<Value>, WsError>) {
        let name = self.crew.members.iter().find(|m| m.id == by).map_or(by, |m| m.name.as_str());
        let note = match &result {
            Ok(_) => AskNote::Sent,
            // The sentence stands there still, with its button.
            Err(e) if e.code == "CREW_MEMBER_BUSY" => AskNote::Failed(format!("{name} is busy.")),
            Err(e) => AskNote::Failed(words(e)),
        };
        let ui = &mut self.crew_ui.routines;
        let on_screen = (&mut ui.ask, &mut ui.ask_note, &mut ui.asking);
        let kept = ui.asks.values_mut().map(|kept| (&mut kept.text, &mut kept.note, &mut kept.asking));
        let sent_from = std::iter::once(on_screen)
            .chain(kept)
            .find(|(_, _, asking)| matches!(asking, Some(asking) if asking.tag == tag));
        let Some((text, said, asking)) = sent_from else { return };
        let Some(Asking { sentence, .. }) = asking.take() else { return };
        // Words typed since are for another routine, and this answer is not about them.
        if text.text.trim() == sentence {
            if result.is_ok() {
                text.clear();
            }
            *said = Some(note);
        }
        if result.is_ok() {
            ui.asked.insert(whose, (sentence, now_ms()));
        }
        ui.asks.retain(|_, kept| !kept.text.text.trim().is_empty());
    }
}

/// The words of the foot while there is nothing to say about a sentence that was sent. A group is
/// named before them, because its faces alone don't say which one it is.
pub(super) fn first_words(to: &AskTo) -> String {
    let words = format!("{} sets it up and shows it to you first", to.by.name);
    to.group.map_or(words.clone(), |group| format!("{} · {words}", group.name))
}

const NOTE: &str = "crew-routine-ask-note";
const OPEN: &str = "crew-routine-ask-open";
const OPEN_CHAT: &str = "Open chat";

fn foot_font(phone: bool) -> TextStyle {
    sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0)
}

/// What of a phone's window is not there for words beside "Use a form": the sides of the page and of
/// the foot, the button and the gap, and with a picker its face, its chevron and what is between.
const BESIDE_FORM: f32 = 175.0;
const BESIDE_PICKER: f32 = 239.0;
/// How much less of it a small phone has.
const SMALLER: f32 = 28.0;

/// The foot of the box on a phone while it tells how a sentence went. It is as tall as before the
/// sentence was sent, and the picker and "Use a form" stay where they are: nothing under the box moves.
/// Only a reason that has no room between the two stands under them.
fn told_on_phone(t: &'static Tokens, to: &AskTo, note: &AskNote, whom: Option<El>, form: El) -> El {
    let c = &t.colors;
    let name = &to.by.name;
    let picks = whom.is_some();
    let small_phone = is_small_phone();
    let (link, inset) = (sans(15.0, 500.0, 18.0), if small_phone { 0.0 } else { 4.0 });
    // "Open chat" is whole between the two, and a long name in the picker gives way to it.
    let least = rune::text::advance(OPEN_CHAT, link).ceil() + 2.0 * inset;
    let say = |words: String, ink| text(words).key(NOTE).role("status").font(foot_font(true)).color(ink).wrap().min_w(0.0);
    let (mut between, mut under) = (None, None);
    match note {
        // The picker says who gets it.
        AskNote::Sending => {
            let words = if picks { "Sending…".to_owned() } else { format!("Sending to {name}…") };
            between = Some(say(words, c.muted_foreground));
        }
        // The member may answer with a question instead of a routine: that is in the chat.
        AskNote::Sent => {
            let words = if picks { "Sent.".to_owned() } else { format!("Sent to {name}.") };
            let member = to.by.id.clone();
            let open = col()
                .key(OPEN)
                .role("button")
                .label(format!("Open chat with {name}"))
                .min_h(TOUCH_TARGET)
                .min_w(0.0)
                .px(inset)
                .justify_center()
                .radius(6.0)
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .hover(c.foreground.alpha(0.04))
                .child(say(words, c.muted_foreground))
                .child(text(OPEN_CHAT).font(link).color(c.foreground).single_line())
                .on_press(move |s: &mut State| s.open_member_here(&member));
            between = Some(open);
        }
        AskNote::Failed(why) => {
            let taken = if picks { BESIDE_PICKER + rune::text::advance(to.owner().name(), foot_font(true)) } else { BESIDE_FORM };
            let taken = if small_phone { taken - SMALLER } else { taken };
            // Two lines are as tall as the button, and a line seldom breaks at its very end.
            let fits = window_width().is_none_or(|width| rune::text::advance(why, foot_font(true)) <= 1.6 * (width - taken));
            let said = say(why.clone(), c.destructive);
            if fits {
                between = Some(said);
            } else {
                under = Some(said.w_full().pr(8.0).pb(10.0));
            }
        }
    }
    let line = row()
        .w_full()
        .min_h(TOUCH_TARGET)
        .gap(if small_phone { 4.0 } else { 8.0 })
        .items_center()
        .children(whom)
        .child(row().key("between").grow(1.0).min_w(least).children(between))
        .child(form.shrink_by(0.0));
    col().w_full().pl(16.0).pr(8.0).child(line).children(under)
}

/// The sentence box: a raised one-line field over a foot that says what happens to it. `whom`
/// begins the foot on a page that is not about one member: it says who sets the routine up, and
/// picks another. While that is all the foot has to say, it stays on one line.
pub(super) fn ask(s: &State, t: &'static Tokens, to: &AskTo, phone: bool, whom: Option<El>) -> El {
    let m = to.by;
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let sending = ui.ask_note == Some(AskNote::Sending);
    let locked = s.routines_locked() || sending;
    // The one line of a phone's field has no room for more.
    let small_phone = phone && is_small_phone();
    let hint = match phone {
        false => "Every Friday at 17:00, send me a summary of the week",
        true if small_phone => "Every Friday, list the sales",
        true => "Every Friday, send me the sales",
    };
    let new = to.whose();
    let send = {
        let (by, whose) = (m.id.clone(), new.clone());
        move |s: &mut State| s.send_ask(&by, whose.clone())
    };
    let submit = send.clone();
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
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| submit(s));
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
            .child(field)
            .child(
                Button::icon_only(&i::ARROW_UP, format!("Send to {}", m.name), ButtonSize::IconSm)
                    .variant(ButtonVariant::Composer)
                    .side(if phone { 36.0 } else { 32.0 })
                    .reach(if phone { TOUCH_TARGET } else { 32.0 })
                    .disabled(locked || ui.ask.text.trim().is_empty())
                    .build(t)
                    .key("crew-routine-ask-send")
                    .on_press(send),
            ),
        &t.shadows.shadow_control,
    );
    let form = Button::new("Use a form")
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(s.routines_locked())
        .build(t)
        .key("crew-routine-new")
        .on_press(move |s: &mut State| s.new_routine_for(new.clone()));
    // Room for who sets it up.
    let form = if small_phone { form.px(10.0) } else { form };
    if let Some(note) = ui.ask_note.as_ref().filter(|_| phone) {
        return boxed(t, card, told_on_phone(t, to, note, whom, form));
    }
    let note = match &ui.ask_note {
        // On a phone there is room for one line beside the button, as on Schedule.
        None if phone => whom.is_none().then(|| (format!("{} sets it up", m.name), c.muted_foreground)),
        None => whom.is_none().then(|| (format!("{}.", first_words(to)), c.muted_foreground)),
        Some(AskNote::Sending) => Some((format!("Sending to {}…", m.name), c.muted_foreground)),
        Some(AskNote::Sent) => {
            Some((format!("Sent to {}. You'll check it here before it's on.", m.name), c.muted_foreground))
        }
        Some(AskNote::Failed(why)) => Some((why.clone(), c.destructive)),
    };
    let note = note.map(|(words, ink)| {
        text(words)
            .key(NOTE)
            .role("status")
            .font(foot_font(phone))
            .color(ink)
            .wrap()
            .grow(1.0)
            .min_w(if phone { 140.0 } else { 180.0 })
    });
    let alone = note.is_none();
    // The member may answer with a question instead of a routine: that is in the chat.
    let chat = (ui.ask_note == Some(AskNote::Sent)).then(|| {
        let member = m.id.clone();
        small(t, OPEN_CHAT, ButtonVariant::Ghost, phone)
            .key(OPEN)
            .on_press(move |s: &mut State| s.open_member_here(&member))
    });
    let foot = row()
        .w_full()
        .min_h(36.0)
        .pl(16.0)
        .pr(8.0)
        .gap(if small_phone { 4.0 } else { 8.0 })
        .items_center();
    let foot = if alone { foot.justify_between() } else { foot.flex_wrap() };
    boxed(t, card, foot.children(whom).children(note).children(chat).child(form))
}

fn boxed(t: &Tokens, card: El, foot: El) -> El {
    let c = &t.colors;
    col()
        .key("crew-routine-ask-box")
        .w_full()
        .radius(20.0)
        .border(0.5, c.border)
        .fill(c.muted)
        .child(card)
        .child(foot)
}
