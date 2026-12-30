//! What the crew does unasked, in the app: the lazy `initiative` watch, and what the answers to
//! an idea send. The host owns the ideas; a command's reply or the next watch frame is what
//! changes them. Drawing is in `today_ideas`.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::CrewPage;
use model::crew_initiative::{self as initiative, CrewIdea, IdeaState, Initiative, MAX_TEXT_BYTES, Status};
use rune::TextEdit;
use serde::Deserialize;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};
use ui::overlay::ToastKind;

use super::about_state::AboutTab;
use super::idea_places::IdeaPlaces;
use super::initiative_settings::SettingsUi;
use super::members::Call;
use super::routines::unknown_read;
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How long the line in place of an answered idea stays, in seconds: the time to press Undo.
/// It stays longer while someone is at the list (`idea_places`).
pub(crate) const NOTE_SECS: f64 = 10.0;
/// The section's key.
pub(crate) const IDEAS: &str = "crew-ideas";
pub(crate) const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
const CANNOT_ANSWER: &str = "This device can't answer ideas.";

/// A person's answer that starts nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Dismiss,
    /// Put it away, and suggest nothing of its kind again.
    Mute,
    /// Undo either.
    Restore,
}

impl Answer {
    fn wire(self) -> &'static str {
        match self {
            Answer::Dismiss => "dismiss",
            Answer::Mute => "mute",
            Answer::Restore => "restore",
        }
    }
}

/// An initiative request on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IdeaCall {
    List,
    /// Start, by idea id.
    Start(String),
    Answer(String, Answer),
}

/// What an idea's row waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Doing {
    Start,
    Answer(Answer),
}

/// A request about one idea.
struct Sent {
    doing: Doing,
    /// The text a start sent.
    text: String,
    command: String,
    /// The link closed before an answer came, so it may have happened.
    lost: bool,
    /// It repeats a start the link lost: the same words under the same command id.
    retry: bool,
    /// The link lost a start of this idea before it, and that one may have happened.
    after_start: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// The member took it.
    OnIt,
    /// Put away here, with Undo.
    Away { muted: bool },
    Elsewhere,
    /// It ran out, or its member is not on the crew any more.
    Gone,
}

/// Why the host did not take an answer, from the error's code and details alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refused {
    /// The link closed: it may have happened.
    Lost,
    /// Someone answered it, or it ran out. The state it is in, if the host says.
    Closed(Option<IdeaState>),
    NotFound,
    /// The idea still waits.
    Other,
}

fn refused(error: &WsError) -> Refused {
    match error.code.as_str() {
        CLOSED => Refused::Lost,
        "not_found" => Refused::NotFound,
        "CREW_IDEA_CLOSED" => {
            let state = error.details.as_ref().and_then(|details| details.get("state"));
            Refused::Closed(state.and_then(|state| IdeaState::deserialize(state).ok()))
        }
        _ => Refused::Other,
    }
}

/// The line that takes an answered idea's place, at the height its row had, so the rows under
/// it stay where they are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Note {
    pub said: Said,
    /// On the app's clock.
    until: f64,
}

/// The dialog that changes an idea's text before it starts.
pub(crate) struct Edit {
    pub idea: String,
    pub text: TextEdit,
}

#[derive(Default)]
pub(crate) struct InitiativeUi {
    pub list: Initiative,
    /// The watch was asked for on this link.
    watched: bool,
    /// The host refused a change from this device.
    pub view_only: bool,
    /// The ideas on screen, in the order they came to it.
    order: Vec<String>,
    /// Where their rows stand.
    pub places: IdeaPlaces,
    sent: BTreeMap<String, Sent>,
    notes: BTreeMap<String, Note>,
    /// Why an answer did not go through, by idea.
    pub errors: BTreeMap<String, String>,
    pub edit: Option<Edit>,
    /// The idea whose menu is open.
    pub menu: Option<String>,
    /// Takes a key press that lands after the dialog closed.
    pub scratch: TextEdit,
    /// When a reason not to look next ends by the clock, in epoch ms.
    next_change: Option<i64>,
    /// What a person is changing of a member's settings and looks.
    pub settings: SettingsUi,
}

