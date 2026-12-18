//! A chat's Changes segment (`ChatStatusChips`' Changes, `useChatChangedFiles`,
//! `useChangesSeen`) and its transcript selection (`SelectionContextLayer`), wired to the app:
//! the chat's folder is read again when its agent's tool calls change or its turn ends, the
//! panel's Discard all runs on the git driver, and a selection in the messages becomes a
//! context pill in the chat's composer.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use model::acp::changed_files::{self, ChatChangedFiles, GitState, Source};
use model::acp::types::SessionStatus;
use model::git::Event;
use model::workspace::{Tab, normalize_path};
use ui::chat::changes::Phase;
use ui::composer::{Context, Pill};

use crate::State;
use crate::composer::Host;

/// `GIT_CHANGES_REFRESH_DEBOUNCE_MS`, in seconds.
const REFRESH_DEBOUNCE: f64 = 0.5;

/// Focused keys inside a transcript that a selection shortcut may come from: its rows' toggles
/// and cards, and the "Add to context" button.
const TRANSCRIPT_KEYS: [&str; 5] = ["activity-toggle-", "run-", "chat-selection-add", "chat-selection-save-note", "md-"];

/// What made a chat's last git read, and when the next one is due.
#[derive(Clone, Debug, PartialEq)]
struct Refresh {
    cwd: String,
    trigger: (usize, usize, bool),
    due: Option<f64>,
}

/// What a cached [`ChangesView`] was built from: the folder, the tool calls (how many, how
/// many settled) and the git store's status revision. A streaming reply changes none of them.
type CacheKey = (String, usize, usize, u64);

/// The Changes panels' state.
#[derive(Default)]
pub struct ChatChanges {
    /// The chat whose Changes panel is open.
    pub open: Option<String>,
    /// "Discard all" by chat: a discard that settles after the panel moved on lands on its own.
    pub phases: BTreeMap<String, Phase>,
    /// The last discard's error, by chat.
    pub errors: BTreeMap<String, String>,
    /// The files each chat showed when its changes were last looked at (`changesFingerprint`).
    pub seen: crate::chat_changes_seen::Seen,
    refreshed: BTreeMap<String, Refresh>,
    /// The chats holding a diff-stat watch, with the folder each watches.
    watched: BTreeMap<String, String>,
    /// Each chat's last built view.
    cache: RefCell<BTreeMap<String, (CacheKey, Rc<ChangesView>)>>,
    /// The visible chat's first Git read, and when it began: its skeleton waits
    /// [`SKELETON_DELAY`] (`useDelayedFlag(firstRead, SKELETON_DELAY_MS)`).
    first_read_since: BTreeMap<String, f64>,
}

/// `SKELETON_DELAY_MS`: a first Git read must take this long before the skeleton shows.
pub(crate) const SKELETON_DELAY: f64 = 0.4;

impl ChatChanges {
    /// "Discard all" in `session`'s panel.
    #[must_use]
    pub fn phase(&self, session: &str) -> Phase {
        self.phases.get(session).copied().unwrap_or_default()
    }
}

/// A transcript selection that can become a context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub session: String,
    pub context: Context,
    pub source: Option<ui::chat::SelectionSource>,
    pub dragging: bool,
    /// The text selection cleared while the pointer was on "Add to context": a press on the
    /// button clears it before its release lands.
    pub cleared: bool,
}

#[derive(Default)]
pub struct ChatSelection {
    pub held: Option<Held>,
    /// Where the button last stood, for the press that cleared the selection.
    pub anchor: Cell<Option<(f32, f32)>>,
    pub hover: bool,
    /// The chat whose transcript the last frame laid out under the held selection.
    pub laid_out: RefCell<Option<String>>,
    /// The last frame laid out the phone shell, which has no Notes panel to open.
    pub phone: Cell<bool>,
    /// The message the phone actions sheet is open on.
    pub sheet: Option<ui::chat::MessageSheet>,
    /// The sheet Copy row's tick and the close it leads to (`SHEET_COPY_TICK_MS`).
    pub sheet_copy: Option<crate::chat_select::SheetCopy>,
    /// Where the visible chat's Notes list and cards were last laid out, for a drop.
    pub note_zone: RefCell<Option<crate::chat_select::NoteZone>>,
    /// The Save to Notes chip being dragged toward the Notes panel.
    pub note_drag: Option<crate::chat_select::NoteDrag>,
}

