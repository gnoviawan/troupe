//! Terminal tabs: "New terminal" spawns a PTY for the visible project and attaches to it, the
//! focused terminal's keys go to its PTY, a measured pane resizes it, and closing the tab
//! kills it. Sessions (`model::terminal`) and their cells outlive project switches: a hidden
//! project's terminals stay attached and keep parsing, so switching back shows the same
//! process with everything it printed meanwhile.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use client::CallId;
use client::terminal::{Command, Output};
use model::terminal::reclaim::Cursor;
use model::terminal::{DEFAULT_SIZE, Spawned, Terminals};
use model::workspace::{Event as WorkspaceEvent, Tab};
use rune::{KeyEvent, Tx};
use serde_json::{Value, json};
use troupe_protocol::terminal::{SpawnedTerminal, TerminalKind, TerminalSpawnOptions, WebTerminalEventPayload, WebTerminalRequestType};
use ui::terminal::{Metrics, RowCache};

/// File paths in output open on Cmd/Ctrl+click.
#[path = "term_paths.rs"]
pub(crate) mod paths;

use crate::State;
use crate::term_host::{Cells, TermEvent, TermHost};

/// A terminal the app draws.
pub struct TermView {
    pub cells: Cells,
    pub cache: RefCell<RowCache>,
    /// Lines scrolled up into the scrollback.
    pub scrolled: usize,
    /// Where the buffer ended when `scrolled` was last right ([`TermView::hold_lines`]).
    end: (bool, usize, usize),
    /// The part of a line the wheel moved that has not scrolled a whole line yet.
    pub wheel: f32,
    pub selection: Option<crate::term_select::Held>,
    pub find: Option<crate::term_select::Find>,
    /// The link under the pointer, underlined.
    pub hover: Option<troupe_term::links::Link>,
    /// The pane's content size from the last layout, so a font change can refit.
    pub content: Option<(f32, f32)>,
    /// Screen reader mode when this view was created. A later change does not move it.
    pub screen_reader: bool,
}

impl TermView {
    pub(crate) fn new(cells: Cells) -> TermView {
        TermView { cells, cache: RefCell::default(), scrolled: 0, end: (false, 0, 0), wheel: 0.0, selection: None, find: None, hover: None, content: None, screen_reader: false }
    }

    /// Keeps the lines being read in place while output comes in below them: `scrolled` counts
    /// from the bottom, which moved (xterm.js holds its viewport the same way).
    pub(crate) fn hold_lines(&mut self) {
        let cells = self.cells.clone();
        if let Ok(term) = cells.lock() {
            self.hold_to(&term);
        }
    }

    /// [`Self::hold_lines`] for a buffer already locked, which then can't move under the caller.
    pub(crate) fn hold_to(&mut self, term: &troupe_term::Term) {
        let start = term.screen_start();
        let end = (term.alt_screen(), term.cols(), term.dropped() + start);
        let same = (end.0, end.1) == (self.end.0, self.end.1);
        if self.scrolled > 0 && same {
            self.scrolled += end.2.saturating_sub(self.end.2);
        }
        self.scrolled = self.scrolled.min(start);
        self.end = end;
    }
}

/// `terminalFontSize`, clamped to the stepper's 10–24 px.
fn terminal_font_size(settings: &model::settings::State) -> f32 {
    settings.get("terminalFontSize").as_f64().unwrap_or(14.0).clamp(10.0, 24.0) as f32
}

/// `terminalBufferSize` for a new terminal, clamped to the menu's 1,000–50,000 lines.
fn terminal_scrollback(settings: &model::settings::State) -> usize {
    settings.get("terminalBufferSize").as_f64().unwrap_or(10_000.0).clamp(1_000.0, 50_000.0) as usize
}

/// Which failure toast a spawn shows (`use-tab-openers.ts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpawnFailure {
    /// Launch Agent: the error, else "Failed to launch agent".
    Agent,
    /// A terminal profile, by its name: "Could not open <name>".
    Profile(String),
    /// New terminal: the error, else "Failed to create terminal".
    NewTerminal,
}

