//! A group's conversation: what the person wrote on the right, what each member said under their
//! face, and a line for the hand-offs that ran into the limit. One turn is in `group_turn.rs`,
//! what it handed to others in `group_plan.rs`.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_hearing::Hears;
use model::crew_mentions;
use model::crew_requests::ApprovalRequest;
use model::crew_room_words as words;
use model::crew_rooms::{self, Item, Message, Reading, Turn, TurnState};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::markdown::{Hooks, Kept, LinkTarget, Mentions};
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_turn::deciding;
use super::made::Homes;
use super::rooms::GroupRoom;
use super::routines::posted;
use super::talk::{self, Look, Said, steady::{self, Stand}};
use super::talk_seen::Marks;
use crate::State;

/// How near the top the page before this one is read.
const NEAR_TOP: f32 = 240.0;
/// The key of the rows of a conversation.
pub(super) const ENTRIES: &str = "crew-group-entries";
/// The portrait beside a 16 px name.
const PORTRAIT: f32 = 17.0;

/// What everything in one group's transcript reads.
pub(super) struct Page<'a> {
    pub s: &'a State,
    pub t: &'static Tokens,
    pub group: &'a CrewGroupView,
    pub room: &'a GroupRoom,
    pub reading: Reading<'a>,
    /// Nothing here can be stopped, tried again or answered.
    pub locked: bool,
    pub phone: bool,
    /// The hand-offs of a member's own chat, drawn in that chat.
    pub own: bool,
    /// The talk's key, which its scroller and its Copy buttons have.
    pub talk: String,
    /// The turn with the last answer, on a phone.
    pub last: Option<String>,
    /// Markdown hooks by the chat a member wrote in: its files and images are that chat's.
    hooks: RefCell<BTreeMap<String, Kept<State>>>,
    /// Which answer has the files of a turn that this page leaves out.
    homes: OnceCell<Homes>,
}

impl<'a> Page<'a> {
    /// The hand-offs one member made in their own chat. `held` is the group that stands for it.
    pub fn own(s: &'a State, t: &'static Tokens, held: &'a CrewGroupView, room: &'a GroupRoom, phone: bool) -> Self {
        let locked = s.groups_locked().is_some();
        Self { s, t, group: held, room, reading: Reading::default(), locked, phone, own: true, talk: held.id.clone(), last: None, hooks: RefCell::default(), homes: OnceCell::new() }
    }

    pub fn homes(&self) -> &Homes {
        self.homes.get_or_init(|| super::made::homes(self))
    }

    pub fn detailed(&self) -> bool {
        self.s.crew.detailed
    }

    pub fn look(&self) -> Look {
        Look::of(self.s, self.t, self.phone)
    }

    pub fn small(&self, weight: f32) -> rune::TextStyle {
        self.look().small(weight)
    }

    pub fn body(&self, weight: f32) -> rune::TextStyle {
        self.look().body(weight)
    }

