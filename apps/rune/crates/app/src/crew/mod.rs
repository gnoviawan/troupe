//! The Crew workspace: mode switch, persisted place, the shell, and snapshot scenes.
//! Code stays the existing shell. Crew draws its own rail and Today page, and opens a
//! chat with a synthetic `Tab::AgentChat` so the Code tabs stay untouched.

mod rail;
mod shell;
mod today;

use model::crew::{self, CrewPage, Record, WorkspaceMode};
use serde_json::Value;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::sync::Pending;

pub use rail::code_rail_header;
pub use shell::{desktop_frame, phone_code_switch_row, phone_frame};

/// Overlay key of the Code / Crew menu on the Troupe mark.
pub const SWITCH_MENU: &str = "workspace-switch";

/// Reserved `/ws` call for the Crew place read. Sequential ids 1–9 stay the boot reads and
/// the first project's workspace and terminals. Tests that take the newest sequential id
/// read `sync.last_call()`, not the max of every sent call.
pub(crate) const PLACE_CALL: client::CallId = 1 << 60;

impl State {
    /// True while the Crew shell is the workspace on screen.
    #[must_use]
    pub fn in_crew(&self) -> bool {
        self.crew.mode == WorkspaceMode::Crew && self.route == crate::Route::Workspace
    }

    /// Switch to Code or Crew and restore that workspace's last place.
    pub fn switch_workspace(&mut self, mode: WorkspaceMode) {
        if self.crew.mode == mode {
            self.close(SWITCH_MENU);
            return;
        }
        let code_tab = self.active_code_tab_id();
        log::info!("[crew] switch to {mode:?}");
        self.crew.switch(mode, code_tab);
        if mode == WorkspaceMode::Code {
            self.restore_code_tab();
        }
        self.route = crate::Route::Workspace;
        self.close(SWITCH_MENU);
        self.close_drawer_raw();
        self.persist_crew();
    }

    /// Open a Crew page (Today, a chat, Settings).
    pub fn open_crew_page(&mut self, page: CrewPage) {
        log::info!("[crew] open page {page:?}");
        if let CrewPage::Settings = page {
            self.crew.open_page(CrewPage::Settings);
            self.open_settings(None);
        } else {
            self.crew.open_page(page);
        }
        self.close_drawer_raw();
        self.persist_crew();
    }

    /// Open a chat inside the Crew shell, without adding a Code workspace tab.
    pub fn open_crew_chat(&mut self, session_id: &str) {
        self.open_crew_page(CrewPage::Chat {
            session_id: session_id.to_owned(),
        });
    }

    /// The Crew chat this window is drawing, for restore and `each_open_chat`.
    #[must_use]
    pub fn crew_chat_session(&self) -> Option<String> {
        self.in_crew()
            .then(|| self.crew.open_chat().map(str::to_owned))
            .flatten()
    }

    fn active_code_tab_id(&self) -> Option<String> {
        let pane = &self.session.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .find(|l| &l.id == pane)?;
        leaf.active_tab_id.clone()
    }

    /// Put the Code tab that was on screen back in front, if it is still in the tree.
    fn restore_code_tab(&mut self) {
        let Some(tab) = self.crew.last_code_tab.clone() else {
            return;
        };
        let Some(pane) =
            model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab)
                .map(|leaf| leaf.id.clone())
        else {
            return;
        };
        log::info!("[crew] restore Code tab {tab}");
        self.session
            .workspace
            .step(model::workspace::Event::SetActivePane(pane.clone()));
        self.session
            .workspace
            .step(model::workspace::Event::SetActiveTab(pane, tab));
    }

    /// Read this device's Crew place after the boot reads, so those keep their call numbers.
    pub(crate) fn read_crew_place(&mut self) {
        self.call_fixed(
            PLACE_CALL,
            WsRequestType::StoreRead,
            serde_json::json!({ "key": self.device_key(crew::KEY) }),
            Pending::ReadCrew,
        );
    }

    pub(crate) fn crew_place_read(
        &mut self,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        match result {
            Ok(reply) => {
                if let Some(value) = crate::sync::stored_value(reply) {
                    match serde_json::from_value::<Record>(value) {
                        Ok(record) => {
                            log::info!(
                                "[crew] restored {:?} / {:?}",
                                record.mode,
                                record.crew_page
                            );
                            self.crew.hydrate(record);
                        }
                        Err(e) => log::warn!("[crew] unreadable workspace place: {e}"),
                    }
                }
            }
            Err(e) => log::warn!("[crew] reading the workspace place failed: {}", e.code),
        }
    }

    fn persist_crew(&mut self) {
        let value = serde_json::to_value(self.crew.record()).unwrap_or(Value::Null);
        self.write(crew::KEY, value, Pending::Write(crew::KEY.to_owned()));
    }
}

/// `--scene crew-shell`: Crew Today with nobody hired.
pub fn shell_scene(s: &mut State) {
    s.session.status = client::link::Status::Live;
    s.layout.status = model::shell_layout::Status::Ready;
    s.layout.record.rail_expanded = true;
    s.crew.members.clear();
    s.crew.groups.clear();
    s.crew.open_page(CrewPage::Today);
}

/// `--scene crew-shell-phone`: the same Today, for a narrow window.
pub fn shell_phone_scene(s: &mut State) {
    shell_scene(s);
}
