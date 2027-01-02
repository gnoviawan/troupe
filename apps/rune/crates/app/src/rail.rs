//! What the rail's overlays hold while open, and the one place an overlay closes. Each overlay
//! is a key on the back stack ([`Overlays`](ui::overlay::Overlays)); the project, chat or group
//! it acts on and the text its fields hold live here, so a back press, Escape, the scrim and a
//! Cancel button all close it the same way.

use rune::{PointerPress, TextEdit};

use crate::State;

/// The project row's context menu (`ProjectContextMenuContent`).
pub const PROJECT_MENU: &str = "project-menu";
/// The key `Menu` anchors the project menu's dropdown to: the row's "More actions" button
/// wears it while that menu, or the colour picker it opened, is up.
pub const PROJECT_MENU_TRIGGER: &str = "project-menu-trigger";
/// Its "Move to group" submenu.
pub const MOVE_MENU: &str = "project-move-menu";
/// Its "Default shell" submenu; the detected shells list ports with the terminal (R7).
pub const SHELL_MENU: &str = "project-shell-menu";
/// The colour swatches (`ColorPickerPopover`).
pub const COLOUR: &str = "colour-picker";
pub const DELETE_PROJECT: &str = "delete-project";
/// The Projects header's `+` menu (`AddProjectMenu`).
pub const ADD_MENU: &str = "add-project-menu";
pub const NEW_PROJECT: &str = "new-project";
pub const NEW_GROUP: &str = "new-group";
/// A group row's context menu (`GroupContextMenuContent`).
pub const GROUP_MENU: &str = "group-menu";
/// Its "Add project" submenu.
pub const GROUP_ADD_MENU: &str = "group-add-project-menu";
pub const DELETE_GROUP: &str = "delete-group";
/// A chat row's "More actions" menu (`RailChatMenu`).
pub const CHAT_MENU: &str = "chat-menu";
/// Its "Move to folder" submenu.
pub const CHAT_FOLDER_MOVE_MENU: &str = "chat-move-to-folder-menu";
pub const DELETE_CHAT: &str = "delete-chat";
/// A chat folder row's menu: Rename, Delete folder.
pub const CHAT_FOLDER_MENU: &str = "chat-folder-menu";

/// The swatches `ColorPickerPopover` offers, in its order (`availableColors`).
pub const COLOURS: [&str; 9] = [
    "blue", "purple", "pink", "red", "orange", "yellow", "green", "cyan", "gray",
];

/// What the colour picker recolours, or the rename field renames.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Paint {
    Project(String),
    Group(String),
    /// A quick chat, by session id: renamed only, never recoloured.
    Chat(String),
    /// A chat folder of the shared sidebar layout: renamed only.
    Folder(String),
}

/// The inline rename field on a project, group or quick chat row.
#[derive(Clone, Debug)]
pub struct Rename {
    pub target: Paint,
    pub edit: TextEdit,
}