impl ChatSelection {
    /// Lets the selection go, and the button with it.
    pub fn drop_held(&mut self) {
        self.held = None;
        self.anchor.set(None);
        self.laid_out.replace(None);
    }
}

/// What a chat's Changes segment draws from.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangesView {
    pub cwd: String,
    pub changes: ChatChangedFiles,
    pub first_read: bool,
    pub status_error: Option<String>,
}

fn settled(tools: &[model::acp::types::Object]) -> usize {
    tools
        .iter()
        .filter(|t| matches!(t.get("status").and_then(serde_json::Value::as_str), Some("completed" | "failed")))
        .count()
}

/// Whether a key with `focused` may add a selection of `session`: nothing focused, its
/// transcript, or its own composer.
pub(crate) fn selection_focus_ok(focused: Option<&str>, session: &str) -> bool {
    let Some(key) = focused else { return true };
    let field = format!("{}-field", Host::Chat(session.to_owned()).key());
    key == field
        || key == format!("chat-scroll-{session}")
        || key == format!("chat-latest-{session}")
        || (key.starts_with("tool-") && !key.starts_with("tool-strip-"))
        || TRANSCRIPT_KEYS.iter().any(|prefix| key.starts_with(prefix))
}

impl State {
    /// A chat's own folder; None for a quick chat (no Git view, no Changes).
    pub(crate) fn chat_cwd(&self, session: &str) -> Option<String> {
        self.file_link_roots(Some(session)).0
    }

    /// The files the chat changed, from its tool calls and the git store, rebuilt only when
    /// the tool calls or the git store's entries change.
    pub(crate) fn chat_changes(&self, session: &str) -> Option<Rc<ChangesView>> {
        let cwd = self.chat_cwd(session)?;
        let tools = self.session.chat.acp.tool_calls.get(session).map_or(&[][..], Vec::as_slice);
        let cache = &self.session.git.cache;
        let key: CacheKey = (cwd.clone(), tools.len(), settled(tools), cache.status_revision());
        if let Some((built, view)) = self.session.chat.changes.cache.borrow().get(session)
            && *built == key
        {
            return Some(view.clone());
        }
        let errors = cache.errors(&cwd);
        let statuses = cache.statuses.get(&normalize_path(&cwd)).map(Vec::as_slice);
        let git = changed_files::git_state(&cwd, statuses, errors.status.is_some(), cache.diff_stat(&cwd), errors.diff_stat.is_some());
        let first_read = git == GitState::Loading;
        let changes = changed_files::chat_changed_files_in(&cwd, tools, git);
        let status_error = errors.status.filter(|_| changes.source == Source::Git);
        let view = Rc::new(ChangesView { cwd, changes, first_read, status_error });
        self.session.chat.changes.cache.borrow_mut().insert(session.to_owned(), (key, view.clone()));
        Some(view)
    }

    /// Whether `session`'s first Git read has run [`SKELETON_DELAY`], so its skeleton shows.
    pub(crate) fn changes_skeleton_shown(&self, session: &str) -> bool {
        self.session.chat.changes.first_read_since.get(session).is_some_and(|since| self.now >= since + SKELETON_DELAY)
    }

