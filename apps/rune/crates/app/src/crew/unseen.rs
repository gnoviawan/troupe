//! What was written in Telegram and nobody has seen in Troupe yet. While there is some, the
//! teammates that know of it ask first, so this window says that it was seen only when a person is
//! here and had all of it in front of them: they pressed something, used a key or sent something
//! after the words came, or opened the talk with that press, and then the beginning and the end of
//! each message were in view, at once or one after the other. A talk too low for an end shows a message
//! that fits in it whole, and of a longer one the beginning is enough. An open window alone says
//! nothing, though it marks the talk as read (`rail_read`, `group_read`).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use model::crew::CrewPage;
use model::crew_posts::written_as;
use model::crew_requests::APPROVE_NOT_ALLOWED;
use model::crew_rooms;
use model::crew_talks::{Talk, UnseenTalk};
use rune::{Cx, El, Tx};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::chat::watched::Watched;

use super::about::member_chat_id;
use super::members::Call;
use super::rooms::RoomCall;
use crate::sync::Pending;
use crate::{Route, State};

/// The wait before each time a look that did not get through goes again, in seconds.
const AGAIN: [f64; 3] = [1.0, 5.0, 15.0];
/// How long something is in view before it was looked at, in seconds.
const LOOKED: f64 = 0.25;
/// How long a message is not in a talk that is here whole before it is taken for gone, in seconds.
/// The host can name one a moment before it arrives.
const GONE: f64 = 10.0;
/// The answers to a device that may not say it. It gets the same one each time.
const REFUSED: [&str; 4] = [APPROVE_NOT_ALLOWED, "forbidden", "REMOTE_POLICY_VIEW_ONLY", "REMOTE_POLICY_OFF"];
/// So much of a message has its beginning: the room over its words, a line of them, and what fades at
/// the edge of the talk.
const LINE: f32 = 66.0;
/// And so much its end. Under its last line stand where it came from and what can be done with it.
/// A talk that is lower than this has no room for it: there [`low_parts`] count.
const END: f32 = 114.0;
/// How far a line can stand out of the talk and still be in view.
const SLACK: f32 = 2.0;
/// How long a talk is waited for that opens to show them, in seconds.
const OPENS: f64 = 10.0;
/// Where the first of them stands below the top of the talk that goes to it.
const TOP: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Nobody was here since the words came.
    Nobody,
    /// A person is here. The talk is in front of them since then.
    Here(Option<f64>),
    /// They saw it, and the host has not answered that. How often it went before.
    Sent(usize),
    /// It did not get through and goes again then, once a tick has set the time.
    Again(usize, Option<f64>),
    /// It went too often. The next press of a person sends it again, and a link that is back.
    Failed,
    /// The host has it, or does not take it from this device.
    Over,
}

/// Whether a person saw something that is in view since then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Sight {
    #[default]
    Not,
    Since(f64),
    Seen,
}

impl Sight {
    /// It is in view `now`, or not. Answers when to look again.
    fn looks(&mut self, in_view: bool, now: f64) -> Option<f64> {
        let since = match *self {
            Sight::Seen => return None,
            _ if !in_view => {
                *self = Sight::Not;
                return None;
            }
            Sight::Not => now,
            Sight::Since(since) => since,
        };
        *self = if now < since + LOOKED { Sight::Since(since) } else { Sight::Seen };
        (*self != Sight::Seen).then_some(since + LOOKED)
    }
}

/// The parts of a message that have to be in view: its beginning, that of its words, which can have
/// pictures and files over them, and its end.
const PARTS: usize = 3;

/// What a person saw of a message.
#[derive(Clone, Copy, Debug, Default)]
struct Read {
    parts: [Sight; PARTS],
    /// Since when it is known not to be there.
    gone: Option<f64>,
}

impl Read {
    fn is_done(&self) -> bool {
        self.parts == [Sight::Seen; PARTS]
    }
}

/// A talk with such words, and what this window knows of a look at it.
struct Unseen {
    rev: i64,
    look: Look,
    /// The messages, the oldest first, by the ids that they were written with.
    messages: Vec<(String, Read)>,
}

impl Unseen {
    /// Whether it waits for a sign of a person.
    fn waits(&self) -> bool {
        matches!(self.look, Look::Nobody | Look::Failed)
    }
}

/// Where a message is.
enum At {
    /// Whether its parts are in view.
    Here([bool; PARTS]),
    /// The talk is here whole and has no such message.
    Nowhere,
    /// Not in view, and nobody knows more: it can be on an older page.
    Away,
}