#[derive(Default)]
pub struct RailUi {
    /// The project a menu, the colour picker or the delete confirm acts on.
    pub project: Option<String>,
    /// The group a group menu or the group delete confirm acts on; the bool asks to delete
    /// its projects too.
    pub group: Option<(String, bool)>,
    /// The projects "Delete group and all projects" named when its confirm opened. Another
    /// device can change the group meanwhile: the confirm then shows the new count and asks again.
    pub group_members: Vec<String>,
    /// The chat a chat menu or the chat delete confirm acts on.
    pub chat: Option<String>,
    /// The chat folder a folder menu acts on.
    pub folder: Option<String>,
    /// The inline filter's field while it is open (`rail_filter`).
    pub filter: Option<TextEdit>,
    /// The row that opened it, as its list rendered it (folded or not).
    pub chat_row: Option<model::chats::Chat>,
    /// The menu opened on a chat peek row. The peek offers no pin or move (`arrange` absent in React).
    pub menu_from_peek: bool,
    /// Where the secondary press opened the context menu; the colour picker opens there too.
    pub at: Option<PointerPress>,
    pub paint: Option<Paint>,
    pub rename: Option<Rename>,
    /// The host's chat list as session index rows (`fromPersistedSessionSummary`), which a
    /// delete adds to the chat index so it reaches a conversation never opened here.
    pub listed: model::acp::revised::Revised<Vec<serde_json::Map<String, serde_json::Value>>>,
    /// Confirmed deletes in flight, counted per session (`pendingHistoryDeletes`): only these
    /// drop their row and GitHub links when the model closes their tab (an index reload
    /// closes tabs too), and one refused attempt leaves a retry still counted.
    pub deleting: std::collections::BTreeMap<String, u32>,
    /// The delete confirm came from the phone Recents sheet (`useChatHistoryEntries`), which
    /// deletes the whole conversation; the desktop rail's quick and older rows delete only
    /// their own session.
    pub delete_from_recents: bool,
    pub opencode_delete: crate::opencode_delete::Choice,
    /// The chat rename field has held focus, so focus leaving it saves (`onBlur`).
    pub rename_focused: bool,
    /// The title the renamed chat's row showed when its field opened (a folded chain shows its
    /// root's title): the field starts with it, and an unchanged edit renames nothing.
    pub rename_shown: Option<String>,
    pub project_path: TextEdit,
    pub project_name: TextEdit,
    pub project_colour: Option<&'static str>,
    pub group_name: TextEdit,
    /// The project "Create new group…" files into the new group.
    pub group_for: Option<String>,
    /// The chat whose collapsed-rail icon the pointer is on: its peek row takes the hover
    /// fill and shows its actions. The expanded rail draws its hover instead (`hover_group`).
    pub hovered_chat: Option<String>,
    /// The chat row whose row or action has keyboard focus: it shows its row actions too, as
    /// React's `group-focus-within` does.
    pub focused_chat: Option<String>,
    /// The project row whose row or action has keyboard focus: its chevron and row actions show.
    pub focused_project: Option<String>,
    /// The chat lists opened past their first rows ("Show N more"), by list key.
    pub shown_all: std::collections::BTreeSet<String>,
    /// The rail sections folded on this device (`rail_sections`), until the shared layout
    /// holds their fold.
    pub folded_sections: std::collections::BTreeSet<String>,
    /// The sections the footer's Collapse all folded, which its next press opens again. Empty
    /// once a section is folded or unfolded by its own header.
    pub reopen_sections: Vec<&'static str>,
    /// The Archived section is open (`showArchived` in `ProjectSidebar`).
    pub show_archived: bool,
    /// The project logos asked for this session (`project_icons`).
    pub icon_attempts: crate::project_icons::Attempts,
    /// The shared custom-icon keys of the listed projects (`project_custom_icons`).
    pub custom_icons: crate::project_custom_icons::CustomIcons,
    /// Live work: the host's chat activity and recent terminal output (`rail_live`).
    pub live: crate::rail_live::Live,
    /// The order hold and a refused drag's hint (`rail_view_options`).
    pub hold: crate::rail_view_options::Hold,
    /// The read markers this client sent (`chat-read-sync.ts`).
    pub read: crate::rail_read::ReadMarks,
    /// The collapsed rail's hover panels (`rail_peek`).
    pub peek: model::rail_peek::Peek,
    /// Whether the last frame drew the desktop rail collapsed (the hover panels and the diff
    /// stat watches exist only then).
    pub collapsed_drawn: std::cell::Cell<bool>,
    /// The height of the window the last frame drew in, for how much of the crew the collapsed
    /// rail shows.
    pub window_height: std::cell::Cell<f32>,
    /// A chat row dragged onto the panes (`rail_drag`).
    pub drag: crate::rail_drag::RailDrag,
    /// The working copies the collapsed rail watches for its project cards' diff stat.
    pub stat_watches: std::collections::BTreeSet<String>,
    /// The project or group drag in flight, including its short snap-back lift.
    pub project_drag: Option<crate::rail_project_drag::ProjectDrag>,
    /// Last-layout rail row geometry for project/group drag hit testing.
    pub project_drag_geometry: crate::rail_project_drag::DragGeometry,
    /// What the rail's cached lists were built from (`rail_stamp`).
    pub stamps: crate::rail_stamp::Stamps,
    /// The rows the lists drew, in order, for Up and Down (`rail_keys`).
    pub rows: crate::rail_keys::Rows,
}

