//! Switching a project's working copy (`worktree-switcher.tsx`, `use-create-worktree.ts`,
//! `use-worktree-shortcuts.ts`): the Rail project row's switcher popover lists the project
//! folder and every listed worktree, filters them, picks one, opens a terminal in one, or makes
//! a new worktree named by the search. The `worktreeSwitchRoot`/`Next`/`Prev` keys move the
//! same pick. The rows are `model::working_copies`.

use client::http::{HttpError, HttpRequest, Method};
use model::shell_layout::Event as LayoutEvent;
use model::working_copies::{self as wc, WorkspaceRow};
use model::workspace::Tab;
use model::worktrees::{self as wt, Listed, Op};
use rune::{Align, El, KeyEvent, Side, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::ModalSurface;
use ui::overlay::ToastKind;
use ui::type_::sans;

use crate::State;
use crate::worktrees::WorktreeFetch;

/// The switcher's create in flight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherCreate {
    pub progress: String,
    pub project: String,
    pub root: String,
    /// Pick the worktree once listed; a choice made meanwhile turns it off.
    pub auto_pick: bool,
}

/// The Rail worktree switcher (`RailWorktreeSwitcherContext` and the panel's state).
#[derive(Default)]
pub struct Switcher {
    /// The project whose switcher is open; at most one is.
    pub open: Option<String>,
    pub query: TextEdit,
    /// The highlighted item: a filtered row, then the create item.
    pub highlight: usize,
    pub creating: Option<SwitcherCreate>,
    /// The inline refusal under the create item.
    pub error: Option<String>,
    /// A created worktree to pick once a listing shows it.
    pub pending_pick: Option<(String, String)>,
    /// A terminal to open once its project's workspace shows.
    pub terminal_when_shown: Option<(String, String)>,
}

/// One item of the switcher's list.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    Row(WorkspaceRow),
    Create(String),
}

/// How a terminal open went (`openTerminalAtCwd`'s outcome, as far as Rune knows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalOpen {
    Opened,
    /// Waits for the project's workspace to show.
    Deferred,
    NoPane,
}

impl State {
    /// `tabPath`: the path a tab is about, or None for tabs without one.
    fn tab_path(&self, tab: &Tab) -> Option<String> {
        let path = match tab {
            Tab::AgentChat { session_id, .. } => {
                self.chats.get(session_id).and_then(|c| c.cwd.clone())
            }
            // A restored terminal not attached yet: the cwd its saved layout entry names.
            Tab::Terminal { terminal_id, .. } => self
                .terms
                .sessions
                .get(terminal_id)
                .map(|t| t.cwd.clone())
                .or_else(|| {
                    let saved = self.terms.layouts.get(self.workspace.project()?)?;
                    model::persistence::terminal_layout::saved_cwd(saved, terminal_id)
                }),
            Tab::Editor { file_path, .. } => Some(file_path.clone()),
            Tab::Diff { cwd, path, .. } | Tab::CommitDiff { cwd, path, .. }
                if !cwd.trim().is_empty() && !path.is_empty() =>
            {
                Some(format!("{}/{path}", cwd.trim_end_matches(['/', '\\'])))
            }
            _ => None,
        };
        path.filter(|p| !p.trim().is_empty())
    }

    /// The paths of the active workspace's tabs (`tabPath`), for the open-tab counts.
    fn tab_paths(&self) -> Vec<String> {
        model::workspace::leaves(self.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| self.tab_path(tab))
            .collect()
    }

    /// `getActiveWorkingCopy`: the active project's working copy of the active pane's active
    /// tab (the first pane's when the active id is stale), else the switcher pick, else the
    /// project folder.
    pub(crate) fn active_working_copy(&self) -> Option<wc::ActiveCopy> {
        let project = self.active_project()?;
        let tab = (self.workspace.project() == Some(project.id.as_str())).then(|| {
            let leaves = model::workspace::leaves(self.workspace.root());
            let active = &self.workspace.tree().active_pane_id;
            let leaf = leaves
                .iter()
                .find(|l| &l.id == active)
                .or_else(|| leaves.first())
                .copied()?;
            leaf.tabs
                .iter()
                .find(|t| Some(t.id()) == leaf.active_tab_id.as_deref())
                .and_then(|t| self.tab_path(t))
        });
        wc::active_working_copy(
            project,
            tab.flatten().as_deref(),
            self.worktree_pick(&project.id),
        )
    }