#[derive(Default)]
pub struct TerminalUi {
    pub host: Option<TermHost>,
    pub sessions: Terminals,
    pub views: BTreeMap<String, TermView>,
    /// The tab names (`Terminal <n>`), by terminal id.
    pub names: BTreeMap<String, String>,
    /// Per project, the terminal layout's list as last read or written (`terminals/<id>`).
    pub(crate) layouts: BTreeMap<String, Vec<Value>>,
    /// Per project, where saving its terminal layout stands.
    pub(crate) layout_sync: BTreeMap<String, crate::term_layout::LayoutSync>,
    /// Terminals opened so far, which numbers the next tab's name.
    opened: usize,
    next_call: CallId,
    /// The terminal tabs the visible project showed last frame, to tell a closed tab from a
    /// project switch.
    pub(crate) shown: Option<(String, BTreeSet<String>)>,
    metrics: Option<Metrics>,
    /// The terminal that took the last key or press: the Terminal Search shortcut's target.
    pub focused: Option<String>,
    /// What a find field edits when its terminal is gone mid-frame.
    pub spare_edit: rune::TextEdit,
    /// When the cursor's blink last restarted (input or output).
    pub blink_from: f64,
    /// The terminal whose context menu is open, and where it was asked for.
    pub menu: Option<(String, rune::PointerPress)>,
    /// The assist card, over the terminal it names.
    pub assist: Option<crate::term_menu::Assist>,
    /// "Close Terminal"'s "Don't ask again" box.
    pub close_remember: bool,
    /// The terminal whose Kill process waits for its confirm.
    pub killing: Option<String>,
    /// Assist runs asked for so far, which numbers the next one's request.
    pub(crate) assist_seq: u64,
    /// Restarts waiting for their new PTY: the spawn call and the terminal it replaces.
    pub restarts: BTreeMap<CallId, String>,
    /// The tab name a spawn's terminal takes, by the spawn call: a respawned restored tab's
    /// saved name, a profile's name or a launched agent's.
    pub restored_names: BTreeMap<CallId, String>,
    /// What a respawned restored tab printed before, by the spawn call and then by its new id:
    /// the host doesn't have it when the terminal is attached again.
    pub(crate) restored_text: BTreeMap<CallId, Vec<String>>,
    pub(crate) starts_with: BTreeMap<String, Vec<String>>,
    /// The failure toast a spawn shows in place of "Couldn't open a terminal", by the spawn
    /// call: Launch Agent's and a terminal profile's, as `use-tab-openers.ts` words them.
    pub spawn_failures: BTreeMap<CallId, SpawnFailure>,
    /// The kills of closed tabs that the host has not answered, by their call.
    pub closing: BTreeMap<CallId, crate::term_kill::Closing>,
    /// Terminals whose tab closed here and whose focus the next poll hands on.
    pub closed_focus: Vec<String>,
    /// A terminal that just opened in the active pane's active tab and takes keyboard focus at
    /// the next poll, as React's `ConnectedTerminal` focuses on mount.
    pub focus_new: Option<String>,
    /// Focus as the last close-free poll saw it: Rune's focus rescue runs in the close's own
    /// commit, so the next poll cannot tell its landing spot from a control the user chose.
    pub focus_before_close: Option<String>,
    pub history: crate::command_history::HistoryUi,
    /// The command editor's sessions, drafts and completions.
    pub editor: crate::command_editor::EditorUi,
    /// The view last drew the phone shell, which shows one pane.
    pub(crate) phone: std::cell::Cell<bool>,
    /// The phone key bar shows only its toggle and Paste.
    pub keys_hidden: bool,
    /// Whether the focused cursor showed in the last frame, to redraw when it blinks.
    pub blink_shown: Option<bool>,
    /// The last pointer report, by terminal: a move to the same cell is not sent again.
    pub last_mouse: Option<(String, troupe_term::mouse::MouseEvent)>,
    /// Write calls on the wire with the terminal each wrote to, to tell their replies from the
    /// other requests' and to know whose episode a reply belongs to.
    pub(crate) writes: BTreeMap<CallId, String>,
    /// The error code each terminal's last write-failure toast was for, by terminal id
    /// (`lastWriteFailureToastRef` lives per `ConnectedTerminal`): one
    /// toast per outage episode, so a held key does not stack them.
    pub(crate) write_failure: BTreeMap<String, String>,
    /// Every command sent, for the tests (a test state has no terminal link).
    #[cfg(test)]
    pub(crate) sent: Vec<Command>,
}

impl TerminalUi {
    /// The cell box, measured once the fonts are loaded.
    pub fn metrics(&self) -> Metrics {
        self.metrics.unwrap_or_else(|| Metrics::new(ui::terminal::FONT_SIZE, ui::terminal::LINE_HEIGHT))
    }

    fn call(&mut self) -> CallId {
        self.next_call += 1;
        self.next_call
    }

    pub(crate) fn send(&mut self, command: Command) {
        #[cfg(test)]
        self.sent.push(command.clone());
        match &mut self.host {
            Some(host) => host.send(command),
            None => log::warn!("[term] no terminal link; {command:?} dropped"),
        }
    }

    /// A command editor session call: never ledgered, as the web transport sends them.
    pub(crate) fn session_request(&mut self, kind: WebTerminalRequestType, payload: Value) -> CallId {
        self.request(kind, payload, false)
    }

    /// A ledgered call: the host requires a `commandId` on it (a spawn), so a reconnect resends it.
    pub(crate) fn ledgered_request(&mut self, kind: WebTerminalRequestType, payload: Value) -> CallId {
        self.request(kind, payload, true)
    }