    /// A message of this group that can be copied.
    pub fn said<'b>(&'b self, id: &'b str, words: &'b str) -> Said<'b> {
        Said { session: &self.talk, id, words }
    }

    pub fn member(&self, id: &str) -> Option<&CrewMemberView> {
        self.s.crew.members.iter().find(|m| m.id == id)
    }

    /// The crew is known and this member is not on it any more.
    pub fn left(&self, id: &str) -> bool {
        self.s.crew.loaded && self.member(id).is_none()
    }

    /// A member's face. Somebody who left keeps one, at half its ink.
    pub fn face(&self, id: &str, name: &str, side: f32) -> El {
        match self.member(id) {
            Some(m) => super::member_view::avatar_on_page(self.s, m, side, ui::crew_face::Motion::Still),
            None => super::today::initials(self.t, name, side).opacity(0.5),
        }
    }

    pub fn small_button(&self, label: String, variant: ButtonVariant) -> Button {
        Button::new(label).variant(variant).size(if self.phone { ButtonSize::Touch } else { ButtonSize::Xs })
    }

    /// The way to the chat a turn ran in: "Open Raka's work" for one Raka has for the group, also
    /// after they left, else "Open Raka's chat", while Raka is on the crew.
    pub fn open_chat(&self, turn: &Turn) -> Option<El> {
        if let Some(chat) = turn.chat_id.clone().filter(|chat| self.s.crew.only_to_read(chat)) {
            let id = turn.id.clone();
            return Some(
                self.small_button(format!("Open {}'s work", turn.member_name), ButtonVariant::Ghost)
                    .build(self.t)
                    .key(format!("crew-group-open-chat-{}", turn.id))
                    .on_press(move |s: &mut State| s.open_work(&chat, Some(&id))),
            );
        }
        let id = self.member(&turn.member_id)?.id.clone();
        Some(
            self.small_button(format!("Open {}'s chat", turn.member_name), ButtonVariant::Ghost)
                .build(self.t)
                .key(format!("crew-group-open-chat-{}", turn.id))
                .on_press(move |s: &mut State| s.open_member_here(&id)),
        )
    }

    /// A member's Markdown, with the files and images of their chat and the names in it as chips.
    /// `open` while more words come.
    pub fn markdown(&self, turn: &Turn, said: &str, open: bool) -> El {
        let chat = turn.chat_id.as_deref().unwrap_or_default();
        let mut cache = self.hooks.borrow_mut();
        let hooks = cache.entry(chat.to_owned()).or_insert_with(|| Kept::new(&hooks(self.s, self.t, chat, self.look().prose())));
        prose(self.s, self.t, &turn.id, said, open, hooks)
    }
}

/// What somebody on the crew said, with the names in it as chips. It is kept while it would look the
/// same.
pub(super) fn prose(s: &State, t: &'static Tokens, id: &str, said: &str, open: bool, hooks: &Kept<State>) -> El {
    let names: Vec<(&str, &str)> = s.crew.members.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect();
    ui::markdown::kept_prose(t, &format!("md-{id}"), (said, names), open, &hooks.for_message(id), || {
        crew_mentions::linked(said, &s.crew.members.iter().collect::<Vec<_>>())
    })
}

/// The member's face as pixels, for a chip in running text.
pub(super) fn portrait(s: &State, m: &CrewMemberView) -> Option<rune::Pixels> {
    let avatar = m.rest.get("avatar").and_then(serde_json::Value::as_str);
    let image = s.crew_faces.portrait(model::crew_face::Face::of_member(&m.id, avatar), PORTRAIT)?;
    Some(image.pixels().clone())
}

/// The chat's own hooks, plus member links: a chip that opens the member's chat.
pub(super) fn hooks(s: &State, t: &'static Tokens, chat: &str, font: rune::TextStyle) -> Hooks<State> {
    let mut hooks = crate::chat_view::hooks(s, Some(chat).filter(|chat| !chat.is_empty()));
    let faces: BTreeMap<String, Option<rune::Pixels>> =
        s.crew.members.iter().map(|m| (m.id.clone(), portrait(s, m))).collect();
    let mut key = std::collections::hash_map::DefaultHasher::new();
    std::ptr::from_ref(t).hash(&mut key);
    for m in &s.crew.members {
        (&m.id, m.rest.get("avatar").and_then(serde_json::Value::as_str), faces[&m.id].is_some()).hash(&mut key);
    }
    let style = ui::mention_pill(t);
    hooks.mentions = Some(Mentions {
        pill: Rc::new(move |url: &str| faces.get(url.strip_prefix(crew_mentions::SCHEME)?).map(|face| (style, face.clone()))),
        key: key.finish(),
    });
    let open = hooks.on_link.clone();
    hooks.on_link = Rc::new(move |s: &mut State, target: LinkTarget, tx: &mut rune::Tx| {
        if let LinkTarget::Url(url) = &target
            && let Some(id) = url.strip_prefix(crew_mentions::SCHEME)
        {
            s.open_member_here(id);
            return;
        }
        open(s, target, tx);
    });
    if let Some(menu) = hooks.on_link_secondary.clone() {
        hooks.on_link_secondary = Some(Rc::new(move |s: &mut State, url: &str, at: rune::PointerPress, tx: &mut rune::Tx| {
            if !url.starts_with(crew_mentions::SCHEME) {
                menu(s, url, at, tx);
            }
        }));
    }
    hooks.body_font = Some(font);
    hooks
}