/// Where a message stands in the window, and its words in it.
#[derive(Default)]
struct Place {
    row: Option<[f32; 4]>,
    words: Option<[f32; 4]>,
}

/// Where the talks and those messages stand in the window.
#[derive(Default)]
struct Places {
    talks: BTreeMap<String, [f32; 4]>,
    messages: BTreeMap<(String, String), Place>,
    /// From where to where the last view was in sight.
    sight: Cell<[f32; 2]>,
}

impl Places {
    /// Whether the parts of a message are in view: in its talk, and where that is in sight.
    fn in_view(&self, talk: &str, id: &str) -> [bool; PARTS] {
        let at = self.messages.get(&(talk.to_owned(), id.to_owned()));
        let row = at.and_then(|at| Some((at.row?, at.words)));
        let Some((&[_, top, _, height], ([_, y, _, high], words))) = self.talks.get(talk).zip(row) else { return [false; PARTS] };
        let [from, to] = self.sight.get();
        let (top, bottom) = (top.max(from), (top + height).min(to));
        // What covers a part of a talk does not make it a low one.
        let (whole, height) = (height, bottom - top);
        let is_low = whole < END;
        let least = if is_low { (whole - SLACK).max(LINE) } else { END };
        if height < least {
            return [false; PARTS];
        }
        let words = words.map_or(y, |[_, words, ..]| words);
        let rest = y + high - words;
        let parts = if is_low {
            let [row, words] = low_parts(whole, high, words - y).map(|(at, high)| (y + at, high));
            [row, words, words]
        } else {
            let end = high.min(END).min(height - TOP);
            [(y, high.min(LINE)), (words, rest.min(LINE)), (y + high - end, end)]
        };
        parts.map(|(at, high)| at >= top - SLACK && at + high <= bottom + SLACK)
    }

    /// How far under the top of its talk a message is to stand, so that what nobody saw of it is in
    /// view. In a low talk that is the first of its [`low_parts`], and after that the other one.
    fn goes_at(&self, talk: &str, id: &str, saw_row: bool) -> f32 {
        let whole = self.talks.get(talk).map_or(END, |[_, _, _, height]| *height);
        if whole >= END {
            return TOP;
        }
        let at = self.messages.get(&(talk.to_owned(), id.to_owned()));
        // One that is not drawn yet can be as high as the talk.
        let Some(([_, y, _, high], words)) = at.and_then(|at| Some((at.row?, at.words))) else { return 0.0 };
        let [row, words] = low_parts(whole, high, words.map_or(0.0, |[_, words, ..]| words - y));
        let (over, part) = if saw_row && high > whole { words } else { row };
        TOP.min(whole - part).max(0.0) - over
    }
}

/// What of a message is to be in view in a talk that is only `whole` high: of its row, which is `high`,
/// and of its words, which begin `over` under the top of the row and can stand under a picture. Each as
/// where it begins in the row and how high it is. What fits is asked for whole, since an order can
/// stand in the last line, and of the rest the beginning.
fn low_parts(whole: f32, high: f32, over: f32) -> [(f32, f32); 2] {
    let rest = high - over;
    let row = if high <= whole { high } else { LINE };
    let words = if rest <= whole { rest } else { (LINE - over).max(LINE - TOP) };
    [(0.0, row), (over, words)]
}

/// The way to the first of them.
struct Goes {
    talk: Talk,
    /// It is given up then, unless an older page is on its way. A tick sets the time.
    until: Option<f64>,
    /// The talk has it. It is drawn, and then the talk can go there.
    is_here: bool,
}

/// The talks with such words, and what this window knows of each.
#[derive(Default)]
pub(crate) struct Looks {
    talks: BTreeMap<Talk, Unseen>,
    /// The computer has said which talks have such words. An answer without the list says nothing.
    is_told: bool,
    places: Places,
    goes: Option<Goes>,
}

impl Looks {
    /// A `groups` frame. More words in a talk take a person anew, and what they saw stays seen.
    pub fn told(&mut self, value: &Value) {
        let rows = value.get("unseen").and_then(Value::as_array);
        self.is_told |= rows.is_some();
        let rows = rows.into_iter().flatten().filter_map(|row| serde_json::from_value::<UnseenTalk>(row.clone()).ok());
        let mut before = std::mem::take(&mut self.talks);
        self.talks = rows
            .map(|UnseenTalk { talk, rev, messages }| {
                let before = before.remove(&talk);
                let look = before.as_ref().filter(|known| known.rev == rev).map_or(Look::Nobody, |known| known.look);
                let read = |id: &String| {
                    let known = before.iter().flat_map(|known| &known.messages).find(|(other, _)| other == id);
                    known.map_or_else(Read::default, |(_, read)| *read)
                };
                let messages = messages.into_iter().map(|id| (id.clone(), read(&id))).collect();
                (talk, Unseen { rev, look, messages })
            })
            .collect();
    }

