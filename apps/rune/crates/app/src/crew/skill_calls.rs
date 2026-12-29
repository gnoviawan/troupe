//! What a person does with a teammate's skills: the switches in About → Abilities, the sheet of one
//! skill (`skill_form`), a suggestion's yes or no, and delete with its Undo. The host owns every
//! skill, so nothing here shows as done before it answers. What is written in one is never logged,
//! and neither is the host's own sentence, which can quote it.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_skills::{MAX_ON, Status};
use rune::TextEdit;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    CrewMemberSkills, CrewSkillAnswerPayload, CrewSkillChange, CrewSkillDetail, CrewSkillFilePayload, CrewSkillOffer, CrewSkillOfferState as Offered,
    CrewSkillPayload, CrewSkillRefusal, CrewSkillRefused, CrewSkillSetPayload, CrewSkillUndoPayload, CrewSkillWritePayload, WsError,
};
use ui::overlay::ToastKind;

use super::about_state::AboutTab;
use super::initiative_settings::Request;
use super::keep_draft::{CHANGES, Form, NEW, closed};
use super::members::Call;
use super::skill_form::{Doing, Fault, Of, Over, Read, SkillSheet, Was};
use crate::State;
use crate::sync::{CLOSED, Pending};

/// The menu of the sheet.
pub(super) const MENU: &str = "crew-skill-menu";
const NO_ANSWER: &str = "Your computer did not answer.";

/// A request about skills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SkillCall {
    /// The whole skill, for the sheet with this number.
    Read(u64),
    /// Something about the sheet with this number, and whose it is.
    Sheet {
        id: u64,
        of: Which,
        doing: Doing,
    },
    /// A skill's switch, or without one whether the teammate learns.
    Set(Which),
    Delete(Which, String),
    Undo(Gone),
    /// The change with this id is taken back under its answer, or put in place again.
    TurnRound(String),
    Give(super::skill_give::Gift),
    /// A gift that took the place of a skill is taken back.
    Unreplace(super::skill_give::Replaced),
}

/// A teammate, and one of their skills. Without one, their learning.
pub(crate) type Which = (String, Option<String>);

/// A skill that was deleted, and the way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gone {
    change: String,
    name: String,
    /// The same one after a lost link, so the host does it once.
    command: String,
}

#[derive(Default)]
pub(crate) struct SkillWork {
    /// The open sheets, the newest last. One whose page is not on screen waits for it when something
    /// is typed in it.
    pub sheets: Vec<SkillSheet>,
    next: u64,
    /// Who the skill of a sheet is given to.
    pub(super) giving: Option<super::skill_give::Giving>,
    /// The gifts that took the place of a skill, by the notice that offers it back.
    pub(super) replaced: Vec<(u64, super::skill_give::Replaced)>,
    /// Takes a key press that lands after its sheet closed.
    pub scratch: TextEdit,
    /// The switches the host was asked to move.
    asked: BTreeSet<Which>,
    /// Why one did not move, and whether nobody knows because the link broke.
    faults: BTreeMap<Which, (String, bool)>,
    /// The skills that are being deleted. Their rows are gone already.
    leaving: BTreeSet<Which>,
    /// By the notice that offers it.
    offered: Vec<(u64, Gone)>,
}

impl SkillWork {
    /// The link was replaced, and the answer to a read is lost. A command settles as `closed`.
    pub fn relink(&mut self) {
        for sheet in self.sheets.iter_mut().filter(|sheet| sheet.read == Read::Asked) {
            sheet.read = Read::Wanted;
        }
    }

    /// Something is typed that the host does not have.
    pub fn unsaved(&self) -> bool {
        self.sheets.iter().any(SkillSheet::filled)
    }

    /// The host has said neither yes nor no to something.
    pub fn waits(&self) -> bool {
        self.giving.as_ref().is_some_and(super::skill_give::Giving::busy) || !self.asked.is_empty() || !self.leaving.is_empty() || self.sheets.iter().any(SkillSheet::busy)
    }

    pub fn switching(&self, of: &Which) -> bool {
        self.asked.contains(of)
    }

    pub fn fault(&self, of: &Which) -> Option<&str> {
        self.faults.get(of).map(|(why, _)| why.as_str())
    }

    /// The host told the whole list, so every switch stands as it is now.
    pub fn told(&mut self) {
        self.faults.retain(|_, (_, lost)| !*lost);
    }

