//! The computer menu under a composer. A pick opens New chat on that computer, and the message
//! being written goes along.
//!
//! The message stays in the composer it was written in until the other computer is ready to take
//! it. So a computer that does not answer, or whose approval is cancelled, loses nothing.

use std::collections::BTreeMap;

use model::remote_cache::LOCAL_HOST_ID;
use ui::composer::{Attachment, Doc, Part, Pill, field};
use ui::overlay::ToastKind;

use crate::State;
use crate::composer::{Draft, Host};
use crate::composer_drafts::SavedDrafts;
use crate::new_chat::QUICK;

/// A message on its way to another computer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DraftMove {
    pub(crate) to: String,
    /// The computer it was written on (`drafts_computer`), and its name in the composer.
    computer: String,
    from: String,
    host: Host,
    /// The name of the project it was written in: the same project opens there when it has one.
    project: Option<String>,
    /// The other computer was on screen. A message still waiting when it leaves the screen stays.
    arrived: bool,
    /// The launcher opened for it, once the other computer is ready.
    launcher: Option<Host>,
}

/// The drafts of a computer that a browser left. It has one `State` for every computer, and two
/// computers can both have a composer under the same id: the quick chat launcher always is.
#[derive(Default)]
pub(crate) struct LeftDrafts {
    drafts: BTreeMap<Host, Draft>,
    saved: SavedDrafts,
}

/// What a composer gives to the computer that was picked.
enum Taken {
    Nothing,
    /// The message points at something that only its own computer has.
    Stays,
    Message { doc: Doc, attachments: Vec<Attachment> },
}

/// Whether a message points at something that only its own computer has.
fn is_tied_to_its_computer(draft: &Draft) -> bool {
    let local = |part: &Part| {
        matches!(
            part,
            Part::Pill(Pill::File { .. } | Pill::Conversation { .. } | Pill::Note { .. } | Pill::Canvas { .. })
        )
    };
    draft.attachments.iter().any(|a| matches!(a, Attachment::FileRef { .. })) || field::doc_of(&draft.edit).parts.iter().any(local)
}

fn is_empty(draft: &Draft) -> bool {
    draft.attachments.is_empty() && draft.edit.text.trim().is_empty()
}

/// Takes the message out of a composer.
fn take_message(draft: &mut Draft) -> Taken {
    if is_empty(draft) {
        return Taken::Nothing;
    }
    if is_tied_to_its_computer(draft) {
        return Taken::Stays;
    }
    let doc = field::doc_of(&draft.edit);
    let attachments = std::mem::take(&mut draft.attachments);
    draft.edit.clear();
    Taken::Message { doc, attachments }
}

/// `moved` after what a composer already holds.
fn joined(held: &Doc, moved: &Doc) -> Doc {
    let (held, moved) = (held.display_text(), moved.display_text());
    let text = match (held.trim().is_empty(), moved.trim().is_empty()) {
        (true, _) => moved,
        (_, true) => held,
        _ => format!("{held}\n\n{moved}"),
    };
    ui::composer::parse_display(&text)
}

impl State {
    /// Whether the window shows the computer that the account lists as `id`.
    pub(crate) fn shows_computer(&self, id: &str) -> bool {
        let connect = &self.troupe_connect;
        match &self.session.remote_host {
            Some(host) => host.id == id,
            // It has not signed in yet: it is known by the id it was opened under.
            None if self.host_switcher.is_desktop && self.host_switcher.active_host_id != LOCAL_HOST_ID => {
                self.host_switcher.active_host_id == id
            }
            None => {
                connect.orig_local_host_id.as_deref() == Some(id)
                    || connect.model.host_status.as_ref().is_some_and(|h| h.host_id == id)
            }
        }
    }

