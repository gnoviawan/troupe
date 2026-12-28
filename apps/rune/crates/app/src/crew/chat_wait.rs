//! What stands where a chat of Crew will be, until it is there: a new teammate getting ready, the
//! shape of a conversation, or why the chat did not open.

use model::crew::{CrewMemberView, CrewPage, MemberChat};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::base::skeleton::skeleton;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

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
    /// The teammate, or the chat of a routine, whose conversation the page has no words of yet.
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
            .child(super::member_view::avatar(s, m, 48.0, ui::crew_face::Motion::Ambient))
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

/// Two lines of a conversation still to come, once the wait is long.
fn shape(s: &State, t: &'static Tokens, key: &'static str, label: String, phone: bool) -> El {
    let out = place(key, label).px(if phone { 16.0 } else { 24.0 }).py(24.0).gap(12.0);
    if !s.crew_ui.wait.long {
        return out;
    }
    out.child(row().key("crew-chat-shape").w_full().child(skeleton(t).w(280.0).h(16.0)))
        .child(row().w_full().child(skeleton(t).w(200.0).h(16.0)))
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
    if let Some(m) = s.crew_member_for_chat(session) {
        if !error {
            return Some(opening(s, t, m, phone));
        }
        let (id, chat) = (m.id.clone(), session.to_owned());
        return Some(failed(t, &format!("{}'s chat", m.name), phone, move |s| {
            s.retry_restore(&chat);
            s.open_crew_member(&id);
        }));
    }
    if s.crew.open_chat() != Some(session) {
        return None;
    }
    if !error {
        return Some(shape(s, t, "crew-chat-opening", "Opening the chat".to_owned(), phone));
    }
    if s.in_history(session) == Some(false) {
        return Some(said(t, "This chat is not on your computer any more.".to_owned(), phone));
    }
    let chat = session.to_owned();
    Some(failed(t, "This chat", phone, move |s| s.retry_restore(&chat)))
}