impl State {
    /// Whether a project's chats show (`useProjectChatsExpanded`): from the shared sidebar
    /// layout (a fold the user set, else focus mode), else this device's own fold.
    pub(crate) fn project_chats_expanded(&self, project: &str) -> bool {
        match self.session.sidebar.shown() {
            Some(layout) => {
                let active = self.session.projects.store.active_project_id.as_str();
                model::sidebar_layout::is_project_expanded(layout, project, Some(active).filter(|a| !a.is_empty()))
            }
            None => self.layout.record.chats_hidden_by_project.get(project) != Some(&true),
        }
    }

    /// Folds or unfolds a project's chat list under its row (`setProjectChatsExpanded`).
    /// `FoldProjects` gives a project with no entry one in the same write, so the fold holds.
    pub fn toggle_project_chats(&mut self, project: &str) {
        let expanded = self.project_chats_expanded(project);
        log::info!("[rail] {} chats {project}", if expanded { "collapse" } else { "expand" });
        let op = model::sidebar_layout::Op::FoldProjects { ids: vec![project.to_owned()], collapsed: Some(expanded) };
        if self.sidebar_apply(op) {
            return;
        }
        self.layout_step(model::shell_layout::Event::SetProjectChatsHidden(project.to_owned(), serde_json::Value::Bool(expanded)));
    }

    /// Collapse all (`true`) or Expand all (`false`) of the projects' chats (`foldAllProjects`).
    pub(crate) fn fold_all_projects(&mut self, collapsed: bool) {
        let ids: Vec<String> = self.session.projects.store.projects.iter().map(|p| p.id.clone()).collect();
        log::info!("[rail] {} all chats ({} projects)", if collapsed { "collapse" } else { "expand" }, ids.len());
        self.sidebar_apply(model::sidebar_layout::Op::FoldProjects { ids, collapsed: Some(collapsed) });
    }

    /// Focus mode on (dropping every fold) or off (`setFocusMode`).
    pub(crate) fn set_focus_mode(&mut self, on: bool) {
        log::info!("[rail] focus mode {}", if on { "on" } else { "off" });
        self.sidebar_apply(model::sidebar_layout::Op::SetFocusMode { on });
    }

    /// A chat list's Show more (`useShowAllChats`): kept in the shared layout under
    /// `project:<id>`, else on this device until the record is read. A record that never set it
    /// keeps this device's choice (Show more pressed before the record was read stays pressed).
    /// This device's key is `project:<id>` too, apart from Quick chats' `quick-chats` (a
    /// project may have that id).
    pub(crate) fn chats_shown_all(&self, list: &str) -> bool {
        let section = format!("project:{list}");
        let saved = self.session.sidebar.shown().and_then(|layout| layout.sections.get(&section)).and_then(|s| s.show_all);
        saved.unwrap_or_else(|| self.rail.shown_all.contains(&section))
    }

    pub(crate) fn toggle_chats_shown_all(&mut self, list: &str) {
        let next = !self.chats_shown_all(list);
        let section = format!("project:{list}");
        let op = model::sidebar_layout::Op::SetShowAll { section: section.clone(), show_all: next };
        if self.session.sidebar.shown().is_some() && self.sidebar_apply(op) {
            return;
        }
        if !self.rail.shown_all.remove(&section) {
            self.rail.shown_all.insert(section);
        }
    }

    /// Closes `key` and what opened above it, and drops what the closed overlays held.
    pub fn close(&mut self, key: &str) {
        for closed in self.overlays.close(key) {
            self.forget(&closed);
        }
    }