    /// `resolveWorkingCopyCwd`: the active working copy's folder; `Ok(None)` when the project
    /// has no path (the caller uses its default, `getDefaultCwdForProject`), and `Err` with the
    /// refusal toast when it is a worktree no longer listed.
    pub(crate) fn working_copy_cwd(&mut self, action: &str) -> Result<Option<String>, ()> {
        match self.active_working_copy() {
            Some(wc::ActiveCopy::Resolved(path)) => Ok(Some(path)),
            Some(wc::ActiveCopy::Unresolved) => {
                log::warn!("[worktrees] {action} refused: the working copy is no longer listed");
                self.toast_error(
                    "This worktree is no longer available",
                    &format!("{action} is blocked while Troupe refreshes the worktree list."),
                );
                Err(())
            }
            None => Ok(None),
        }
    }

    /// The folders a busy chat of `project` works in. Rune keeps no terminal activity flag,
    /// so a working terminal does not mark its row.
    fn running_cwds(&self, project: &str) -> Vec<String> {
        self.chats
            .of_project(project)
            .filter(|c| !self.chat.acp.is_ephemeral_session(&c.session_id))
            .filter(|c| {
                self.chat
                    .acp
                    .sessions
                    .get(&c.session_id)
                    .is_some_and(model::acp::types::Session::turn_busy)
            })
            .filter_map(|c| c.cwd.clone())
            .collect()
    }

    fn switcher_rows(&self, project: &str) -> Vec<WorkspaceRow> {
        let Some(p) = self.project_by_id(project) else {
            return Vec::new();
        };
        wc::workspace_rows(p, &self.tab_paths(), &self.running_cwds(project))
    }

    fn worktree_pick(&self, project: &str) -> Option<&str> {
        self.layout
            .record
            .worktree_pick_by_project
            .get(project)
            .map(String::as_str)
    }

    /// The filtered rows, then the create item when nothing matches in a git project.
    fn switcher_items(&self, project: &str) -> Vec<Item> {
        let rows = self.switcher_rows(project);
        let query = &self.worktrees.switcher.query.text;
        let filtered: Vec<Item> = wc::filter_rows(&rows, query)
            .into_iter()
            .cloned()
            .map(Item::Row)
            .collect();
        let git = self
            .project_by_id(project)
            .is_some_and(|p| p.client.is_git_repo == Some(true));
        let mut items = filtered;
        if items.is_empty() && !query.trim().is_empty() && git {
            let name = wc::worktree_name_from_query(query);
            if !name.is_empty() {
                items.push(Item::Create(name));
            }
        }
        items
    }

    /// "Switch worktree…" and the branch chip: the switcher of `project`, on the picked row.
    pub(crate) fn open_worktree_switcher(&mut self, project: &str) {
        let Some(p) = self.project_by_id(project) else {
            return;
        };
        let picked = wc::picked_key(p, self.worktree_pick(project));
        let rows = self.switcher_rows(project);
        let highlight = rows
            .iter()
            .position(|r| Some(&r.key) == picked.as_ref())
            .unwrap_or(0);
        log::info!("[rail] open worktree switcher");
        let s = &mut self.worktrees.switcher;
        s.open = Some(project.to_owned());
        s.query = TextEdit::default();
        s.highlight = highlight;
        s.error = None;
    }

    pub(crate) fn close_worktree_switcher(&mut self) {
        self.worktrees.switcher.open = None;
    }

    /// Typing restarts the highlight from the top and clears the refusal.
    fn switcher_query_changed(&mut self) {
        self.worktrees.switcher.highlight = 0;
        self.worktrees.switcher.error = None;
    }

