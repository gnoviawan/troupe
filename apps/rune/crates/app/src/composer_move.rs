//! The computer menu under a composer. A pick opens New chat on that computer, and the message
//! being written goes along.
//!
//! The message stays in the composer it was written in until the other computer is ready to take
//! it. So a computer that does not answer, or whose approval is cancelled, loses nothing.

use ui::composer::{Attachment, Doc, Part, Pill, field};
use ui::overlay::ToastKind;

use crate::State;
use crate::composer::{Draft, Host};
use crate::new_chat::QUICK;

/// A message on its way to another computer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DraftMove {
    pub(crate) to: String,
    /// The computer it was written on, by the id it is shown under.
    computer: String,
    host: Host,
    /// The name of the project it was written in: the same project opens there when it has one.
    project: Option<String>,
    /// The other computer was on screen. A message still waiting when it leaves the screen stays.
    arrived: bool,
    /// The launcher opened for it, once the other computer is ready.
    launcher: Option<Host>,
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
            None => {
                connect.orig_local_host_id.as_deref() == Some(id)
                    || connect.model.host_status.as_ref().is_some_and(|h| h.host_id == id)
            }
        }
    }

    /// A pick in the computer menu of `host`'s composer.
    pub(crate) fn composer_open_computer(&mut self, host: &Host, id: Option<String>) {
        let Some(to) = id.filter(|id| !self.shows_computer(id)) else { return };
        let project = self.project_of(host).and_then(|id| self.project_by_id(&id)).map(|p| p.name.clone());
        log::info!("[composer] open New chat on {to}");
        self.troupe_connect.draft_move = Some(DraftMove {
            to: to.clone(),
            computer: self.host_switcher.active_host_id.clone(),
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
        let was_read = self.session.composer.saved.by_host.get(&launcher).is_some_and(|saved| !saved.reading && !saved.unread);
        if !was_read {
            return false;
        }
        self.troupe_connect.draft_move = None;
        self.composer_move_land(&moving, &launcher);
        true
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
        } else if moving.host == *launcher {
            // A browser has one `State`, so the message is in this composer already.
            Taken::Nothing
        } else {
            self.take_moving_message(&moving.host)
        };
        match taken {
            Taken::Nothing => {}
            Taken::Stays => {
                let label = crate::rail_hosts_view::computer_label(self, &moving.computer);
                let why = "It has files, chats, notes or canvas layers that only exist there.";
                self.toasts.push(self.now, ToastKind::Info, format!("Your message stayed on {label}"), Some(why));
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
        let Some(draft) = self.draft(host).filter(|draft| !is_empty(draft)) else { return Taken::Nothing };
        if is_tied_to_its_computer(draft) {
            return Taken::Stays;
        }
        let draft = self.draft_mut(host);
        let doc = field::doc_of(&draft.edit);
        let attachments = std::mem::take(&mut draft.attachments);
        draft.edit.clear();
        self.composer_changed(host);
        Taken::Message { doc, attachments }
    }
}

#[cfg(test)]
#[path = "composer_move_tests.rs"]
mod tests;
