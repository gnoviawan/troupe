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
        self.offer_group_undo(id, Change::Archived(false), &title, Some("Work under way still finishes."));
    }

    /// Says what was done, unless nothing came of the press.
    fn offer_group_undo(&mut self, id: &str, back: Change, title: &str, more: Option<&str>) {
        if !self.can_undo(id, &back) {
            return;
        }
        let toast = self.toasts.push(self.now, ToastKind::Message, title, more);
        self.toasts.action(toast, "Undo");
        self.crew_ui.groups.undos.push(Undo { toast, group: id.to_owned(), back });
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
        self.change_group(&undo.group, undo.back);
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
        for undo in std::mem::take(&mut self.crew_ui.groups.undos) {
            self.toasts.dismiss(undo.toast);
        }
    }
}