    /// A new skill for the teammate was written and could not be saved so far.
    pub fn waits_for_room(&self, member: &str) -> bool {
        self.sheets.iter().any(|sheet| sheet.aside && sheet.of == Of::New && sheet.member == member)
    }

    pub fn leaves(&self, member: &str, skill: &str) -> bool {
        self.leaving.iter().any(|(of, id)| of == member && id.as_deref() == Some(skill))
    }

    pub fn sheet(&mut self, id: u64) -> Option<&mut SkillSheet> {
        self.sheets.iter_mut().find(|sheet| sheet.id == id)
    }
}

/// The sheet as something that is not lost by one wrong press.
pub(super) static FORM: Form = Form {
    key: "crew-skill-throw-away",
    title: |s| if s.shown_skill_sheet().is_some_and(|sheet| sheet.of == Of::New) { NEW } else { CHANGES },
    lost: |s| {
        let Some(sheet) = s.shown_skill_sheet() else { return String::new() };
        let name = s.crew_name(&sheet.member);
        match sheet.of {
            Of::New => "The skill isn't saved yet, and what you wrote is lost.".to_owned(),
            Of::Skill(_) => format!("{name} keeps the skill as it was."),
            Of::Offer(_) => format!("The suggestion stays as {name} wrote it."),
        }
    },
    filled: |s| s.shown_skill_sheet().is_some_and(|sheet| sheet.filled() && !sheet.busy()),
    close: State::close_skill_sheet,
};

/// Out of the earlier versions, or of who it is given to, back to the skill, and out of that to the page.
pub(super) fn leave(s: &mut State) {
    if s.leave_skill_giving() {
        return;
    }
    let id = s.shown_skill_sheet().filter(|sheet| sheet.versions).map(|sheet| sheet.id);
    if let Some(sheet) = id.and_then(|id| s.crew_ui.skill_work.sheet(id)) {
        sheet.versions = false;
    } else if !s.put_skill_aside() {
        super::keep_draft::leave(s, &FORM);
    }
}

/// What the host answered, or an error of its own for an answer that nobody can read.
pub(super) fn read<T: DeserializeOwned>(result: Result<Option<Value>, WsError>) -> Result<T, WsError> {
    let value = result?.unwrap_or_default();
    serde_json::from_value(value).map_err(|_| WsError { code: "unreadable".into(), message: String::new(), details: None })
}

pub(super) fn refused(error: &WsError) -> Option<CrewSkillRefused> {
    serde_json::from_value(error.details.clone()?).ok()
}

impl State {
    /// The sheet that is on screen: the newest one of those whose page or answer is.
    pub(super) fn shown_skill_sheet(&self) -> Option<&SkillSheet> {
        let member = self.about_member_id().filter(|_| self.crew_ui.about_tab == AboutTab::Abilities);
        self.crew_ui.skill_work.sheets.iter().rev().filter(|sheet| !sheet.aside).find(|sheet| match &sheet.over {
            Over::Abilities => member.as_ref() == Some(&sheet.member),
            Over::Chat(chat) => self.answers_on_screen(chat),
            Over::Today => self.on_today(),
        })
    }

    /// Who a skill is a copy from, by name.
    pub(super) fn skill_giver(&self, id: &str) -> String {
        let giver = self.crew.members.iter().find(|member| member.id == id);
        giver.map_or_else(|| "a teammate who left".to_owned(), |giver| giver.name.clone())
    }

    fn put_skill_sheet(&mut self, over: Over, make: impl FnOnce(u64) -> SkillSheet) {
        let work = &mut self.crew_ui.skill_work;
        work.next += 1;
        let sheet = make(work.next);
        // One that is under another comes up with what is typed in it.
        let under = work.sheets.iter().position(|old| old.member == sheet.member && old.of == sheet.of);
        let mut sheet = under.map_or(sheet, |at| work.sheets.remove(at));
        sheet.over = over;
        if std::mem::take(&mut sheet.aside) {
            sheet.fault = None;
        }
        work.sheets.push(sheet);
        self.skill_sheets_tick();
    }

    pub(crate) fn open_skill(&mut self, member: &str, skill: &str) {
        self.open_skill_over(Over::Abilities, member, skill);
    }

    pub(super) fn open_skill_over(&mut self, over: Over, member: &str, skill: &str) {
        self.put_skill_sheet(over, |id| SkillSheet::new(id, member, Of::Skill(skill.to_owned())));
    }