pub(super) fn reading<'a>(s: &State, room: &'a GroupRoom) -> Reading<'a> {
    // What somebody began and then tried again has its steps with the newer turn.
    let begun = |turn: &Turn| deciding::has_begun(s, room, turn) && !room.room.retried(&turn.id);
    let mut out = room.room.read(s.crew.detailed, &room.open_chains, |turn| s.turn_shows(turn) || begun(turn));
    if !s.crew.detailed {
        super::works_rounds::leave_out(s, &room.room, &mut out);
    }
    super::works_group::leave_out(s, room, &mut out);
    out
}

fn key(item: &Item) -> String {
    match item {
        Item::Message(message) => format!("crew-group-message-{}", message.id),
        Item::Turn(turn) => format!("crew-group-turn-{}", turn.id),
        Item::Chain { cap, .. } => format!("crew-group-chain-{}", cap.id),
        Item::Deciding(_) => deciding::ROW.to_owned(),
        Item::Stopped(turns) => format!("crew-group-stopped-{}", turns[0].id),
    }
}

/// The row `key` of the talk named `talk`, for a scroll that takes the talk there. It names the column
/// of the rows too, as a row that is far away is laid out only for a scroll that does.
pub(super) fn place(talk: &str, key: &str) -> String {
    format!("{}/{ENTRIES}/{key}", ui::chat::scroll_key(talk))
}

/// The keys of what a group's transcript shows, from the top, without what came before `from`.
pub(super) fn shown_keys(s: &State, group: &str, from: i64) -> Vec<String> {
    let seq = |item: &&Item| match item {
        Item::Message(message) => message.seq,
        Item::Turn(turn) | Item::Chain { cap: turn, .. } => turn.seq,
        Item::Deciding(turns) | Item::Stopped(turns) => turns[0].seq,
    };
    let Some(room) = s.crew_ui.rooms.group(group) else { return Vec::new() };
    reading(s, room).items.iter().filter(|item| seq(item) >= from).map(key).collect()
}