    pub(crate) fn request(&mut self, kind: WebTerminalRequestType, payload: Value, ledgered: bool) -> CallId {
        let call = self.call();
        self.send(Command::Call { call, kind, payload, ledgered });
        call
    }
}

impl State {
    /// The `+` menu's "New terminal" and the `worktreeOpenTerminal` key
    /// (`handleCreateTerminalInPane`): a login shell in the active working copy (the active
    /// tab's worktree, else the switcher pick, else the project folder).
    pub(crate) fn new_terminal(&mut self, pane: Option<String>) {
        self.open_terminal(pane, None);
    }

    /// A new terminal in the active working copy. `shell` is a detected shell
    /// path; `None` lets the host resolve the saved default.
    pub(crate) fn open_terminal(&mut self, pane: Option<String>, shell: Option<String>) {
        self.show_workspace();
        // No working copy path: the spawn's own default folder, as `getDefaultCwdForProject`.
        let Ok(cwd) = self.working_copy_cwd("Opening a terminal") else { return };
        self.leave_quick_view("new-terminal");
        if let Some(call) = self.spawn_terminal_with(pane, cwd, shell) {
            self.session.terms.spawn_failures.insert(call, SpawnFailure::NewTerminal);
        }
    }

    /// Asks the host for a shell in the visible project's folder; the spawn's call, when a
    /// project is shown.
    pub(crate) fn spawn_terminal(&mut self, pane: Option<String>) -> Option<CallId> {
        self.spawn_terminal_in(pane, None)
    }

    /// [`Self::spawn_terminal`] in `cwd` instead of the project's folder (the explorer's Open in
    /// Terminal).
    pub(crate) fn spawn_terminal_in(&mut self, pane: Option<String>, cwd: Option<String>) -> Option<CallId> {
        self.spawn_terminal_with(pane, cwd, None)
    }

    /// [`Self::spawn_terminal_in`] with a shell (a snapshot's restore). An empty shell follows
    /// the project shell, then the app default (`shellName || project.defaultShell || settings.defaultShell`).
    pub(crate) fn spawn_terminal_with(&mut self, pane: Option<String>, cwd: Option<String>, shell: Option<String>) -> Option<CallId> {
        let options = TerminalSpawnOptions { shell, cwd, kind: Some(TerminalKind::Shell), ..TerminalSpawnOptions::default() };
        self.spawn_terminal_options(pane, options)
    }

    /// Spawns `options` (a profile's program, args and env, or an agent's) for the visible
    /// project in its folder unless `options` names one, at the default size.
    pub(crate) fn spawn_terminal_options(&mut self, pane: Option<String>, options: TerminalSpawnOptions) -> Option<CallId> {
        let Some(project) = self.active_project().cloned() else {
            log::warn!("[term] new terminal with no project shown");
            return None;
        };
        let shell = self.terminal_shell(options.shell.clone());
        let shell_name = shell.as_deref().unwrap_or("system default").to_owned();
        let (cols, rows) = DEFAULT_SIZE;
        let env = options.env.clone().or_else(|| {
            let env = crate::palette_launch::project_env(self, &project);
            (!env.is_empty()).then_some(env)
        });
        let options = TerminalSpawnOptions {
            shell,
            cwd: options.cwd.clone().or_else(|| project.path.clone()),
            cols: Some(cols),
            rows: Some(rows),
            project_id: Some(project.id.clone()),
            env,
            ..options
        };
        let payload = serde_json::to_value(options).unwrap_or(Value::Null);
        let call = self.session.terms.request(WebTerminalRequestType::Spawn, payload, true);
        self.session.terms.sessions.spawn(call, &project.id, pane);
        log::info!("[term] spawning a terminal for {} (call {call}, shell {shell_name})", project.id);
        Some(call)
    }

    /// An explicit shell, else the project's shell, else the app default. Empty stores the host's
    /// system shell.
    fn terminal_shell(&self, explicit: Option<String>) -> Option<String> {
        if let Some(shell) = explicit.filter(|shell| !shell.is_empty()) {
            return Some(shell);
        }
        if let Some(shell) = self.active_project().and_then(|project| project.client.default_shell.clone()).filter(|shell| !shell.is_empty()) {
            return Some(shell);
        }
        let app = self.settings.str("defaultShell");
        if app.is_empty() { None } else { Some(app.to_owned()) }
    }