    /// Times the visible chat's first Git read; returns when its skeleton is due to show.
    fn time_first_read(&mut self, session: &str) -> Option<f64> {
        let first = self.chat_changes(session).is_some_and(|v| v.first_read);
        let ui = &mut self.session.chat.changes;
        if !first {
            ui.first_read_since.remove(session);
            return None;
        }
        let since = *ui.first_read_since.entry(session.to_owned()).or_insert(self.now);
        Some(since + SKELETON_DELAY).filter(|due| *due > self.now)
    }

    /// The segment's blue dot: changed files not looked at yet.
    pub(crate) fn chat_changes_new(&self, session: &str, changes: &ChatChangedFiles) -> bool {
        !changes.files.is_empty() && !self.session.chat.changes.seen.is_seen(session, &changed_files::fingerprint(&changes.files))
    }

    fn mark_changes_seen(&mut self, session: &str) {
        if let Some(view) = self.chat_changes(session) {
            let fingerprint = changed_files::fingerprint(&view.changes.files);
            self.mark_seen_files(session, &fingerprint);
        }
    }

    /// Each frame: closes a full-window table and lets a selection of a chat no longer shown go, releases the watches of
    /// closed chats, reads the visible chat's folder on first sight and again 0.5 s after its
    /// tool calls change or its turn ends (`useGitChangedFiles`); a Git view on that folder
    /// counts as looking at its changes. Returns whether a table, its Download menu or a
    /// full-window diagram closed, and when this tick wants to run next.
    pub(crate) fn chat_changes_tick(&mut self) -> (bool, Option<f64>) {
        let changed = self.table_zoom_tick() | self.diagram_zoom_tick();
        self.suggestion_left_tick();
        self.read_changes_seen();
        self.skill_index_tick();
        let visible = crate::view::active_chat_session(self);
        // Shown means drawn last frame anywhere (a pane that isn't active, a quick chat), as
        // `selection_visible` counts it, not only the active pane's tab.
        if self.session.chat.selection.held.as_ref().is_some_and(|h| !self.session.chat.drawn.borrow().iter().any(|d| *d == h.session)) {
            log::info!("[chat] selection dropped: its chat is no longer shown");
            self.session.chat.selection.drop_held();
        }
        self.release_closed_watches();
        // Only the visible chat's first read is timed: a chat shown no more drops its timer.
        self.session.chat.changes.first_read_since.retain(|s, _| visible.as_ref() == Some(s));
        if self.session.status != client::link::Status::Live {
            self.session.chat.changes.first_read_since.clear();
            return (changed, None);
        }
        let Some(session) = visible else {
            return (changed, None);
        };
        // A closed chat's agent changes nothing more: no reads, no watch.
        if self.session.chat.acp.sessions.get(&session).is_none_or(|s| s.status == SessionStatus::Closed) {
            self.session.chat.changes.first_read_since.clear();
            return (changed, None);
        }
        let Some(cwd) = self.chat_cwd(&session) else {
            self.session.chat.changes.first_read_since.clear();
            return (changed, None);
        };
        let skeleton = self.time_first_read(&session);
        let tools = self.session.chat.acp.tool_calls.get(&session).map_or(&[][..], Vec::as_slice);
        let trigger = (tools.len(), settled(tools), ui::chat::turn_active(&self.session.chat.acp, &session));
        let now = self.now;
        let refresh = match self.session.chat.changes.refreshed.get(&session) {
            Some(r) if r.cwd == cwd && r.trigger == trigger => r.due.is_some_and(|due| due <= now),
            Some(r) if r.cwd == cwd => {
                let due = now + REFRESH_DEBOUNCE;
                self.session.chat.changes.refreshed.insert(session.clone(), Refresh { cwd: cwd.clone(), trigger, due: Some(due) });
                return (changed, [Some(due), skeleton].into_iter().flatten().reduce(f64::min));
            }
            _ => true,
        };
        // A git write in flight holds the index; the read runs once it settles.
        if refresh && self.session.git.mutating {
            return (changed, skeleton);
        }
        if refresh {
            self.session.chat.changes.refreshed.insert(session.clone(), Refresh { cwd: cwd.clone(), trigger, due: None });
            self.refresh_chat_folder(&session, &cwd);
        }
        if self.git_view_shows(&cwd) && self.chat_changes(&session).is_some_and(|v| self.chat_changes_new(&session, &v.changes)) {
            self.mark_changes_seen(&session);
        }
        let due = self.session.chat.changes.refreshed.get(&session).and_then(|r| r.due);
        (changed, [due, skeleton].into_iter().flatten().reduce(f64::min))
    }