pub(super) fn view(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let mut page = Page {
        s,
        t,
        group,
        room,
        reading: reading(s, room),
        locked: s.groups_locked().is_some() || group.archived,
        phone,
        own: false,
        talk: crew_rooms::scope(&group.id),
        last: None,
        hooks: RefCell::default(),
        homes: OnceCell::new(),
    };
    if phone {
        page.last = deciding::last(&page).unwrap_or_else(|| last_answer(room));
    }
    let look = page.look();
    let (top, bottom) = look.ends();
    let mut content = col()
        .key(ENTRIES)
        .w_full()
        .max_w(look.column())
        .gap(look.gap())
        .pt(top)
        .pb(bottom)
        .growth(rune::GrowthSpec::default())
        .children(room.room.has_more.then(|| earlier(&page)));
    let mut marks = Marks::of(s, look, &page.talk);
    let new_at = s.crew_ui.rooms.reads.new_at(&group.id, &page.reading);
    let mut stands = Vec::new();
    for (n, item) in page.reading.items.iter().enumerate() {
        let (at, said, drawn) = match item {
            Item::Message(message) => (message.at, None, posted::marker(&page, message).unwrap_or_else(|| written(&page, message))),
            Item::Turn(turn) => {
                stands.extend(goes_again(&page, turn));
                let said = turn.said().or(room.room.writing(turn)).and(turn.finished_at.or(turn.started_at));
                (turn.started_at.unwrap_or(turn.created_at), said, super::group_turn::view(&page, turn))
            }
            Item::Chain { cap, turns, open } => (cap.created_at, None, chain(&page, cap, turns, *open)),
            Item::Deciding(turns) => {
                stands.push(Stand::row(deciding::ROW));
                (turns[0].created_at, None, deciding::view(&page, turns))
            }
            Item::Stopped(turns) => (turns[0].created_at, None, deciding::stopped(&page, turns)),
        };
        let lines = match new_at {
            Some(new_at) => marks.lines(at as f64, new_at == Some(n)),
            None => marks.before(at as f64, said.map(|said| said as f64)),
        };
        let drawn = drawn.key(key(item));
        let drawn = match item {
            Item::Message(message) => super::unseen::message(s, drawn, &page.talk, &message.id),
            Item::Turn(turn) => super::reply::marked(s, look, &turn.id, drawn),
            Item::Chain { .. } | Item::Deciding(_) | Item::Stopped(_) => drawn,
        };
        let topic = match item {
            Item::Message(message) if message.new_topic => {
                let line = super::new_topic::line(look, format!("crew-topic-{}", message.id));
                // Code has more room around a message than the talk gives it.
                Some(if look.code { line.pb(12.0) } else { line })
            }
            _ => None,
        };
        content = content.children(lines).children(topic).child(drawn);
    }
    let strays: Vec<&ApprovalRequest> = s.stray_requests(group).filter(|r| s.crew_turn_shows(r)).collect();
    let waiting: Vec<_> = s.stray_chats(&group.id).collect();
    if room.room.is_empty() && strays.is_empty() && waiting.is_empty() {
        return empty(&page);
    }
    // Nothing that holds a card grows or fades: it and the rows by it take their places at once. All
    // requests count, not only this group's, since Code can have two groups side by side.
    let asks = ui::workspace::swapped("crew-group-asks", super::approval_card::shapes(s) + &super::works_rounds::group_shape(s));
    // The talk opens at the "New" line, so the line does not grow in either.
    let news = ui::workspace::swapped("crew-group-new", s.crew_ui.rooms.reads.lines());
    // While a card waits it is pressed where it is drawn, so an answer above it lands at once too.
    // So do the words that it held.
    let held = ui::workspace::swapped("crew-group-held", s.crew_ui.rooms.held());
    // The end of an answer and what it made come in one frame, and nothing under them glides.
    let made = ui::workspace::swapped("crew-group-made", s.made_shape());
    // So do an answer and the row of those who decide, which gives it its place.
    let decide = ui::workspace::swapped("crew-group-decided", deciding::shape(s));
    if asks || news || held || made || decide || room.room.keeps_words() {
        content = content.instant_changes();
    }
    stands.extend(strays.iter().map(|request| Stand::card(&request.request_id)));
    content = content
        .children(strays.into_iter().map(|request| stray(&page, request)))
        .children(waiting.iter().map(|seat| super::work_view::stray_chat(&page, seat)));
    content = talk::near(s, content, &stands);

    let session = page.talk.clone();
    // Code's talks go on as every chat of Troupe does.
    if !look.code {
        let typed = page.reading.items.iter().rev().find_map(|item| match item {
            Item::Message(message) if message.routine.is_none() => Some(message.id.as_str()),
            _ => None,
        });
        content = steady::keep(s, look, &session, ENTRIES, content, stands, &steady::at(s, typed));
    }
    let content = super::works_group::watched(content, session.clone());
    let (at_end, top) = (session.clone(), group.id.clone());
    let list = super::card_places::scrolls(col(), &session)
        .key(ui::chat::scroll_key(&session))
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .px(look.side())
        .scroll(rune::ScrollSpec { stick_bottom: true })
        // What is read stays put when something above it grows or arrives.
        .scroll_anchor()
        .on_at_bottom_if(move |s: &mut State, end| s.session.chat.reader.set_at_end(&at_end, end))
        .on_near_top_if(NEAR_TOP, move |s: &mut State, near| {
            let failed = s.crew_ui.rooms.group(&top).is_some_and(|room| room.older_failed);
            near && !failed && s.read_older_messages(&top)
        })
        .child(content)
        .thin_bar(t);
    let jump = s.session.chat.reader.is_away(&session).then(|| ui::chat::latest::scroll_to_latest::<State>(t, &session, 0));
    let edges = look.code.then(|| ui::chat::edges(t)).into_iter().flatten();
    let out = super::unseen::stands(el(), &session);
    let out = out.key("crew-group-transcript").w_full().grow(1.0).min_h(0.0).child(list).children(edges).children(jump);
    if !s.crew_ui.rooms.reads.is_opening(&group.id) {
        return out;
    }
    let id = group.id.clone();
    out.on_any_press(move |s: &mut State, _, p: rune::PointerEvent, _: &mut rune::Tx| {
        if (0.0..=p.w).contains(&p.x) && (0.0..=p.h).contains(&p.y) {
            s.crew_ui.rooms.reads.touch(&id);
        }
    })
}