    fn switcher_key(&mut self, key: rune::Key) -> bool {
        let Some(project) = self.worktrees.switcher.open.clone() else {
            return false;
        };
        let items = self.switcher_items(&project);
        if items.is_empty() {
            return false;
        }
        let n = items.len();
        let h = self.worktrees.switcher.highlight.min(n - 1);
        match key {
            rune::Key::Down => self.worktrees.switcher.highlight = (h + 1) % n,
            rune::Key::Up => self.worktrees.switcher.highlight = (h + n - 1) % n,
            rune::Key::Enter => match items[h].clone() {
                Item::Row(r) => self.switcher_choose(&project, &r),
                Item::Create(name) => self.switcher_create(&name),
            },
            _ => return false,
        }
        true
    }

    /// A row's pick: a worktree, or the project folder.
    fn switcher_choose(&mut self, project: &str, row: &WorkspaceRow) {
        if row.outside_project_root {
            return;
        }
        let worktree = row.kind == wc::RowKind::Worktree;
        self.cancel_pending_pick(project);
        self.layout_step(LayoutEvent::SetWorktreePick(
            project.to_owned(),
            worktree.then(|| Value::from(row.path.clone())),
        ));
        log::info!(
            "[rail] worktree switch: {}",
            if worktree {
                "a worktree"
            } else {
                "the project folder"
            }
        );
        self.close_worktree_switcher();
    }

    fn switcher_terminal(&mut self, project: &str, row: &WorkspaceRow) {
        if row.outside_project_root {
            return;
        }
        self.close_worktree_switcher();
        match self.open_terminal_at(project, row.path.clone()) {
            TerminalOpen::Opened => {
                self.toasts.push(
                    self.now,
                    ToastKind::Success,
                    "Terminal opened",
                    Some(&format!("Opened at {}", row.path)),
                );
            }
            TerminalOpen::Deferred => {}
            TerminalOpen::NoPane => self.toast_error(
                "No active pane",
                "Cannot open terminal without an active workspace pane.",
            ),
        }
    }

    /// `openTerminalAtCwd`: a terminal in `cwd`; another project's opens once it shows.
    pub(crate) fn open_terminal_at(&mut self, project: &str, cwd: String) -> TerminalOpen {
        self.leave_ssh_workspace_if_open();
        if self.active_project().map(|p| p.id.as_str()) == Some(project) {
            return match self.spawn_terminal_in(None, Some(cwd)) {
                Some(_) => TerminalOpen::Opened,
                None => TerminalOpen::NoPane,
            };
        }
        log::info!("[rail] open terminal switches project");
        self.worktrees.switcher.terminal_when_shown = Some((project.to_owned(), cwd));
        self.select_project(project);
        TerminalOpen::Deferred
    }

    /// Opens a deferred terminal once its project's workspace shows.
    pub(crate) fn open_deferred_terminal(&mut self) {
        let ready = self
            .worktrees
            .switcher
            .terminal_when_shown
            .as_ref()
            .is_some_and(|(project, _)| {
                self.workspace.project() == Some(project.as_str())
                    && self.workspace.record().is_some()
            });
        if !ready {
            return;
        }
        if let Some((_, cwd)) = self.worktrees.switcher.terminal_when_shown.take()
            && self.spawn_terminal_in(None, Some(cwd)).is_none()
        {
            self.toast_error(
                "No active pane",
                "Cannot open terminal without an active workspace pane.",
            );
        }
    }

    /// The `worktreeSwitchRoot`/`Next`/`Prev` keys on the active project.
    pub(crate) fn worktree_switch_shortcut(&mut self, id: &str) {
        let Some(p) = self.active_project().cloned() else {
            return;
        };
        let next = match id {
            "worktreeSwitchRoot" => None,
            "worktreeSwitchNext" | "worktreeSwitchPrev" => {
                let step = if id == "worktreeSwitchNext" { 1 } else { -1 };
                match wc::cycle_pick(&p, self.worktree_pick(&p.id), step) {
                    Some(path) => Some(Value::from(path)),
                    None => return,
                }
            }
            _ => return,
        };
        self.cancel_pending_pick(&p.id);
        self.layout_step(LayoutEvent::SetWorktreePick(p.id, next));
    }