    /// "Teach Bima a skill".
    pub(crate) fn teach_skill(&mut self, member: &str) {
        let room = super::skill_words::no_room(self, member).is_none();
        if room && !self.skills_locked() && !self.crew_ui.skills.list.unreadable(member) {
            self.put_skill_sheet(Over::Abilities, |id| SkillSheet::new(id, member, Of::New));
        }
    }

    /// What a teammate suggests, to be kept or not.
    pub(crate) fn open_skill_offer(&mut self, member: &str, offer: &str) {
        self.open_skill_offer_over(Over::Abilities, member, offer);
    }

    pub(super) fn open_skill_offer_over(&mut self, over: Over, member: &str, offer: &str) {
        let Some(offer) = self.crew_ui.skills.list.offer(member, offer).cloned() else { return };
        self.put_skill_sheet(over, |id| SkillSheet::offered(id, member, &offer));
    }

    /// A new skill cannot be saved while there is no room for one, and what makes room is under the
    /// sheet. So the words wait, and nobody has to throw them away to get there.
    fn put_skill_aside(&mut self) -> bool {
        let Some(sheet) = self.shown_skill_sheet().filter(|sheet| sheet.filled() && !sheet.busy()) else { return false };
        let new = match &sheet.of {
            Of::New => true,
            Of::Skill(_) => false,
            Of::Offer(id) => self.crew_ui.skills.list.offer(&sheet.member, id).is_some_and(|offer| offer.skill_id.is_none()),
        };
        if !new || super::skill_words::no_room(self, &sheet.member).is_none() {
            return false;
        }
        let id = sheet.id;
        if let Some(sheet) = self.crew_ui.skill_work.sheet(id) {
            sheet.aside = true;
        }
        closed(self);
        true
    }

    pub(crate) fn close_skill_sheet(&mut self) {
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        self.crew_ui.skill_work.sheets.retain(|sheet| Some(sheet.id) != shown);
        self.close(MENU);
        closed(self);
    }

    /// One with something typed in it stays, and so does one that waits for its answer.
    pub(super) fn close_unchanged_skill_sheet(&mut self) {
        if self.shown_skill_sheet().is_some_and(|sheet| !sheet.filled() && !sheet.busy()) {
            self.close_skill_sheet();
        }
    }

    /// Reads the skill of the sheet on screen, and again once the list has a newer one. A sheet whose
    /// page was left stays only for what is typed in it.
    pub(crate) fn skill_sheets_tick(&mut self) {
        if self.crew_ui.skill_work.sheets.is_empty() {
            return;
        }
        self.follow_skill_offers();
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        let (loaded, members) = (self.crew.loaded, &self.crew.members);
        self.crew_ui.skill_work.sheets.retain(|sheet| {
            let here = !loaded || members.iter().any(|member| member.id == sheet.member);
            here && (Some(sheet.id) == shown || sheet.filled() || sheet.busy())
        });
        if self.session.status != client::link::Status::Live {
            return;
        }
        let ui = &mut self.crew_ui;
        let Some(sheet) = shown.and_then(|id| ui.skill_work.sheet(id)) else { return };
        let Of::Skill(skill) = &sheet.of else { return };
        let list = &ui.skills.list;
        match list.skill(&sheet.member, skill) {
            Some(now) => {
                let old = |of: &CrewSkillDetail| now.rev > of.skill.rev || now.rev == of.skill.rev && now.file_changed != of.skill.file_changed;
                if sheet.read == Read::Done && sheet.detail.as_ref().is_some_and(old) {
                    sheet.read = Read::Wanted;
                }
            }
            None if list.status == Status::Ready && !list.unreadable(&sheet.member) && sheet.detail.is_some() && !sheet.busy() => {
                let id = sheet.id;
                self.skill_went(id);
                return;
            }
            None => {}
        }
        if sheet.read == Read::Wanted {
            sheet.read = Read::Asked;
            let (id, payload) = (sheet.id, json!(CrewSkillPayload { member_id: sheet.member.clone(), skill_id: skill.clone() }));
            self.raw_call_with("crew_skill_get", payload, |_| Pending::Crew(Call::Skill(SkillCall::Read(id))));
        }
    }

