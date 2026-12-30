//! "Remembered: “Invoices go out on Fridays”", with Undo: what a teammate wrote into their notes
//! during a turn, under what they said. The host compares the notes and tells (the `remembered`
//! scope). About → Memory asks here where a note was learned.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::types::ChatMessage;
use model::crew::{CrewMemberView, MemoryNote};
use model::crew_places::Place;
use model::crew_posts::turn_id;
use model::crew_remembered::{self as notes, Remembered};
use model::crew_rooms::Turn;
use rune::{El, Span, col, icon, row, text};
use serde_json::{Value, json};
use theme::icons as i;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered, CrewRememberedKind as Kind, DeviceAccess, WsError, WsRequestType, WsWatchName};
use ui::markdown::Noted;
use ui::{Button, ButtonSize, ButtonVariant};

use super::form_rows::pressed;
use super::group_transcript::Page;
use super::local_time;
use super::members::Call;
use super::talk::Look;
use super::works_group::Spot;
use crate::State;
use crate::sync::Pending;

/// The host left the note as it is: it is not what the change made of it any more.
pub(super) const NOTE_CHANGED: &str = "CREW_NOTE_CHANGED";
pub(super) const GONE: &str = "That note is gone or was changed since, so nothing was done.";
/// The words of a line start here, and those under it: its icon, and the gap of 2 after that.
pub(super) const INDENT: f32 = 22.0;
const IN_NOTES: &str = "What changed in the notes";

#[derive(Default)]
pub(crate) struct RememberedUi {
    pub list: Remembered,
    /// The host answered once, also that it has none of this.
    pub heard: bool,
    /// This link was asked for the scope.
    watched: bool,
    /// The changes the host was asked to turn round, until it answers.
    asked: BTreeSet<String>,
    /// The changes it could not turn round, by the `rev` they had then.
    gone: BTreeMap<String, u64>,
}

impl RememberedUi {
    /// The link was replaced: watch again. What was asked settles as `closed`.
    pub fn relink(&mut self) {
        self.watched = false;
        self.asked.clear();
    }
}

impl State {
    /// Watch the notes while a page that tells about them is on screen. Never at boot.
    pub(crate) fn crew_remembered_tick(&mut self) {
        if self.crew_ui.remembered.watched || self.session.status != client::link::Status::Live || !self.crew.loaded {
            return;
        }
        if !self.crew_talk_on() && !self.activity_on_screen() && self.about_member_id().is_none() {
            return;
        }
        self.crew_ui.remembered.watched = true;
        self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: notes::SCOPE.to_owned() });
    }

    /// A frame of the scope. An older host answers with its Crew view, which has none of this.
    pub(crate) fn crew_remembered_watched(&mut self, value: &Value, delta: bool) {
        self.crew_ui.remembered.heard = true;
        if delta {
            for member in self.crew_ui.remembered.list.add(value) {
                self.notes_changed(&member);
            }
        } else if !self.crew_ui.remembered.list.replace(value) {
            log::info!("[crew.remembered] this host does not tell what teammates remember");
        }
    }

    /// Memory reads its list again when it is the one of `member`.
    fn notes_changed(&mut self, member: &str) {
        let memory = &mut self.crew_ui.memory;
        memory.stale |= memory.member.as_deref() == Some(member);
    }

    /// Whether this device may only look.
    fn remembered_locked(&self) -> bool {
        self.crew.read_only || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }

    /// Undo, and Undo of that: the change is taken back, or put in place again.
    fn turn_round(&mut self, id: &str) {
        let ui = &mut self.crew_ui.remembered;
        let Some(undone) = ui.list.get(id).map(|change| !change.undone) else { return };
        if !ui.asked.insert(id.to_owned()) {
            return;
        }
        log::info!("[crew.remembered] {} change {id}", if undone { "taking back" } else { "putting back" });
        let payload = json!({"changeId": id, "undone": undone});
        self.command(WsRequestType::CrewRememberedSet, payload, Pending::Crew(Call::Remembered(id.to_owned())));
    }

    pub(super) fn crew_remembered_reply(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.remembered;
        ui.asked.remove(id);
        match result {
            Ok(value) => {
                let change = value.and_then(|value| serde_json::from_value::<CrewRemembered>(value).ok());
                let Some(change) = change else {
                    log::warn!("[crew.remembered] the answer about change {id} could not be read");
                    return;
                };
                let member = change.member_id.clone();
                if ui.list.put(change) {
                    self.notes_changed(&member);
                }
            }
            Err(e) if e.code == NOTE_CHANGED => {
                if let Some(rev) = ui.list.get(id).map(|change| change.rev) {
                    ui.gone.insert(id.to_owned(), rev);
                }
            }
            Err(e) => {
                log::warn!("[crew.remembered] change {id} refused: {}", e.code);
                let member = ui.list.get(id).map(|change| change.member_id.clone());
                let why = match (e.code.as_str(), member) {
                    ("VALIDATION_ERROR", Some(member)) => {
                        format!("What {} remembers is too long to change here. Make it shorter first.", self.crew_name(&member))
                    }
                    _ => super::rooms::words(&e),
                };
                self.toast_error("Could not undo it", &why);
            }
        }
    }
}