    /// A pick in the computer menu of `host`'s composer.
    pub(crate) fn composer_open_computer(&mut self, host: &Host, id: Option<String>) {
        let Some(to) = id.filter(|id| !self.shows_computer(id)) else {
            return self.composer_move_cancel("the computer shown was picked");
        };
        let project = self.project_of(host).and_then(|id| self.project_by_id(&id)).map(|p| p.name.clone());
        log::info!("[composer] open New chat on {to}");
        self.troupe_connect.draft_move = Some(DraftMove {
            to: to.clone(),
            computer: self.drafts_computer(),
            from: self.shown_computer_label(),
            host: host.clone(),
            project,
            arrived: false,
            launcher: None,
        });
        self.troupe_connect_switch_to_host(&to);
    }

    /// Opens New chat on the computer that was picked, then puts the message there once its saved
    /// draft was read. True when something changed.
    pub(crate) fn composer_move_tick(&mut self) -> bool {
        let Some(moving) = self.troupe_connect.draft_move.clone() else { return false };
        if !self.shows_computer(&moving.to) {
            let elsewhere = self.host_switcher.is_desktop && self.host_switcher.active_host_id != moving.computer;
            if moving.arrived || elsewhere {
                log::info!("[composer] the computer picked left the screen; the message stays where it was written");
                self.troupe_connect.draft_move = None;
            }
            return false;
        }
        if let Some(waiting) = &mut self.troupe_connect.draft_move {
            waiting.arrived = true;
        }
        if self.session.status != client::link::Status::Live || !self.session.projects.store.is_loaded {
            return false;
        }
        let Some(launcher) = moving.launcher.clone() else {
            let project = self.composer_move_project(moving.project.as_deref());
            match &project {
                Some(id) => self.open_new_chat(Some(id), None, "composer-computer"),
                None => self.open_new_quick_chat("composer-computer"),
            }
            let launcher = Host::Launcher(project.unwrap_or_else(|| QUICK.to_owned()));
            self.troupe_connect.draft_move = Some(DraftMove { arrived: true, launcher: Some(launcher), ..moving });
            return true;
        };
        if !self.launcher_is_open(&launcher) {
            log::info!("[composer] another place opened there; the message stays where it was written");
            self.troupe_connect.draft_move = None;
            return false;
        }
        let was_read = self.session.composer.saved.by_host.get(&launcher).is_some_and(|saved| !saved.reading && !saved.unread);
        if !was_read {
            return false;
        }
        self.troupe_connect.draft_move = None;
        self.composer_move_land(&moving, &launcher);
        true
    }

    /// Calls off a pick whose computer is not on screen yet: the window and the message stay.
    pub(crate) fn composer_move_cancel(&mut self, why: &str) {
        if self.troupe_connect.draft_move.take_if(|moving| !moving.arrived).is_none() {
            return;
        }
        log::info!("[composer] the computer picked does not open: {why}");
        self.troupe_connect.show_next = None;
        // A grant still on its way must not take the window there.
        self.troupe_connect.switch_seq += 1;
    }

    /// A Send from the composer whose message waits for another computer: it is sent here.
    pub(crate) fn composer_move_sent(&mut self, host: &Host) {
        let computer = self.drafts_computer();
        if self.troupe_connect.draft_move.as_ref().is_some_and(|m| m.host == *host && m.computer == computer) {
            self.composer_move_cancel("its message was sent");
        }
    }

    /// The window goes to `host_id`: a pick that waits for another computer is off.
    pub(crate) fn composer_move_leaves_for(&mut self, host_id: &str) {
        let Some(moving) = &self.troupe_connect.draft_move else { return };
        let is_this_desktop = host_id == LOCAL_HOST_ID && self.this_desktop_host_id().as_ref() == Some(&moving.to);
        if moving.to != host_id && !is_this_desktop {
            self.composer_move_cancel("another computer opened");
        }
    }

