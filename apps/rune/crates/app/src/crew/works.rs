//! The jobs teammates go on with until they are done: what the computer told of them, the presses on
//! their cards, and what became of a press that did nothing. `works_card` draws them; the words are
//! in `model::crew_works`.

use std::collections::BTreeMap;

use model::crew_requests::Heard;
use model::crew_rooms::Turn;
use model::crew_works::{self as works, Press, Works};
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{
    CrewWork, CrewWorkAnswerPayload, CrewWorkReply, CrewWorkState, DeviceAccess, WsError, WsRequestType, WsWatchName,
};

use super::form_rows::choices_for;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const CHANGED: &str = "CREW_WORK_CHANGED";
const OTHER_RUNS: &str = "CREW_WORK_OTHER_RUNS";
const LOST: &str = "That did not reach your computer. Try again.";
/// The menu with how many rounds an offer allows.
pub(super) const ROUNDS_MENU: &str = "crew-work-rounds-menu";
/// The rounds an offer allows until the person picks another number.
const ROUNDS: u32 = 10;

/// Why a press did nothing.
enum Trouble {
    /// Another job goes on in the chat.
    OtherRuns,
    Words(String),
}

/// The open menu with how many rounds an offer allows.
struct RoundsMenu {
    /// The offer.
    id: String,
    /// A talk was on screen since it opened. Before the first drawing none is.
    seen: bool,
}

#[derive(Default)]
pub(crate) struct WorksUi {
    pub list: Works,
    /// What the computer has answered so far, for a page that says that nobody needs the person.
    pub heard: Heard,
    /// This link was asked for the scope.
    watched: bool,
    /// The presses the computer has not answered, by job.
    asked: BTreeMap<String, Press>,
    /// The presses that did nothing, by job, with the `rev` it had then.
    trouble: BTreeMap<String, (u64, Trouble)>,
    /// How many rounds the person picked for an offer.
    picked: BTreeMap<String, u32>,
    menu: Option<RoundsMenu>,
    pub(super) row: super::works_group::RowUi,
    pub(super) ends: super::works_notices::Ends,
}

impl WorksUi {
    /// The link was replaced: watch again. The presses it still owes an answer end as `closed`.
    pub fn relink(&mut self) {
        self.watched = false;
        self.heard.link_back();
    }

    /// The press on this job that waits for its answer.
    pub(super) fn asked(&self, id: &str) -> Option<&Press> {
        self.asked.get(id)
    }

    /// How many rounds the offer `id` allows.
    pub(super) fn picked(&self, id: &str) -> u32 {
        self.picked.get(id).copied().unwrap_or(ROUNDS)
    }

    /// Why the last press did nothing, as long as that is still so, and whether another one would do
    /// nothing either.
    pub(super) fn trouble(&self, work: &CrewWork, name: &str) -> Option<(String, bool)> {
        let (_, trouble) = self.trouble.get(&work.id).filter(|(rev, _)| *rev == work.rev)?;
        match trouble {
            Trouble::Words(words) => Some((words.clone(), false)),
            Trouble::OtherRuns => {
                let runs = self.list.running_in(&work.chat_id).is_some_and(|other| other.id != work.id);
                runs.then(|| (format!("{name} works on another job here. Stop that one first."), true))
            }
        }
    }

    fn failed(&mut self, id: &str, trouble: Trouble) {
        if let Some(work) = self.list.get(id) {
            self.trouble.insert(id.to_owned(), (work.rev, trouble));
        }
    }
}