/// What the turn with the chat's own id `turn` left behind, for under its answer: the files it made,
/// the job it goes on with, a routine or a skill it suggested, what the teammate learned to do, then what it left in the
/// notes. None when it left nothing. One question at a time: the suggestions wait until the job is
/// over. `folds` is whether the page folds the earlier rounds of a job away.
fn under(s: &State, look: Look, chat: &str, turn: &str, spot: Spot<'_>, folds: bool, placed: impl Fn(&str) -> bool) -> Option<El> {
    let made = super::made::under(s, look, chat, turn, spot, folds, &placed);
    let noted = in_notes(s, look, chat, turn, &placed);
    let works = super::works_card::under(s, look, chat, turn, spot, folds);
    let learned = super::learned::under(s, look, chat, turn, &placed);
    let asks = s.works_here(chat, turn, spot.group()).any(|work| !model::crew_works::is_over(work));
    let suggested = if asks { None } else { super::suggested::under(s, look, chat, turn, &placed) };
    let skills = if asks { None } else { super::skill_offer::under(s, look, chat, turn, placed) };
    let left: Vec<El> = [made, works, suggested, skills, learned, noted].into_iter().flatten().collect();
    // One alone has the column too: what indents it is no space inside a card.
    (!left.is_empty()).then(|| col().key(format!("crew-left-{chat}-{turn}")).w_full().gap(6.0).children(left))
}

