//! Hand-offs in a member's chat: the rows that say who asked and what came back, and under a
//! reply the card with what its turn handed to others.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_handoffs::by_chat_turn;
use model::crew_posts::{HandOff, Kind, Post};
use model::crew_rooms::{Cause, Turn, TurnState};
use rune::{El, Span, col, icon, row, text};
use theme::Tokens;

use super::group_transcript::Page;
use super::handoffs::own_room;
use super::rooms::GroupRoom;
use super::talk::Look;
use crate::State;

/// The words under a member's name start here.
const INDENT: f32 = 44.0;

/// Which group the host's posts in one member's chat are about.
#[derive(Clone, Copy)]
pub(super) struct Posts<'a> {
    s: &'a State,
    /// The member's hand-offs.
    room: Option<&'a GroupRoom>,
}

impl<'a> Posts<'a> {
    pub fn of(s: &'a State, member: &CrewMemberView) -> Self {
        Self { s, room: s.crew_ui.rooms.group(&own_room(&member.id)) }
    }

    /// The group a post is about, while it exists. Its turn says which one; without that it is the
    /// only group of that name.
    pub fn group(self, turn: Option<&str>, name: &str) -> Option<&'a CrewGroupView> {
        let known = self.room.and_then(|room| room.room.turns().find(|t| t.chat_turn_id.is_some() && t.chat_turn_id.as_deref() == turn));
        if let Some(turn) = known {
            return self.s.group_named(turn.group_id.as_deref()?);
        }
        // A group that was renamed since still has the turn, once its page was open.
        let id = turn.and_then(|turn| turn.strip_prefix("crew-"));
        let has = |group: &&CrewGroupView| {
            let held = self.s.crew_ui.rooms.group(&group.id);
            id.is_some_and(|id| held.is_some_and(|held| held.room.turn(id).is_some()))
        };
        if let Some(group) = self.s.crew.groups.iter().find(has) {
            return Some(group);
        }
        let mut named = self.s.crew.groups.iter().filter(|group| group.name.split_whitespace().eq(name.split_whitespace()));
        named.next().filter(|_| named.next().is_none())
    }

    /// The group whose conversation the turn of this post was a part of, while it exists.
    pub fn in_group(self, post: &Post<'_>, id: &str) -> Option<&'a CrewGroupView> {
        let turn = model::crew_posts::turn_id(id);
        let says = post.hand_off(|name| self.group(turn.as_deref(), name).is_some());
        let name = if post.kind == Kind::Group { Some(post.name) } else { says.and_then(|says| says.group()) };
        self.group(turn.as_deref(), name?)
    }
}

/// What the turns of one member's chat handed to others.
pub(super) struct HandedOff<'a> {
    s: &'a State,
    t: &'static Tokens,
    member: &'a CrewMemberView,
    pub posts: Posts<'a>,
    /// Stands for the member's chat where a group's page has its group.
    held: CrewGroupView,
    phone: bool,
    /// The chat they have with the person, and not one that is only to read.
    own: bool,
    /// The group the chat is for. Its page is the one this chat lies over.
    here: Option<&'a str>,
    /// Every hand-off is a row where it was made, and what was asked stands under its marker.
    all: bool,
    /// Not drawn yet, by the chat's turn id.
    left: BTreeMap<&'a str, Vec<&'a Turn>>,
    /// The chat turn whose reply is being read.
    turn: Option<String>,
}

impl<'a> HandedOff<'a> {
    pub fn of(s: &'a State, t: &'static Tokens, member: &'a CrewMemberView, session: &'a str, phone: bool) -> Self {
        let posts = Posts::of(s, member);
        let mut left = posts.room.map(|room| by_chat_turn(room.room.turns(), &member.id)).unwrap_or_default();
        super::works_group::leave_to_cards(s, session, &mut left);
        let held = CrewGroupView::new(own_room(&member.id), member.name.clone(), Vec::new());
        let own = !s.crew.only_to_read(session);
        let here = s.crew.seat(session).and_then(|seat| seat.place.group());
        Self { s, t, member, posts, held, phone, own, here, all: s.crew.detailed || !own, left, turn: None }
    }