/// What of a turn goes again: the cards that wait, and the row for its first word.
fn goes_again(p: &Page, turn: &Turn) -> Vec<Stand> {
    let requests = p.s.turn_requests(turn).filter(|r| r.is_pending() && p.s.crew_turn_shows(r)).map(|r| Stand::card(&r.request_id));
    let question = p.s.turn_question(turn).map(|asks| Stand::card(&asks.question_id));
    let blocked = p.s.turn_blocked(turn).then(|| Stand::card(&turn.id));
    let is_silent = turn.open() && turn.said().or(p.room.room.writing(turn)).is_none();
    requests.chain(question).chain(blocked).chain(is_silent.then(|| Stand::row(&turn.id))).collect()
}

/// The way to the page before this one, for a transcript too short to scroll and a read that failed.
fn earlier(p: &Page) -> El {
    let id = p.group.id.clone();
    let room = p.look().room();
    let out = row().key("crew-group-earlier").no_scroll_anchor().w_full().justify_center().min_h(if p.phone { 44.0 } else { 28.0 } + 2.0 * room).items_center();
    if p.room.reading_older() {
        return out.child(ui::Spinner::new().size(14.0).label("Loading earlier messages").build(p.t.colors.muted_foreground, false));
    }
    let label = if p.room.older_failed { "Earlier messages didn't load. Try again" } else { "Show earlier messages" };
    out.child(
        p.small_button(label.to_owned(), ButtonVariant::Ghost)
            .build(p.t)
            .key("crew-group-earlier-read")
            .on_press(move |s: &mut State| {
                s.read_older_messages(&id);
            }),
    )
}

/// The turn with the last answer there is, once nobody works any more, or the one that runs and
/// will be that, also before its first word.
pub(super) fn last_answer(room: &GroupRoom) -> Option<String> {
    let turns = || room.room.turns();
    let works = |turn: &Turn| turn.state == TurnState::Running || room.room.writing(turn).is_some();
    let is_busy = turns().any(|turn| turn.state == TurnState::Running);
    let answers = turns().filter(|turn| turn.said().is_some() || works(turn));
    let last = answers.max_by_key(|turn| (turn.started_at.unwrap_or(turn.created_at), turn.seq));
    last.filter(|turn| !is_busy || works(turn)).map(|turn| turn.id.clone())
}

fn empty(p: &Page) -> El {
    let lead = p.s.group_lead(p.group);
    let id = p.group.id.clone();
    let asks = lead.is_none();
    let ideas = talk::ideas(p.look(), p.s.group_people(p.group), |idea, member| {
        let (id, member) = (id.clone(), member.id.clone());
        move |s: &mut State, tx: &mut rune::Tx| s.start_group_message(&id, idea.words, Some(member.as_str()).filter(|_| asks), tx)
    });
    let say = text(words::empty(Hears::of(p.group, lead.map(|m| m.name.as_str())))).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap();
    let faces = super::group_faces::faces(p.s, p.group, 48.0, p.t.colors.background);
    talk::nothing_yet("crew-group-empty", faces, [say].into_iter().chain(ideas.filter(|_| !p.locked)))
}