    /// The link was replaced: there can be more that is not on screen yet, so it takes a person
    /// anew. A look that was not answered goes again.
    pub fn relink(&mut self) {
        for unseen in self.talks.values_mut() {
            unseen.look = match unseen.look {
                Look::Here(_) => Look::Nobody,
                Look::Sent(_) => Look::Again(0, None),
                same => same,
            };
        }
    }

    /// The link is back after a break.
    pub fn link_back(&mut self) {
        for unseen in self.talks.values_mut().filter(|unseen| unseen.look == Look::Failed) {
            unseen.look = Look::Again(0, None);
        }
    }

    /// A person did something in this window.
    pub fn person_is_here(&mut self) {
        for unseen in self.talks.values_mut().filter(|unseen| unseen.waits()) {
            unseen.look = Look::Here(None);
        }
    }

    /// Whether a sign of a person would change something.
    fn waits(&self) -> bool {
        self.talks.values().any(Unseen::waits)
    }

    /// Whether the computer still waits for a look at some talk.
    pub(crate) fn is_empty(&self) -> bool {
        self.talks.is_empty()
    }

    /// Whether the computer still waits for a look at `talk`. It does until it says otherwise.
    pub(super) fn is_unseen(&self, talk: &Talk) -> bool {
        !self.is_told || self.talks.contains_key(talk)
    }

    /// The first message of `talk` that nobody saw in this window.
    fn first(&self, talk: &Talk) -> Option<&str> {
        let mut messages = self.talks.get(talk)?.messages.iter();
        messages.find(|(_, read)| !read.is_done()).map(|(id, _)| id.as_str())
    }

    /// Whether the beginning of that message was seen.
    fn saw_row(&self, talk: &Talk, id: &str) -> bool {
        let messages = self.talks.get(talk).map(|unseen| &unseen.messages);
        messages.into_iter().flatten().any(|(other, read)| other == id && read.parts[0] == Sight::Seen)
    }

    fn has(&self, id: &str) -> bool {
        self.talks.values().flat_map(|unseen| &unseen.messages).any(|(other, _)| other == id)
    }
}

/// Notes a press anywhere in the window, while that matters.
pub(crate) fn watched(s: &State, root: El) -> El {
    if !s.crew_ui.rooms.looks.waits() {
        return root;
    }
    root.on_any_press(|s: &mut State, _, _: rune::PointerEvent, _: &mut Tx| s.crew_ui.rooms.looks.person_is_here())
}

/// `list` shows the talk named `talk`: a chat, or the scope of a group.
pub(super) fn stands(list: El, talk: &str) -> El {
    let talk = talk.to_owned();
    list.on_layout_tx(move |s: &mut State, rect: [f32; 4], _: &mut Tx| {
        s.crew_ui.rooms.looks.places.talks.insert(talk.clone(), rect);
    })
}

/// `row` is the message `id` in the talk named `talk`.
pub(super) fn message(s: &State, row: El, talk: &str, id: &str) -> El {
    let id = written_as(id);
    if !s.crew_ui.rooms.looks.has(&id) {
        return row;
    }
    let gone = (talk.to_owned(), id);
    tells(row, gone.clone(), |place, rect| place.row = Some(rect)).on_unmount(move |s: &mut State, tx: &mut Tx| {
        s.crew_ui.rooms.looks.places.messages.remove(&gone);
        tx.live_only();
    })
}

/// `drawn` is what that message says, without its pictures and files.
pub(super) fn words(s: &State, drawn: El, talk: &str, id: &str) -> El {
    let id = written_as(id);
    if !s.crew_ui.rooms.looks.has(&id) {
        return drawn;
    }
    tells(drawn, (talk.to_owned(), id), |place, rect| place.words = Some(rect))
}