impl InitiativeUi {
    /// The link was replaced: watch again. Commands in flight settle as `closed`.
    pub fn relink(&mut self) {
        self.watched = false;
        self.view_only = false;
        if self.list.status != Status::Ready {
            self.list.status = Status::Loading;
        }
    }

    /// What this idea's row waits for.
    pub fn doing(&self, id: &str) -> Option<Doing> {
        self.sent.get(id).filter(|sent| !sent.lost).map(|sent| sent.doing)
    }

    /// Whether the link lost a start of this idea, which may have happened.
    fn lost_start(&self, id: &str) -> bool {
        self.sent.get(id).is_some_and(|sent| sent.after_start || (sent.lost && sent.doing == Doing::Start))
    }

    pub fn note(&self, id: &str) -> Option<Said> {
        self.notes.get(id).map(|note| note.said)
    }

    /// Show a line in place of an idea, for a scene.
    pub fn say(&mut self, id: &str, said: Said, until: f64) {
        self.notes.insert(id.to_owned(), Note { said, until });
    }

    /// An idea has a row while it waits, while its answer is on the wire, and while a line
    /// stands in its place.
    fn has_row(&self, id: &str) -> bool {
        let waits = self.list.idea(id).is_some_and(|idea| idea.waits() || self.doing(id).is_some());
        waits || self.notes.contains_key(id)
    }

    /// The rows of "Ideas from your crew": the ones already on screen where they are, then what
    /// came since. One the host does not list any more has no idea to show.
    pub fn rows(&self) -> Vec<(&str, Option<&CrewIdea>)> {
        let new = self.list.ideas().iter().map(|idea| &idea.id).filter(|id| !self.order.contains(id));
        let ids = self.order.iter().chain(new).filter(|id| self.has_row(id));
        ids.map(|id| (id.as_str(), self.list.idea(id))).collect()
    }

    /// Keep the rows on screen where they are, whatever the next frame brings.
    fn pin(&mut self) {
        self.order = self.rows().into_iter().map(|(id, _)| id.to_owned()).collect();
        self.places.keep(&self.order);
    }

    /// Whether no row may leave its place now.
    fn held(&self, now: f64) -> bool {
        self.places.held(now) || self.menu.is_some() || self.edit.is_some()
    }

    /// Take the lines away that have had their time, unless someone is at the list.
    fn release(&mut self, now: f64) -> bool {
        if self.held(now) {
            return false;
        }
        let over: Vec<String> =
            self.notes.iter().filter(|(_, note)| note.until <= now).map(|(id, _)| id.clone()).collect();
        for id in &over {
            self.notes.remove(id);
            self.errors.remove(id);
            self.places.forget(id);
        }
        !over.is_empty()
    }

    /// Today is closed: the next visit lists the newest first again.
    fn leave_page(&mut self) {
        self.order.clear();
        self.notes.clear();
        self.places = IdeaPlaces::default();
        self.edit = None;
        self.menu = None;
    }

    fn forget(&mut self, id: &str) {
        self.sent.remove(id);
        self.errors.remove(id);
        if self.menu.as_deref() == Some(id) {
            self.menu = None;
        }
        if self.edit.as_ref().is_some_and(|edit| edit.idea == id) {
            self.edit = None;
        }
    }

    /// The idea is answered: `said` takes its row's place for a while.
    fn settle(&mut self, id: &str, state: IdeaState, said: Said, now: f64) {
        self.forget(id);
        self.list.set_state(id, state);
        self.notes.insert(id.to_owned(), Note { said, until: now + NOTE_SECS });
    }

    /// Nobody can answer the idea any more. A line keeps its place if it had one on screen.
    fn gone(&mut self, id: &str, now: f64) {
        self.forget(id);
        if self.places.seen(id) {
            self.notes.insert(id.to_owned(), Note { said: Said::Gone, until: now + NOTE_SECS });
        } else {
            self.notes.remove(id);
        }
    }