    /// Carries out what the terminal link said; true when the view must redraw.
    pub(crate) fn pump_terminals(&mut self, now: f64) -> bool {
        let font_changed = self.sync_terminal_font();
        let Some(host) = &mut self.session.terms.host else { return font_changed | self.refresh_terminal_finds(&[], now) };
        let events = host.drain(now);
        let mut changed = false;
        let mut redrawn = Vec::new();
        for event in events {
            changed = true;
            match event {
                TermEvent::Changed(id) => {
                    if self.session.terms.focused.as_ref() == Some(&id) {
                        self.session.terms.blink_from = now;
                    }
                    if let Some(view) = self.session.terms.views.get_mut(&id) {
                        view.hold_lines();
                    }
                    self.command_editor_screen(&id);
                    self.notify_terminal_output(&id, now);
                    self.rail_terminal_output(&id, now);
                    self.github_sign_in_output(&id);
                    redrawn.push(id)
                }
                TermEvent::Attached(id, state) => self.terminal_state(&id, state),
                TermEvent::Link(output) => self.terminal_output(output),
            }
        }
        font_changed | changed | self.reap_closed_tabs() | self.refresh_terminal_finds(&redrawn, now)
    }

    /// Applies `terminalFontSize` to the live terminals and refits panes already measured.
    fn sync_terminal_font(&mut self) -> bool {
        let size = terminal_font_size(&self.settings);
        if self.session.terms.metrics.is_some_and(|metrics| (metrics.style.size - size).abs() < 0.01) {
            return false;
        }
        let had = self.session.terms.metrics.is_some();
        self.session.terms.metrics = Some(Metrics::new(size, ui::terminal::LINE_HEIGHT));
        self.session.terms.editor.metrics = Default::default();
        if had {
            log::info!("[term] font size is {size} px");
        }
        let measured: Vec<(String, f32, f32)> = self.session.terms.views.iter().filter_map(|(id, view)| view.content.map(|(w, h)| (id.clone(), w, h))).collect();
        for (id, width, height) in measured {
            self.terminal_fit(&id, width, height);
        }
        true
    }

    pub(crate) fn terminal_output(&mut self, output: Output) {
        if let Output::Reply { call, result } = &output
            && self.command_editor_reply(*call, result)
        {
            return;
        }
        if let Output::Event(event) = &output
            && self.command_editor_event(event)
        {
            return;
        }
        if let Output::Reply { call, result } = &output
            && let Some(id) = self.session.terms.writes.remove(call)
        {
            self.terminal_write_replied(&id, result);
            return;
        }
        if matches!(output, Output::Status(client::link::Status::Live)) {
            // Channel recovery starts a new episode: the next failure toasts again.
            self.session.terms.write_failure.clear();
            self.session.terms.sessions.linked();
        }
        match output {
            Output::Reply { call, result } if self.session.terms.sessions.spawning.contains_key(&call) => match result {
                Ok(data) => match serde_json::from_value::<SpawnedTerminal>(data) {
                    Ok(spawned) => self.terminal_spawned(call, spawned),
                    Err(e) => {
                        self.session.terms.sessions.spawn_failed(call);
                        self.session.terms.restarts.remove(&call);
                        self.session.terms.restored_names.remove(&call);
                        self.session.terms.restored_text.remove(&call);
                        self.session.terms.spawn_failures.remove(&call);
                        log::error!("[term] unreadable spawn reply: {e}");
                    }
                },
                Err(e) => {
                    self.session.terms.sessions.spawn_failed(call);
                    self.session.terms.restarts.remove(&call);
                    self.session.terms.restored_names.remove(&call);
                    self.session.terms.restored_text.remove(&call);
                    log::error!("[term] spawn failed: {} {}", e.code, e.message);
                    match self.session.terms.spawn_failures.remove(&call) {
                        _ if self.github_sign_in_spawn_failed(call) => {}
                        // `toast.error(result.error || 'Failed to launch agent')`: the error is the title.
                        Some(SpawnFailure::Agent) => {
                            let title = if e.message.is_empty() { "Failed to launch agent" } else { e.message.as_str() };
                            self.toast_error(title, "");
                        }
                        Some(SpawnFailure::Profile(name)) => self.toast_error(&format!("Could not open {name}"), &e.message),
                        // `toast.error(result.error || 'Failed to create terminal')`.
                        Some(SpawnFailure::NewTerminal) => {
                            let title = if e.message.is_empty() { "Failed to create terminal" } else { e.message.as_str() };
                            self.toast_error(title, "");
                        }
                        None => self.toast_error("Couldn't open a terminal", &e.message),
                    }
                }
            },
            Output::Reply { call, result } if self.session.terms.sessions.restoring.contains_key(&call) => self.terminal_restored(call, result),
            Output::Reply { call, result } if self.session.terms.sessions.reclaiming(call).is_some() => self.terminal_reclaimed(call, result),
            Output::Reply { call, result } if self.session.terms.closing.contains_key(&call) => self.terminal_close_answered(call, result),
            Output::Reply { result: Err(e), .. } => log::warn!("[term] request failed: {} {}", e.code, e.message),
            Output::Status(status) => self.session.connection.note_terminal(&status, self.now),
            Output::Reply { .. } | Output::Data { .. } | Output::Replay { .. } => {}
            Output::Attached(attached) => {
                log::info!("[term] attached {} (pid {})", attached.id, attached.pid);
                self.session.terms.sessions.attached(&attached.id);
            }
            Output::Lost { terminal_id, log_epoch, last_seq, error } => self.terminal_lost(&terminal_id, Cursor { log_epoch, last_seq }, &error),
            Output::Event(event) => match event {
                WebTerminalEventPayload::Exit { terminal_id, exit_code, .. } => {
                    log::info!("[term] {terminal_id} exited ({exit_code:?})");
                    self.notify_terminal_exit(&terminal_id, exit_code);
                    self.session.terms.sessions.exited(&terminal_id, exit_code);
                }
                WebTerminalEventPayload::CwdChanged { terminal_id, cwd } => self.session.terms.sessions.cwd_changed(&terminal_id, &cwd),
                WebTerminalEventPayload::ExitCodeChanged { terminal_id, exit_code } => {
                    self.session.terms.sessions.exit_code_changed(&terminal_id, exit_code);
                }
                _ => {}
            },
        }
    }

