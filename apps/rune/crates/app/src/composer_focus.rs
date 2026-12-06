//! A chat that shows takes focus in its composer (`use-composer-focus-on-show.ts`): a switch to
//! its tab, a project switch, a reload. Like a terminal tab, only the chat in the active pane (or
//! the quick chat view) does, and only as it turns visible: making a visible chat's pane active
//! (a press in its transcript) leaves focus where the press put it. The phone shell never does,
//! since focus would open the keyboard. The request waits for the field (`Tx::focus_when_shown`),
//! so a chat still restoring gets focus once its composer shows; a pending agent question draws
//! no composer, so it keeps focus. A key or a press while it waits drops it.

use std::cell::Cell;
use std::collections::BTreeSet;

use model::workspace::Tab;
use rune::Tx;

use crate::{Route, State};
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};

#[derive(Default)]
pub struct FocusOnShowUi {
    /// The chats visible at the last poll: each pane's visible chat tab and the quick chat.
    visible: BTreeSet<String>,
    /// The last frame drew the phone shell.
    pub(crate) phone: Cell<bool>,
}

impl State {
    /// Whether the main area draws something other than the workspace or the quick chat view
    /// (`main_area`): the Snapshots page or the SSH workspace.
    fn main_replaced(&self) -> bool {
        self.route != Route::Workspace || (self.ssh.model.workspace_open && self.ssh_available())
    }

    /// The visible project's tabs on screen, one per pane. None while another surface replaces
    /// the workspace (the quick chat view, Snapshots, SSH), as React unmounts the project trees
    /// then: a chat shows again, and asks focus again, when the workspace comes back.
    fn visible_tabs(&self) -> Vec<&Tab> {
        if self.main_replaced() || self.new_chat.quick.is_some() {
            return Vec::new();
        }
        if self.workspace.record().is_none() || self.workspace.project() != self.active_project().map(|p| p.id.as_str()) {
            return Vec::new();
        }
        model::workspace::leaves(self.workspace.root())
            .into_iter()
            .filter_map(|leaf| leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()))
            .collect()
    }

    fn visible_chats(&self) -> BTreeSet<String> {
        let mut chats: BTreeSet<String> = self
            .visible_tabs()
            .into_iter()
            .filter_map(|tab| match tab {
                Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
                _ => None,
            })
            .collect();
        // The quick chat draws only while the main area is not replaced, as `chat_in_view` reads it.
        if let Some(QuickView::Chat(id)) = &self.new_chat.quick
            && !self.main_replaced()
        {
            chats.insert(id.clone());
        }
        chats
    }

    /// The chat the user looks at: the quick chat over the workspace, else the active pane's.
    fn chat_in_view(&self) -> Option<String> {
        if self.main_replaced() {
            return None;
        }
        match &self.new_chat.quick {
            Some(QuickView::Chat(id)) => Some(id.clone()),
            Some(_) => None,
            None => crate::view::active_chat_session(self),
        }
    }

    /// Whether `host`'s composer is on screen in the current state, not only in the last frame: a
    /// poll can switch tabs (a deferred open) before the frame that draws the switch.
    pub(crate) fn composer_on_screen(&self, host: &Host) -> bool {
        if self.main_replaced() {
            return false;
        }
        match host {
            Host::Chat(id) => self.visible_chats().contains(id),
            Host::Launcher(project) if project == QUICK => {
                matches!(self.new_chat.quick, Some(QuickView::Launcher | QuickView::Starting))
            }
            // The overlay over a pane with tabs, or the content of an empty pane (which
            // `launcher_pane` leaves out).
            Host::Launcher(project) => {
                self.new_chat.quick.is_none()
                    && self.workspace.record().is_some()
                    && self.workspace.project() == Some(project.as_str())
                    && self.active_project().map(|p| p.id.as_str()) == Some(project.as_str())
                    && (self.workspace.launcher_pane().is_some()
                        || model::workspace::leaves(self.workspace.root()).iter().any(|leaf| leaf.tabs.is_empty()))
            }
        }
    }

    /// Whether `focused` is a field the user types in that is still on screen, outside `host`:
    /// another composer drawn last frame that still shows, or a visible terminal.
    pub(crate) fn typing_outside(&self, focused: &str, host: &Host) -> bool {
        let composer = self
            .composer
            .attach
            .shown
            .borrow()
            .iter()
            .any(|h| h != host && focused == format!("{}-field", h.key()) && self.composer_on_screen(h));
        composer
            || self.visible_tabs().into_iter().any(|tab| {
                matches!(tab, Tab::Terminal { terminal_id, .. } if focused == format!("terminal-surface-{terminal_id}"))
            })
    }

    /// A poll's step: the chat that just turned visible in view asks focus for its composer.
    pub(crate) fn composer_focus_on_show(&mut self, tx: &mut Tx) {
        let visible = self.visible_chats();
        let shown = self.chat_in_view().filter(|id| !self.composer.focus_on_show.visible.contains(id));
        self.composer.focus_on_show.visible = visible;
        let Some(id) = shown else { return };
        if self.composer.focus_on_show.phone.get() {
            return;
        }
        // Where the chat showed, not its session id (CodeQL reads that as cleartext logging):
        // the pane it shows in, or the quick chat view.
        let place = match self.new_chat.quick {
            Some(QuickView::Chat(_)) => "the quick chat view".to_owned(),
            _ => format!("pane {}", self.workspace.tree().active_pane_id),
        };
        let host = Host::Chat(id);
        if let Some(focused) = tx.focused()
            && self.typing_outside(focused, &host)
        {
            log::info!("[composer] a chat showed in {place} while another field had typing; focus left there");
            return;
        }
        log::info!("[composer] a chat showed in {place}: focus its composer");
        tx.focus_when_shown(format!("{}-field", host.key()), true);
    }
}