    /// Take the host's view. An idea on screen that someone answered says what became of it.
    fn replace(&mut self, value: &Value, now: f64) {
        self.pin();
        let shown: Vec<String> = self.list.ideas().iter().filter(|i| i.waits()).map(|i| i.id.clone()).collect();
        self.list.replace(value);
        if self.list.status == Status::Unsupported {
            // An older build answers on this link: nothing here can be started any more.
            self.leave_page();
            self.sent.clear();
            self.errors.clear();
            return;
        }
        for id in shown {
            let Some(state) = self.list.idea(&id).map(|idea| idea.state) else {
                self.gone(&id, now);
                continue;
            };
            if state == IdeaState::Starting {
                // The row says "Starting…"; what the link lost is under way after all.
                self.errors.remove(&id);
            }
            // An answer on the wire says it itself.
            if matches!(state, IdeaState::New | IdeaState::Starting) || self.doing(&id).is_some() {
                continue;
            }
            let lost = self.sent.get(&id).map(|sent| sent.doing);
            let said = match (state, lost) {
                (IdeaState::Started, Some(Doing::Start)) => Said::OnIt,
                (IdeaState::Dismissed | IdeaState::Muted, Some(Doing::Answer(_))) => {
                    Said::Away { muted: state == IdeaState::Muted }
                }
                (IdeaState::Started | IdeaState::Dismissed | IdeaState::Muted, _) => Said::Elsewhere,
                _ => {
                    self.gone(&id, now);
                    continue;
                }
            };
            self.settle(&id, state, said, now);
        }
        let mut back = Vec::new();
        for (id, note) in &mut self.notes {
            match self.list.idea(id) {
                None => note.said = Said::Gone,
                Some(idea) if idea.waits() => back.push(id.clone()),
                // A start that was on its way failed, and then someone put the idea away.
                Some(idea) if matches!(idea.state, IdeaState::Dismissed | IdeaState::Muted) => {
                    if note.said == Said::OnIt {
                        note.said = Said::Elsewhere;
                    }
                }
                Some(_) => {}
            }
        }
        // An Undo the link lost may come through after its line had its time.
        for (id, sent) in &self.sent {
            let undo = sent.lost && sent.doing == Doing::Answer(Answer::Restore);
            if undo && self.list.idea(id).is_some_and(CrewIdea::waits) {
                back.push(id.clone());
            }
        }
        // One that waits again was brought back, here or on another device.
        for id in back {
            self.notes.remove(&id);
            self.places.back(&id, now);
            if self.doing(&id).is_none() {
                self.forget(&id);
            }
        }
        self.pin();
    }
}

fn words(error: &WsError, name: &str) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "CREW_MEMBER_BUSY" => format!("{name} is busy. Try again in a moment."),
        // Someone pressed Stop in the chat before its agent had the idea.
        "STOPPED" | "TURN_STOPPED_BEFORE_SENT" => format!("This start was stopped before {name} got it."),
        // The host says this for a stopped start too, so it does not blame the chat.
        "CREW_CHAT_FAILED" => format!("{name} didn't get this idea. You can start it again."),
        "CREW_ROUTINES_UNAVAILABLE" => "Ideas aren't running on your computer right now.".to_owned(),
        "forbidden" => CANNOT_ANSWER.to_owned(),
        code if error.message.is_empty() => code.to_owned(),
        // `CREW_CANNOT_ASK_FIRST` too: the host's message says what helps.
        _ => error.message.clone(),
    }
}

impl State {
    /// Whether this device may only look at ideas.
    pub(crate) fn ideas_locked(&self) -> bool {
        self.crew.read_only
            || self.crew_ui.initiative.view_only
            || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }

    pub(super) fn on_today(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Today
    }