    fn refresh_chat_folder(&mut self, session: &str, cwd: &str) {
        match self.session.chat.changes.watched.get(session) {
            Some(watched) if watched == cwd => {}
            previous => {
                if let Some(previous) = previous.cloned() {
                    self.git_step(Event::UnwatchDiffStat(previous));
                }
                self.session.chat.changes.watched.insert(session.to_owned(), cwd.to_owned());
                self.git_step(Event::WatchDiffStat(cwd.to_owned()));
            }
        }
        self.git_step(Event::RefreshStatus(cwd.to_owned()));
        self.git_step(Event::RefreshDiffStat(cwd.to_owned()));
    }

    /// A chat that closed or went away gives back its diff-stat watch and its cached view.
    fn release_closed_watches(&mut self) {
        let sessions = &self.session.chat.acp.sessions;
        let gone: Vec<String> = self
            .session.chat
            .changes
            .watched
            .keys()
            .filter(|id| sessions.get(*id).is_none_or(|s| s.status == SessionStatus::Closed))
            .cloned()
            .collect();
        for id in gone {
            if let Some(cwd) = self.session.chat.changes.watched.remove(&id) {
                self.git_step(Event::UnwatchDiffStat(cwd));
            }
            self.session.chat.changes.refreshed.remove(&id);
            self.session.chat.changes.cache.borrow_mut().remove(&id);
        }
    }

    /// A Git view shows `cwd`'s working copy: a Git tab on it is the active tab of a pane, the
    /// desktop Changes panel or the phone Git sheet is open on it.
    fn git_view_shows(&self, cwd: &str) -> bool {
        let key = normalize_path(cwd);
        let tab_shows = self.session.workspace.ready
            && model::workspace::leaves(self.session.workspace.root()).into_iter().any(|leaf| {
                leaf.tabs.iter().any(|tab| match tab {
                    Tab::Git { id, cwd } => leaf.active_tab_id.as_deref() == Some(id.as_str()) && normalize_path(cwd) == key,
                    _ => false,
                })
            });
        if tab_shows {
            return true;
        }
        let Some(project) = self.active_project() else { return false };
        let sheet = self.overlays.is_open(crate::git::GIT_SHEET) && self.git_sheet_cwd().is_some_and(|c| normalize_path(&c) == key);
        if sheet {
            return true;
        }
        if self.git_cwd().is_none_or(|g| normalize_path(&g) != key) {
            return false;
        }
        self.layout.record.side_panel_visible && self.layout.tab(&project.id) == model::shell_layout::Tab::Changes
    }

    /// Opens or closes a chat's Changes panel; opening counts its changes as seen.
    pub(crate) fn set_changes_open(&mut self, session: &str, open: bool) {
        if self.session.chat.changes.phase(session) == Phase::Confirm {
            self.session.chat.changes.phases.remove(session);
        }
        if open {
            self.session.chat.changes.open = Some(session.to_owned());
            self.mark_changes_seen(session);
        } else if self.session.chat.changes.open.as_deref() == Some(session) {
            self.session.chat.changes.open = None;
        }
    }

    /// "Discard all" asks, or its Cancel: the open chat's own phase; a running discard stays.
    pub(crate) fn set_changes_phase(&mut self, session: &str, phase: Phase) {
        if self.session.chat.changes.open.as_deref() == Some(session) && self.session.chat.changes.phase(session) != Phase::Running {
            self.session.chat.changes.phases.insert(session.to_owned(), phase);
        }
    }