    /// The reply before a message is over: what its turn handed off, then the message's own turn.
    pub fn next(&mut self, turn: Option<String>) -> Option<El> {
        let ended = std::mem::replace(&mut self.turn, turn)?;
        let rows = self.left.remove(ended.as_str()).unwrap_or_default();
        self.draw(&ended, Some(&ended), &rows).map(indented)
    }

    /// [`HandedOff::next`] where nobody sees it: the turn that is over was in a group, and the
    /// group's page has what it handed off.
    pub fn skip(&mut self, turn: Option<String>) {
        if let Some(ended) = std::mem::replace(&mut self.turn, turn) {
            self.left.remove(ended.as_str());
        }
    }

    /// Where all is shown, what the turn handed off before the message at `at`: like its tool calls,
    /// these stand under the name and above the words that came after them (mockup 13).
    pub fn before(&mut self, at: f64) -> Option<El> {
        if !self.all {
            return None;
        }
        let turn = self.turn.as_deref()?;
        let left = self.left.get_mut(turn)?;
        let made = left.partition_point(|row| row.created_at as f64 <= at);
        let rows: Vec<&'a Turn> = left.drain(..made).collect();
        self.draw(&rows.first()?.id, None, &rows)
    }

    /// What goes on and belongs to no message that is here. What is done is in Activity, and in
    /// Simple what goes on in a group is in the group. Work apart from the talk has nothing of it.
    pub fn rest(&mut self) -> Option<El> {
        let room = self.posts.room.filter(|_| self.own)?;
        let in_group = |turn: &Turn| turn.group_id.as_deref().and_then(|id| self.s.group_named(id)).is_some();
        // What they asked for in a chat apart is not of this talk. Activity has it.
        let here = |turn: &Turn| (self.s.crew.detailed || !in_group(turn)) && self.s.asked_apart(turn).is_none();
        let goes_on = |turn: &&Turn| here(turn) && (turn.open() || !room.room.open_below(&turn.id).is_empty());
        let rows: Vec<&Turn> = std::mem::take(&mut self.left).into_values().flatten().filter(goes_on).collect();
        self.draw("rest", None, &rows).map(indented)
    }

    /// These hand-offs, and the way on when the chat's `turn` is the one that hit the limit: outside
    /// a group no other page has that. A chat apart has it under the talk (`apart::dock`).
    fn draw(&self, id: &str, turn: Option<&str>, rows: &[&Turn]) -> Option<El> {
        let page = Page::own(self.s, self.t, &self.held, self.posts.room?, self.phone);
        let key = format!("crew-hand-offs-{id}");
        let limit = |t: &&Turn| t.cause == Cause::Cap && t.group_id.is_none() && t.can_continue;
        let limit = turn.filter(|_| self.own).and_then(|turn| page.room.room.turns().filter(limit).find(|t| t.chat_turn_id.as_deref() == Some(turn)));
        let mut limit = limit.map(|turn| super::group_turn::limit(&page, turn));
        let body = if self.all {
            let rows = super::group_plan::asked_rows(&page, rows.iter().copied());
            (!rows.is_empty()).then(|| col().key(key.clone()).w_full().children(rows))
        } else {
            let went = rows.iter().copied().filter(|turn| turn.state != TurnState::Refused);
            super::group_plan::plan(&page, &key, &self.member.name, went, &mut limit)
        };
        (body.is_some() || limit.is_some())
            .then(|| col().key(format!("{key}-under")).w_full().gap(8.0).children(body).children(limit))
    }

