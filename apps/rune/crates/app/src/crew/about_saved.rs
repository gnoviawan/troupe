//! What About says of a change: "Saving…" under the job while it is on its way, and "Saved" for
//! two seconds once the host has it, wherever on the page it was made.

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;

use super::about_state::{AboutTab, MemoryPending};
use super::approval_settings::SettingsCall;
use super::initiative_settings::MemberCall;
use super::members::Call;
use crate::State;

/// How long "Saved" stays, in seconds.
const SHOWN: f64 = 2.0;

/// The last change of a member the host took, while the page says so.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    member: String,
    /// The job's text says it under its own field.
    job: bool,
    until: f64,
}

impl State {
    /// The host took `call`. Only what a person changes about one member is said to be saved.
    pub(super) fn note_about_saved(&mut self, call: &Call) {
        let (member, job) = match call {
            Call::Role { id, .. } => (Some(id.clone()), true),
            Call::Memory(MemoryPending::Read, ..) => return,
            Call::Save { id, .. } | Call::Memory(_, id, _) => (Some(id.clone()), false),
            Call::Member(call) => (self.initiative_member(call), false),
            Call::Settings(SettingsCall::Rule(id, _)) => {
                (self.crew_ui.approval_settings.rules.iter().find(|rule| rule.id == *id).map(|rule| rule.member_id.clone()), false)
            }
            _ => return,
        };
        // A change of nobody known takes no other member's "Saved" away.
        if let Some(member) = member {
            self.crew_ui.saved = Some(Saved { member, job, until: self.now + SHOWN });
        }
    }

    /// Whose Initiative `call` changed. A look that is gone from the list by now is nobody's.
    fn initiative_member(&self, call: &MemberCall) -> Option<String> {
        match call {
            MemberCall::Set(member) | MemberCall::Save { member, .. } | MemberCall::Unmute { member, .. } => Some(member.clone()),
            MemberCall::Look(id) => self.crew_ui.initiative.list.look(id).map(|look| look.member_id.clone()),
        }
    }

    /// The change on screen that was saved a moment ago, by whether it is the job's text.
    fn about_saved(&self) -> Option<bool> {
        let saved = self.crew_ui.saved.as_ref()?;
        (self.about_member_id().as_deref() == Some(saved.member.as_str())).then_some(saved.job)
    }

    /// Takes "Saved" away once its time is over. Returns whether the page changed.
    pub(super) fn about_saved_tick(&mut self) -> bool {
        let over = self.crew_ui.saved.as_ref().is_some_and(|saved| self.now >= saved.until);
        if over {
            self.crew_ui.saved = None;
        }
        over
    }

    /// Wakes the page when "Saved" is over.
    pub(super) fn about_saved_wake(&self, tx: &mut rune::Tx) {
        if let Some(saved) = self.crew_ui.saved.as_ref().filter(|saved| saved.until.is_finite()) {
            tx.wake_at(saved.until);
        }
    }
}

fn says(t: &Tokens, key: &str, saved: bool, phone: bool) -> El {
    let c = &t.colors;
    let words = if saved { "Saved" } else { "Saving…" };
    row()
        .key(key.to_owned())
        .role("status")
        .label(words)
        .gap(4.0)
        .items_center()
        .shrink_by(0.0)
        .children(saved.then(|| icon(&i::CHECK, 14.0).color(c.success).a11y_hidden()))
        .child(
            text(words)
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(c.muted_foreground)
                .single_line(),
        )
}

/// Beside the name in the page's bar. The job says it under its field while that is on screen.
pub(super) fn in_bar(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let job = s.about_saved()?;
    (!job || s.crew_ui.about_tab != AboutTab::Job).then(|| says(t, "crew-about-saved", true, phone))
}

/// Under the job's field, for the member it belongs to.
pub(super) fn under_job(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let id = s.about_member_id()?;
    let role = &s.crew_ui.role;
    let going = role.queued.contains_key(&id) || role.sending.as_ref().is_some_and(|(member, _)| *member == id);
    if going {
        return Some(says(t, "crew-about-role-saved", false, phone));
    }
    (s.about_saved() == Some(true)).then(|| says(t, "crew-about-role-saved", true, phone))
}

/// "Saved", for a scene: it stays.
pub(super) fn saved_for_scene(s: &mut State, member: &str, job: bool) {
    s.crew_ui.saved = Some(Saved { member: member.to_owned(), job, until: f64::INFINITY });
}

#[cfg(test)]
#[path = "about_saved_tests.rs"]
mod tests;