/// `el` tells its place, as `note` keeps it, in the message `at`.
fn tells(el: El, at: (String, String), note: fn(&mut Place, [f32; 4])) -> El {
    el.on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        let places = &mut s.crew_ui.rooms.looks.places;
        let before = places.in_view(&at.0, &at.1);
        note(places.messages.entry(at.clone()).or_default(), rect);
        if places.in_view(&at.0, &at.1) == before {
            tx.live_only();
        }
    })
}

/// The same in Code's own transcript of the chat `chat`.
pub(crate) fn in_code(chat: &str) -> Watched<State> {
    let [list, row, said] = [chat, chat, chat].map(str::to_owned);
    Watched {
        list: Rc::new(move |el: El| stands(el, &list)),
        is_watched: Rc::new(|s: &State, id: &str| s.crew_ui.rooms.looks.has(&written_as(id))),
        row: Rc::new(move |s: &State, el: El, id: &str| message(s, el, &row, id)),
        words: Rc::new(move |s: &State, el: El, id: &str| words(s, el, &said, id)),
    }
}

/// Notes what of this view is in sight for sure. The keyboard of a phone covers the lower part of the
/// window, and a browser moves the page up, by that much at most, so that the field in use is seen.
/// It does not say how far.
pub(crate) fn notes_sight(s: &State, cx: &Cx<State>) {
    let [_, y, _, height] = cx.visible_viewport();
    let sight = [cx.window_height() - height, y + height];
    let looks = &s.crew_ui.rooms.looks;
    if looks.places.sight.replace(sight) != sight
        && !looks.is_empty()
        && let Some(wake) = &s.waker
    {
        // The last poll was before this view.
        wake();
    }
}

/// Whether two fingers made the page larger than the window. A browser tells that only to those who
/// ask, so [`notes_sight`] does not know it.
#[cfg(target_arch = "wasm32")]
fn is_zoomed() -> bool {
    let get = |of: &wasm_bindgen::JsValue, name: &str| js_sys::Reflect::get(of, &wasm_bindgen::JsValue::from_str(name)).ok();
    let scale = get(&js_sys::global(), "visualViewport").and_then(|view| get(&view, "scale"));
    scale.and_then(|scale| scale.as_f64()).is_some_and(|scale| scale > 1.01)
}

#[cfg(not(target_arch = "wasm32"))]
fn is_zoomed() -> bool {
    false
}

impl State {
    /// The chat that is `talk` now, when it is a teammate's own.
    fn chat_of_talk(&self, talk: &Talk) -> Option<String> {
        let Talk::Member(id) = talk else { return None };
        member_chat_id(self, self.crew.members.iter().find(|m| m.id == *id)?)
    }

    /// Whether `talk` is on screen, with what was said in it.
    fn talk_on_screen(&self, talk: &Talk) -> bool {
        match talk {
            Talk::Group(id) => self.group_talk_on_screen(id),
            Talk::Member(_) => self.chat_of_talk(talk).is_some_and(|chat| self.session.chat.loaded.contains(&chat) && self.viewing().contains(&chat)),
        }
    }

    /// Whether `talk` can be opened: its teammate or group is there.
    fn talk_opens(&self, talk: &Talk) -> bool {
        match talk {
            Talk::Group(id) => self.group_named(id).is_some(),
            Talk::Member(id) => self.crew.members.iter().any(|m| m.id == *id),
        }
    }

    pub(super) fn open_talk(&mut self, talk: &Talk) {
        match talk {
            Talk::Group(id) => self.open_group_here(id),
            Talk::Member(id) => self.open_member_here(id),
        }
    }

    /// The name of `talk` in [`Places`].
    fn name_of_talk(&self, talk: &Talk) -> Option<String> {
        match talk {
            Talk::Group(id) => Some(crew_rooms::scope(id)),
            Talk::Member(_) => self.chat_of_talk(talk),
        }
    }

    /// Whether `talk` is in front of who is here, with nothing over it. A chat's own window does not
    /// note what is over it.
    fn talk_in_front(&self, talk: &Talk) -> bool {
        let is_covered = self.session.strips.overlay_drawn.get() || matches!(self.route, Route::ThreadWindow(_));
        self.window_watched() && !is_covered && !is_zoomed() && self.talk_on_screen(talk)
    }

    /// Whether **Read it** leads to something: one of the messages was not in view, and a look at it
    /// counts in this window.
    pub(super) fn has_unseen_to_read(&self, talk: &Talk) -> bool {
        let looks = &self.crew_ui.rooms.looks;
        let is_left = looks.is_unseen(talk) && (!self.talk_on_screen(talk) || looks.first(talk).is_some());
        is_left && self.talk_opens(talk) && !matches!(self.route, Route::ThreadWindow(_))
    }

