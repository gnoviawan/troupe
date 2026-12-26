//! The project settings window's state (`ProjectSettingsModal`): the draft of the project it was
//! opened for, Save and Discard, the unsaved-changes confirm on close, the `.env` import and the
//! worktree symlinks read from `.gitignore`. The draft's rules are `model::settings::project`;
//! the pages are `project_settings_view`.

use client::http::{HttpError, HttpRequest, Method};
use model::prefs::{EnvVar, REDACTED};
use model::projects::{Event as ProjectEvent, Project};
use model::settings::project::{self, Draft};
use rune::TextEdit;
use serde_json::{Value, json};
use ui::overlay::toast::ToastKind;

use crate::State;
use crate::host::Fetch;

/// The overlay key of the project settings window.
pub const PROJECT: &str = "settings-project";
/// The "Unsaved changes" confirm a close raises over a dirty draft.
pub const LEAVE: &str = "settings-project-leave";

/// One environment variable row: its two fields, and whether its value is a secret.
#[derive(Default)]
pub struct EnvRow {
    pub key: TextEdit,
    pub value: TextEdit,
    pub is_secret: Option<bool>,
}

impl EnvRow {
    fn of(var: &EnvVar) -> Self {
        let value = TextEdit::new(&var.value);
        Self {
            key: TextEdit::new(&var.key),
            value: if var.is_secret == Some(true) { value.secure() } else { value },
            is_secret: var.is_secret,
        }
    }

    /// Puts the loaded secret in the value field, which keeps the keyboard if it has it. A
    /// placeholder selected whole leaves the secret selected whole, so typing still replaces it.
    fn fill_secret(&mut self, value: &str) {
        let focused = self.value.focused;
        let len = self.value.text.len();
        let all = len > 0 && self.value.range() == (0, len);
        self.value = TextEdit::new(value).secure();
        self.value.focused = focused;
        self.value.set_selection(if all { 0 } else { value.len() }, value.len());
    }

    fn var(&self) -> EnvVar {
        EnvVar { key: self.key.text.clone(), value: self.value.text.clone(), is_secret: self.is_secret }
    }
}

/// What `.gitignore` is read for: the first fill of an empty list, or the Sync button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitignoreRead {
    AutoFill,
    Sync,
}

#[derive(Default)]
pub struct ProjectSettingsUi {
    /// The page; None is General.
    pub page: Option<&'static str>,
    /// The project the window was opened for; None follows the active project.
    pub target: Option<String>,
    /// The project whose fields the form holds (`symlinkInitProjectRef`).
    pub inited: Option<String>,
    /// The draft as saved: the form is dirty while it differs.
    pub base: Draft,
    pub name: TextEdit,
    pub path: TextEdit,
    pub color: String,
    pub shell: String,
    pub env: Vec<EnvRow>,
    pub dirs: Vec<TextEdit>,
    pub import_error: Option<String>,
    pub import_warning: Option<String>,
    /// Bumped by every import and reset, so a late `.env` read is dropped.
    pub import_request: u64,
    pub syncing: bool,
    /// The project whose empty list `.gitignore` already filled once.
    pub autofilled: Option<String>,
    /// The Accounts page's choices, saved with the footer Save.
    pub accounts: crate::project_accounts::ProjectAccountsUi,
    /// The Icon field's inline error (`ProjectIconField`).
    pub icon_error: Option<String>,
    /// An icon file is being read or resized.
    pub icon_busy: bool,
    /// What the web picker read (`project_icon_upload`), drained by the poll.
    pub icon_inbox: crate::project_icon_upload::Inbox,
}

impl State {
    /// `openProject(projectId, page)`: the window on `page` (else General) for `project`
    /// (else the active one).
    pub fn open_project_settings(&mut self, project: Option<&str>, page: Option<&str>) {
        let ui = &mut self.session.project_ui;
        ui.target = project.map(str::to_owned);
        ui.page = page.and_then(|id| ui::settings::pages::PROJECT_PAGES.iter().find(|p| p.id == id)).map(|p| p.id);
        self.settings_ui.search = TextEdit::new("");
        self.settings_ui.target = None;
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        let Some(p) = self.settings_project().cloned() else {
            log::warn!("[project-settings] no project to open settings for");
            return;
        };
        log::info!("[project-settings] open {} on {}", p.id, self.session.project_ui.page.unwrap_or("general"));
        if self.session.project_ui.inited.as_deref() != Some(p.id.as_str()) {
            self.reset_project_form(&p);
        }
        self.fetch_shells();
        self.autofill_symlinks(&p);
        self.accounts_opened();
        self.project_policy_page_opened();
        if !self.overlays.is_open(PROJECT) {
            self.overlays.open(PROJECT);
        }
    }

