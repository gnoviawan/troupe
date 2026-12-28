//! What stands where a chat of Crew will be, until it is there: a new teammate getting ready, the
//! shape of a conversation, or why the chat did not open.

use model::crew::{CrewMemberView, CrewPage, MemberChat};
use model::crew_box_words::{self as words, Chat};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::bubble::BUBBLE_TEXT;
use ui::base::skeleton::skeleton;
use ui::composer::talk::{MessageBox, Strip, message_box};
use ui::pointer::TOUCH_TARGET;
use ui::type_::{TEXT_BASE, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use super::talk::COLUMN;
use crate::State;

/// A chat that opens within this time shows nothing before it, so the page does not flicker.
const HOLD: f64 = 0.3;

/// The chat the page on screen waits for, and since when.
#[derive(Default)]
pub(crate) struct Wait {
    pub(super) of: Option<String>,
    pub(super) since: f64,
    /// It took longer than [`HOLD`].
    pub(super) long: bool,
}

impl State {
    /// The teammate, or the chat, whose conversation the page has no words of yet.
    fn crew_waits_for(&self) -> Option<&str> {
        if !self.in_crew() {
            return None;
        }
        let read = |chat: &str| self.session.chat.loaded.contains(chat);
        match &self.crew.crew_page {
            CrewPage::Member { id } if !self.crew_ui.about => {
                let failed = matches!(&self.crew.member_chat, MemberChat::Error { member_id, .. } if member_id == id);
                let there = super::member_view::shown_chat(self, id).is_some_and(read);
                (!failed && !there).then_some(id.as_str())
            }
            CrewPage::Chat { session_id } => (!read(session_id)).then_some(session_id.as_str()),
            CrewPage::Group { .. } => self.work_on_screen().filter(|chat| !read(chat)),
            _ => None,
        }
    }

    /// Notes what the page waits for, and shows the shape of a conversation once that takes long.
    /// Whether the screen changes.
    pub(crate) fn crew_wait_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let of = self.crew_waits_for().map(str::to_owned);
        let wait = &mut self.crew_ui.wait;
        if wait.of != of {
            *wait = Wait { of, since: now, long: false };
        }
        if wait.of.is_none() || wait.long {
            return false;
        }
        let due = wait.since + HOLD;
        if now < due {
            tx.wake_at(due);
            return false;
        }
        wait.long = true;
        true
    }
}

/// A teammate's chat on its way.
pub(super) fn opening(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let now = crate::ids::now_ms() as u64;
    if model::crew_intro::is_new(m, &s.rail.live.activity, now) {
        let words = format!("{} is getting ready…", m.name);
        return place("crew-member-opening", words.clone())
            .center()
            .gap(12.0)
            .child(super::member_view::avatar_on_page(s, m, 48.0, ui::crew_face::Motion::Ambient))
            .child(line(t, words, phone));
    }
    shape(s, t, "crew-member-opening", format!("Opening {}'s chat", m.name), phone)
}

fn place(key: &'static str, label: String) -> El {
    col().key(key).role("status").label(label).w_full().grow(1.0).min_h(0.0)
}

fn line(t: &Tokens, words: String, phone: bool) -> El {
    text(words).font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0)).color(t.colors.muted_foreground).wrap()
}

/// Somebody and two lines of what they said, still to come, once the wait is long. They stand where
/// a conversation has them.
fn shape(s: &State, t: &'static Tokens, key: &'static str, label: String, phone: bool) -> El {
    let out = place(key, label).items_center().px(if phone { 16.0 } else { 24.0 }).py(24.0);
    if !s.crew_ui.wait.long {
        return out;
    }
    let bar = |across: f32, high: f32| skeleton(t).w(across).max_w_full().h(high);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .child(row().h(28.0).items_center().child(bar(120.0, 12.0)))
        .child(bar(280.0, 16.0))
        .child(bar(200.0, 16.0));
    let face = skeleton(t).size(28.0, 28.0).radius(14.0).shrink_by(0.0);
    out.child(row().key("crew-chat-shape").w_full().max_w(COLUMN).gap(12.0).items_start().child(face).child(words))
}

