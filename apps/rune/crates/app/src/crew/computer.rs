//! Which computer this window's Crew state belongs to. `active_host_id` alone cannot say: a
//! switch through Troupe Connect replaces the link and leaves that id as it was.

use std::collections::BTreeMap;

use ui::overlay::ToastKind;

use crate::State;

use super::first_run::{CrewRun, Hire};
use super::intro::IntroUi;
use super::members::Ui;
use super::routine_commands::RETRY_MS;

impl State {
    /// The computer the link is made for, else the one the window shows (a page's own server and
    /// this desktop's have no id in their link).
    pub(crate) fn crew_computer(&self) -> String {
        let asked = self.session.host.as_ref().and_then(|host| host.config().expected_host_id.clone());
        asked.unwrap_or_else(|| self.host_switcher.active_host_id.clone())
    }

    /// The link was replaced. The new one can name the same computer in another way, by its id
    /// where the old one had none, so what was typed is filed under that name.
    pub(crate) fn crew_link_replaced(&mut self, same_computer: bool) {
        if !same_computer {
            self.leave_crew();
            return;
        }
        let computer = self.crew_computer();
        for host in [&mut self.crew.host, &mut self.first_run.crew.host].into_iter().flatten() {
            host.clone_from(&computer);
        }
    }

    /// Another computer opens. Its members can have the same ids, so nothing typed for this one
    /// goes there. Only the words that name nobody stay in their fields: Today's and the first
    /// run's.
    pub(crate) fn leave_crew(&mut self) {
        if self.crew_has_unsaved() {
            log::warn!("[crew] another computer opened while something typed here was not saved");
            self.toasts.push(
                self.now,
                ToastKind::Warning,
                "Some crew changes may not be saved",
                Some("You opened another computer first. Check them when you come back to this one."),
            );
        }
        self.forget_group_undos();
        self.forget_memory_undos();
        self.forget_known_undos();
        self.forget_skill_undos();
        self.forget_folders();
        self.forget_projects();
        self.forget_replaced();
        self.forget_group_not_sent(|_| true);
        self.crew.host = None;
        self.crew_ui = Ui { intro: IntroUi::keep_words(&mut self.crew_ui.intro), ..Ui::default() };
        let run = &mut self.first_run.crew;
        if run.host.is_some() || !run.people.is_empty() {
            *run = CrewRun::with_answer(std::mem::take(&mut run.answer));
        }
    }

    /// Something typed or pressed in Crew has no yes from the host. An open form counts, because
    /// most of them do not know what they opened with.
    fn crew_has_unsaved(&self) -> bool {
        let ui = &self.crew_ui;
        let run = &self.first_run.crew;
        self.crew_has_unanswered()
            || ui.role.unsaved()
            || !ui.memory.add.text.trim().is_empty()
            || ui.phone.typed()
            || ui.editor.is_some()
            || ui.code_tabs.hire_waits()
            || ui.routines.unsaved()
            || ui.groups.unsaved()
            || ui.rooms.unsaved()
            || ui.skill_work.unsaved()
            || self.group_files_wait()
            || !ui.approval.editing.is_empty()
            || run.people.iter().any(|p| p.on && p.hire != Hire::Hired)
    }

    /// A command went out and the host has said neither yes nor no. Asked of what each page keeps,
    /// because a switch through Troupe Connect has already dropped the link's own calls.
    ///
    /// For a job, a memory note, a group, a rule's delete, an offer on Today, a routine and a group's
    /// conversation, the answer can also be gone with a lost link. The last two keep when they went out, and count
    /// only while the host still knows them by their command id. The others (a member's settings,
    /// the pause, an approval's answer, the approval settings) count while their answer is on its
    /// way: a lost link ends them with a notice of its own.
    pub(crate) fn crew_has_unanswered(&self) -> bool {
        let ui = &self.crew_ui;
        let settings = &ui.approval_settings;
        let now = crate::ids::now_ms();
        let waits = |commands: &BTreeMap<u64, (String, f64)>| commands.values().any(|(_, at)| now - at < RETRY_MS);
        ui.mutation_pending
            || !ui.role.unanswered.is_empty()
            || ui.memory.add_command.is_some()
            || ui.memory.remove_command.is_some()
            || waits(&ui.routines.commands)
            || !ui.groups.unanswered.is_empty()
            || waits(&ui.rooms.commands)
            || !ui.approval.busy.is_empty()
            || ui.approval.rule_command.is_some()
            || !settings.rule_changes.is_empty()
            || !settings.approve_changes.is_empty()
            || ui.known.unanswered()
            || ui.phone.asked().is_some()
            || ui.offers.unanswered()
            || ui.skill_work.waits()
            || ui.folders.unanswered()
            || ui.projects.unanswered()
    }

    /// The computer opened as `was` told its id. It is the same one, so what was typed stays.
    pub(crate) fn crew_host_named(&mut self, was: &str, id: &str) {
        for host in [&mut self.crew.host, &mut self.first_run.crew.host] {
            if host.as_deref() == Some(was) {
                *host = Some(id.to_owned());
            }
        }
    }
}

#[cfg(test)]
#[path = "computer_tests.rs"]
mod tests;