    /// The id that the message has in `talk`, when it is here.
    fn in_talk(&self, talk: &Talk, id: &str) -> Option<String> {
        match talk {
            Talk::Group(group) => self.crew_ui.rooms.group(group)?.room.message(id).map(|message| message.id.clone()),
            Talk::Member(_) => {
                let said = self.session.chat.acp.messages.get(&self.chat_of_talk(talk)?)?;
                said.iter().find(|message| written_as(&message.id) == id).map(|message| message.id.clone())
            }
        }
    }

    /// Whether all of `talk` is here: there is no older page, and what the host had written when the
    /// link came was read over it.
    fn talk_is_whole(&self, talk: &Talk) -> bool {
        match talk {
            Talk::Group(id) => self.crew_ui.rooms.group(id).is_some_and(|group| group.fresh && group.room.loaded && !group.room.has_more),
            Talk::Member(_) => self.chat_of_talk(talk).is_some_and(|chat| {
                let chats = &self.session.chat;
                let is_cut = chats.acp.history_cut(&chat) || chats.acp.loading_older(&chat);
                let opens = chats.acp.history_opening(&chat) || self.chat_reopening(&chat);
                chats.loaded.contains(&chat) && chats.follows.is_read(&chat) && !is_cut && !opens && !chats.held_events.lacks_words(&chat)
            }),
        }
    }

    fn place_of_message(&self, talk: &Talk, id: &str) -> At {
        if self.in_talk(talk, id).is_none() {
            return if self.talk_is_whole(talk) { At::Nowhere } else { At::Away };
        }
        self.name_of_talk(talk).map_or(At::Away, |name| At::Here(self.crew_ui.rooms.looks.places.in_view(&name, id)))
    }

    /// Takes the person to the first message that nobody saw, in its talk.
    pub(super) fn read_unseen(&mut self, talk: &Talk) {
        if !self.talk_on_screen(talk) {
            self.open_talk(talk);
        }
        self.crew_ui.rooms.looks.goes = Some(Goes { talk: talk.clone(), until: None, is_here: false });
    }

    /// The step of that, which reads older pages for as long as the message is on none that is here.
    fn goes_to_unseen(&mut self, now: f64, tx: &mut Tx) -> bool {
        let looks = &mut self.crew_ui.rooms.looks;
        let Some(mut goes) = looks.goes.take() else { return false };
        let Some(first) = looks.first(&goes.talk).map(str::to_owned) else { return false };
        if !self.talk_on_screen(&goes.talk) {
            let opens = match &goes.talk {
                Talk::Member(id) if self.in_crew() => self.crew.crew_page == CrewPage::Member { id: id.clone() },
                Talk::Group(id) => self.groups_on_screen().contains(id),
                Talk::Member(_) => true,
            };
            let waits = now < *goes.until.get_or_insert(now + OPENS);
            self.crew_ui.rooms.looks.goes = (opens && waits).then_some(goes);
            return false;
        }
        let Some(name) = self.name_of_talk(&goes.talk) else { return false };
        if let Some(id) = self.in_talk(&goes.talk, &first) {
            if goes.is_here {
                let row = match &goes.talk {
                    Talk::Group(_) => super::group_transcript::place(&name, &format!("crew-group-message-{id}")),
                    Talk::Member(_) if self.in_crew() => format!("{}/crew-message-{id}", super::transcript::rows_key(&name)),
                    // Code names the row after the message.
                    Talk::Member(_) => id,
                };
                let looks = &self.crew_ui.rooms.looks;
                let at = looks.places.goes_at(&name, &first, looks.saw_row(&goes.talk, &first));
                tx.scroll_key_to(row, at);
            } else {
                self.crew_ui.rooms.looks.goes = Some(Goes { is_here: true, ..goes });
            }
            return true;
        }
        if self.talk_is_whole(&goes.talk) {
            return false;
        }
        let has_failed = match &goes.talk {
            Talk::Group(id) => self.crew_ui.rooms.group(id).is_some_and(|group| group.older_failed),
            Talk::Member(_) => self.session.chat.acp.older_failed(&name),
        };
        if has_failed {
            // Try again is over the talk.
            return false;
        }
        let asked = match &goes.talk {
            Talk::Group(id) => self.read_older_messages(id),
            Talk::Member(_) => self.read_older_in(&name),
        };
        let reads = match &goes.talk {
            Talk::Group(id) => self.crew_ui.rooms.group(id).is_some_and(|group| group.reading_older()),
            Talk::Member(_) => self.session.chat.acp.loading_older(&name),
        };
        if asked || reads {
            goes.until = None;
        }
        // The talk can still be opening. It does not move under a person long after their press.
        let waits = now < *goes.until.get_or_insert(now + OPENS);
        self.crew_ui.rooms.looks.goes = waits.then_some(goes);
        asked
    }