/// The message box of a teammate whose chat is on its way, switched off. It comes with the shape,
/// and the real one stands in its place as soon as the chat is known.
pub(super) fn waiting_box(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Option<El> {
    if !s.crew_ui.wait.long || model::crew_intro::is_new(m, &s.rail.live.activity, crate::ids::now_ms() as u64) {
        return None;
    }
    let (side, reach) = if phone { (36.0, TOUCH_TARGET) } else { (32.0, 32.0) };
    let off = |glyph: &'static rune::Icon, label: &'static str, variant: ButtonVariant| {
        let button = Button::icon_only(glyph, label, ButtonSize::IconSm).variant(variant).disabled(true).side(side).reach(reach);
        button.glyph(if phone { 20.0 } else { 18.0 }).build(t)
    };
    let field = text(format!("Message {}", m.name)).font(if phone { TEXT_BASE } else { BUBBLE_TEXT }).color(t.colors.muted_foreground);
    let parts = MessageBox {
        key: "crew-chat-waiting-box".to_owned(),
        field_key: "crew-chat-waiting-field".to_owned(),
        phone,
        one_row: phone,
        busy: false,
        files: None,
        above: None,
        field: field.single_line().truncate().min_h(24.0),
        start: Some(off(&i::PLUS, "Add files or photos", ButtonVariant::Ghost)),
        end: off(&i::ARROW_UP, "Send message", ButtonVariant::Composer),
        strip: Strip {
            key: "crew-chat-waiting-for".to_owned(),
            faces: vec![super::member_view::avatar(s, m, 16.0, ui::crew_face::Motion::Still)],
            words: words::chat(&m.name, Chat::Ready),
            failed: false,
        },
    };
    let boxed = message_box(t, parts).max_w(COLUMN).self_center();
    Some(crate::chat_strips::gutter("crew-chat-waiting-dock".to_owned(), phone, false, 12.0, if phone { 12.0 } else { 18.0 }, boxed))
}

/// Why a chat is not here, and the way to try again.
fn failed(t: &'static Tokens, whose: &str, phone: bool, again: impl Fn(&mut State) + 'static) -> El {
    said(t, format!("{whose} didn't open. Check that your computer is on, then try again."), phone).child(
        Button::new("Try again")
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
            .build(t)
            .key("crew-member-retry")
            .on_press(again),
    )
}

fn said(t: &'static Tokens, words: String, phone: bool) -> El {
    let words = line(t, words, phone).color(t.colors.foreground).key("crew-chat-failed").role("alert").max_w(420.0).align(rune::Align::Center);
    col().w_full().grow(1.0).min_h(0.0).px(16.0).center().gap(12.0).child(words)
}

/// A teammate's chat that the computer did not open.
pub(super) fn not_open(t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let id = m.id.clone();
    failed(t, &format!("{}'s chat", m.name), phone, move |s| s.open_crew_member(&id))
}

/// What a page of Crew draws while the messages of `session` are not here, or None in Code, where
/// a chat is a tab.
pub(crate) fn instead_of_chat(s: &State, t: &'static Tokens, session: &str, phone: bool) -> Option<El> {
    if !s.in_crew() {
        return None;
    }
    let error = s.session.chat.restore.error(session).is_some();
    let drawn = s.crew_member_for_chat(session);
    if let Some(m) = drawn.filter(|_| matches!(s.crew.crew_page, CrewPage::Member { .. })) {
        if !error {
            return Some(opening(s, t, m, phone));
        }
        let (id, chat) = (m.id.clone(), session.to_owned());
        return Some(failed(t, &format!("{}'s chat", m.name), phone, move |s| {
            s.retry_restore(&chat);
            s.open_crew_member(&id);
        }));
    }
    if s.crew.open_chat() != Some(session) && drawn.is_none() {
        return None;
    }
    if !error {
        return Some(shape(s, t, "crew-chat-opening", "Opening the chat".to_owned(), phone));
    }
    // A teammate's work is in no list at all.
    if s.in_history(session) == Some(false) && !s.crew.only_to_read(session) {
        return Some(said(t, "This chat is not on your computer any more.".to_owned(), phone));
    }
    let chat = session.to_owned();
    Some(failed(t, "This chat", phone, move |s| s.retry_restore(&chat)))
}
