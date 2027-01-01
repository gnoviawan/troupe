//! Delete, and the way back: the row goes at once, the notice has Undo, and after a lost link the next
//! list says what became of it.

use serde_json::json;
use troupe_protocol::ws::{CrewSkillChange, CrewSkillPayload, CrewSkillUndoPayload, WsError};
use ui::overlay::ToastKind;

use super::super::skill_form::Of;
use super::{Gone, NO_ANSWER, SkillCall, Which};
use crate::State;
use crate::sync::CLOSED;

impl State {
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

    pub(super) fn skill_deleted(&mut self, of: &Which, name: String, result: Result<CrewSkillChange, WsError>) {
        let (member, Some(skill)) = of else { return };
        let work = &mut self.crew_ui.skill_work;
        // It may have happened, and the next list says so. Once another computer is open, its list
        // is about other teammates.
        if result.as_ref().is_err_and(|error| error.code == CLOSED) {
            if work.leaving.contains(of) {
                work.doubted.insert(of.clone(), name);
            }
            return;
        }
        work.leaving.remove(of);
        match result {
            Ok(change) => {
                let list = &mut self.crew_ui.skills.list;
                list.drop_skill(member, skill);
                let way_back = change.can_undo.then(|| change.id.clone());
                list.put_change(change);
                self.say_deleted(name, way_back);
            }
            // Another device was first.
            Err(error) if error.code == "not_found" => self.crew_ui.skills.list.drop_skill(member, skill),
            Err(error) => {
                let why = self.skill_fault(member, "", &error).words;
                self.toast_error(&format!("Could not delete \u{201c}{name}\u{201d}"), &why);
            }
        }
    }

    /// The list came after the link broke over a delete: the skill is gone, or it is still there.
    pub(in crate::crew) fn settle_lost_deletes(&mut self) {
        for (of, name) in std::mem::take(&mut self.crew_ui.skill_work.doubted) {
            self.crew_ui.skill_work.leaving.remove(&of);
            let (member, Some(skill)) = &of else { continue };
            let list = &self.crew_ui.skills.list;
            // A teammate whose skills cannot be read has none in the list, and still has them all.
            if list.skill(member, skill).is_some() || list.unreadable(member) {
                self.toast_error(&format!("Could not delete \u{201c}{name}\u{201d}"), NO_ANSWER);
            } else {
                let way_back = list.deletion(member, skill).filter(|change| change.can_undo).map(|change| change.id.clone());
                self.say_deleted(name, way_back);
            }
        }
    }

    /// `way_back` is the change that Undo takes back.
    fn say_deleted(&mut self, name: String, way_back: Option<String>) {
        match way_back {
            Some(change) => self.offer_skill_undo(Gone { change, name, command: crate::ids::uuid() }),
            None => {
                self.toasts.push(self.now, ToastKind::Message, format!("\u{201c}{name}\u{201d} is deleted"), None);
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

    pub(super) fn skill_stays_gone(&mut self, gone: Gone, error: &WsError) {
        let member = self.crew_ui.skills.list.change(&gone.change).map(|change| change.member_id.clone()).unwrap_or_default();
        let why = self.skill_fault(&member, "", error).words;
        let title = format!("Could not bring \u{201c}{}\u{201d} back", gone.name);
        // A change that is gone cannot be turned round, now or later.
        if error.code == "not_found" {
            self.toast_error(&title, &format!("{why} A deleted skill is kept for a day."));
            return;
        }
        let command = if error.code == CLOSED { gone.command.clone() } else { crate::ids::uuid() };
        let toast = self.toast_try_again(&title, &why);
        self.crew_ui.skill_work.offered.push((toast, Gone { command, ..gone }));
    }

    /// Another computer opens, and its teammates can have the same ids.
    pub(in crate::crew) fn forget_skill_undos(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.skill_work.offered) {
            self.toasts.dismiss(toast);
        }
    }
}