    /// The Browser or Computer Use page of the project window showed: read its rules.
    pub(crate) fn project_policy_page_opened(&mut self) {
        match self.session.project_ui.page {
            Some(crate::settings_browser::PAGE) => self.browser_project_opened(),
            Some(crate::settings_comu::PAGE) => self.comu_project_opened(),
            _ => {}
        }
    }

    /// The project the window edits.
    pub(crate) fn settings_project(&self) -> Option<&Project> {
        match &self.session.project_ui.target {
            Some(id) => self.session.projects.store.projects.iter().find(|p| p.id == *id),
            None => self.active_project(),
        }
    }

    /// `resetForm`: every field back to the saved project; a pending `.env` read is dropped.
    fn reset_project_form(&mut self, p: &Project) {
        let draft = Draft::of(p);
        self.project_accounts_reset();
        let ui = &mut self.session.project_ui;
        ui.inited = Some(p.id.clone());
        ui.name = TextEdit::new(&draft.name);
        ui.path = TextEdit::new(&draft.path);
        ui.color.clone_from(&draft.color);
        ui.shell.clone_from(&draft.shell);
        ui.env = draft.env_vars.iter().map(EnvRow::of).collect();
        ui.dirs = draft.symlink_dirs.iter().map(TextEdit::new).collect();
        ui.import_request += 1;
        ui.import_error = None;
        ui.import_warning = None;
        ui.icon_error = None;
        ui.icon_busy = false;
        ui.base = draft;
    }

    /// The form as a draft.
    pub(crate) fn project_draft(&self) -> Draft {
        let ui = &self.session.project_ui;
        Draft {
            name: ui.name.text.clone(),
            color: ui.color.clone(),
            path: ui.path.text.clone(),
            shell: ui.shell.clone(),
            env_vars: ui.env.iter().map(EnvRow::var).collect(),
            symlink_dirs: ui.dirs.iter().map(|d| d.text.clone()).collect(),
        }
    }

    pub(crate) fn project_dirty(&self) -> bool {
        self.session.project_ui.inited.is_some() && (self.project_draft() != self.session.project_ui.base || self.project_accounts_dirty())
    }

    /// The project the form's fields were loaded from, while it is listed and not archived.
    fn form_project(&self) -> Option<&Project> {
        let id = self.session.project_ui.inited.as_deref()?;
        self.session.projects.store.projects.iter().find(|p| p.id == id && p.is_archived != Some(true))
    }

    /// `handleSave`: one `updateProject` with the normalized draft, which the form then shows.
    /// It goes to the project the form was loaded from, never to whichever is active now.
    pub(crate) fn save_project_settings(&mut self) {
        self.project_settings_check_target();
        let Some(id) = self.form_project().map(|p| p.id.clone()) else { return };
        let updates = self.project_draft().updates();
        log::info!("[project-settings] save {id}");
        let env = updates.client.env_vars.clone().unwrap_or_default();
        let dirs = updates.client.symlink_dirs.clone().unwrap_or_default();
        self.session.project_ui.env = env.iter().map(EnvRow::of).collect();
        self.session.project_ui.dirs = dirs.iter().map(TextEdit::new).collect();
        let draft = self.project_draft();
        if self.unloaded_secret_was_renamed(&id, &env) {
            self.toast_error(
                "Could not save project settings",
                "This secret has not loaded. Enter its value, or restart the app and save again.",
            );
            return;
        }
        self.projects_step(ProjectEvent::UpdateProject(id.clone(), updates));
        self.projects_step(ProjectEvent::PersistProjectPrefs);
        self.note_settings_save(&id, draft);
        self.save_project_accounts(&id);
    }

    /// A loaded secret replaced a placeholder. A dirty form keeps other edits and
    /// fills the row with this key. A renamed row is filled only when this key is
    /// the one saved name missing from the form and that row is the one new name.
    pub(crate) fn merge_loaded_secret(&mut self, project_id: &str, key: &str, value: &str) {
        if self.session.project_ui.inited.as_deref() != Some(project_id) {
            return;
        }
        let mut matched = false;
        for row in &mut self.session.project_ui.env {
            if row.key.text == key && row.is_secret == Some(true) && row.value.text == REDACTED {
                row.fill_secret(value);
                matched = true;
            }
        }
        if !matched {
            self.fill_renamed_secret(key, value);
        }
        for var in &mut self.session.project_ui.base.env_vars {
            if var.key == key && var.is_secret == Some(true) && var.value == REDACTED {
                var.value = value.to_owned();
            }
        }
    }