    /// Closes the top overlay: what Escape and a back press do. False when none was open.
    pub fn close_top(&mut self) -> bool {
        // React's paste-back dialog cannot be dismissed while its paste is completing.
        if self.overlays.top() == Some(crate::settings_mcp_dialog::PASTE) && self.mcp_ui.paste.completing {
            return true;
        }
        if self.overlays.top() == Some(crate::mcp_install::INSTALL) && self.install_busy() {
            return true;
        }
        if self.snapshot_confirm_busy()
            || (self.overlays.top() == Some(crate::bug_report::KEY)
                && (self.bug.submitting || self.bug.drafting))
        {
            return true;
        }
        if self.overlays.top() == Some(crate::project_settings::PROJECT) && self.project_dirty() {
            self.overlays.open(crate::project_settings::LEAVE);
            return true;
        }
        if self.overlays.top() == Some(crate::ssh::FILE_EDITOR) && self.sftp_file_dirty() {
            self.overlays.open(crate::ssh::UNSAVED_FILE);
            return true;
        }
        // Back on the busy dialog is Keep project; a resend in flight holds it, and the next
        // waiting request keeps the dialog up.
        if self.overlays.top() == Some(crate::project_busy::PROJECT_BUSY) {
            self.dismiss_project_busy();
            return true;
        }
        // Back on a running import stops it instead of hiding it.
        if self.overlays.top() == Some(crate::import_chats::IMPORT_CHATS) && self.import_ui.chats.importing {
            self.import_stop();
            return true;
        }
        let back = self.settings_back_to().filter(|_| self.overlays.top() == Some(crate::settings_view::APP));
        let Some(top) = self.overlays.pop() else {
            return false;
        };
        self.forget(&top);
        if let Some(back) = back {
            self.switch_host(&back);
        }
        true
    }