    /// The sheets of suggestions that are not open any more.
    fn follow_skill_offers(&mut self) {
        if self.crew_ui.skills.list.status != Status::Ready {
            return;
        }
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        let list = &self.crew_ui.skills.list;
        let private = self.crew_ui.skill_work.sheets.iter().filter_map(|sheet| {
            let Of::Offer(id) = &sheet.of else { return None };
            Some((sheet.id, super::skill_words::private_group(self, list.offer(&sheet.member, id)?)?))
        });
        let private: Vec<(u64, String)> = private.collect();
        let ui = &mut self.crew_ui;
        for (id, group) in private {
            if let Some(sheet) = ui.skill_work.sheet(id) {
                sheet.kept_to = Some(group);
            }
        }
        let mut landed = Vec::new();
        for sheet in ui.skill_work.sheets.iter_mut().filter(|sheet| !sheet.busy()) {
            let Of::Offer(id) = &sheet.of else { continue };
            let list = &ui.skills.list;
            let offer = list.offer(&sheet.member, id);
            let state = offer.map_or(Offered::Gone, |offer| offer.state);
            if state == Offered::Open || list.unreadable(&sheet.member) {
                continue;
            }
            if let Some((doing, _)) = sheet.sent.take_if(|(_, sent)| sent.lost) {
                // Only the answer was lost.
                sheet.fault = None;
                if matches!((doing, state), (Doing::Keep, Offered::Kept) | (Doing::Refuse, Offered::Refused)) {
                    landed.push(sheet.id);
                    continue;
                }
            }
            if !sheet.filled() {
                continue;
            }
            // One that was new and kept elsewhere has a skill by now, too.
            match offer.and_then(|offer| offer.skill_id.clone()) {
                None => sheet.went(Was::Offer),
                Some(skill) if list.skill(&sheet.member, &skill).is_some() => sheet.over_skill(skill),
                Some(_) => sheet.went(Was::Skill),
            }
        }
        ui.skill_work.sheets.retain(|sheet| !landed.contains(&sheet.id));
        if shown.is_some_and(|id| landed.contains(&id)) {
            closed(self);
        }
    }

    /// Somebody deleted the skill of the sheet with this number.
    fn skill_went(&mut self, id: u64) {
        let read = self.crew_ui.skill_work.sheets.iter().find(|sheet| sheet.id == id).and_then(|sheet| sheet.detail.as_ref());
        let private = read.and_then(|detail| super::skill_words::only_group(self, &detail.skill));
        let ui = &mut self.crew_ui;
        let Some(sheet) = ui.skill_work.sheet(id) else { return };
        let (member, of) = (sheet.member.clone(), sheet.of.clone());
        let Of::Skill(skill) = of else { return };
        let listed = ui.skills.list.skill(&member, &skill).map(|skill| skill.name.clone());
        ui.skills.list.drop_skill(&member, &skill);
        if sheet.filled() {
            sheet.kept_to = private.or(sheet.kept_to.take());
            sheet.went(Was::Skill);
            return;
        }
        let name = sheet.detail.as_ref().map(|detail| detail.text.name.clone()).or(listed);
        if self.shown_skill_sheet().is_some_and(|sheet| sheet.id == id) {
            self.close_skill_sheet();
        } else {
            self.crew_ui.skill_work.sheets.retain(|sheet| sheet.id != id);
        }
        let title = name.map_or_else(|| "That skill is deleted".to_owned(), |name| format!("\u{201c}{name}\u{201d} is deleted"));
        self.toasts.push(self.now, ToastKind::Message, title, None);
    }

    /// "Try again" where a skill could not be read.
    pub(super) fn retry_skill_read(&mut self) {
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        if let Some(sheet) = shown.and_then(|id| self.crew_ui.skill_work.sheet(id)) {
            sheet.read = Read::Wanted;
        }
        self.skill_sheets_tick();
    }

    pub(super) fn send_skill(&mut self, kind: &'static str, payload: Value, command: String, call: SkillCall) {
        log::info!("[crew.skills] {kind}");
        self.raw_call_with_command_id(kind, payload, command, |_| Pending::Crew(Call::Skill(call)));
    }