    /// Whether the page on screen can show who looks around: Today, Settings, and About a member,
    /// whose Initiative tab is whole in its first frame because the view is there before it.
    fn initiative_wanted(&self) -> bool {
        let settings = self.in_crew() && self.crew.crew_page == CrewPage::Settings;
        self.on_today() || settings || self.about_member_id().is_some()
    }

    /// The pages that show it read the crew's initiative while they are on screen. Never at boot.
    pub(crate) fn crew_initiative_tick(&mut self) -> bool {
        let wanted = self.initiative_wanted();
        let mut changed = self.ideas_tick();
        changed |= self.offers_tick();
        self.done_alone_tick();
        if !wanted {
            self.crew_ui.initiative.settings.leave();
            if !self.counts_own_ideas() {
                return changed;
            }
        }
        let wall = now_ms() as i64;
        let ui = &mut self.crew_ui.initiative;
        changed |= ui.next_change.is_some_and(|at| at <= wall);
        ui.next_change = ui.list.next_change(wall);
        if self.session.status != client::link::Status::Live || !self.crew.loaded {
            return changed;
        }
        changed | self.watch_initiative()
    }

    /// Today's rows: the ones that have had their time go, and so do those of members let go.
    fn ideas_tick(&mut self) -> bool {
        let now = self.now;
        let today = self.on_today();
        let crew: BTreeSet<&str> = self.crew.members.iter().map(|m| m.id.as_str()).collect();
        let ui = &mut self.crew_ui.initiative;
        if !today {
            ui.leave_page();
            return false;
        }
        let mut changed = ui.release(now);
        let left: Vec<String> = ui
            .rows()
            .into_iter()
            .filter(|(id, idea)| {
                ui.note(id).is_none()
                    && ui.places.seen(id)
                    && idea.is_some_and(|idea| !crew.contains(idea.member_id.as_str()))
            })
            .map(|(id, _)| id.to_owned())
            .collect();
        for id in left {
            ui.gone(&id, now);
            changed = true;
        }
        ui.pin();
        changed
    }

    /// The tick, with where the pointer and the focus are, and a wake for when a line has had its time or a
    /// reason not to look ends.
    pub(crate) fn crew_initiative_poll(&mut self, tx: &mut rune::Tx) -> bool {
        let hovered = tx.is_hovered(IDEAS) && !ui::pointer::coarse();
        // A click leaves the focus behind as well, so only the keyboard's counts.
        let focused = tx.focus_within(IDEAS) && tx.focus_visible();
        self.crew_ui.initiative.places.at_list(hovered, focused);
        let changed = self.crew_initiative_tick();
        self.crew_initiative_wake(tx);
        changed
    }

    fn crew_initiative_wake(&self, tx: &mut rune::Tx) {
        let ui = &self.crew_ui.initiative;
        // A line that has had its time waits for the pointer and the focus to leave, which polls by itself.
        for note in ui.notes.values().filter(|note| note.until > self.now) {
            tx.wake_at(note.until);
        }
        if let Some(at) = ui.places.touch_ends(self.now).filter(|_| !ui.notes.is_empty()) {
            tx.wake_at(at);
        }
        if let Some(at) = self.crew_ui.done.wake() {
            tx.wake_at(at);
        }
        if let Some(at) = ui.next_change.filter(|_| self.initiative_wanted()) {
            tx.wake_at(self.now + (at as f64 - now_ms()).max(0.0) / 1000.0);
        }
    }