/// What a turn left in the notes.
fn in_notes(s: &State, look: Look, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Option<El> {
    let changes = s.crew_ui.remembered.list.of_turn(chat, turn, placed);
    let (first, more) = changes.split_first()?;
    let key = format!("crew-remembered-{chat}-{turn}");
    let toggled = s.session.chat.reader.is_tool_open(&key);
    if more.is_empty() {
        let arrow = notes::has_more(first).then(|| arrow(look, IN_NOTES, key.clone(), toggled));
        return Some(change(s, look, first, toggled, true, kept_words(s, &first.only_in), arrow).key(key));
    }
    // What may be a password is not behind a press.
    let open = toggled != first.secret;
    // What holds for all that is in the notes now is said once.
    let there = changes.iter().filter(|change| change.kind == Kind::Changed || change.undone == (change.kind == Kind::Removed));
    let mut kept: Vec<Option<String>> = there.map(|change| kept_words(s, &change.only_in)).collect();
    kept.dedup();
    let all = if let [all] = kept.as_slice() { all.clone() } else { None };
    let line = row()
        .w_full()
        .gap(2.0)
        .items_start()
        .child(marked_words(look, &i::BRAIN, with(notes::several_words(&changes), all.as_deref())))
        .child(arrow(look, IN_NOTES, key.clone(), open));
    let list = open.then(|| {
        let kept = |one: &CrewRemembered| kept_words(s, &one.only_in).filter(|_| all.is_none());
        let rows: Vec<El> = changes.iter().map(|one| change(s, look, one, true, false, kept(one), None).role("listitem")).collect();
        col().key("list").role("list").label(IN_NOTES).w_full().pl(INDENT).children(rows)
    });
    Some(col().key(key).w_full().child(line).children(list))
}

/// How high a line and its buttons are.
pub(super) fn side(look: Look) -> f32 {
    if look.phone { 44.0 } else { 28.0 }
}

/// `words` beside the icon of what they are about, which stands at their first line.
pub(super) fn marked_words(look: Look, glyph: &'static rune::Icon, words: String) -> El {
    let glyph = icon(glyph, 14.0).color(look.t.colors.muted_foreground).a11y_hidden();
    let mark = row().key("mark").shrink_by(0.0).w(INDENT - 2.0).h(look.small(400.0).line_height).items_center().child(glyph);
    line_of(look, row().min_w(0.0).shrink().gap(2.0).items_start().child(mark).child(said(look, words)))
}

fn words(look: Look, words: String) -> El {
    line_of(look, said(look, words))
}

fn said(look: Look, words: String) -> El {
    text(words).font(look.small(400.0)).color(look.t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status")
}

fn line_of(look: Look, said: El) -> El {
    row().min_w(0.0).shrink().min_h(side(look)).items_center().child(said)
}

pub(super) fn arrow(look: Look, label: &str, key: String, open: bool) -> El {
    let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
    Button::icon_only(glyph, label, ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .rest_ink(look.t.colors.muted_foreground)
        .side(side(look))
        .build(look.t)
        .shrink_by(0.0)
        .key(format!("{key}-open"))
        .expanded(open)
        .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&key))
}

/// Where a note counts that the groups `only_in` keep to themselves. None when it counts everywhere.
pub(super) fn kept_words(s: &State, only_in: &[String]) -> Option<String> {
    let names: Vec<Option<&str>> = only_in.iter().map(|id| s.group_named(id).map(|group| group.name.as_str())).collect();
    notes::kept_words(&names)
}

pub(super) fn with(said: String, kept: Option<&str>) -> String {
    match kept {
        Some(kept) => format!("{said} \u{b7} {kept}"),
        None => said,
    }
}

/// One change with its Undo. `whole` shows every word of it, and `kept` is where the note counts when
/// that is not everywhere.
fn change(s: &State, look: Look, change: &CrewRemembered, whole: bool, marked: bool, kept: Option<String>, arrow: Option<El>) -> El {
    let c = &look.t.colors;
    let ui = &s.crew_ui.remembered;
    let gone = ui.gone.get(&change.id) == Some(&change.rev);
    let said = if whole { notes::whole_words(change) } else { notes::line_words(change) };
    let undo = (change.can_undo && !gone && !s.remembered_locked()).then(|| {
        let waits = ui.asked.contains(&change.id);
        let id = change.id.clone();
        let button = Button::new("Undo")
            .variant(ButtonVariant::Ghost)
            .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(waits)
            .build(look.t)
            .label(format!("Undo. {}", notes::line_words(change)))
            .min_h(side(look))
            .shrink_by(0.0)
            .key(format!("crew-remembered-undo-{}", change.id));
        pressed(button, waits, move |s| s.turn_round(&id))
    });
    let said = with(said, kept.as_deref());
    // In a list the buttons stand under each other.
    let said = if marked { marked_words(look, &i::BRAIN, said) } else { words(look, said).grow(1.0) };
    let line = row()
        .w_full()
        .gap(2.0)
        .items_start()
        .child(said)
        .children(undo)
        .children(arrow);
    let other = notes::other(change).filter(|_| whole && !change.secret).map(|other| format!("It was \u{201c}{other}\u{201d}."));
    let under = other.into_iter().chain(gone.then(|| GONE.to_owned())).map(|words| {
        let words = text(words).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status");
        row().w_full().pl(if marked { INDENT } else { 0.0 }).pb(4.0).child(words)
    });
    col().key(format!("crew-remembered-one-{}", change.id)).w_full().child(line).children(under.collect::<Vec<_>>())
}

pub(super) fn has_turn(messages: &[ChatMessage], turn: &str) -> bool {
    messages.iter().any(|message| turn_id(&message.id).as_deref() == Some(turn))
}

/// Whether the agent took this message into the turn that ran, whose answer goes on.
pub(super) fn steered(message: &ChatMessage) -> bool {
    message.rest.get("steered").and_then(Value::as_bool) == Some(true)
}

/// Follows a chat from message to message, and has the line for each turn as it ends.
pub(super) struct Told<'a> {
    s: &'a State,
    look: Look,
    chat: &'a str,
    messages: &'a [ChatMessage],
    turn: Option<String>,
}

