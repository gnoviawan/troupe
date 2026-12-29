//! The top of a chat a teammate has apart from their own (`apart`): the way back to where the person
//! can write, and the older chat that such a chat took over from. In Crew the way back is in the
//! page's bar. In Code such a chat lies over the tabs, and its bar stands where they were, with an
//! arrow to what it was opened over. Both are outside what a question or a request covers.

use model::acp::splice_origin;
use model::crew::{CrewMemberView, WorkspaceMode};
use model::crew_places::{Place, Seat};
use model::crew_route;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::new_chat::QuickView;
use crate::{Route, State};

/// From how many letters on a name leaves the button. The bar has it at its other end.
const LONG_NAME: usize = 25;

impl State {
    /// To the teammate's own chat. When that is the page before this one it goes back there, as the
    /// arrow does. As a new step it would have an arrow that leads down here again.
    fn leave_for_own(&mut self, member: &str) {
        let own = crew_route::Place::Member { id: member.to_owned(), about: false };
        if self.in_crew() && self.page_from_code().is_none() && self.crew_back_place() == own {
            self.leave_crew_page();
        } else {
            self.open_member_here(member);
        }
    }

    /// The chat that had the work or the talk of this one before it, takes nothing new now, and has
    /// what cannot be read here. The host lists a teammate's chats in the order they began. A talk
    /// that went on with another AI has the newest of them in front of it (`another_ai_view`).
    fn earlier_chat(&self, chat: &str) -> Option<Seat<'_>> {
        let here = self.crew.seat(chat)?;
        let member = here.member?;
        let of = match here.place {
            Place::Personal => Place::Earlier,
            Place::Group(_) => return None,
            place => place,
        };
        let same = |seat: &Seat<'_>| seat.place == of && seat.member.is_some_and(|m| m.id == member.id);
        let before: Vec<Seat<'_>> = self.crew.seats().filter(same).take_while(|seat| seat.chat != chat).filter(|seat| seat.ended).collect();
        // Until the talk is read up to its beginning nobody knows, and a row that goes again would move it.
        let read = self.session.chat.loaded.contains(chat) && !self.session.chat.acp.history_opening(chat);
        if of == Place::Earlier && (!read || self.session.chat.acp.history_cut(chat)) {
            return None;
        }
        let here = before.iter().position(|seat| self.has_in_front(chat, seat.chat)).unwrap_or(before.len());
        before[..here].last().copied()
    }

    /// Whether what was said in `before` stands in the talk of `chat`.
    fn has_in_front(&self, chat: &str, before: &str) -> bool {
        let messages = self.session.chat.acp.messages.get(chat).into_iter().flatten();
        let mut from = messages.filter_map(|message| splice_origin(&message.id));
        from.any(|origin| origin.source_id == before)
    }

    /// This chat, when it is apart from a teammate's own or was that one before.
    fn beside_own(&self, chat: &str) -> Option<Seat<'_>> {
        self.apart(chat).or_else(|| self.crew.seat(chat).filter(|seat| seat.place == Place::Earlier))
    }

    /// The chat of the crew that lies over Code by itself, where a teammate's own chat is a tab.
    pub(crate) fn chat_over_code(&self) -> Option<Seat<'_>> {
        let here = self.crew.mode == WorkspaceMode::Code && self.route == Route::Workspace;
        let Some(QuickView::Chat(chat)) = self.new_chat.quick.as_ref().filter(|_| here) else { return None };
        self.crew.seat(chat).filter(|seat| !seat.is_personal())
    }

    /// Escape does what the arrow does, but not under a question, where somebody can be typing.
    pub(crate) fn escape_chat_over_code(&mut self) -> bool {
        let Some(chat) = self.chat_over_code().map(|seat| seat.chat.to_owned()) else { return false };
        let acp = &self.session.chat.acp;
        if acp.pending_questions.values().any(|q| q.session_id == chat) || acp.pending_elicitations.values().any(|e| e.session_id == chat) {
            return false;
        }
        self.leave_apart_in_code(&chat);
        true
    }

    /// The browser's Back to `chat`, which this chat was opened over. Whether it led there.
    pub(super) fn back_under(&mut self, chat: &str) -> bool {
        let Some(over) = self.chat_over_code().map(|seat| seat.chat.to_owned()) else { return false };
        if !self.is_under(&over, chat) {
            return false;
        }
        self.leave_apart_in_code(&over);
        true
    }

    /// Close a chat that lies over Code, and show what it was opened over.
    fn leave_apart_in_code(&mut self, chat: &str) {
        self.crew_address.up = true;
        let under = self.crew_ui.code_tabs.take_under(chat);
        self.leave_quick_view("close-crew");
        self.new_chat.quick = under;
        self.close_gone_group_tabs();
        // With a project its panes are there again.
        if self.new_chat.quick.is_none() && self.active_project().is_none() {
            self.open_crew_home();
        }
    }
}

fn button(t: &'static Tokens, chat: &str, words: String, phone: bool) -> El {
    let button = Button::new(words).variant(ButtonVariant::Secondary).size(if phone { ButtonSize::Touch } else { ButtonSize::Xs });
    button.build(t).key(format!("crew-apart-back-{chat}")).shrink_by(0.0)
}

/// Opens the teammate's own chat. The page names them in its bar already, a phone in its header.
fn open_own(t: &'static Tokens, chat: &str, member: &CrewMemberView, phone: bool) -> El {
    let whole = format!("Open {}'s chat", member.name);
    let short = phone || member.name.chars().count() >= LONG_NAME;
    let words = if short { "Open chat".to_owned() } else { whole.clone() };
    let id = member.id.clone();
    button(t, chat, words, phone).label(whole).on_press(move |s: &mut State| s.leave_for_own(&id))
}