    /// Subscribe once per link.
    fn watch_initiative(&mut self) -> bool {
        if self.crew_ui.initiative.watched {
            return false;
        }
        self.crew_ui.initiative.watched = true;
        log::info!("[crew.initiative] watching initiative");
        self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: initiative::SCOPE.to_owned() });
        true
    }

    /// Try again after an error.
    pub(crate) fn retry_initiative(&mut self) {
        let ui = &mut self.crew_ui.initiative;
        ui.list.status = Status::Loading;
        ui.watched = false;
        self.crew_initiative_tick();
    }

    pub(crate) fn crew_initiative_watched(&mut self, value: &Value) {
        let now = self.now;
        let ui = &mut self.crew_ui.initiative;
        ui.replace(value, now);
        log::debug!(
            "[crew.initiative] {} members, {} ideas, {} shown",
            ui.list.members().len(),
            ui.list.ideas().len(),
            ui.order.len()
        );
        self.offers_tick();
        self.initiative_settings_watched();
    }

    /// The host refused the watch. The plain read says why: an older host does not know it.
    pub(crate) fn crew_initiative_refused(&mut self, error: &WsError) {
        log::warn!("[crew.initiative] watch refused: {}", error.code);
        // The link asks for a refused watch again for as long as it is wanted. Each refusal is
        // read once, so the page says what is wrong now, until the host turns out to be too old.
        if error.code != "rate_limited" && self.crew_ui.initiative.list.status != Status::Unsupported {
            self.read_initiative();
        }
    }

    /// The host's view once more, now rather than with its next change.
    pub(super) fn read_initiative(&mut self) {
        self.raw_call_with("crew_initiative", json!({}), |_| Pending::Crew(Call::Initiative(IdeaCall::List)));
    }

    fn initiative_read(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => self.crew_initiative_watched(&value.unwrap_or(Value::Null)),
            // The next link watches again.
            Err(e) if e.code == CLOSED => {}
            Err(e) => {
                log::warn!("[crew.initiative] read refused: {}", e.code);
                if unknown_read(&e) {
                    // No view at all, as from a host that is too old for ideas.
                    self.crew_initiative_watched(&Value::Null);
                    return;
                }
                let why = if e.message.is_empty() { e.code } else { e.message };
                self.crew_ui.initiative.list.status = Status::Error(why);
            }
        }
    }

    /// The member an idea is from, as the crew names them.
    fn idea_member_name(&self, id: &str) -> Option<String> {
        let member = &self.crew_ui.initiative.list.idea(id)?.member_id;
        self.crew.members.iter().find(|m| m.id == *member).map(|m| m.name.clone())
    }

    /// Whether a press may answer this idea now.
    fn can_answer(&self, id: &str) -> bool {
        let ui = &self.crew_ui.initiative;
        !self.ideas_locked() && ui.doing(id).is_none()
    }

    /// Start on an idea's row, with the words it shows. A press on a row that has only just come
    /// under the finger or the pointer was meant for another; a key goes where the focus is.
    pub(crate) fn press_idea_start(&mut self, id: &str, text: &str, tx: &rune::Tx) {
        if tx.press_point().is_some() && self.crew_ui.initiative.places.just_moved(id) {
            log::info!("[crew.initiative] start of idea {id} ignored: its row just moved");
            return;
        }
        self.start_idea(id, text);
    }

    /// Start an idea with `text`: what the row shows, or what the dialog holds. While the first
    /// press is unanswered another one sends nothing, and the same text after a dropped link goes
    /// under the same command id, so the member gets it once.
    pub(crate) fn start_idea(&mut self, id: &str, text: &str) {
        self.crew_ui.initiative.menu = None;
        let text = text.trim();
        let new = self.crew_ui.initiative.list.idea(id).is_some_and(|idea| idea.state == IdeaState::New);
        if !new || !self.can_answer(id) || text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return;
        }
        let ui = &mut self.crew_ui.initiative;
        let after_start = ui.lost_start(id);
        let again = ui.sent.remove(id).filter(|sent| sent.doing == Doing::Start && sent.text == text);
        let retry = again.is_some();
        let command = again.map_or_else(crate::ids::uuid, |sent| sent.command);
        let (doing, text) = (Doing::Start, text.to_owned());
        let payload = json!({"ideaId": id, "text": text});
        let sent = Sent { doing, text, command: command.clone(), lost: false, retry, after_start };
        ui.sent.insert(id.to_owned(), sent);
        ui.errors.remove(id);
        log::info!("[crew.initiative] start idea {id}");
        let call = IdeaCall::Start(id.to_owned());
        self.raw_call_with_command_id("crew_idea_start", payload, command, |_| Pending::Crew(Call::Initiative(call)));
    }

    /// Put an idea away, with or without its kind, or bring it back.
    pub(crate) fn answer_idea(&mut self, id: &str, answer: Answer) {
        self.crew_ui.initiative.menu = None;
        let ui = &self.crew_ui.initiative;
        let fits = match answer {
            Answer::Restore => matches!(ui.note(id), Some(Said::Away { .. })),
            Answer::Dismiss | Answer::Mute => ui.list.idea(id).is_some_and(|idea| idea.state == IdeaState::New),
        };
        if !fits || !self.can_answer(id) {
            return;
        }
        // The same answer twice changes nothing, so each press is a command of its own.
        let command = crate::ids::uuid();
        let ui = &mut self.crew_ui.initiative;
        let sent = Sent {
            doing: Doing::Answer(answer),
            text: String::new(),
            command: command.clone(),
            lost: false,
            retry: false,
            after_start: ui.lost_start(id),
        };
        ui.sent.insert(id.to_owned(), sent);
        ui.errors.remove(id);
        log::info!("[crew.initiative] {} idea {id}", answer.wire());
        let call = IdeaCall::Answer(id.to_owned(), answer);
        let payload = json!({"ideaId": id, "answer": answer.wire()});
        self.raw_call_with_command_id("crew_idea_answer", payload, command, |_| Pending::Crew(Call::Initiative(call)));
    }

    /// "Edit before starting": the dialog, with the idea's own text in it.
    pub(crate) fn edit_idea(&mut self, id: &str) {
        self.crew_ui.initiative.menu = None;
        if !self.can_answer(id) {
            return;
        }
        let ui = &mut self.crew_ui.initiative;
        let Some(idea) = ui.list.idea(id).filter(|idea| idea.state == IdeaState::New) else { return };
        ui.edit = Some(Edit { idea: id.to_owned(), text: TextEdit::new(&idea.text) });
        ui.errors.remove(id);
    }

    pub(crate) fn submit_idea_edit(&mut self) {
        let edit = self.crew_ui.initiative.edit.as_ref().map(|edit| (edit.idea.clone(), edit.text.text.clone()));
        if let Some((id, text)) = edit {
            self.start_idea(&id, &text);
        }
    }

    pub(crate) fn crew_initiative_reply(&mut self, call: IdeaCall, result: Result<Option<Value>, WsError>) {
        let (id, doing) = match call {
            IdeaCall::List => return self.initiative_read(result),
            IdeaCall::Start(id) => (id, Doing::Start),
            IdeaCall::Answer(id, answer) => (id, Doing::Answer(answer)),
        };
        let now = self.now;
        let error = match result {
            Ok(value) => {
                log::info!("[crew.initiative] {doing:?} done for idea {id}");
                let ui = &mut self.crew_ui.initiative;
                if let Some(idea) = value.as_ref().and_then(|value| value.get("idea"))
                    && let Ok(idea) = serde_json::from_value::<CrewIdea>(idea.clone())
                {
                    ui.list.upsert(idea);
                }
                match doing {
                    Doing::Start => ui.settle(&id, IdeaState::Started, Said::OnIt, now),
                    Doing::Answer(Answer::Dismiss) => {
                        ui.settle(&id, IdeaState::Dismissed, Said::Away { muted: false }, now);
                    }
                    Doing::Answer(Answer::Mute) => ui.settle(&id, IdeaState::Muted, Said::Away { muted: true }, now),
                    Doing::Answer(Answer::Restore) => {
                        ui.forget(&id);
                        ui.notes.remove(&id);
                        ui.places.back(&id, now);
                        ui.list.set_state(&id, IdeaState::New);
                    }
                }
                return;
            }
            Err(error) => error,
        };
        log::warn!("[crew.initiative] {doing:?} refused for idea {id}: {}", error.code);
        self.idea_refused(&id, doing, &error);
    }

    fn idea_refused(&mut self, id: &str, doing: Doing, error: &WsError) {
        let now = self.now;
        let name = self.idea_member_name(id);
        let who = name.as_deref().unwrap_or("Your teammate");
        let ui = &mut self.crew_ui.initiative;
        if error.code == "forbidden" {
            ui.view_only = true;
        }
        let undo = doing == Doing::Answer(Answer::Restore);
        // The row keeps its place and says it is gone; this says why.
        let mut why = None;
        match refused(error) {
            Refused::Lost => {
                // The next frame tells, and a retry of a start is the same one.
                if let Some(sent) = ui.sent.get_mut(id) {
                    sent.lost = true;
                }
                ui.errors.insert(id.to_owned(), words(error, who));
            }
            Refused::Other => {
                // The host puts it back, and its frame follows. An idea put away stays away.
                ui.sent.remove(id);
                if !undo {
                    ui.list.set_state(id, IdeaState::New);
                }
                ui.errors.insert(id.to_owned(), words(error, who));
            }
            Refused::NotFound => {
                ui.list.remove(id);
                ui.gone(id, now);
                let left = name.is_none() || error.message.contains("crew member");
                let words = if left { "They aren't on the crew any more" } else { "That idea isn't there any more" };
                why = Some(words.to_owned());
            }
            Refused::Closed(_) if undo => {
                ui.gone(id, now);
                why = Some("It's too late to bring that idea back".to_owned());
            }
            Refused::Closed(Some(IdeaState::Expired)) => {
                ui.list.set_state(id, IdeaState::Expired);
                ui.gone(id, now);
                why = Some("That idea is too old to start now".to_owned());
            }
            Refused::Closed(Some(state @ (IdeaState::Starting | IdeaState::Started))) if ui.lost_start(id) => {
                // The start the link lost may be what closed it, or another device's. The member
                // is on it either way, and that is all this says.
                if ui.sent.get(id).is_some_and(|sent| !sent.retry) {
                    why = Some(match doing {
                        Doing::Start => format!("{who} had already started on this idea. This Start did nothing"),
                        Doing::Answer(_) => format!("{who} had already started on this idea"),
                    });
                }
                if state == IdeaState::Started {
                    ui.settle(id, state, Said::OnIt, now);
                } else {
                    ui.list.set_state(id, state);
                    ui.errors.remove(id);
                    if let Some(sent) = ui.sent.get_mut(id) {
                        // What is left open is the lost start. With no text, a new press never
                        // repeats the command the host just refused.
                        (sent.doing, sent.lost) = (Doing::Start, true);
                        sent.text.clear();
                    }
                }
            }
            // The next frame has the state it is in when the host did not say.
            Refused::Closed(state) => ui.settle(id, state.unwrap_or(IdeaState::Started), Said::Elsewhere, now),
        }
        if undo && let Some(note) = ui.notes.get_mut(id) {
            // Time to press Undo again.
            note.until = note.until.max(now + NOTE_SECS);
        }
        if let Some(why) = why {
            self.toasts.push(now, ToastKind::Info, why, None);
        }
    }

    /// Go to the chat a started idea runs in.
    pub(crate) fn open_idea_chat(&mut self, id: &str) {
        let idea = self.crew_ui.initiative.list.idea(id).map(|idea| (idea.member_id.clone(), idea.chat_id.clone()));
        let Some((member, chat)) = idea else { return };
        // The member had begun it before the person did.
        if let Some(chat) = chat.filter(|chat| self.apart(chat).is_some()) {
            self.open_chat_in_place(&chat);
            return;
        }
        self.open_member_here(&member);
    }

    /// Where a member's looks are set.
    pub(crate) fn open_member_initiative(&mut self, member: &str) {
        self.crew_ui.initiative.menu = None;
        self.open_about_here(member);
        self.select_about_tab(AboutTab::Initiative);
    }
}