impl<'a> Told<'a> {
    pub fn of(s: &'a State, look: Look, chat: &'a str, messages: &'a [ChatMessage]) -> Self {
        Self { s, look, chat, messages, turn: None }
    }

    /// `message` begins a turn, so the one before it is over. `seen` is whether that one is on this
    /// page: what was said in a group has its line there.
    pub fn next(&mut self, message: &ChatMessage, seen: bool) -> Option<El> {
        if steered(message) {
            return None;
        }
        let ended = std::mem::replace(&mut self.turn, turn_id(&message.id))?;
        if seen { self.line(&ended) } else { None }
    }

    /// The line under everything that is here.
    pub fn last(&mut self) -> Option<El> {
        let ended = self.turn.take()?;
        self.line(&ended)
    }

    fn line(&self, turn: &str) -> Option<El> {
        let folds = !self.s.crew.detailed && !self.s.crew.only_to_read(self.chat);
        let spot = Spot::chat(self.s, self.chat);
        let line = under(self.s, self.look, self.chat, turn, spot, folds, |id| has_turn(self.messages, id))?;
        Some(line.pl(if self.look.phone { 0.0 } else { super::transcript::FACE + 12.0 }))
    }
}

/// The entry of a group that the chat's turn `turn` is.
pub(super) fn entry(turn: &str) -> Option<&str> {
    turn.strip_prefix("crew-")
}

/// The line under a teammate's answer in a group.
pub(super) fn in_group(p: &Page, turn: &Turn) -> Option<El> {
    let (chat, own) = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref())?;
    let placed = |id: &str| entry(id).is_some_and(|id| p.room.room.turn(id).is_some());
    under(p.s, p.look(), chat, own, Spot::Group(p), !p.detailed(), placed)
}

impl State {
    /// Whether a turn of a group left something in the notes: then it has a place of its own there.
    pub(super) fn turn_remembered(&self, turn: &Turn) -> bool {
        let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
        chat.is_some_and(|(chat, own)| !self.crew_ui.remembered.list.of_turn(chat, own, |_| true).is_empty())
    }
}

/// Under each answer in a teammate's chat, where the whole chat is drawn: their own in Code, and the
/// one they have for a group.
pub(crate) fn member_noted(s: &State, session: Option<&str>) -> Option<Noted<State>> {
    let session = session?.to_owned();
    s.crew_chat_member(&session)?;
    Some(std::rc::Rc::new(move |s: &State, t: &'static theme::Tokens, asked: &str, phone: bool| {
        let messages = s.session.chat.acp.messages.get(&session).map_or(&[][..], Vec::as_slice);
        let (spot, folds) = (Spot::chat(s, &session), !s.crew.only_to_read(&session));
        under(s, Look::new(t, phone), &session, &turn_id(asked)?, spot, folds, |id| has_turn(messages, id))
    }))
}