    /// Follows what was written in Telegram: takes the person to it, and tells the host which talks
    /// they looked at. The time is when to look again.
    pub(crate) fn crew_unseen_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        if self.crew_ui.rooms.looks.is_empty() || self.session.status != client::link::Status::Live {
            return (false, None);
        }
        let mut changed = self.goes_to_unseen(now, tx);
        let mut wake: Option<f64> = None;
        let mut due: Vec<(Talk, i64, usize)> = Vec::new();
        let mut talks = std::mem::take(&mut self.crew_ui.rooms.looks.talks);
        for (talk, unseen) in &mut talks {
            let (at, tries) = match &mut unseen.look {
                Look::Here(since) if self.talk_in_front(talk) => {
                    let since = *since.get_or_insert(now);
                    let next = self.looks_at(talk, &mut unseen.messages, now);
                    changed |= next.1;
                    wake = earlier(wake, next.0);
                    if unseen.messages.iter().any(|(_, read)| !read.is_done()) {
                        continue;
                    }
                    (since + LOOKED, 0)
                }
                Look::Here(since) => {
                    *since = None;
                    for (_, read) in &mut unseen.messages {
                        read.gone = None;
                        read.parts.iter_mut().for_each(|part| _ = part.looks(false, now));
                    }
                    continue;
                }
                Look::Again(tries, at) => (*at.get_or_insert(now + AGAIN[*tries]), *tries + 1),
                Look::Nobody | Look::Sent(_) | Look::Failed | Look::Over => continue,
            };
            if now < at {
                wake = earlier(wake, Some(at));
                continue;
            }
            unseen.look = Look::Sent(tries);
            due.push((talk.clone(), unseen.rev, tries));
        }
        self.crew_ui.rooms.looks.talks = talks;
        for (talk, rev, tries) in due {
            let payload = json!(UnseenTalk::up_to(talk.clone(), rev));
            let call = RoomCall::Seen { talk, rev, tries };
            self.raw_call_with("crew_talk_seen", payload, |_| Pending::Crew(Call::Room(call, 0)));
        }
        (changed, wake)
    }

    /// Notes what of `messages` is in view. Answers when to look again, and whether one more was
    /// seen.
    fn looks_at(&self, talk: &Talk, messages: &mut [(String, Read)], now: f64) -> (Option<f64>, bool) {
        let (mut wake, mut changed) = (None, false);
        for (id, read) in messages.iter_mut().filter(|(_, read)| !read.is_done()) {
            let parts = match self.place_of_message(talk, id) {
                At::Nowhere => {
                    let gone = *read.gone.get_or_insert(now) + GONE;
                    if now >= gone {
                        read.parts = [Sight::Seen; PARTS];
                    } else {
                        wake = earlier(wake, Some(gone));
                    }
                    changed |= read.is_done();
                    continue;
                }
                At::Here(parts) => parts,
                At::Away => [false; PARTS],
            };
            read.gone = None;
            for (sight, in_view) in read.parts.iter_mut().zip(parts) {
                wake = earlier(wake, sight.looks(in_view, now));
            }
            changed |= read.is_done();
        }
        (wake, changed)
    }

    /// The host's answer. Its next `groups` frame does not have the talk any more, or only what came
    /// after that.
    pub(super) fn talk_seen_answered(&mut self, talk: &Talk, rev: i64, tries: usize, result: &Result<Option<Value>, WsError>) {
        let known = self.crew_ui.rooms.looks.talks.get_mut(talk);
        let Some(unseen) = known.filter(|unseen| unseen.rev == rev && unseen.look == Look::Sent(tries)) else { return };
        unseen.look = match result {
            Err(error) if !REFUSED.contains(&error.code.as_str()) => {
                if tries == AGAIN.len() { Look::Failed } else { Look::Again(tries, None) }
            }
            _ => Look::Over,
        };
    }
}

fn earlier(one: Option<f64>, other: Option<f64>) -> Option<f64> {
    one.into_iter().chain(other).reduce(f64::min)
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
