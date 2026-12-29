//! The top of a chat a teammate has apart from their own (`apart`): the way back to where the person
//! can write, and the older chat that such a chat took over from. In Crew the way back is in the
//! page's bar. Code has no bar for a chat, so there it is a line over the talk. Both are outside
//! what a question or a request covers.

use model::acp::splice_origin;
use model::crew::{CrewMemberView, WorkspaceMode};
use model::crew_places::{Place, Seat};
use model::crew_route;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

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

/// What stands over the talk of a chat apart: its bar in Code, then the way to the older chat, when
/// that has more than this page. A teammate's own chat has only the second.
/// A window of the chat alone opens nothing else, so it has neither.
pub(crate) fn top(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Vec<El> {
    if s.route != Route::Workspace {
        return Vec::new();
    }
    let bar = s.beside_own(chat).filter(|_| s.crew.mode == WorkspaceMode::Code).map(|seat| in_code(s, t, &seat, phone));
    bar.into_iter().chain(earlier(s, t, chat, phone)).collect()
}

/// The bar in Code. A phone's header names the chat already.
fn in_code(s: &State, t: &'static Tokens, seat: &Seat<'_>, phone: bool) -> El {
    let c = &t.colors;
    let back = match seat.member {
        Some(member) => open_own(t, seat.chat, member, phone),
        None => {
            let chat = seat.chat.to_owned();
            button(t, seat.chat, "Back".to_owned(), phone).on_press(move |s: &mut State| s.leave_apart_in_code(&chat))
        }
    };
    let bar = row()
        .key("code-crew-apart-bar")
        .w_full()
        .min_h(if phone { 52.0 } else { 44.0 })
        .px(16.0)
        .gap(8.0)
        .items_center()
        .shrink_by(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    if phone {
        return bar.child(back);
    }
    let title = s.work_title(seat.chat).unwrap_or_default();
    let face = seat.member.map(|member| super::member_view::avatar(s, member, 20.0, ui::crew_face::Motion::Still));
    bar.children(face)
        .child(text(title).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .child(el().grow(1.0))
        .child(back)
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