impl State {
    /// Watch the jobs while a talk of the crew or a page that tells of them is on screen, never at
    /// boot. To watch is a promise: from then on the computer lets teammates offer to go on, because
    /// somebody sees the card, or a row that leads to it.
    /// The menu goes with its offer.
    pub(crate) fn crew_works_tick(&mut self) {
        let talk = self.crew_talk_on();
        if let Some(menu) = self.crew_ui.works.menu.take() {
            if (menu.seen && !talk) || !self.offers_rounds(&menu.id) {
                self.close(ROUNDS_MENU);
            } else {
                self.crew_ui.works.menu = Some(RoundsMenu { seen: menu.seen || talk, ..menu });
            }
        }
        if !(talk || self.jobs_on_page()) || self.crew_ui.works.watched || self.session.status != client::link::Status::Live || !self.crew.loaded {
            return;
        }
        self.crew_ui.works.watched = true;
        self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: works::SCOPE.to_owned() });
    }

    /// A frame of the scope. An older host answers with its Crew view, which has none of this.
    pub(crate) fn crew_works_watched(&mut self, value: &Value, delta: bool) {
        let ui = &mut self.crew_ui.works;
        let before = ui.list.known().then(|| ui.list.clone());
        if delta {
            ui.list.change(value);
        } else if ui.list.replace(value) {
            ui.heard = Heard::Answer;
        } else {
            log::info!("[crew.works] this host does not tell of work that goes on");
            ui.heard = Heard::HasNone;
        }
        let WorksUi { list, trouble, picked, .. } = ui;
        trouble.retain(|id, (rev, _)| list.get(id).is_some_and(|work| work.rev == *rev));
        picked.retain(|id, _| list.get(id).is_some());
        self.crew_tell_works(before);
    }

    /// The jobs whose card stands under an answer in `chat`, on a page of `group` or on none of any
    /// group. A job of a group is told of nowhere else.
    pub(super) fn works_here<'a>(&'a self, chat: &'a str, turn: &'a str, group: Option<&'a str>) -> impl Iterator<Item = &'a CrewWork> {
        self.crew_ui.works.list.under(chat, turn).filter(move |work| work.group_id.as_deref() == group)
    }

    /// Whether a turn of a group has the card of a job under it: then it has a place of its own there.
    pub(super) fn turn_has_work(&self, turn: &Turn) -> bool {
        let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
        chat.is_some_and(|(chat, own)| self.works_here(chat, own, turn.group_id.as_deref()).next().is_some())
    }

    /// The host has no jobs to tell of, or it refused for now.
    pub(crate) fn crew_works_refused(&mut self, error: &WsError) {
        log::info!("[crew.works] the watch was refused: {}", error.code);
        let heard = &mut self.crew_ui.works.heard;
        if super::rooms::unknown(error) { *heard = Heard::HasNone } else { heard.refuse() }
    }

    /// Whether this device may only look.
    pub(super) fn works_locked(&self) -> bool {
        self.crew.read_only || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }

    fn offers_rounds(&self, id: &str) -> bool {
        let work = self.crew_ui.works.list.get(id);
        work.is_some_and(|work| work.state == CrewWorkState::Offered) && !self.works_locked()
    }

    pub(super) fn open_work_rounds(&mut self, id: &str) {
        self.crew_ui.works.menu = Some(RoundsMenu { id: id.to_owned(), seen: false });
        self.overlays.open(ROUNDS_MENU);
    }

    /// A press on a button of the job `id`. One that is still on its way, or that the job does not
    /// take any more, does nothing.
    pub(super) fn press_work(&mut self, id: &str, press: Press) {
        let live = self.session.status == client::link::Status::Live;
        let locked = self.works_locked();
        let ui = &mut self.crew_ui.works;
        let Some(work) = ui.list.get(id).filter(|_| live && !locked) else { return };
        if ui.asked.contains_key(id) || !works::presses(work, ui.picked(id)).contains(&press) {
            return;
        }
        let payload = CrewWorkAnswerPayload { work_id: id.to_owned(), rev: work.rev, answer: press.answer, rounds: press.rounds };
        log::info!("[crew.works] {:?} for {id}", press.answer);
        ui.trouble.remove(id);
        ui.asked.insert(id.to_owned(), press);
        self.command(WsRequestType::CrewWorkAnswer, json!(payload), Pending::Crew(Call::Work(id.to_owned())));
    }

    pub(super) fn crew_work_reply(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.works;
        ui.asked.remove(id);
        let read = |value: Option<Value>| value.and_then(|value| serde_json::from_value::<CrewWorkReply>(value).ok());
        let error = match result {
            Ok(value) => {
                match read(value) {
                    Some(reply) => ui.list.put(reply.work),
                    None => log::warn!("[crew.works] the answer about {id} could not be read"),
                }
                return;
            }
            Err(error) => error,
        };
        log::warn!("[crew.works] {id} refused: {}", error.code);
        let trouble = match error.code.as_str() {
            CLOSED => Some(Trouble::Words(LOST.to_owned())),
            OTHER_RUNS => Some(Trouble::OtherRuns),
            // Another device was first. The card shows what became of the job.
            CHANGED => None,
            "CREW_ROOMS_UNAVAILABLE" => Some(Trouble::Words("Your computer can't do this right now. Try again later.".to_owned())),
            _ => Some(Trouble::Words(super::rooms::words(&error))),
        };
        if let Some(reply) = read(error.details) {
            ui.list.put(reply.work);
        }
        if let Some(trouble) = trouble {
            ui.failed(id, trouble);
        }
    }
}

/// The menu of an offer, over the page in Crew and in Code.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let menu = s.crew_ui.works.menu.as_ref().filter(|menu| s.offers_rounds(&menu.id));
    let Some(id) = menu.map(|menu| menu.id.clone()) else { return };
    let options = works::ROUNDS.map(works::rounds);
    let names = options.each_ref().map(String::as_str);
    let picked = works::ROUNDS.iter().position(|rounds| *rounds == s.crew_ui.works.picked(&id));
    let anchor = rounds_key(&id);
    choices_for(s, t, ROUNDS_MENU, &anchor, "How many rounds at most", &names, picked, phone, layer, move |s, n| {
        s.crew_ui.works.menu = None;
        s.crew_ui.works.picked.insert(id.clone(), works::ROUNDS[n]);
    });
}

/// The button with how many rounds the offer `id` allows.
pub(super) fn rounds_key(id: &str) -> String {
    format!("crew-work-rounds-{id}")
}