/// The way back in the bar of Crew's page. Nothing opens somebody who left: a phone has its Back
/// for that, and a desktop gets one here.
pub(super) fn way_back(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Option<El> {
    if let Some(member) = s.beside_own(chat)?.member {
        return Some(open_own(t, chat, member, phone));
    }
    // A page that was opened from Code has "Back to Code" in its bar already.
    let here = !phone && s.page_from_code().is_none();
    here.then(|| button(t, chat, s.leave_crew_page_words().to_owned(), false).on_press(|s: &mut State| s.leave_crew_page()))
}

/// The bar of a chat that lies over Code, in the row the tabs have: the arrow, who it is, what it
/// is, and the way to their own chat. The window's own buttons cover `caption` points of that row.
pub(crate) fn over_code(s: &State, t: &'static Tokens, caption: f32) -> Option<El> {
    let seat = s.chat_over_code()?;
    let bar = super::member_view::bar(t, BAR, false).pl(8.0).pr(6.0);
    let title = title(s, t, &seat, false).shrink();
    let drag = el().grow(1.0).h_full().window_drag();
    let out = bar.child(leave(s, t, seat.chat, false)).child(super::work_view::face(s, t, &seat, 20.0)).child(title).child(drag);
    let own = seat.member.map(|member| open_own(t, seat.chat, member, false));
    Some(out.children(own).children(ui::shell::controls_inset(caption)))
}

/// The same on a phone, in place of the header.
pub(crate) fn phone_head(s: &State, t: &'static Tokens) -> Option<El> {
    let seat = s.chat_over_code()?;
    // Beside a button a title like "Bima's work for teammates" takes two lines.
    let title = col().grow(1.0).min_w(0.0).pl(4.0).child(title(s, t, &seat, true).wrap().max_lines(2));
    let bar = super::member_view::bar(t, BAR, true).child(leave(s, t, seat.chat, true)).child(super::work_view::face(s, t, &seat, 28.0));
    Some(bar.child(title).children(seat.member.map(|member| open_own(t, seat.chat, member, true))))
}

const BAR: &str = "code-crew-apart-bar";

fn leave(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> El {
    let (words, chat) = (s.leave_chat_words(chat), chat.to_owned());
    let arrow = if phone {
        ui::mobile::icon_button(t, &i::CHEVRON_LEFT, words)
    } else {
        let button = Button::icon_only(&i::CHEVRON_LEFT, words, ButtonSize::IconXs).variant(ButtonVariant::Ghost);
        button.build(t).min_w(28.0).min_h(28.0).help(words)
    };
    arrow.key("code-crew-apart-leave").shrink_by(0.0).on_press(move |s: &mut State| s.leave_apart_in_code(&chat))
}

fn title(s: &State, t: &'static Tokens, seat: &Seat<'_>, phone: bool) -> El {
    let words = crate::chat_view::tab_title(s, &super::today::chat_tab(seat.chat)).unwrap_or_default();
    super::member_view::bar_line(words, 500.0, t.colors.foreground, phone).key("code-crew-apart-title").role("heading")
}

/// What stands over the talk of a chat apart: its bar when it is a tab in Code, then the way to the
/// older chat, when that has more than this page. A teammate's own chat has only the second.
/// A window of the chat alone opens nothing else, so it has neither.
pub(crate) fn top(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Vec<El> {
    if s.route != Route::Workspace {
        return Vec::new();
    }
    let tab = s.crew.mode == WorkspaceMode::Code && s.chat_over_code().is_none_or(|over| over.chat != chat);
    let bar = s.beside_own(chat).filter(|_| tab).and_then(|seat| in_tab(s, t, &seat, phone));
    bar.into_iter().chain(earlier(s, t, chat, phone)).collect()
}

/// The bar of a tab, which was a teammate's own chat once. A phone's header names the chat already.
fn in_tab(s: &State, t: &'static Tokens, seat: &Seat<'_>, phone: bool) -> Option<El> {
    let c = &t.colors;
    let member = seat.member?;
    let own = open_own(t, seat.chat, member, phone);
    let bar = row()
        .key(BAR)
        .w_full()
        .min_h(if phone { 52.0 } else { 44.0 })
        .px(16.0)
        .gap(8.0)
        .items_center()
        .shrink_by(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    if phone {
        return Some(bar.child(own));
    }
    let face = super::member_view::avatar(s, member, 20.0, ui::crew_face::Motion::Still);
    Some(bar.child(face).child(title(s, t, seat, false).shrink()).child(el().grow(1.0)).child(own))
}

/// "Earlier work for teammates": a quiet line that opens the chat this one took over from.
fn earlier(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Option<El> {
    let seat = s.earlier_chat(chat)?;
    let c = &t.colors;
    let words = match seat.place {
        Place::Initiative => "Earlier ideas",
        Place::Earlier => "Earlier chat",
        _ => "Earlier work for teammates",
    };
    let to = seat.chat.to_owned();
    let line = row()
        .key("crew-apart-earlier")
        .role("button")
        .min_h(if phone { 44.0 } else { 28.0 })
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(icon(&i::HISTORY, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words).font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 })).color(c.muted_foreground).single_line())
        .on_press(move |s: &mut State| {
            s.open_chat_in_place(&to);
        });
    Some(col().w_full().items_center().shrink_by(0.0).pt(4.0).child(line))
}

#[cfg(test)]
#[path = "apart_bar_tests.rs"]
mod tests;