/// The answer a note or a skill comes from, as far as its page still exists.
pub(super) enum Way {
    Group(String, Option<String>),
    Own(String, Option<String>),
    Work(String),
}

impl Way {
    pub fn go(&self, s: &mut State) {
        match self {
            Way::Group(id, turn) => {
                s.open_group_here(id);
                if let Some(turn) = turn {
                    s.jump_to_group_turn(id, turn.clone());
                }
            }
            Way::Own(id, turn) => {
                s.open_member_here(id);
                s.jump_to_turn(turn.clone());
            }
            Way::Work(chat) => {
                s.open_chat_in_place(chat);
            }
        }
    }
}

pub(super) fn way(s: &State, from: &CrewNoteFrom) -> Option<Way> {
    let chat = from.chat_id.as_deref()?;
    let seat = s.crew.seat(chat)?;
    let turn = from.turn_id.clone();
    Some(match seat.place {
        Place::Group(id) => {
            let turn = [&from.turn_id, &from.goes_on_with].into_iter().flatten().find_map(|turn| entry(turn));
            Way::Group(s.group_named(id)?.id.clone(), turn.map(str::to_owned))
        }
        Place::Personal => Way::Own(seat.member?.id.clone(), turn),
        Place::Earlier | Place::Teammates | Place::Initiative => Way::Work(chat.to_owned()),
    })
}

/// Where and when a note of `member` was learned, and where it counts when a group keeps it to itself.
/// None when nobody knows more than the date.
pub(super) fn origin_words(s: &State, member: &CrewMemberView, note: &MemoryNote, now: i64) -> Option<String> {
    let from = note.from.as_ref();
    let when = from.map(|from| local_time::since(i64::try_from(from.at).unwrap_or(i64::MAX), now));
    let group = from.and_then(|from| s.group_named(from.place.as_ref()?.group()?));
    let origin = from.zip(when.as_deref()).and_then(|(from, when)| {
        notes::origin_words(from, &member.name, group.map(|group| group.name.as_str()), when)
    });
    let Some(kept) = kept_words(s, &note.only_in) else { return origin };
    let learned_there = group.is_some_and(|group| note.only_in == [group.id.as_str()]);
    Some(notes::kept_origin(&kept, origin.as_deref(), learned_there, when.as_deref()))
}

/// These words under a note in About → Memory, a link to the answer it was learned in while there is
/// one. `more` stands after them, and on a phone under them, so that they keep the width.
pub(super) fn origin(s: &State, look: Look, note: &MemoryNote, words: String, more: Option<El>) -> El {
    let c = &look.t.colors;
    let label = text(words.clone()).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere().min_w(0.0).shrink();
    let whole = Span::new(0, words.len()).underline(c.muted_foreground);
    let line = row().key(format!("crew-memory-from-{}", note.id)).min_w(0.0).shrink().items_center();
    let around = |line: El| {
        let line = row().w_full().gap(4.0).items_center().child(line);
        match more {
            Some(more) if look.phone => col().w_full().child(line).child(row().w_full().child(more)),
            more => line.children(more),
        }
    };
    let from = note.from.as_ref().filter(|from| from.by == CrewNoteBy::Member);
    let Some(way) = from.and_then(|from| way(s, from)) else { return around(line.child(label)) };
    let line = line
        .role("button")
        .label(format!("{words}. Open it"))
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .radius(6.0)
        .min_h(if look.phone { 44.0 } else { 20.0 })
        .hover(c.row_hover)
        .child(label.spans(vec![whole]))
        .on_press(move |s: &mut State| {
            // The sheet of a skill can stand over the very answer that this leads to.
            s.close_unchanged_skill_sheet();
            way.go(s);
        });
    around(line)
}
