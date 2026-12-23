//! What the crew does unasked, in the app: the lazy `initiative` watch, and what the answers to
//! an idea send. The host owns the ideas; a command's reply or the next watch frame is what
//! changes them. Drawing is in `today_ideas`.

use std::collections::BTreeMap;

use model::crew::CrewPage;
use model::crew_initiative::{self as initiative, CrewIdea, IdeaState, Initiative, MAX_TEXT_BYTES, Status};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};
use ui::overlay::ToastKind;

use super::members::Call;
use super::routines::unknown_read;
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How long the line in place of an answered idea stays, in seconds: the time to press Undo.
pub(crate) const NOTE_SECS: f64 = 10.0;
pub(crate) const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
const CANNOT_ANSWER: &str = "This device can't answer ideas";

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
    /// It repeats one the link lost.
    retry: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// The member took it.
    OnIt,
    /// Put away here, with Undo.
    Away { muted: bool },
    Elsewhere,
}

/// The line that takes an answered idea's place, so the rows under it stay where they are.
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
    view_only: bool,
    /// The ideas on screen, in the order they came to it.
    order: Vec<String>,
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

    pub fn note(&self, id: &str) -> Option<Said> {
        self.notes.get(id).map(|note| note.said)
    }

    /// Show a line in place of an idea, for a scene.
    pub fn say(&mut self, id: &str, said: Said, until: f64) {
        self.notes.insert(id.to_owned(), Note { said, until });
    }

    /// An idea has a row while it waits, while its answer is on the wire, and while a line
    /// stands in its place.
    fn has_row(&self, idea: &CrewIdea) -> bool {
        idea.waits() || self.doing(&idea.id).is_some() || self.notes.contains_key(&idea.id)
    }

    /// The rows of "Ideas from your crew": the ones already on screen where they are, then what
    /// came since.
    pub fn rows(&self) -> Vec<&CrewIdea> {
        let listed = self.order.iter().filter_map(|id| self.list.idea(id));
        let new = self.list.ideas().iter().filter(|idea| !self.order.contains(&idea.id));
        listed.chain(new).filter(|idea| self.has_row(idea)).collect()
    }

    /// Keep the rows on screen where they are, whatever the next frame brings.
    fn pin(&mut self) {
        self.order = self.rows().into_iter().map(|idea| idea.id.clone()).collect();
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

    /// Take the host's view. An idea on screen that someone answered says what became of it.
    fn replace(&mut self, value: &Value, now: f64) {
        self.pin();
        let shown: Vec<String> = self.list.ideas().iter().filter(|i| i.waits()).map(|i| i.id.clone()).collect();
        self.list.replace(value);
        for id in shown {
            let Some(state) = self.list.idea(&id).map(|idea| idea.state) else {
                self.forget(&id);
                continue;
            };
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
                    self.forget(&id);
                    continue;
                }
            };
            self.settle(&id, state, said, now);
        }
        // One that waits again was brought back, here or on another device.
        let list = &self.list;
        let waits = |id: &str| list.idea(id).is_some_and(CrewIdea::waits);
        self.notes.retain(|id, _| !waits(id));
        self.pin();
    }
}