    /// "Open in Git": the chat's own folder (its worktree), in a Git tab on the desktop
    /// (`GitPanel cwd={tab.cwd}`) and in the Git sheet on the phone (`openGitSheet(session.cwd)`).
    pub(crate) fn open_git_changes(&mut self, session: &str, phone: bool) {
        self.session.chat.changes.open = None;
        let cwd = self.chat_cwd(session);
        if phone {
            // A chat with no folder of its own: the project's sheet.
            self.open_git_sheet(cwd);
            return;
        }
        let Some(cwd) = cwd else { return };
        log::info!("[chat-changes] open the Git tab for the chat's folder");
        self.session.workspace.step(model::workspace::Event::AddGitTab(cwd, None));
    }

    /// The confirmed Discard all: the chat's files, relative to the repository root. Only for
    /// a git folder, on a server that admits writes, with no turn running, and with no write on
    /// this chat's own repository in flight (a write elsewhere does not hold it: #2751).
    pub(crate) fn discard_chat_changes(&mut self, session: &str) {
        let Some(view) = self.chat_changes(session) else { return };
        let busy = ui::chat::turn_active(&self.session.chat.acp, session) || self.session.chat.changes.phase(session) == Phase::Running;
        if view.changes.source != Source::Git || view.changes.files.is_empty() || busy || self.git_write_busy_in(&view.changes.row_base) || !self.writes_admitted() {
            return;
        }
        let root = view.changes.row_base.clone();
        let paths: Vec<String> = view.changes.files.iter().map(|f| changed_files::repo_relative(&f.path, &root)).collect();
        log::info!("[chat-changes] discarding {} files", paths.len());
        self.session.chat.changes.phases.insert(session.to_owned(), Phase::Running);
        self.git_chat_discard(session.to_owned(), view.cwd.clone(), root, paths);
    }

    /// A discard settled: it ends that chat's own phase and records that chat's error.
    pub(crate) fn chat_discard_settled(&mut self, session: String, cwd: String, root: String, error: Option<String>) {
        self.session.chat.changes.phases.remove(&session);
        match error {
            Some(error) => {
                log::warn!("[chat-changes] discard failed");
                self.session.chat.changes.errors.insert(session, error);
            }
            None => {
                self.session.chat.changes.errors.remove(&session);
            }
        }
        // The discard refreshed the repository root; the chat reads its own folder.
        if normalize_path(&root) != normalize_path(&cwd) {
            self.git_step(Event::RefreshStatus(cwd));
        }
    }

    /// The error's "Try again".
    pub(crate) fn retry_chat_changes(&mut self, session: &str) {
        self.session.chat.changes.errors.remove(session);
        if let Some(cwd) = self.chat_cwd(session) {
            self.git_step(Event::RefreshStatus(cwd));
        }
    }

    /// The transcript's selection changed. A clear while the pointer is on the button keeps it
    /// for the press; any other clear lets it and the button go.
    pub(crate) fn transcript_selected(&mut self, session: &str, selected: Option<ui::chat::Selected>) {
        let sel = &mut self.session.chat.selection;
        match selected {
            Some(s) => sel.held = Some(Held { session: session.to_owned(), context: s.context, source: s.source, dragging: s.dragging, cleared: false }),
            None if sel.hover && sel.held.is_some() => {
                if let Some(held) = &mut sel.held {
                    held.cleared = true;
                }
            }
            None => sel.drop_held(),
        }
    }

    /// The pointer entered or left "Add to context".
    pub(crate) fn selection_button_hover(&mut self, on: bool) {
        self.session.chat.selection.hover = on;
        // A drag of Save to Notes leaves the chip with the selection in hand.
        if !on && self.session.chat.selection.note_drag.is_none() && self.session.chat.selection.held.as_ref().is_some_and(|h| h.cleared) {
            self.session.chat.selection.drop_held();
        }
    }

