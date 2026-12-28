//! A group's conversation: what the person wrote on the right, what each member said under their
//! face, and a line for the hand-offs that ran into the limit. One turn is in `group_turn.rs`,
//! what it handed to others in `group_plan.rs`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_mentions;
use model::crew_requests::ApprovalRequest;
use model::crew_room_words as words;
use model::crew_rooms::{self, Item, Message, Reading, Turn};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::markdown::{Hooks, LinkTarget, Mentions};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::rooms::GroupRoom;
use crate::State;

/// The conversation's column, Simple and Detailed.
pub(super) fn column(s: &State) -> f32 {
    if s.crew.detailed { 680.0 } else { 640.0 }
}

/// How near the top the page before this one is read.
const NEAR_TOP: f32 = 240.0;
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
    /// Markdown hooks by the chat a member wrote in: its files and images are that chat's.
    hooks: RefCell<BTreeMap<String, Hooks<State>>>,
}

impl<'a> Page<'a> {
    /// The hand-offs one member made in their own chat. `held` is the group that stands for it.
    pub fn own(s: &'a State, t: &'static Tokens, held: &'a CrewGroupView, room: &'a GroupRoom, phone: bool) -> Self {
        let locked = s.groups_locked().is_some();
        Self { s, t, group: held, room, reading: Reading::default(), locked, phone, own: true, hooks: RefCell::default() }
    }

    pub fn detailed(&self) -> bool {
        self.s.crew.detailed
    }

    /// 12 px on a desktop, 15 px on a phone.
    pub fn small(&self, weight: f32) -> rune::TextStyle {
        if self.phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
    }

    /// 14 px on a desktop, 15 px on a phone.
    pub fn body(&self, weight: f32) -> rune::TextStyle {
        sans(if self.phone { 15.0 } else { 14.0 }, weight, 20.0)
    }

    fn prose(&self) -> rune::TextStyle {
        if self.phone { sans(15.0, 400.0, 22.0) } else { sans(16.0, 400.0, 24.0) }
    }

    pub fn member(&self, id: &str) -> Option<&CrewMemberView> {
        self.s.crew.members.iter().find(|m| m.id == id)
    }