/// The person's message.
fn written(p: &Page, message: &Message) -> El {
    let named: Vec<&CrewMemberView> = message.mentions.iter().filter_map(|id| p.member(id)).collect();
    let via = model::crew_via::words(message.via.as_deref());
    // What a phone's message quotes is drawn by `elsewhere`.
    let (reply, typed) = if message.via.is_some() { (None, message.text.as_str()) } else { model::crew_via::split(&message.text) };
    let has_words = !typed.trim().is_empty();
    let files = super::group_file_view::files(p, message);
    let body = (has_words || files.is_none() || reply.is_some()).then(|| {
        let draws = if message.via.is_some() { super::written::elsewhere } else { super::written::plain };
        let words = draws(p.s, p.look(), typed, &named);
        let is_shown = |to: &str| p.reading.items.iter().any(|item| matches!(item, Item::Turn(turn) if turn.id == to));
        let quote = reply.map(|reply| super::reply::quote(p.s, p.t, p.look().prose(), (&p.talk, &message.id), &reply, is_shown, p.phone).0);
        let words = match quote {
            Some(quote) => super::reply::over(quote, typed, words),
            None => words,
        };
        super::unseen::words(p.s, words, &p.talk, &message.id)
    });
    let own = p.said(&message.id, typed);
    let copy = (!p.phone && has_words).then(|| talk::copy(p.s, p.look(), own));
    talk::held(p.look(), talk::written(p.look(), via, files, copy, body), own, false)
}

/// "Raka asked Bima · Bima asked Raka": the hand-offs a limit ended, as one line that opens.
fn chain(p: &Page, cap: &Turn, turns: &[&Turn], open: bool) -> El {
    let c = &p.t.colors;
    let label = turns.iter().map(|turn| words::asked_words(turn)).collect::<Vec<_>>().join(", ");
    let mut line = row()
        .role("button")
        .label(label)
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .min_h(if p.phone { 44.0 } else { 20.0 })
        .gap(6.0)
        .items_center()
        .flex_wrap()
        .radius(6.0)
        .hover(c.row_hover)
        .child(icon(&i::ARROW_RIGHT_LEFT, 12.0).color(c.muted_foreground));
    for (n, turn) in turns.iter().enumerate() {
        let asker = turn.from_member_id.as_deref().unwrap_or_default();
        let asked = words::asked_words(turn);
        let last = n + 1 == turns.len();
        line = line.child(
            row()
                .key(format!("asked-{}", turn.id))
                .gap(6.0)
                .items_center()
                .child(p.face(asker, turn.from_member_name.as_deref().unwrap_or("Someone"), 14.0))
                .child(text(if last { asked } else { format!("{asked} ·") }).font(p.small(400.0)).color(c.muted_foreground)),
        );
    }
    let (group, cap) = (p.group.id.clone(), cap.id.clone());
    let line = line.on_press(move |s: &mut State| {
        let open = &mut s.crew_ui.rooms.group_mut(&group).open_chains;
        if !open.remove(&cap) {
            open.insert(cap.clone());
        }
    });
    let look = p.look();
    if look.code { col().w_full().py(look.room()).child(line.key("chain")) } else { line }
}

/// A request whose turn this page does not have: it still waits for the person, so it shows last.
fn stray(p: &Page, request: &ApprovalRequest) -> El {
    let name = p.s.crew_approval_name(request);
    let id = request.member_id.as_deref().unwrap_or_default();
    let face = p.face(id, &name, p.look().face());
    let card = super::approval_card::turn_card(p.s, p.t, request, p.phone, &p.talk);
    talk::waits(p.look(), face, name, p.look().docked(&request.request_id, card)).key(format!("crew-group-stray-{}", request.request_id))
}

impl State {
    /// An idea from an empty group fills its box. `to` is who gets it where nobody leads.
    fn start_group_message(&mut self, id: &str, words: &str, to: Option<&str>, tx: &mut rune::Tx) {
        tx.focus(self.group_field(id), true);
        let draft = self.group_draft(id);
        let typed = draft.text.trim();
        // What somebody typed themselves stays.
        if !(typed.is_empty() || model::crew_intro::is_idea(typed)) {
            return;
        }
        draft.replace_text(if to.is_some() { "@" } else { words });
        draft.set_caret(draft.text.len());
        if let Some(member) = to {
            self.pick_group_mention(id, member);
            self.group_draft(id).insert(words);
        }
        self.group_draft_changed(id);
    }
}

#[cfg(test)]
#[path = "words_cost_tests.rs"]
mod words_cost;

#[cfg(test)]
#[path = "far_rows_tests.rs"]
mod far_rows;