fn words(error: &WsError, name: &str) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "CREW_MEMBER_BUSY" => format!("{name} is busy. Try again in a moment"),
        "CREW_CHAT_FAILED" => "The chat didn't open. Try again in a minute.".to_owned(),
        "CREW_ROUTINES_UNAVAILABLE" => "Ideas aren't running on this computer right now.".to_owned(),
        "forbidden" => CANNOT_ANSWER.to_owned(),
        code if error.message.is_empty() => code.to_owned(),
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

    /// Today reads the crew's ideas while it is on screen. Never at boot.
    pub(crate) fn crew_initiative_tick(&mut self) -> bool {
        let now = self.now;
        let today = self.on_today();
        let ui = &mut self.crew_ui.initiative;
        let notes = ui.notes.len();
        ui.notes.retain(|_, note| note.until > now);
        let mut changed = notes != ui.notes.len();
        if !today {
            // The next visit lists the newest first again.
            ui.order.clear();
            ui.edit = None;
            ui.menu = None;
            return false;
        }
        ui.pin();
        let wall = now_ms() as i64;
        changed |= ui.next_change.is_some_and(|at| at <= wall);
        ui.next_change = ui.list.next_change(wall);
        if self.session.status != client::link::Status::Live || !self.crew.loaded {
            return changed;
        }
        changed | self.watch_initiative()
    }

    /// Draw again when a line has had its time or a reason not to look ends.
    pub(crate) fn crew_initiative_wake(&self, tx: &mut rune::Tx) {
        let ui = &self.crew_ui.initiative;
        for note in ui.notes.values() {
            tx.wake_at(note.until);
        }
        if let Some(at) = ui.next_change.filter(|_| self.on_today()) {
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
    }

    /// The host refused the watch. The plain read says why: an older host does not know it.
    pub(crate) fn crew_initiative_refused(&mut self, error: &WsError) {
        log::warn!("[crew.initiative] watch refused: {}", error.code);
        // The link asks a refused watch again a few times; one answer is enough.
        if error.code != "rate_limited" && self.crew_ui.initiative.list.status != Status::Unsupported {
            self.raw_call_with("crew_initiative", json!({}), |_| Pending::Crew(Call::Initiative(IdeaCall::List)));
        }
    }

    fn initiative_read(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => self.crew_initiative_watched(&value.unwrap_or(Value::Null)),
            Err(e) => {
                log::warn!("[crew.initiative] read refused: {}", e.code);
                self.crew_ui.initiative.list.status = if unknown_read(&e) {
                    Status::Unsupported
                } else {
                    Status::Error(if e.message.is_empty() { e.code } else { e.message })
                };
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
        let again = ui.sent.remove(id).filter(|sent| sent.doing == Doing::Start && sent.text == text);
        let retry = again.is_some();
        let command = again.map_or_else(crate::ids::uuid, |sent| sent.command);
        let sent = Sent { doing: Doing::Start, text: text.to_owned(), command: command.clone(), lost: false, retry };
        ui.sent.insert(id.to_owned(), sent);
        ui.errors.remove(id);
        log::info!("[crew.initiative] start idea {id}");
        let call = IdeaCall::Start(id.to_owned());
        self.raw_call_with_command_id("crew_idea_start", json!({"ideaId": id, "text": text}), command, |_| {
            Pending::Crew(Call::Initiative(call))
        });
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
        let sent =
            Sent { doing: Doing::Answer(answer), text: String::new(), command: command.clone(), lost: false, retry: false };
        let ui = &mut self.crew_ui.initiative;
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
        let ui = &mut self.crew_ui.initiative;
        if error.code == "forbidden" {
            ui.view_only = true;
        }
        match (error.code.as_str(), doing) {
            // It may have happened: the next frame tells, and a retry of a start is the same one.
            (CLOSED, _) => {
                if let Some(sent) = ui.sent.get_mut(id) {
                    sent.lost = true;
                }
            }
            (_, Doing::Answer(Answer::Restore)) => {
                ui.forget(id);
                ui.notes.remove(id);
                let words = match error.code.as_str() {
                    "CREW_IDEA_CLOSED" => "It's too late to bring that idea back".to_owned(),
                    _ => words(error, name.as_deref().unwrap_or("Your teammate")),
                };
                self.toasts.push(self.now, ToastKind::Info, words, None);
                return;
            }
            ("CREW_IDEA_CLOSED", _) if error.message.contains("too old") => {
                ui.forget(id);
                ui.list.set_state(id, IdeaState::Expired);
                self.toasts.push(self.now, ToastKind::Info, "That idea is too old to start now", None);
                return;
            }
            ("CREW_IDEA_CLOSED", _) => {
                // Our own start is still under way on the host when the link lost its answer.
                let ours = ui.sent.get(id).is_some_and(|sent| sent.retry) && error.message.contains("being started");
                let said = if ours { Said::OnIt } else { Said::Elsewhere };
                // The next frame has the state it is really in.
                ui.settle(id, IdeaState::Started, said, now);
                return;
            }
            ("not_found", _) => {
                ui.forget(id);
                ui.list.remove(id);
                let gone = name.filter(|_| !error.message.contains("crew member"));
                let words = match gone {
                    Some(_) => "That idea isn't there any more",
                    None => "They aren't on the crew any more",
                };
                self.toasts.push(self.now, ToastKind::Info, words, None);
                return;
            }
            _ => {
                ui.sent.remove(id);
                // The host puts it back, and its frame follows.
                ui.list.set_state(id, IdeaState::New);
            }
        }
        ui.errors.insert(id.to_owned(), words(error, name.as_deref().unwrap_or("Your teammate")));
    }

    /// Go to the chat a started idea runs in.
    pub(crate) fn open_idea_chat(&mut self, id: &str) {
        let member = self.crew_ui.initiative.list.idea(id).map(|idea| idea.member_id.clone());
        if let Some(member) = member {
            self.crew_ui.initiative.notes.remove(id);
            self.open_crew_member(&member);
        }
    }

    /// Where a member's looks are set. That is their About page until it has a tab for them.
    pub(crate) fn open_member_initiative(&mut self, member: &str) {
        self.crew_ui.initiative.menu = None;
        self.open_crew_member(member);
        self.open_crew_about(member);
    }
}