    /// Moves the switch of a skill, or of learning.
    pub(crate) fn set_skill(&mut self, of: &Which, on: bool) {
        if self.skills_locked() || self.crew_ui.skill_work.switching(of) {
            return;
        }
        let (member, skill) = of;
        if on && skill.is_some() && super::skill_words::follows_enough(self, member) {
            let words = self.skill_refusal(member, CrewSkillRefusal::TooManyOn);
            self.crew_ui.skill_work.faults.insert(of.clone(), (words, false));
            return;
        }
        // What was wrong with another one may be cured by this.
        self.crew_ui.skill_work.faults.retain(|(old, _), _| old != member);
        self.crew_ui.skill_work.asked.insert(of.clone());
        let (on, learns) = if skill.is_some() { (Some(on), None) } else { (None, Some(on)) };
        let payload = CrewSkillSetPayload { member_id: member.clone(), skill_id: skill.clone(), on, everywhere: None, learns };
        self.send_skill("crew_skill_set", json!(payload), crate::ids::uuid(), SkillCall::Set(of.clone()));
    }

    /// Asks for something about the sheet on screen.
    fn ask_sheet(&mut self, kind: &'static str, doing: Doing, payload: impl FnOnce(&SkillSheet) -> Option<Value>) {
        if self.skills_locked() {
            return;
        }
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        let Some(sheet) = shown.and_then(|id| self.crew_ui.skill_work.sheet(id)).filter(|sheet| !sheet.busy()) else { return };
        let Some(payload) = payload(&*sheet) else { return };
        let request = Request::new(payload.clone(), sheet.sent.take().map(|(_, before)| before));
        let command = request.command.clone();
        (sheet.sent, sheet.doing, sheet.fault) = (Some((doing, request)), Some(doing), None);
        let skill = if let Of::Skill(id) = &sheet.of { Some(id.clone()) } else { None };
        let call = SkillCall::Sheet { id: sheet.id, of: (sheet.member.clone(), skill), doing };
        self.send_skill(kind, payload, command, call);
    }

    /// Save, and Keep it. The field that keeps it from being saved, by its key.
    pub(super) fn save_skill_sheet(&mut self) -> Option<String> {
        let sheet = self.shown_skill_sheet().filter(|sheet| !sheet.busy() && sheet.newer.is_none())?;
        let (id, name, offered) = (sheet.id, self.crew_name(&sheet.member), matches!(sheet.of, Of::Offer(_)));
        if matches!(sheet.of, Of::Skill(_)) && !sheet.filled() {
            self.close_skill_sheet();
            return None;
        }
        if let Some((field, why)) = sheet.missing(&name) {
            self.crew_ui.skill_work.sheet(id)?.fault = Some(Fault::new(why));
            return Some(field.key());
        }
        if offered {
            self.answer_skill_offer(true);
            return None;
        }
        self.ask_sheet("crew_skill_write", Doing::Save, |sheet| {
            let over = sheet.detail.as_ref().map(|detail| (detail.skill.id.clone(), detail.skill.rev));
            let (skill_id, base) = over.unzip();
            Some(json!(CrewSkillWritePayload { member_id: sheet.member.clone(), skill_id, base, fields: sheet.fields() }))
        });
        None
    }

    pub(super) fn answer_skill_offer(&mut self, keep: bool) {
        let doing = if keep { Doing::Keep } else { Doing::Refuse };
        self.ask_sheet("crew_skill_answer", doing, |sheet| {
            let Of::Offer(offer_id) = sheet.of.clone() else { return None };
            let fields = (keep && sheet.filled()).then(|| sheet.fields());
            Some(json!(CrewSkillAnswerPayload { member_id: sheet.member.clone(), offer_id, keep, fields }))
        });
    }

    /// Which words count after the file was changed on the computer.
    pub(super) fn answer_skill_file(&mut self, take: bool) {
        self.ask_sheet("crew_skill_file", Doing::Take(take), |sheet| {
            let Of::Skill(skill_id) = sheet.of.clone() else { return None };
            // The answer is for the words on screen, and not for what the file says by then.
            let seen = sheet.detail.as_ref().and_then(|detail| detail.file_hash.clone());
            Some(json!(CrewSkillFilePayload { member_id: sheet.member.clone(), skill_id, take, seen }))
        });
    }

    /// The skill was learned in a group that keeps to itself, and counts everywhere from now on.
    pub(super) fn use_skill_everywhere(&mut self) {
        let list = &self.crew_ui.skills.list;
        let skill = self.shown_skill_sheet().and_then(|sheet| if let Of::Skill(id) = &sheet.of { list.skill(&sheet.member, id) } else { None });
        // The host switched it off when its group was deleted, so who wants it everywhere wants it on.
        // One that the person switched off stays off, and so does one whose file has to be looked at.
        let on_too = skill.is_some_and(|skill| {
            let gone = skill.only_in.as_deref().is_some_and(|group| self.group_named(group).is_none());
            gone && !skill.on && !skill.file_changed
        });
        self.ask_sheet("crew_skill_set", Doing::Everywhere(on_too), |sheet| {
            let Of::Skill(skill_id) = sheet.of.clone() else { return None };
            let (on, learns) = (None, None);
            Some(json!(CrewSkillSetPayload { member_id: sheet.member.clone(), skill_id: Some(skill_id), on, everywhere: Some(true), learns }))
        });
    }