    /// The saved secret `key` is gone and one new placeholder name remains, so that
    /// row is the rename. Any other placeholder keeps its own key.
    fn fill_renamed_secret(&mut self, key: &str, value: &str) {
        let known: Vec<String> = self
            .session.project_ui
            .base
            .env_vars
            .iter()
            .filter(|var| var.is_secret == Some(true))
            .map(|var| var.key.clone())
            .collect();
        let missing = known
            .iter()
            .filter(|name| !self.session.project_ui.env.iter().any(|row| row.key.text == **name))
            .count();
        if missing != 1 || !known.iter().any(|name| name == key) {
            return;
        }
        if self.session.project_ui.env.iter().any(|row| row.key.text == key) {
            return;
        }
        let renamed: Vec<usize> = self
            .session.project_ui
            .env
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                !row.key.text.is_empty()
                    && row.is_secret == Some(true)
                    && row.value.text == REDACTED
                    && !known.iter().any(|name| name == &row.key.text)
            })
            .map(|(index, _)| index)
            .collect();
        if renamed.len() != 1 {
            return;
        }
        self.session.project_ui.env[renamed[0]].fill_secret(value);
    }

    /// `handleDiscard`.
    pub(crate) fn discard_project_settings(&mut self) {
        if let Some(p) = self.form_project().cloned() {
            self.reset_project_form(&p);
        }
    }

    /// `handleClose`: a dirty draft asks first.
    pub fn close_project_settings(&mut self) {
        if self.project_dirty() {
            self.overlays.open(LEAVE);
        } else {
            self.select_close();
            self.close(PROJECT);
        }
    }

    /// The confirm's Leave: the edits go, then the window.
    pub(crate) fn leave_project_settings(&mut self) {
        self.close(LEAVE);
        self.discard_project_settings();
        self.select_close();
        self.close(PROJECT);
    }

    fn select_close(&mut self) {
        if self.settings_ui.select.is_some() {
            self.close_select();
        }
    }

    /// After a registry or selection change: a window that follows the active project loads the
    /// new one (React's reset effect), and a window whose project is gone or archived drops the
    /// edits and closes.
    pub(crate) fn project_settings_check_target(&mut self) {
        if !self.overlays.is_open(PROJECT) {
            return;
        }
        let resolved = self.settings_project().filter(|p| p.is_archived != Some(true)).cloned();
        match resolved {
            Some(p) if self.session.project_ui.inited.as_deref() == Some(p.id.as_str()) => return,
            Some(p) if self.session.project_ui.target.is_none() => {
                log::info!("[project-settings] the active project is now {}; the form follows it", p.id);
                self.close(LEAVE);
                self.select_close();
                self.reset_project_form(&p);
                self.autofill_symlinks(&p);
                self.project_policy_page_opened();
                return;
            }
            _ => {}
        }
        log::info!("[project-settings] the project was removed; closing");
        self.session.project_ui.inited = None;
        self.session.project_ui.import_request += 1;
        self.close(LEAVE);
        self.select_close();
        self.close(PROJECT);
        self.toasts.push(self.now, ToastKind::Info, "Project was removed, settings closed.", None);
    }

    pub(crate) fn add_env_var(&mut self) {
        self.session.project_ui.env.push(EnvRow::default());
    }

    pub(crate) fn remove_env_var(&mut self, index: usize) {
        if index < self.session.project_ui.env.len() {
            self.session.project_ui.env.remove(index);
        }
    }

    pub(crate) fn add_symlink_dir(&mut self) {
        self.session.project_ui.dirs.push(TextEdit::new(""));
    }

    pub(crate) fn remove_symlink_dir(&mut self, index: usize) {
        if index < self.session.project_ui.dirs.len() {
            self.session.project_ui.dirs.remove(index);
        }
    }

    /// `handleImportEnvFile`: reads `.env` under the root the form shows.
    pub(crate) fn import_env(&mut self) {
        let ui = &mut self.session.project_ui;
        ui.import_request += 1;
        ui.import_error = None;
        ui.import_warning = None;
        let root = ui.path.text.trim().to_owned();
        if root.is_empty() {
            ui.import_error = Some("Project root is required to import .env.".into());
            return;
        }
        let (request, project) = (ui.import_request, ui.inited.clone().unwrap_or_default());
        let path = project::env_path(&root);
        log::info!("[project-settings] import {path}");
        if let Some(host) = &mut self.session.host {
            host.fetch(
                format!("/fs/read?path={}", ui::composer::encode_query(&path)),
                Fetch::ProjectEnv { request, project, root },
            );
        }
    }

    /// The `.env` read: dropped when another import, a reset, another project or a new root
    /// came since.
    pub(crate) fn env_read(&mut self, (request, project, root): (u64, String, String), result: Result<Value, HttpError>) {
        let ui = &self.session.project_ui;
        if request != ui.import_request || ui.inited.as_deref() != Some(project.as_str()) || ui.path.text.trim() != root {
            log::info!("[project-settings] a stale .env read was dropped");
            return;
        }
        let content = match result {
            Ok(v) => v.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
            Err(e) => {
                let message = match e {
                    HttpError::Refused { message, .. } => message,
                    other => other.to_string(),
                };
                self.session.project_ui.import_error = Some(format!("Failed to read .env: {message}"));
                return;
            }
        };
        let existing: Vec<EnvVar> = self.session.project_ui.env.iter().map(EnvRow::var).collect();
        let done = project::import(&existing, &content);
        log::info!("[project-settings] .env import: {} rows, warning {}", done.vars.as_ref().map_or(0, Vec::len), done.warning.is_some());
        let ui = &mut self.session.project_ui;
        if let Some(vars) = done.vars {
            ui.env = vars.iter().map(EnvRow::of).collect();
            // The rows are keyed by position: a text field menu open on one would act on
            // whichever row now sits there.
            ui::overlay::text_menu::close_on("env-key-");
            ui::overlay::text_menu::close_on("env-value-");
        }
        ui.import_error = done.error;
        ui.import_warning = done.warning;
    }

    /// D5: a git project that never listed directories gets them from `.gitignore`, once.
    fn autofill_symlinks(&mut self, p: &Project) {
        let empty = p.client.symlink_dirs.as_ref().is_none_or(Vec::is_empty);
        if p.client.is_git_repo != Some(true) || !empty || self.session.project_ui.autofilled.as_deref() == Some(p.id.as_str()) {
            return;
        }
        self.read_gitignore(p, GitignoreRead::AutoFill);
    }

    /// The Sync from .gitignore button.
    pub(crate) fn sync_gitignore(&mut self) {
        if let Some(p) = self.form_project().cloned() {
            self.session.project_ui.syncing = true;
            self.read_gitignore(&p, GitignoreRead::Sync);
        }
    }

    fn read_gitignore(&mut self, p: &Project, why: GitignoreRead) {
        let Some(path) = p.path.clone() else { return };
        let request = HttpRequest {
            method: Method::Post,
            path: "/worktree/parse-gitignore".into(),
            body: Some(json!({ "projectPath": path })),
            command_id: None,
        };
        if let Some(host) = &mut self.session.host {
            host.request(request, Fetch::Gitignore { project: p.id.clone(), why });
        }
    }

    /// `.gitignore`'s directories that exist: the first fill sets the list, Sync adds the new ones.
    pub(crate) fn gitignore_parsed(&mut self, project: &str, why: GitignoreRead, result: Result<Value, HttpError>) {
        if why == GitignoreRead::Sync {
            self.session.project_ui.syncing = false;
        }
        if self.session.project_ui.inited.as_deref() != Some(project) {
            return;
        }
        let found: Vec<String> = match result {
            Ok(Value::Array(dirs)) => dirs
                .iter()
                .filter(|d| d["exists"] == Value::Bool(true))
                .filter_map(|d| d["dirName"].as_str().map(str::to_owned))
                .collect(),
            Ok(_) => Vec::new(),
            Err(e) => {
                log::warn!("[project-settings] reading .gitignore failed: {e}");
                return;
            }
        };
        let ui = &mut self.session.project_ui;
        match why {
            GitignoreRead::AutoFill => {
                if !found.is_empty() {
                    ui.autofilled = Some(project.to_owned());
                    ui.dirs = found.iter().map(TextEdit::new).collect();
                    ui::overlay::text_menu::close_on("dir-path-");
                }
            }
            GitignoreRead::Sync => {
                let mut kept: Vec<String> = ui.dirs.iter().map(|d| d.text.clone()).filter(|d| !d.is_empty()).collect();
                let new: Vec<String> = found.into_iter().filter(|d| !kept.contains(d)).collect();
                if !new.is_empty() {
                    kept.extend(new);
                    ui.dirs = kept.iter().map(TextEdit::new).collect();
                    // Positional keys, as with the environment rows above.
                    ui::overlay::text_menu::close_on("dir-path-");
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "project_settings_tests.rs"]
mod tests;