    /// `useCreateWorktree.create`: a new worktree and branch named `name`, then picked.
    fn switcher_create(&mut self, name: &str) {
        if !self.writes_admitted() || self.worktrees.switcher.creating.is_some() {
            return;
        }
        let Some(project) = self
            .worktrees
            .switcher
            .open
            .as_deref()
            .and_then(|id| self.project_by_id(id))
            .cloned()
        else {
            return;
        };
        let locked = self.projects.store.is_worktree_operation_locked;
        if let Some(refusal) = wc::create_refusal(&project, name, locked) {
            self.worktrees.switcher.error = Some(refusal);
            return;
        }
        let root = project.path.clone().unwrap_or_default();
        let progress = crate::ids::uuid();
        self.worktrees.switcher.error = None;
        self.worktrees.switcher.creating = Some(SwitcherCreate {
            progress: progress.clone(),
            project: project.id.clone(),
            root: root.clone(),
            auto_pick: true,
        });
        self.worktrees
            .ops
            .insert(progress.clone(), Op::begin(Some(name.to_owned())));
        self.projects_step(model::projects::Event::SetWorktreeOperationLock(true));
        let request = wt::CreateRequest {
            project_path: root,
            name: name.to_owned(),
            branch: name.to_owned(),
            is_new_branch: true,
            start_ref: None,
        };
        let http = HttpRequest {
            method: Method::Post,
            path: "/worktree/create".into(),
            body: Some(request.body(&progress)),
            command_id: Some(crate::ids::uuid()),
        };
        log::info!("[worktree] switcher create start");
        self.worktree_stream(http, WorktreeFetch::Create { progress });
    }

    pub(crate) fn is_switcher_progress(&self, progress: &str) -> bool {
        self.worktrees
            .switcher
            .creating
            .as_ref()
            .is_some_and(|c| c.progress == progress)
    }

    /// The switcher's create settled: re-list, link the symlink folders, pick it once listed.
    pub(crate) fn switcher_created(&mut self, result: Result<Value, HttpError>) {
        let Some(job) = self.worktrees.switcher.creating.take() else {
            return;
        };
        self.worktrees.ops.remove(&job.progress);
        self.worktrees.collapsed.remove(&job.progress);
        self.projects_step(model::projects::Event::SetWorktreeOperationLock(false));
        let created = match result.and_then(client::http::decode::<Listed>) {
            Ok(created) => created,
            Err(e) => {
                // The error text only: never the branch name or anything the user typed.
                log::warn!(
                    "[workspace-switcher] create worktree failed code={}",
                    crate::worktrees::error_code(&e)
                );
                self.toast_error("Failed to create worktree", &crate::worktrees::reason(&e));
                // git may have made the checkout before the reply was lost: list what exists.
                self.reconcile_worktrees(&job.project);
                return;
            }
        };
        if job.auto_pick {
            self.worktrees.switcher.pending_pick =
                Some((job.project.clone(), created.path.clone()));
        }
        self.reconcile_worktrees(&job.project);
        let symlinks = self
            .project_by_id(&job.project)
            .and_then(|p| p.client.symlink_dirs.clone())
            .unwrap_or_default();
        if !symlinks.is_empty() {
            let request = HttpRequest {
                method: Method::Post,
                path: "/worktree/create-symlinks".into(),
                body: Some(
                    json!({ "projectPath": job.root, "worktreePath": created.path, "symlinkDirs": symlinks }),
                ),
                command_id: None,
            };
            self.worktree_request(request, WorktreeFetch::SwitcherSymlinks);
        }
        self.toasts
            .push(self.now, ToastKind::Success, "Worktree created", None);
        if self.worktrees.switcher.open.as_deref() == Some(job.project.as_str()) {
            self.close_worktree_switcher();
        }
    }

    /// A newer explicit choice wins over a created worktree still waiting to be listed.
    fn cancel_pending_pick(&mut self, project: &str) {
        self.worktrees
            .switcher
            .pending_pick
            .take_if(|(p, _)| p == project);
        // A create still running settles as usual, without picking.
        if let Some(job) = self
            .worktrees
            .switcher
            .creating
            .as_mut()
            .filter(|c| c.project == project)
        {
            job.auto_pick = false;
        }
    }