    /// "Use this one": the words of the version that counted until then are the skill's again. A newer
    /// one can have come in before the press, so its place in the list says nothing.
    pub(crate) fn use_skill_version(&mut self, until: u64) {
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        let Some(sheet) = shown.and_then(|id| self.crew_ui.skill_work.sheet(id)) else { return };
        let Some(text) = sheet.detail.as_ref().and_then(|detail| detail.earlier.iter().find(|version| version.until == until)).map(|version| version.text.clone()) else { return };
        sheet.versions = false;
        sheet.fill(&text);
        self.save_skill_sheet();
    }

    /// The answer to "This skill was changed meanwhile."
    pub(super) fn settle_newer_skill(&mut self, mine: bool) {
        let shown = self.shown_skill_sheet().map(|sheet| sheet.id);
        let Some(sheet) = shown.and_then(|id| self.crew_ui.skill_work.sheet(id)) else { return };
        if mine {
            // It was to be saved when the question came, so now it is. Another request that got lost is
            // no reason to.
            let go = matches!(sheet.sent.take(), Some((Doing::Save, _)));
            sheet.keep_mine();
            if go {
                self.save_skill_sheet();
            }
        } else if let Some(newer) = sheet.newer.take() {
            sheet.show(newer);
        }
    }

    /// The row goes at once, and the notice brings it back.
    pub(crate) fn delete_skill(&mut self) {
        let Some(sheet) = self.shown_skill_sheet().filter(|sheet| !sheet.busy() && !self.skills_locked()) else { return };
        let Of::Skill(skill_id) = sheet.of.clone() else { return };
        let member_id = sheet.member.clone();
        let of = (member_id.clone(), Some(skill_id.clone()));
        let name = self.crew_ui.skills.list.skill(&member_id, &skill_id).map(|skill| skill.name.clone()).unwrap_or_default();
        self.close_skill_sheet();
        self.crew_ui.skill_work.leaving.insert(of.clone());
        let payload = json!(CrewSkillPayload { member_id, skill_id });
        self.send_skill("crew_skill_delete", payload, crate::ids::uuid(), SkillCall::Delete(of, name));
    }

    pub(super) fn crew_skill_reply(&mut self, call: SkillCall, result: Result<Option<Value>, WsError>) {
        match call {
            SkillCall::Read(id) => self.skill_read(id, read(result)),
            SkillCall::Sheet { id, of, doing } => self.skill_sheet_reply(id, &of, doing, result),
            SkillCall::Set(of) => {
                self.crew_ui.skill_work.asked.remove(&of);
                match read::<CrewMemberSkills>(result) {
                    Ok(now) => self.crew_ui.skills.list.put(now),
                    Err(error) => {
                        let fault = self.skill_fault(&of.0, "Could not change it.", &error);
                        self.crew_ui.skill_work.faults.insert(of, (fault.words, error.code == CLOSED));
                    }
                }
            }
            SkillCall::Delete(of, name) => self.skill_deleted(&of, name, read(result)),
            SkillCall::Undo(gone) => match read::<CrewSkillChange>(result) {
                // The skill itself comes with the next list.
                Ok(change) => self.crew_ui.skills.list.put_change(change),
                Err(error) => self.skill_stays_gone(gone, &error),
            },
            SkillCall::TurnRound(id) => self.skill_turned_round(id, read(result)),
            SkillCall::Give(gift) => self.skill_given(&gift, result),
            SkillCall::Unreplace(new) => self.skill_unreplaced(new, read(result)),
        }
    }

    fn skill_read(&mut self, id: u64, result: Result<CrewSkillDetail, WsError>) {
        let ui = &mut self.crew_ui;
        let Some(sheet) = ui.skill_work.sheet(id) else { return };
        match result {
            Ok(detail) => {
                ui.skills.list.put_skill(&sheet.member, detail.skill.clone());
                sheet.heard(detail);
            }
            // The next link asks again.
            Err(error) if error.code == CLOSED => sheet.read = Read::Wanted,
            Err(error) if error.code == "not_found" => self.skill_went(id),
            Err(error) => {
                log::warn!("[crew.skills] a skill could not be read: {}", error.code);
                sheet.read = Read::Failed;
            }
        }
    }