    fn terminal_spawned(&mut self, call: CallId, s: SpawnedTerminal) {
        let restarted = self.session.terms.restarts.remove(&call);
        let restored_name = self.session.terms.restored_names.remove(&call);
        let restored_text = self.session.terms.restored_text.remove(&call);
        self.session.terms.spawn_failures.remove(&call);
        let spawned = Spawned { id: s.id.clone(), shell: s.shell, cwd: s.cwd, pid: s.pid, cols: s.cols, rows: s.rows, claim: s.claim.clone() };
        let Some((session, pane)) = self.session.terms.sessions.spawned(call, spawned) else { return };
        let (project, cols, rows) = (session.project_id.clone(), session.cols, session.rows);
        log::info!("[term] spawned {} (pid {}) for {project}", s.id, session.pid);
        self.login_terminal_spawn_replied(call, &s.id);
        let switched = self.session.workspace.project() != Some(project.as_str());
        let orphaned = restarted.as_deref().is_some_and(|old| !self.shows_terminal(old));
        if switched || orphaned {
            // The project closed or switched, or the restarted tab closed, before the PTY
            // started: release it, as React does when the pane it was asked for is gone.
            log::info!("[term] released {}: nothing shows it", s.id);
            // A restored tab's replacement released by a switch: its old id is asked about
            // again when its project is shown and settled, so it still gets one fresh shell.
            if let Some(old) = &restarted
                && switched
            {
                self.session.terms.sessions.retry_restore(old);
            }
            self.session.terms.sessions.close(&s.id);
            self.session.terms.request(WebTerminalRequestType::Kill, json!({ "terminalId": s.id }), true);
            return;
        }
        if let Some(lines) = restored_text {
            log::info!("[term] {} shows {} lines of the terminal it replaces", s.id, lines.len());
            self.session.terms.starts_with.insert(s.id.clone(), lines);
        }
        self.terminal_attach(&s.id, &s.claim, cols, rows);
        self.snapshot_terminal_named(call, &s.id);
        match restarted {
            Some(old) => self.terminal_restarted(&old, &s.id),
            None => {
                self.github_sign_in_spawned(call, &s.id);
                self.session.workspace.step(WorkspaceEvent::AddTerminalTab(s.id.clone(), pane));
            }
        }
        if self.shown_active_terminal().as_deref() == Some(s.id.as_str()) {
            self.session.terms.focus_new = Some(s.id.clone());
        }
        if let Some(name) = restored_name {
            self.session.terms.names.insert(s.id, name);
        }
    }

    /// The active pane's active tab, when it is a terminal this client shows.
    pub(crate) fn shown_active_terminal(&self) -> Option<String> {
        let active = &self.session.workspace.tree().active_pane_id;
        model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .find(|leaf| &leaf.id == active)
            .and_then(|leaf| leaf.tabs.iter().find(|tab| leaf.active_tab_id.as_deref() == Some(tab.id())))
            .and_then(|tab| match tab {
                Tab::Terminal { terminal_id, .. } if self.session.terms.views.contains_key(terminal_id) => Some(terminal_id.clone()),
                _ => None,
            })
    }

    /// A terminal that just opened takes the keys at once (`ConnectedTerminal`'s
    /// `autoFocus && isActivePane && isVisible`), unless another tab took its place first.
    pub(crate) fn focus_new_terminal(&mut self, tx: &mut Tx) {
        let Some(id) = self.session.terms.focus_new.take() else { return };
        if self.shown_active_terminal().as_deref() != Some(id.as_str()) {
            log::info!("[term] {id} opened but is no longer the active tab; focus stays");
            return;
        }
        log::info!("[term] {id} opened; it takes keyboard focus");
        self.session.terms.focused = Some(id.clone());
        tx.focus_when_shown(format!("terminal-surface-{id}"), false);
    }

