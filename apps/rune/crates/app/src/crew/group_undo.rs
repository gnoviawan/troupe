//! Removing a teammate from a group and archiving a group act on one press. Each says what became
//! of it, with the way back.

use model::crew_groups::Change;
use ui::overlay::ToastKind;

use crate::State;

/// The way back that a notice on screen offers.
pub(super) struct Undo {
    toast: u64,
    group: String,
    back: Change,
    title: String,
    more: Option<&'static str>,
}

/// The ways back that were pressed and are not known to be saved.
#[derive(Default)]
pub(super) struct Pressed {
    /// On their way to the host.
    sent: Vec<Undo>,
    /// A link dropped with them. The next Crew frame says whether they are still needed.
    lost: Vec<Undo>,
}

impl State {
    pub(crate) fn remove_from_group(&mut self, id: &str, member: &str) {
        let Some(group) = self.shown_group(id) else { return };
        let Some(at) = group.members.iter().position(|m| m == member) else { return };
        let name = self.crew.members.iter().find(|m| m.id == member).map(|m| m.name.clone());
        let led = group.lead.as_deref() == Some(member);
        self.change_group(id, Change::Remove(member.to_owned()));
        let back = Change::PutBack { id: member.to_owned(), at, led };
        let title = format!("{} left {}", name.as_deref().unwrap_or("A teammate"), group.name);
        self.offer_group_undo(id, back, &title, led.then_some("Nobody leads it now."));
    }

    pub(super) fn say_group_archived(&mut self, id: &str) {
        let Some(group) = self.shown_group(id) else { return };
        let title = format!("{} is archived", group.name);
        let more = match self.routines_that_wait(id) {
            0 => "Work under way still finishes, but nobody can pass it on.",
            1 => "Work under way still finishes, but nobody can pass it on. Its routine waits until you bring it back.",
            _ => "Work under way still finishes, but nobody can pass it on. Its routines wait until you bring it back.",
        };
        self.offer_group_undo(id, Change::Archived(false), &title, Some(more));
    }

    /// Says what was done, unless nothing came of the press.
    fn offer_group_undo(&mut self, id: &str, back: Change, title: &str, more: Option<&'static str>) {
        if !self.can_undo(id, &back) {
            return;
        }
        let toast = self.toasts.push(self.now, ToastKind::Message, title, more);
        self.toasts.action(toast, "Undo");
        let undo = Undo { toast, group: id.to_owned(), back, title: title.to_owned(), more };
        self.crew_ui.groups.undos.push(undo);
    }

    /// Whether `back` would still bring anything back.
    fn can_undo(&self, id: &str, back: &Change) -> bool {
        if let Change::PutBack { id: member, .. } = back
            && !self.crew.members.iter().any(|m| m.id == *member)
        {
            return false;
        }
        self.shown_group(id).is_some_and(|now| {
            let mut then = now.clone();
            then.apply(back);
            then != now
        })
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_group_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.groups.undos.iter().position(|undo| undo.toast == toast) else { return };
        if let Some(why) = self.groups_locked() {
            self.toast_error("Could not undo it", &why);
            return;
        }
        let undo = self.crew_ui.groups.undos.remove(at);
        self.toasts.dismiss(toast);
        let (group, back) = (undo.group.clone(), undo.back.clone());
        self.crew_ui.groups.pressed.sent.push(undo);
        self.change_group(&group, back);
    }

    /// The host answered a change. Only what was pressed after it still waits for an answer.
    pub(super) fn group_undos_answered(&mut self) {
        let ui = &mut self.crew_ui.groups;
        ui.pressed.sent.retain(|undo| ui.waiting.iter().any(|(id, change)| *id == undo.group && *change == undo.back));
    }

    /// The link dropped with a pressed Undo. Its notice comes back at once where the group still
    /// shows the change it takes back, and else once the crew is read. One that waits for another
    /// group still goes out by itself.
    pub(super) fn group_undos_lost(&mut self) {
        let ui = &mut self.crew_ui.groups;
        let waits = |undo: &Undo| ui.waiting.iter().any(|(id, change)| *id == undo.group && *change == undo.back);
        let pressed = std::mem::take(&mut ui.pressed.sent);
        let (waiting, lost): (Vec<Undo>, Vec<Undo>) = pressed.into_iter().partition(waits);
        ui.pressed.sent = waiting;
        for undo in lost {
            if self.can_undo(&undo.group, &undo.back) {
                self.offer_group_undo(&undo.group, undo.back, &undo.title, undo.more);
            } else {
                self.crew_ui.groups.pressed.lost.push(undo);
            }
        }
    }

    /// The crew was read, so it is known which of the lost ones came through.
    pub(super) fn offer_lost_group_undos(&mut self) {
        for undo in std::mem::take(&mut self.crew_ui.groups.pressed.lost) {
            self.offer_group_undo(&undo.group, undo.back, &undo.title, undo.more);
        }
    }

    /// A notice goes once it is not true any more: the host refused the change, or somebody else
    /// took it back or deleted the group.
    pub(super) fn drop_stale_group_undos(&mut self) {
        for undo in std::mem::take(&mut self.crew_ui.groups.undos) {
            if !self.toasts.contains(undo.toast) {
                continue;
            }
            if self.can_undo(&undo.group, &undo.back) {
                self.crew_ui.groups.undos.push(undo);
            } else {
                self.toasts.dismiss(undo.toast);
            }
        }
    }

    /// Another computer opens, and its groups can have the same ids.
    pub(super) fn forget_group_undos(&mut self) {
        self.crew_ui.groups.pressed = Pressed::default();
        for undo in std::mem::take(&mut self.crew_ui.groups.undos) {
            self.toasts.dismiss(undo.toast);
        }
    }
}