    fn skill_sheet_reply(&mut self, id: u64, of: &Which, doing: Doing, result: Result<Option<Value>, WsError>) {
        let member = of.0.as_str();
        if let Some(sheet) = self.crew_ui.skill_work.sheet(id) {
            sheet.doing = None;
        }
        let list = &mut self.crew_ui.skills.list;
        let done = match doing {
            Doing::Save | Doing::Take(_) => read::<CrewSkillDetail>(result).map(|detail| {
                list.put_skill(member, detail.skill.clone());
                Some(detail)
            }),
            Doing::Keep | Doing::Refuse => read::<CrewSkillOffer>(result).map(|offer| {
                list.put_offer(member, offer);
                None
            }),
            Doing::Everywhere(_) => read::<CrewMemberSkills>(result).map(|now| {
                list.put(now);
                None
            }),
        };
        let sheet = self.crew_ui.skill_work.sheet(id);
        match (done, doing) {
            (Err(error), _) => self.skill_sheet_refused(id, member, doing, &error),
            (Ok(_), Doing::Save | Doing::Keep | Doing::Refuse) => {
                let shown = self.shown_skill_sheet().is_some_and(|sheet| sheet.id == id);
                self.crew_ui.skill_work.sheets.retain(|sheet| sheet.id != id);
                if shown {
                    closed(self);
                }
            }
            (Ok(detail), Doing::Take(_) | Doing::Everywhere(_)) => {
                if let Some(sheet) = sheet {
                    sheet.sent = None;
                    if let Some(detail) = detail {
                        sheet.heard(detail);
                    }
                }
                if doing == Doing::Everywhere(true) {
                    self.set_skill(of, true);
                }
            }
        }
    }

    fn skill_sheet_refused(&mut self, id: u64, member: &str, doing: Doing, error: &WsError) {
        log::warn!("[crew.skills] refused: {}", error.code);
        let what = if matches!(doing, Doing::Refuse) { "Your answer did not get there." } else { "Could not save it." };
        let fault = self.skill_fault(member, what, error);
        let Some(sheet) = self.crew_ui.skill_work.sheet(id) else {
            // The sheet was closed while this was on its way.
            self.toast_error("A skill was not saved", &fault.words);
            return;
        };
        let refused = refused(error);
        if matches!(doing, Doing::Take(_)) && refused.as_ref().is_some_and(|refused| refused.reason == CrewSkillRefusal::ChangedSince) {
            sheet.file_moved(refused.and_then(|refused| refused.current), fault);
            return;
        }
        if let Some(current) = refused.and_then(|refused| refused.current) {
            sheet.newer = Some(current);
            return;
        }
        // The same request goes again under the same id only when nobody knows what became of it.
        sheet.sent = sheet.sent.take().filter(|_| error.code == CLOSED).map(|(doing, sent)| (doing, Request { lost: true, ..sent }));
        sheet.fault = Some(fault);
    }

    fn skill_deleted(&mut self, of: &Which, name: String, result: Result<CrewSkillChange, WsError>) {
        self.crew_ui.skill_work.leaving.remove(of);
        let (member, Some(skill)) = of else { return };
        match result {
            Ok(change) => {
                let list = &mut self.crew_ui.skills.list;
                list.drop_skill(member, skill);
                let way_back = change.can_undo.then(|| change.id.clone());
                list.put_change(change);
                let title = format!("\u{201c}{name}\u{201d} is deleted");
                match way_back {
                    Some(change) => self.offer_skill_undo(Gone { change, name, command: crate::ids::uuid() }),
                    None => {
                        self.toasts.push(self.now, ToastKind::Message, title, None);
                    }
                }
            }
            // Another device was first.
            Err(error) if error.code == "not_found" => self.crew_ui.skills.list.drop_skill(member, skill),
            Err(error) => {
                let why = self.skill_fault(member, "", &error).words;
                self.toast_error(&format!("Could not delete \u{201c}{name}\u{201d}"), &why);
            }
        }
    }