    /// A member's face, or a neutral one for somebody who left.
    pub fn face(&self, id: &str, name: &str, side: f32) -> El {
        match self.member(id) {
            Some(m) => super::member_view::avatar(self.s, m, side, ui::crew_face::Motion::Still),
            None => super::today::initials(self.t, name, side),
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

    /// A member's Markdown, with the names in it as chips.
    pub fn markdown(&self, turn: &Turn, said: &str) -> El {
        let chat = turn.chat_id.clone().unwrap_or_default();
        let mut cache = self.hooks.borrow_mut();
        let hooks = cache.entry(chat.clone()).or_insert_with(|| hooks(self.s, self.t, &chat, self.prose()));
        let crew: Vec<&CrewMemberView> = self.s.crew.members.iter().collect();
        let linked = crew_mentions::linked(said, &crew);
        ui::markdown::prose(self.t, &format!("md-{}", turn.id), &linked, false, &hooks.for_message(&turn.id))
    }
}

/// The member's face as pixels, for a chip in running text.
pub(super) fn portrait(s: &State, m: &CrewMemberView) -> Option<rune::Pixels> {
    let avatar = m.rest.get("avatar").and_then(serde_json::Value::as_str);
    let image = s.crew_faces.portrait(model::crew_face::Face::of_member(&m.id, avatar), PORTRAIT)?;
    Some(image.pixels().clone())
}

/// The chat's own hooks, plus member links: a chip that opens the member's chat.
fn hooks(s: &State, t: &'static Tokens, chat: &str, font: rune::TextStyle) -> Hooks<State> {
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

fn reading<'a>(s: &State, room: &'a GroupRoom) -> Reading<'a> {
    room.room.read(s.crew.detailed, &room.open_chains, |turn| s.turn_shows(turn))
}

fn key(item: &Item) -> String {
    match item {
        Item::Message(message) => format!("crew-group-message-{}", message.id),
        Item::Turn(turn) => format!("crew-group-turn-{}", turn.id),
        Item::Chain { cap, .. } => format!("crew-group-chain-{}", cap.id),
    }
}

/// The keys of what a group's transcript shows, from the top, without what came before `from`.
pub(super) fn shown_keys(s: &State, group: &str, from: i64) -> Vec<String> {
    let seq = |item: &&Item| match item {
        Item::Message(message) => message.seq,
        Item::Turn(turn) | Item::Chain { cap: turn, .. } => turn.seq,
    };
    let Some(room) = s.crew_ui.rooms.group(group) else { return Vec::new() };
    reading(s, room).items.iter().filter(|item| seq(item) >= from).map(key).collect()
}

pub(super) fn view(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let page = Page {
        s,
        t,
        group,
        room,
        reading: reading(s, room),
        locked: s.groups_locked().is_some() || group.archived,
        phone,
        own: false,
        hooks: RefCell::default(),
    };
    let mut content = col()
        .key("crew-group-entries")
        .w_full()
        .max_w(column(s))
        .gap(if phone { 14.0 } else { 16.0 })
        .pt(if phone { 14.0 } else { 24.0 })
        .pb(24.0)
        .growth(rune::GrowthSpec::default())
        .children(room.room.has_more.then(|| earlier(&page)));
    for item in &page.reading.items {
        let drawn = match item {
            Item::Message(message) => written(&page, message),
            Item::Turn(turn) => super::group_turn::view(&page, turn),
            Item::Chain { cap, turns, open } => chain(&page, cap, turns, *open),
        };
        content = content.child(drawn.key(key(item)));
    }
    let strays: Vec<&ApprovalRequest> = s.stray_requests(group).collect();
    let waiting: Vec<_> = s.stray_chats(&group.id).collect();
    if room.room.is_empty() && strays.is_empty() && waiting.is_empty() {
        return empty(&page);
    }
    // Nothing that holds a card grows or fades: it and the rows by it take their places at once. All
    // requests count, not only this group's, since Code can have two groups side by side.
    if ui::workspace::swapped("crew-group-asks", super::approval_card::shapes(s)) {
        content = content.instant_changes();
    }
    content = content
        .children(strays.into_iter().map(|request| stray(&page, request)))
        .children(waiting.iter().map(|seat| super::work_view::stray_chat(&page, seat)));

    let session = crew_rooms::scope(&group.id);
    let (at_end, top) = (session.clone(), group.id.clone());
    let list = col()
        .key(ui::chat::scroll_key(&session))
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .px(if phone { 16.0 } else { 24.0 })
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
    el().key("crew-group-transcript").w_full().grow(1.0).min_h(0.0).child(list).children(jump)
}

/// The way to the page before this one, for a transcript too short to scroll and a read that failed.
fn earlier(p: &Page) -> El {
    let id = p.group.id.clone();
    let out = row().key("crew-group-earlier").no_scroll_anchor().w_full().justify_center().min_h(if p.phone { 44.0 } else { 28.0 }).items_center();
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

fn empty(p: &Page) -> El {
    let lead = p.s.group_lead(p.group).map(|m| m.name.as_str());
    col()
        .key("crew-group-empty")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(24.0)
        .gap(12.0)
        .center()
        .child(super::group_faces::faces(p.s, p.group, 48.0, p.t.colors.background))
        .child(text(words::empty(lead)).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap())
}

/// The person's message.
fn written(p: &Page, message: &Message) -> El {
    let c = &p.t.colors;
    let named: Vec<&CrewMemberView> = message.mentions.iter().filter_map(|id| p.member(id)).collect();
    let (shown, names) = crew_mentions::shown(&message.text, &named);
    let style = ui::mention_pill(p.t);
    let bold: Vec<rune::Span> = names.iter().map(|(at, _)| rune::Span::new(at.start, at.end).weight(600.0)).collect();
    let mut body = text(shown).font(p.prose()).color(c.foreground).wrap().spans(bold);
    for (at, member) in names {
        body = match portrait(p.s, member) {
            Some(face) => body.pill_with_image(at, style, face),
            None => body.pill(at, style),
        };
    }
    row().w_full().justify_end().child(
        col()
            .max_w(if p.phone { 270.0 } else { column(p.s) * 0.75 })
            .px(14.0)
            .py(8.0)
            .radius(16.0)
            .fill(c.muted)
            .child(body),
    )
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
    line.on_press(move |s: &mut State| {
        let open = &mut s.crew_ui.rooms.group_mut(&group).open_chains;
        if !open.remove(&cap) {
            open.insert(cap.clone());
        }
    })
}

/// A request whose turn this page does not have: it still waits for the person, so it shows last.
fn stray(p: &Page, request: &ApprovalRequest) -> El {
    let name = p.s.crew_approval_name(request);
    let id = request.member_id.as_deref().unwrap_or_default();
    row()
        .key(format!("crew-group-stray-{}", request.request_id))
        .w_full()
        .gap(12.0)
        .items_start()
        .child(p.face(id, &name, 28.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .child(text(name).font(p.small(500.0)).color(p.t.colors.foreground))
                .child(super::approval_card::turn_card(p.s, p.t, request, p.phone)),
        )
}