    /// The computer whose drafts the composers hold now.
    fn drafts_computer(&self) -> String {
        if self.host_switcher.is_desktop {
            return self.host_switcher.active_host_id.clone();
        }
        let connect = &self.troupe_connect;
        let shown = self.session.remote_host.as_ref().map(|host| host.id.clone());
        shown
            .or_else(|| connect.orig_local_host_id.clone())
            .or_else(|| connect.model.host_status.as_ref().map(|status| status.host_id.clone()))
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    /// A browser opens `to` in place: the drafts of the computer it leaves wait for its return.
    pub(crate) fn composer_drafts_go_to(&mut self, to: &str) {
        let from = self.drafts_computer();
        if self.host_switcher.is_desktop || from == to {
            return;
        }
        if let Some(moving) = self.troupe_connect.draft_move.as_mut().filter(|moving| moving.to == to) {
            moving.computer.clone_from(&from);
        }
        let composer = &mut self.session.composer;
        let mut back = composer.left.remove(to).unwrap_or_default();
        // A late read of the computer left must not pass for one of this computer.
        back.saved.next_read_seq = composer.saved.next_read_seq;
        let mut left = LeftDrafts {
            drafts: std::mem::replace(&mut composer.drafts, back.drafts),
            saved: std::mem::replace(&mut composer.saved, back.saved),
        };
        left.saved.link_ended();
        composer.left.insert(from, left);
    }

    /// Whether `launcher` is what the window shows, or is about to.
    fn launcher_is_open(&self, launcher: &Host) -> bool {
        let Host::Launcher(project) = launcher else { return false };
        let is_quick = self.new_chat.quick.is_some();
        if project == QUICK { is_quick } else { !is_quick && self.active_project().is_some_and(|p| p.id == *project) }
    }

    /// Whether a Send from `host` still starts its chat. Its composer keeps the message until then.
    fn is_starting_from(&self, host: &Host) -> bool {
        self.session.composer.launching.as_ref().is_some_and(|launch| match host {
            Host::Launcher(project) => launch.replaces.is_none() && launch.project_id == *project,
            Host::Chat(session) => launch.replaces.as_ref() == Some(session),
        })
    }

    fn composer_move_project(&self, name: Option<&str>) -> Option<String> {
        let same = self.session.projects.store.projects.iter().find(|p| {
            Some(p.name.as_str()) == name && p.path.as_deref().is_some_and(|dir| !dir.is_empty())
        });
        same.map(|p| p.id.clone()).or_else(|| self.resolve_launch_project().map(|(id, _)| id))
    }

    fn composer_move_land(&mut self, moving: &DraftMove, launcher: &Host) {
        let taken = if let Some((computer, mut left)) = self.fleet.parked.remove_entry(&moving.computer) {
            self.trade_window(&mut left);
            let taken = left.take_moving_message(&moving.host);
            self.trade_window(&mut left);
            self.fleet.parked.insert(computer, left);
            taken
        } else {
            let left = self.session.composer.left.get_mut(&moving.computer);
            left.and_then(|left| left.drafts.get_mut(&moving.host)).map_or(Taken::Nothing, take_message)
        };
        match taken {
            Taken::Nothing => {}
            Taken::Stays => {
                let why = "It has files, chats, notes or canvas layers that only exist there.";
                self.toasts.push(self.now, ToastKind::Info, format!("Your message stayed on {}", moving.from), Some(why));
            }
            Taken::Message { doc, attachments } => {
                let held = self.draft(launcher).map(|draft| field::doc_of(&draft.edit)).unwrap_or_default();
                let draft = self.draft_mut(launcher);
                field::set_doc(&mut draft.edit, &joined(&held, &doc));
                draft.attachments.extend(attachments);
                self.composer_changed(launcher);
                log::info!("[composer] the message went along to {}", moving.to);
            }
        }
    }

    fn take_moving_message(&mut self, host: &Host) -> Taken {
        if self.is_starting_from(host) {
            return Taken::Nothing;
        }
        let taken = self.session.composer.drafts.get_mut(host).map_or(Taken::Nothing, take_message);
        if matches!(taken, Taken::Message { .. }) {
            self.composer_changed(host);
        }
        taken
    }
}

#[cfg(test)]
#[path = "composer_move_tests.rs"]
mod tests;