    fn forget(&mut self, key: &str) {
        let r = &mut self.rail;
        match key {
            // A rename still open when the drawer goes is kept, as React's field does on blur.
            crate::DRAWER => self.drawer_end_rename(true),
            crate::subagent_panel_view::SUBAGENT_SHEET => self.close_subagent_sheet(),
            // Back, or the stack closing under it, cancels "Close Terminal".
            crate::git::DROP_STASH_CONFIRM => self.session.git.drop_stash = None,
            crate::settings_subagents::DELETE_CONFIRM => self.subagents_ui.deleting = None,
            crate::term_close::KILL => self.session.terms.killing = None,
            crate::term_close::KEY => {
                self.session.terms.close_remember = false;
                self.session.workspace.cancel_terminal_close();
            }
            crate::ssh::EDITOR => {
                self.ssh.form.password = TextEdit::default();
                self.ssh.form.passphrase = TextEdit::default();
            }
            crate::ssh::FILE_EDITOR => {
                self.ssh.file_saving = false;
                self.ssh.model.set_editing_file(None);
            }
            crate::ssh::HOST_MENU => self.ssh.host_menu = None,
            crate::worktree_switcher::ROW_MENU => self.session.worktrees.switcher.menu = None,
            // The press point belongs to the project menu: a submenu closing under it (one
            // submenu swapping for another) keeps it, or the open menu jumps to the row's "…".
            PROJECT_MENU => r.at = r.at.filter(|_| self.overlays.is_open(COLOUR)),
            MOVE_MENU | SHELL_MENU => {
                if !self.overlays.is_open(PROJECT_MENU) {
                    r.at = r.at.filter(|_| self.overlays.is_open(COLOUR));
                }
            }
            COLOUR => r.paint = None,
            NEW_PROJECT => self.new_project_reset(),
            crate::new_project::PICKER => self.folder_picker_closed(),
            NEW_GROUP => {
                r.group_name = TextEdit::new("");
                r.group_for = None;
            }
            GROUP_MENU | DELETE_GROUP => r.group = None,
            // A create in flight keeps its dialog, so reopening shows it; it settles either way.
            crate::worktrees::NEW_WORKTREE => {
                if self.session.worktrees.dialog.as_ref().is_none_or(|d| d.creating.is_none()) {
                    self.session.worktrees.dialog = None;
                }
            }
            CHAT_FOLDER_MENU => r.folder = None,
            CHAT_MENU | DELETE_CHAT => {
                r.chat = None;
                r.chat_row = None;
                r.delete_from_recents = false;
                r.opencode_delete.reset();
            }
            crate::chat_select::MESSAGE_SHEET => self.session.chat.selection.sheet = None,
            crate::chat_select::MESSAGE_SELECT => self.message_select_closed(),
            crate::import_chats::IMPORT_CHATS => self.import_closed(),
            // A closed sheet drops the pick a busy chat held, as the desktop menu does.
            crate::model_sheet::MODEL_SHEET => {
                if let Some(host) = self.session.composer.sheet_host.clone() {
                    self.draft_mut(&host).switch_confirm = None;
                }
            }
            crate::model_picker::SHEET => self.picker_sheet_closed(),
            crate::theme_picker::KEY => self.picker_closed(),
            crate::host_switcher::KEY => self.host_switcher_closed(),
            // Add a computer's sheet stops watching the account when it goes.
            crate::remote_access_popover::ADD_COMPUTER => self.add_computer_hide(),
            // Back or Escape on Add a device clears the sheet and unmounts its pairing code.
            crate::settings_remote_access::ADD_DEVICE => self.remote_access_close_sheet(),
            crate::host_switcher::REMOVE_CONFIRM => self.host_remove_closed(),
            crate::keys::MENU => self.keys.recording = None,
            // Every way Settings closes (Escape, Back, the generic overlay close) unmounts the
            // pairing panel, so a hidden QR never re-mints on expiry.
            crate::settings_view::APP => {
                self.keys.recording = None;
                self.device_trust_close_settings();
                self.fleet.settings_return = None;
            }
            crate::settings_view::SELECT => self.settings_ui.select = None,
            crate::project_settings::PROJECT => self.session.project_ui.import_request += 1,
            crate::snapshots::CREATE | crate::snapshots::RESTORE | crate::snapshots::DELETE => self.snapshot_dialog_closed(key),
            crate::settings_mcp_dialog::DIALOG => self.mcp_ui.dialog = None,
            crate::mcp_install::INSTALL => self.install_closed(),
            ui::markdown::TABLE_ZOOM => self.table_zoom_closed(),
            ui::markdown::DIAGRAM_ZOOM => self.diagram_zoom_closed(),
            ui::chat::lightbox::LIGHTBOX => self.lightbox_closed(),
            crate::crew::viewer::VIEWER => self.crew_ui.viewer.closed(),
            crate::chat_lifecycle::RELOAD_CONFIRM => {
                if let Some(request) = self.session.chat.lifecycle.reload_confirm.take() {
                    log::info!("[acp.reloadChat] Reload cancelled: {} background agents and {} background commands running", request.agents, request.commands);
                }
            }
            crate::settings_mcp_dialog::PASTE => {
                if let Some(id) = self.mcp_ui.paste.flow.as_ref().map(|(id, _)| id.clone()) {
                    self.acp_step(model::acp::Event::CancelMcpOAuth(id));
                }
                self.mcp_ui.paste = crate::settings_mcp_dialog::PasteUi::default();
            }
            crate::phone::MORE | crate::phone::PROJECTS | crate::phone::RECENTS | crate::phone_terminal_sheet::TERMINAL_SHEET => {
                self.phone.drag = ui::overlay::SheetDrag::default();
                if key == crate::phone_terminal_sheet::TERMINAL_SHEET {
                    // Its rename field ends as a blur would: a real new name is kept.
                    self.terminal_sheet_end_rename(true);
                }
                if key == crate::phone::RECENTS {
                    // Its rename field ends as a blur would: a real new title is kept.
                    self.recents_end_rename(true);
                    self.phone.chat = None;
                    self.phone.chat_row = None;
                }
            }
            _ => {}
        }
    }

    /// Opens `key` on top, first closing the menu that chose it.
    pub fn open_from_menu(&mut self, menu: &str, key: &str) {
        let at = self.rail.at;
        self.close(menu);
        self.rail.at = at;
        self.overlays.open(key);
    }
}