    /// An SSH session's shell: its cells, attached with its claim from the start
    /// (`attachSSHTerminal`), under the tab name `SSH: <host>`.
    pub(crate) fn attach_ssh_terminal(&mut self, id: &str, claim: &str, name: String) {
        self.terminal_attach(id, claim, model::ssh::INITIAL_COLS, model::ssh::INITIAL_ROWS);
        self.session.terms.names.insert(id.to_owned(), name);
    }

    /// Drops an SSH shell's view and kills its terminal on the host (`releaseTerminal`).
    pub(crate) fn release_ssh_terminal(&mut self, id: &str) {
        self.session.terms.views.remove(id);
        self.session.terms.names.remove(id);
        if let Some(host) = &mut self.session.terms.host {
            host.forget(id);
        }
        self.session.terms.request(WebTerminalRequestType::Kill, json!({ "terminalId": id }), true);
    }

    /// Opens the cells of a session this client now holds and attaches from the start, so the
    /// host replays what the PTY printed.
    pub(crate) fn terminal_attach(&mut self, id: &str, claim: &str, cols: u16, rows: u16) {
        let scrollback = terminal_scrollback(&self.settings);
        let screen_reader = self.settings.bool("terminalScreenReaderMode");
        let history = self.session.terms.starts_with.get(id).cloned().unwrap_or_default();
        let cells = {
            let Some(host) = &mut self.session.terms.host else { return };
            host.open(id, cols, rows, scrollback, history)
        };
        self.session.terms.views.insert(id.to_owned(), self.terminal_view(cells));
        log::info!("[term] {id} attached with {scrollback} lines of scrollback; screen reader {}", if screen_reader { "on" } else { "off" });
        self.session.terms.opened += 1;
        self.session.terms.names.insert(id.to_owned(), format!("Terminal {}", self.session.terms.opened));
        self.session.terms.send(Command::Attach { terminal_id: id.to_owned(), claim: claim.to_owned(), log_epoch: None, last_seq: 0 });
    }

    /// A view for cells this client just opened. Screen reader mode is the setting now.
    fn terminal_view(&self, cells: Cells) -> TermView {
        let mut view = TermView::new(cells);
        view.screen_reader = self.settings.bool("terminalScreenReaderMode");
        view
    }

    /// The `list_preserved` reply for a restored tab: re-attach its PTY when the host still
    /// runs it, as React's restore does.
    fn terminal_restored(&mut self, call: CallId, result: Result<Value, client::terminal::TermError>) {
        let (restore_project, terminal_id) =
            self.session.terms.sessions.restoring.get(&call).map(|r| (r.project_id.clone(), r.terminal_id.clone())).unwrap_or_default();
        let found = match result {
            Ok(data) => preserved_entry(&data, &terminal_id),
            Err(e) => {
                log::warn!("[term] list_preserved for a restored tab failed: {} {}", e.code, e.message);
                None
            }
        };
        let Some(session) = self.session.terms.sessions.restored(call, found) else {
            log::info!("[term] restored tab {terminal_id} has no preserved PTY to attach");
            self.respawn_restored_terminal(&restore_project, &terminal_id);
            return;
        };
        let (id, claim, cols, rows, pid) = (session.id.clone(), session.claim.clone(), session.cols, session.rows, session.pid);
        let project = session.project_id.clone();
        log::info!("[term] re-attaching restored terminal {id} (pid {pid})");
        self.terminal_attach(&id, &claim, cols, rows);
        // The name it had before the restart (`PersistedTerminal.name`), from its own
        // project's layout: the reply can land after a project switch.
        let saved = self.session.terms.layouts.get(&project).and_then(|l| model::persistence::terminal_layout::saved_name(l, &id));
        if let Some(name) = saved {
            self.session.terms.names.insert(id, name);
        }
    }

    /// A restored tab whose PTY the host no longer runs (the app quit and took its own server
    /// with it): a fresh shell in the same tab, in the folder and shell the saved layout holds
    /// and under the saved name, as React's `restoreFromLayout` re-spawns it.
    fn respawn_restored_terminal(&mut self, project: &str, id: &str) {
        // A project switch still loading: the spawn would go to the newly active project while the
        // workspace still shows this one, and the new PTY would be released on arrival.
        if self.session.terms.restarts.values().any(|old| old == id) {
            return;
        }
        if self.active_project().map(|p| p.id.as_str()) != Some(project) || self.session.workspace.project() != Some(project) {
            // Asked again once its project is shown and settled.
            log::info!("[term] restored tab not respawned yet: its project is not the one shown");
            self.session.terms.sessions.retry_restore(id);
            return;
        }
        let Some(pane) = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .find(|leaf| leaf.tabs.iter().any(|tab| matches!(tab, Tab::Terminal { terminal_id, .. } if terminal_id == id)))
            .map(|leaf| leaf.id.clone())
        else {
            return;
        };
        let saved = self.session.terms.layouts.get(project);
        let cwd = saved.and_then(|l| model::persistence::terminal_layout::saved_cwd(l, id));
        let shell = saved.and_then(|l| model::persistence::terminal_layout::saved_shell(l, id));
        let name = saved.and_then(|l| model::persistence::terminal_layout::saved_name(l, id));
        let text = self.saved_terminal_text(project, id);
        log::info!("[term] respawning restored tab {id}");
        if let Some(call) = self.spawn_terminal_with(Some(pane), cwd, shell) {
            self.session.terms.restarts.insert(call, id.to_owned());
            if !text.is_empty() {
                self.session.terms.restored_text.insert(call, text);
            }
            if let Some(name) = name {
                self.session.terms.restored_names.insert(call, name);
            }
        }
    }