    /// The row that stands for a post about a group or a hand-off. None for any other post.
    pub fn marker(&self, post: &Post<'_>, id: &str, time: &str) -> Option<El> {
        let turn = model::crew_posts::turn_id(id);
        let says = post.hand_off(|name| self.posts.group(turn.as_deref(), name).is_some());
        let (words, place) = match (post.kind, says) {
            (Kind::Group, None) => {
                // The detailed view names the kind of turn too (mockup 13).
                let lead = if self.s.crew.detailed { "Group · " } else { "" };
                (format!("{lead}{}", post.name), Some(post.name))
            }
            (_, Some(says)) => {
                let words = says.words(&self.member.name);
                (says.group().map_or_else(|| words.clone(), |group| format!("{words} · {group}")), says.group())
            }
            _ => return None,
        };
        let group = place.and_then(|name| self.posts.group(turn.as_deref(), name));
        let group = group.filter(|group| self.here != Some(group.id.as_str()));
        let slug = if post.kind == Kind::Group { "group" } else { "hand-off" };
        let line = self.line(id, ui::chat::crew_post::glyph(post), words, time, group);
        let mut out = col().key(format!("crew-{slug}-marker-{id}")).w_full().gap(4.0).child(line);
        // A person's words are a message of their own, and the host's word that they may go on is
        // all in the row.
        let told = says.is_some_and(|says| !matches!(says, HandOff::More { .. }));
        if told && self.all && !post.body.is_empty() {
            let key = format!("crew-{slug}-marker-body-{id}");
            let answers = matches!(says, Some(HandOff::Replies { .. } | HandOff::Limit { .. }));
            out = out.child(if answers {
                let (words, names) = answered(post.body);
                super::transcript::post_body(self.t, key, &words, self.phone).spans(names)
            } else {
                // What it is about and the question are one message.
                super::transcript::post_body(self.t, key, &post.body.replace("\n\n", "\n"), self.phone)
            });
        }
        Some(out)
    }

    /// [`open_line`] in this chat, with its time.
    fn line(&self, id: &str, glyph: &'static rune::Icon, words: String, time: &str, group: Option<&CrewGroupView>) -> El {
        let look = Look { t: self.t, phone: self.phone };
        drawn_line(look, id, glyph, words, Some(time), group.map(|group| (group.id.as_str(), group.name.as_str())))
    }
}

/// The answers in a post, one on a line, and where the name of who answered stands in each. The host
/// writes them for the member, as a list with dashes.
fn answered(body: &str) -> (String, Vec<Span>) {
    let (mut words, mut names) = (String::new(), Vec::new());
    for line in body.lines() {
        if !words.is_empty() {
            words.push('\n');
        }
        let answer = line.strip_prefix("- ");
        if let Some((name, _)) = answer.and_then(|answer| answer.split_once(": ")) {
            names.push(Span::new(words.len(), words.len() + name.len()).weight(500.0));
        }
        words.push_str(answer.unwrap_or(line));
    }
    (words, names)
}

/// One line that opens the group it names, by id and name.
pub(super) fn open_line(look: Look, id: &str, glyph: &'static rune::Icon, words: String, group: Option<(&str, &str)>) -> El {
    drawn_line(look, id, glyph, words, None, group)
}

fn drawn_line(look: Look, id: &str, glyph: &'static rune::Icon, words: String, time: Option<&str>, group: Option<(&str, &str)>) -> El {
    let c = &look.t.colors;
    let whole = time.map_or_else(|| words.clone(), |time| format!("{words} · {time}"));
    let line = row()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words).font(look.small(400.0)).color(c.muted_foreground).single_line().truncate().shrink().min_w(0.0))
        .children(time.map(|time| super::transcript::marker_time(look, time)));
    let Some((to, name)) = group else { return line.w_full() };
    let to = to.to_owned();
    let line = line
        .key(format!("crew-marker-open-{id}"))
        .role("button")
        .label(format!("{whole}. Open {name}"))
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .radius(6.0)
        .hover(c.row_hover)
        .on_press(move |s: &mut State| s.open_group_here(&to));
    // As wide as its words: the rest of the line is not the way to the group.
    let line = if look.phone { line.min_h(44.0) } else { line };
    row().w_full().child(line.shrink().min_w(0.0))
}

fn indented(rows: El) -> El {
    rows.pl(INDENT)
}