    /// After a successful listing of `project`: pick the switcher's new worktree if the listing
    /// has it (a failed listing leaves it waiting).
    pub(crate) fn settle_pending_pick(&mut self, project: &str) {
        let Some((_, path)) = self
            .worktrees
            .switcher
            .pending_pick
            .take_if(|(p, _)| p == project)
        else {
            return;
        };
        let key = model::workspace::normalize_path(&path);
        let listed = self
            .project_by_id(project)
            .and_then(|p| p.client.worktrees.as_ref())
            .is_some_and(|ws| {
                ws.iter()
                    .any(|w| model::workspace::normalize_path(&w.path) == key)
            });
        if listed {
            self.layout_step(LayoutEvent::SetWorktreePick(
                project.to_owned(),
                Some(Value::from(path)),
            ));
        } else {
            log::warn!(
                "[workspace-switcher] created worktree is not listed after reconcile; not picked"
            );
        }
    }
}

// The view.

const ROW_H: f32 = 32.0;

/// The switcher popover of the project whose switcher is open, anchored to its Rail row:
/// below it in the expanded rail, beside it in the collapsed one.
pub fn layer(s: &State, t: &'static Tokens, collapsed: bool, layer: &mut Vec<El>) {
    let Some(project) = s.worktrees.switcher.open.clone() else {
        return;
    };
    let Some(p) = s.project_by_id(&project) else {
        return;
    };
    let c = &t.colors;
    let sw = &s.worktrees.switcher;
    let items = s.switcher_items(&project);
    let picked = wc::picked_key(p, s.worktree_pick(&project));
    let highlight = sw.highlight.min(items.len().saturating_sub(1));
    let admitted = s.writes_admitted();

    let input = text_input(&sw.query, sans(12.0, 400.0, 16.0))
        .key("worktree-switcher-search")
        .label("Search or create a worktree")
        .placeholder("Search or create a worktree…", c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .autofocus()
        .on_edit(rune::edit_access(|s: &mut State| {
            &mut s.worktrees.switcher.query
        }))
        .on_input_change(|s: &mut State, _tx: &mut Tx| s.switcher_query_changed())
        .on_input_key(|s: &mut State, k: &KeyEvent, _tx: &mut Tx| s.switcher_key(k.key.clone()));
    let band = row()
        .key("worktree-switcher-band")
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(
            icon(&i::SEARCH, 14.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(col().grow(1.0).min_w(0.0).child(input));

    let mut list = col()
        .key("worktree-switcher-list")
        .role("listbox")
        .label("Working copies")
        .w_full();
    let mut create = None;
    for (n, item) in items.iter().enumerate() {
        match item {
            Item::Row(r) => {
                let selected = picked.as_deref() == Some(r.key.as_str());
                list = list.child(row_view(t, &project, r, selected, n == highlight, n));
            }
            Item::Create(name) => create = Some((name.clone(), n == highlight)),
        }
    }
    let no_match =
        !sw.query.text.trim().is_empty() && items.iter().all(|it| matches!(it, Item::Create(_)));
    let mut body = col()
        .key("worktree-switcher-body")
        .w_full()
        .padding(4.0)
        .max_h(256.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    if items.iter().any(|it| matches!(it, Item::Row(_))) {
        body = body.child(list);
    }
    if no_match {
        body = body.child(
            row()
                .key("no-match")
                .w_full()
                .px(12.0)
                .py(12.0)
                .center()
                .child(
                    text("No matching working copies")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                ),
        );
        if let Some((name, lit)) = create {
            body = body.child(create_view(s, t, &name, lit, admitted));
        }
    }
    let surface = col()
        .key("worktree-switcher-content")
        .role("dialog")
        .label("Working copies")
        .w(320.0)
        .clip_rounded(12.0)
        .child(band)
        .child(body)
        .focus_return(format!("project-item-{project}"));
    let surface = ui::paint::shadows(
        surface.radius(12.0).fill(c.popover).border(1.0, c.border),
        &t.shadows.elevation_lg,
    )
    .modal_surface(true, |s: &mut State| s.close_worktree_switcher());
    let anchor = format!("project-item-{project}");
    let surface = if collapsed {
        surface.anchored(&anchor, Side::Right, Align::Start, 4.0)
    } else {
        surface.anchored_fit(&anchor, Side::Bottom, Align::Start, 4.0)
    };
    layer.push(surface.anchored_round());
}

fn row_view(
    t: &'static Tokens,
    project: &str,
    r: &WorkspaceRow,
    selected: bool,
    lit: bool,
    n: usize,
) -> El {
    let c = &t.colors;
    let disabled = r.outside_project_root;
    let mut option = row()
        .key(format!("option-{n}"))
        .role("option")
        .label(r.label.clone())
        .description(if disabled {
            wt::OUTSIDE_PROJECT_ROOT_REASON.to_owned()
        } else {
            r.path.clone()
        })
        .focus_selected(selected)
        .grow(1.0)
        .min_w(0.0)
        .h(ROW_H)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .child(
            text(r.label.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.foreground)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    if r.open_tab_count > 0 || r.running {
        let tabs = format!(
            "{} open {}",
            r.open_tab_count,
            if r.open_tab_count == 1 { "tab" } else { "tabs" }
        );
        let mut status = row().key("status").gap(6.0).items_center().label(format!(
            "{tabs}{}",
            if r.running { ", working" } else { "" }
        ));
        if r.running {
            status = status.child(
                el().key("live-dot")
                    .size(6.0, 6.0)
                    .radius(3.0)
                    .fill(c.primary)
                    .a11y_hidden(),
            );
        }
        if r.open_tab_count > 0 {
            status = status.child(
                text(r.open_tab_count.to_string())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .a11y_hidden(),
            );
        }
        option = option.child(status);
    }
    if disabled {
        option = option.opacity(0.5).disabled(true);
    } else {
        option = if selected {
            option.fill(c.foreground.alpha(0.1))
        } else if lit {
            option.fill(c.foreground.alpha(0.06))
        } else {
            option.hover(c.foreground.alpha(0.06))
        };
        let (pick, pid) = (r.clone(), project.to_owned());
        let hover = n;
        option = option
            .on_press(move |s: &mut State| s.switcher_choose(&pid, &pick))
            .on_hover_change(move |s: &mut State, inside, _| {
                if inside {
                    s.worktrees.switcher.highlight = hover;
                }
            });
    }
    let (term, tid) = (r.clone(), project.to_owned());
    let mut terminal = row()
        .key(format!("worktree-terminal-{n}"))
        .role("button")
        .label(format!("Open terminal in {}", r.label))
        .description(format!("Open terminal at {}", r.path))
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .child(
            icon(&i::TERMINAL, 12.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        );
    if disabled {
        terminal = terminal.disabled(true).opacity(0.5);
    } else {
        terminal = terminal
            .hover(c.foreground.alpha(0.03))
            .on_press(move |s: &mut State| s.switcher_terminal(&tid, &term));
        if !lit {
            terminal = terminal.group_opacity(0.0, 1.0);
        }
    }
    row()
        .key(format!("row-{n}"))
        .hover_group()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(option)
        .child(terminal)
}

fn create_view(s: &State, t: &'static Tokens, name: &str, lit: bool, admitted: bool) -> El {
    let c = &t.colors;
    let creating = s.worktrees.switcher.creating.is_some();
    let lead = if creating {
        ui::Spinner::new()
            .size(13.0)
            .decorative()
            .build(c.muted_foreground, false)
    } else {
        icon(&i::PLUS, 13.0).color(c.muted_foreground).a11y_hidden()
    };
    let mut button = row()
        .key("create-worktree")
        .role("button")
        .label(format!("Create worktree {name}"))
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .child(lead)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text("Create worktree")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text(name.to_owned())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.foreground)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    if lit {
        button = button.fill(c.foreground.alpha(0.06));
    }
    if !admitted {
        button = ui::base::write_gate(t, true, button.opacity(0.4).disabled(true));
    } else if creating {
        button = button.disabled(true);
    } else {
        let name = name.to_owned();
        button = button
            .hover(c.foreground.alpha(0.06))
            .on_press(move |s: &mut State| s.switcher_create(&name));
    }
    let mut out = col()
        .key("create")
        .w_full()
        .pt(4.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
        .child(button);
    if let Some(error) = &s.worktrees.switcher.error {
        out = out.child(
            text(error.clone())
                .key("create-error")
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive)
                .px(10.0)
                .pt(4.0),
        );
    }
    out
}

#[cfg(test)]
#[path = "worktree_switcher_tests.rs"]
mod tests;