    /// Keyboard focus after a terminal tab closed (`handleClosePane` in React, where the
    /// remaining pane's terminal takes focus): the active pane's active terminal, unless focus
    /// already sits somewhere the close did not remove.
    pub(crate) fn refocus_after_close(&mut self, tx: &mut Tx) {
        self.focus_new_terminal(tx);
        if self.session.terms.closed_focus.is_empty() {
            self.session.terms.focus_before_close = tx.focused().map(str::to_owned);
            return;
        }
        let closed = std::mem::take(&mut self.session.terms.closed_focus);
        // Rune rescues focus in the close's own commit, before this poll can run. The key it
        // rescued to is not a place the user chose: keep focus only where it already was before
        // the close, and never on the closed terminal's own departing controls.
        let before = self.session.terms.focus_before_close.as_deref();
        let kept = tx.focused().is_some_and(|key| {
            before == Some(key) && !closed.iter().any(|id| key.contains(id.as_str()))
        });
        if kept {
            return;
        }
        if let Some(id) = self.shown_active_terminal() {
            self.session.terms.focused = Some(id.clone());
            tx.focus_when_shown(format!("terminal-surface-{id}"), false);
        }
    }

    /// A tab's inline Rename committed (`renameTerminal`): the layout autosave carries it.
    pub(crate) fn rename_terminal(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        log::info!("[term] renamed a terminal from its tab");
        self.session.terms.names.insert(id.to_owned(), name.to_owned());
    }

    /// A tab menu's Kill Process: kill the PTY and leave the tab open to show its exit state.
    pub(crate) fn kill_terminal_process(&mut self, id: &str) {
        log::info!("[term] killing a terminal process from its tab menu");
        self.session.terms.request(WebTerminalRequestType::Kill, json!({ "terminalId": id }), true);
    }

    /// A key while terminal `id` has focus: true when the terminal took it.
    pub(crate) fn terminal_key(&mut self, id: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.session.terms.editor.lines.contains_key(id) {
            // The editor owns input at a trusted prompt; the screen hands keys and focus to it.
            tx.focus(crate::command_editor::field_key(id), false);
            return self.command_editor_key(id, key, tx);
        }
        self.session.terms.focused = Some(id.to_owned());
        self.session.terms.sessions.used(id);
        self.session.terms.blink_from = self.now;
        if let Some(chord) = crate::keys::chord(key, self.shortcuts.platform)
            && model::shortcuts::find_match(&self.shortcuts, &chord).is_some()
        {
            return false;
        }
        if self.terminal_clipboard_key(id, key, tx) {
            return true;
        }
        let Some(view) = self.session.terms.views.get_mut(id) else { return false };
        let app_cursor = view.cells.lock().map(|t| t.modes().application_cursor_keys).unwrap_or(false);
        if key.mods.shift && matches!(key.key, rune::Key::PageUp | rune::Key::PageDown) {
            view.hold_lines();
            let (rows, history) = view.cells.lock().map(|t| (t.rows(), t.screen_start())).unwrap_or((0, 0));
            let page = rows.saturating_sub(1).max(1);
            view.scrolled = if matches!(key.key, rune::Key::PageUp) {
                (view.scrolled + page).min(history)
            } else {
                view.scrolled.saturating_sub(page)
            };
            return true;
        }
        let Some(bytes) = ui::terminal::keys::encode(key, app_cursor) else { return false };
        view.scrolled = 0;
        view.selection = None;
        self.terminal_write(id, &String::from_utf8_lossy(&bytes));
        true
    }

    /// The wheel over terminal `id` moved its content `dy` points down: the program takes it
    /// when it reports the pointer or shows the alternate screen, else the scrollback scrolls.
    pub(crate) fn terminal_wheel(&mut self, id: &str, e: &rune::WheelEvent) -> bool {
        let cell_h = self.session.terms.metrics().cell_h;
        let Some(view) = self.session.terms.views.get_mut(id) else { return false };
        view.wheel += e.dy / cell_h;
        let lines = view.wheel.trunc();
        view.wheel -= lines;
        if self.terminal_wheel_input(id, lines as i32, e) {
            return true;
        }
        let Some(view) = self.session.terms.views.get_mut(id) else { return false };
        view.hold_lines();
        let history = view.cells.lock().map(|t| t.screen_start()).unwrap_or(0);
        view.scrolled = (view.scrolled as f32 + lines).clamp(0.0, history as f32) as usize;
        true
    }