    fn offer_skill_undo(&mut self, gone: Gone) {
        let title = format!("\u{201c}{}\u{201d} is deleted", gone.name);
        let toast = self.toasts.push(self.now, ToastKind::Message, title, None);
        self.toasts.action(toast, "Undo");
        self.crew_ui.skill_work.offered.push((toast, gone));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_skill_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.skill_work.offered.iter().position(|(on, _)| *on == toast) else { return };
        let (_, gone) = self.crew_ui.skill_work.offered.remove(at);
        self.toasts.dismiss(toast);
        let payload = json!(CrewSkillUndoPayload { change_id: gone.change.clone(), undone: true });
        self.send_skill("crew_skill_undo", payload, gone.command.clone(), SkillCall::Undo(gone));
    }

    fn skill_stays_gone(&mut self, gone: Gone, error: &WsError) {
        let member = self.crew_ui.skills.list.change(&gone.change).map(|change| change.member_id.clone()).unwrap_or_default();
        let gone_for_good = error.code == "not_found";
        let mut why = self.skill_fault(&member, "", error).words;
        if gone_for_good {
            why.push_str(" A deleted skill is kept for a day.");
        }
        self.toast_error(&format!("Could not bring \u{201c}{}\u{201d} back", gone.name), &why);
        // A change that is gone cannot be turned round, now or later.
        if !gone_for_good {
            let command = if error.code == CLOSED { gone.command.clone() } else { crate::ids::uuid() };
            self.offer_skill_undo(Gone { command, ..gone });
        }
    }

    /// Another computer opens, and its teammates can have the same ids.
    pub(super) fn forget_skill_undos(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.skill_work.offered) {
            self.toasts.dismiss(toast);
        }
    }

    /// Why the host did not do something, in words. `what` did not happen, for a reason that is not in
    /// what was written.
    pub(super) fn skill_fault(&self, member: &str, what: &str, error: &WsError) -> Fault {
        if let Some(refused) = refused(error) {
            let open = refused.skill_id.filter(|_| refused.reason == CrewSkillRefusal::NameTaken);
            return Fault { words: self.skill_refusal(member, refused.reason), open };
        }
        let why = match error.code.as_str() {
            CLOSED => NO_ANSWER.to_owned(),
            "not_found" => "It isn't there any more.".to_owned(),
            "CREW_READ_ONLY" => "The crew can't be changed right now.".to_owned(),
            "forbidden" | "CREW_WRITE_FAILED" => super::rooms::words(error),
            _ => "Try again.".to_owned(),
        };
        Fault::new(format!("{what} {why}").trim())
    }

    pub(super) fn skill_refusal(&self, member: &str, reason: CrewSkillRefusal) -> String {
        let name = self.crew_name(member);
        match reason {
            CrewSkillRefusal::MayHoldSecret => "This looks like a password. Skills are plain files, so leave it out.".to_owned(),
            CrewSkillRefusal::NameTaken => format!("{name} already has a skill with this name."),
            CrewSkillRefusal::TooManyOn => format!("{name} can follow {MAX_ON} skills at a time. Switch one off first."),
            CrewSkillRefusal::Full => format!("{name} has no room for another skill. Delete one first."),
            CrewSkillRefusal::GroupIsGone => "The group it was learned in is gone. Open the skill and press \u{201c}Use everywhere\u{201d} first.".to_owned(),
            CrewSkillRefusal::ChangedSince => "It was changed since. Look at it again.".to_owned(),
            CrewSkillRefusal::OfferClosed => "This suggestion isn't open any more.".to_owned(),
            CrewSkillRefusal::UnreadableFile => "The file can't be read as a skill. Keep the words that are here.".to_owned(),
            CrewSkillRefusal::Missing => "Something is not filled in yet.".to_owned(),
            CrewSkillRefusal::TooLong => "One line is too long. Make it shorter first.".to_owned(),
            CrewSkillRefusal::TooMany => "There are too many lines. Take some out first.".to_owned(),
            CrewSkillRefusal::NotOneLine => "Give each step a line of its own.".to_owned(),
            CrewSkillRefusal::OnlyInGroup => format!("{name} uses this one only for one group. Press \u{201c}Use everywhere\u{201d} in it first."),
            CrewSkillRefusal::MemberIsGone => "One of them isn't in your crew any more.".to_owned(),
            CrewSkillRefusal::NotSaved => format!("Could not save it for {name}. Try again."),
            CrewSkillRefusal::Unknown => "Could not save it. Try again.".to_owned(),
        }
    }
}