    /// The held selection's chat is the visible one, its transcript was laid out last frame
    /// and its composer shows.
    pub(crate) fn selection_shown(&self, held: &Held) -> bool {
        self.selection_visible(held) && crate::chat_view::composer_shown(self, &held.session)
    }

    /// Whether the held selection's chat is on screen and laid out: drawn last frame in any
    /// pane, not only the active one, as React's per-chat `SelectionContextLayer` acts in
    /// whichever pane holds it. Save to Notes needs only this: a question card in the
    /// composer's place does not stop it.
    pub(crate) fn selection_visible(&self, held: &Held) -> bool {
        self.session.chat.drawn.borrow().iter().any(|d| *d == held.session)
            && self.session.chat.selection.laid_out.borrow().as_deref() == Some(held.session.as_str())
    }

    /// Makes the pane holding `session`'s chat the active one, as a press inside it does: the
    /// selection bar floats above the panes, so a press on it reaches no pane. A caller with a
    /// view in hand passes its pane; a caller without one (the selection bar) finds the chat's.
    pub(crate) fn focus_chat_pane(&mut self, session: &str) {
        self.focus_chat_pane_in(None, session);
    }

    /// [`Self::focus_chat_pane`] from the view drawn in `pane`: that pane when it still holds
    /// `session`'s chat, else the pane that does. A thread window shows its chat on its own
    /// route, so the workspace behind it (the opener's layout) must not move.
    pub(crate) fn focus_chat_pane_in(&mut self, pane: Option<&str>, session: &str) {
        if matches!(&self.route, crate::Route::ThreadWindow(_)) {
            return;
        }
        let holds = |leaf: &model::workspace::Leaf| {
            leaf.tabs.iter().any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == session))
        };
        let pane = pane
            .filter(|id| model::workspace::find_leaf(self.session.workspace.root(), id).is_some_and(|leaf| holds(leaf)))
            .map(str::to_owned)
            .or_else(|| {
                // No view in hand, or its pane is gone: the pane holding the chat.
                model::workspace::leaves(self.session.workspace.root()).into_iter().find(|leaf| holds(leaf)).map(|leaf| leaf.id.clone())
            });
        if let Some(pane) = pane
            && self.session.workspace.tree().active_pane_id != pane
        {
            self.session.workspace.focus_pane(&pane);
        }
    }

    /// Whether Cmd/Ctrl+L, arriving with `focused` focused, has a selection to add.
    pub(crate) fn can_add_selection(&self, focused: Option<&str>) -> bool {
        self.session.chat
            .selection
            .held
            .as_ref()
            .is_some_and(|h| !h.cleared && !h.dragging && self.selection_shown(h) && selection_focus_ok(focused, &h.session))
    }

    /// Adds the held selection to its chat's composer as a context pill at the caret.
    pub(crate) fn add_selection_context(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(held) = self.session.chat.selection.held.clone() else { return false };
        if !self.selection_shown(&held) {
            self.session.chat.selection.drop_held();
            return false;
        }
        self.session.chat.selection.drop_held();
        self.session.chat.selection.hover = false;
        // The composer takes the keyboard, so its pane becomes the active one.
        self.focus_chat_pane(&held.session);
        let kind = if held.context.language.is_some() { "code" } else { "text" };
        log::info!("[chat] added a selection context ({kind}, {} chars)", held.context.text.chars().count());
        let pill = Pill::Context { text: held.context.text, language: held.context.language };
        let host = Host::Chat(held.session);
        ui::composer::field::insert_pill_at_caret(&mut self.draft_mut(&host).edit, &pill);
        // Same as a note pill: the browse must end, or Undo revives it (#2471).
        self.composer_changed(&host);
        tx.clear_text_selection();
        tx.focus(format!("{}-field", host.key()), true);
        true
    }
}

#[cfg(test)]
#[path = "chat_changes_tests.rs"]
mod tests;