    /// Input for terminal `id`'s PTY, unless the command editor holds it (`canTerminalWriteToPty`):
    /// nothing while the editor is mounted, only Ctrl+C while a submit is on the wire.
    pub(crate) fn terminal_write(&mut self, id: &str, data: &str) {
        let session = self.session.terms.editor.sessions.read(id);
        if !model::terminal::store::can_write_to_pty(session.mode, session.phase, data) {
            log::info!("[term] input to {id} held: the command editor owns it ({:?})", session.mode);
            return;
        }
        self.terminal_write_raw(id, data);
    }

    /// Input for terminal `id`'s PTY past the command editor's guard (its own `^D`).
    pub(crate) fn terminal_write_raw(&mut self, id: &str, data: &str) {
        let live = self.session.terms.sessions.get(id).is_some_and(|s| s.status == model::terminal::Status::Live);
        if live {
            let call = self.session.terms.request(WebTerminalRequestType::Write, json!({ "terminalId": id, "data": data }), true);
            self.session.terms.writes.insert(call, id.to_owned());
        }
    }

    /// A write's reply (`reportWriteFailure`, `ConnectedTerminal.tsx:329-340`): a failure raises
    /// an error toast carrying the host's message, once per error code until a write is
    /// delivered or the channel recovers. The reply only comes once the host took the frame,
    /// so a buffered offline write never ends an episode early (`:409-413`, `:610-613`).
    fn terminal_write_replied(&mut self, id: &str, result: &Result<Value, client::terminal::TermError>) {
        let Err(e) = result else {
            self.session.terms.write_failure.remove(id);
            return;
        };
        let key = if e.code.is_empty() { "UNKNOWN_ERROR" } else { e.code.as_str() };
        if self.session.terms.write_failure.get(id).map(String::as_str) != Some(key) {
            self.session.terms.write_failure.insert(id.to_owned(), key.to_owned());
            self.toast_error(&e.message, "");
            // Metadata only: the code, never the input.
            log::warn!("[term] write failed ({key}); user notified, dedup episode started");
        }
    }

    /// The pane holding terminal `id` was laid out at `width` x `height` points of content.
    pub(crate) fn terminal_measured(&mut self, id: &str, width: f32, height: f32, _tx: &mut Tx) {
        if let Some(view) = self.session.terms.views.get_mut(id) {
            view.content = Some((width, height));
        }
        self.terminal_fit(id, width, height);
    }

    fn terminal_fit(&mut self, id: &str, width: f32, height: f32) {
        // A pane dragged or squeezed this small shows nothing useful, and a program that redraws
        // for one row does not get its screen back.
        if width.round() < MIN_FIT || height.round() < MIN_FIT {
            return;
        }
        let (cols, rows) = self.session.terms.metrics().fit(width, height);
        if !self.session.terms.sessions.resize(id, cols, rows) {
            return;
        }
        if let Some(view) = self.session.terms.views.get_mut(id) {
            if let Ok(mut term) = view.cells.lock() {
                term.resize(cols, rows);
            }
            // The lines wrap at other places now, so what points into them is out of date.
            view.selection = None;
            view.hover = None;
            if let Some(find) = &mut view.find {
                find.set_stale();
            }
        }
        log::info!("[term] resize {id} to {cols}x{rows}");
        self.session.terms.request(WebTerminalRequestType::Resize, json!({ "terminalId": id, "cols": cols, "rows": rows }), false);
    }
}

/// `MIN_FIT_WIDTH` and `MIN_FIT_HEIGHT` of `use-terminal-resize-v2.ts`.
const MIN_FIT: f32 = 40.0;

/// The `list_preserved` entry for `terminal_id` with a claim, if the reply holds one.
pub(crate) fn preserved_entry(data: &Value, terminal_id: &str) -> Option<Spawned> {
    let entry = data.get("terminals")?.as_array()?.iter().find(|e| e.get("id").and_then(Value::as_str) == Some(terminal_id))?;
    let text = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    let number = |key: &str| entry.get(key).and_then(Value::as_u64);
    Some(Spawned {
        id: terminal_id.to_owned(),
        shell: text("shell").unwrap_or_default(),
        cwd: text("cwd").unwrap_or_default(),
        pid: number("pid").and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        cols: number("cols").and_then(|n| u16::try_from(n).ok()).unwrap_or(DEFAULT_SIZE.0),
        rows: number("rows").and_then(|n| u16::try_from(n).ok()).unwrap_or(DEFAULT_SIZE.1),
        claim: text("claim")?,
    })
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "terminal_focus_tests.rs"]
mod focus_tests;
