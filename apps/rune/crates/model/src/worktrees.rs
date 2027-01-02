//! Worktree creation, as React does it: the New Worktree dialog's name, branch and base rules
//! (`NewWorktreeModal.tsx`), its branch list, the live `git worktree add` progress
//! (`worktree-progress-store.ts`, `WorktreeCreationCard.tsx`), the reconciler's merge of a
//! `/worktree/list` reply into `project.worktrees` (`worktree-reconciler.ts`) and the
//! Workspace-switcher pick (`active-worktree.ts`).
//!
//! Pure: the app sends the `/worktree/*` routes and feeds the replies back here.

use serde::Deserialize;
use serde_json::Value;

use crate::prefs::Worktree;
use crate::projects::Project;
use crate::workspace::ids::normalize_path;

/// Windows `MAX_PATH` is 260; leave room for the files inside the worktree.
pub const MAX_TARGET_PATH: usize = 240;

/// `sanitizeBranchName`: every character git refuses becomes `-`, runs of `-` collapse, and
/// one leading and one trailing `-` go.
#[must_use]
pub fn sanitize_branch_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        let keep = ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '.' | '-');
        let ch = if keep { ch } else { '-' };
        if ch == '-' && out.ends_with('-') {
            continue;
        }
        out.push(ch);
    }
    if out.starts_with('-') {
        out.remove(0);
    }
    if out.ends_with('-') {
        out.pop();
    }
    out
}

/// The dialog's Advanced branch choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BranchType {
    #[default]
    New,
    Existing,
}

/// The New Worktree dialog's fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub branch_type: BranchType,
    /// The Existing branch pick (`''` for none).
    pub selected_branch: String,
    /// Advanced "Branch Name (optional)".
    pub new_branch_name: String,
    /// Advanced "Start Reference (optional)".
    pub start_ref: String,
    /// "Name": the primary field.
    pub worktree_name: String,
}

impl Form {
    /// The name the dialog fills in from the branch while the user has not typed one: the
    /// sanitized new branch, or the existing branch's last segment. `None` leaves it as is.
    #[must_use]
    pub fn auto_name(&self) -> Option<String> {
        if !self.worktree_name.trim().is_empty() {
            return None;
        }
        match self.branch_type {
            BranchType::New if !self.new_branch_name.is_empty() => {
                Some(sanitize_branch_name(&self.new_branch_name))
            }
            BranchType::Existing if !self.selected_branch.is_empty() => Some(
                self.selected_branch
                    .rsplit('/')
                    .next()
                    .unwrap_or(&self.selected_branch)
                    .to_owned(),
            ),
            _ => None,
        }
    }

    /// The branch the worktree checks out: the pick, or the sanitized Advanced branch name
    /// (the Name when that is empty).
    #[must_use]
    pub fn branch(&self) -> String {
        match self.branch_type {
            BranchType::Existing => self.selected_branch.clone(),
            BranchType::New => sanitize_branch_name(self.effective_new_branch()),
        }
    }

    fn effective_new_branch(&self) -> &str {
        let typed = self.new_branch_name.trim();
        if typed.is_empty() {
            self.worktree_name.trim()
        } else {
            typed
        }
    }

    /// The Advanced branch field's hint: what sanitizing makes of it, else the default.
    #[must_use]
    pub fn branch_hint(&self) -> String {
        let sanitized = sanitize_branch_name(&self.new_branch_name);
        if !self.new_branch_name.is_empty() && sanitized != self.new_branch_name {
            format!("Will be sanitized to: {sanitized}")
        } else {
            "Defaults to the name above.".to_owned()
        }
    }

    /// The Advanced branch field's placeholder.
    #[must_use]
    pub fn branch_placeholder(&self) -> String {
        if self.worktree_name.is_empty() {
            "feature/my-feature".to_owned()
        } else {
            sanitize_branch_name(&self.worktree_name)
        }
    }

    /// `validate`: the first reason the dialog cannot create, in React's order.
    #[must_use]
    pub fn validate(&self, project: &Project, locked: bool) -> Option<String> {
        if project.client.is_git_repo != Some(true) {
            return Some("Project is not a git repository".into());
        }
        if locked {
            return Some("Another worktree operation is in progress".into());
        }
        let branch = self.branch();
        let exists = project
            .client
            .worktrees
            .iter()
            .flatten()
            .any(|w| w.branch == branch || w.name == self.worktree_name);
        if exists {
            return Some(format!("A worktree for branch \"{branch}\" already exists"));
        }
        match self.branch_type {
            BranchType::New => {
                let effective = self.effective_new_branch();
                if effective.is_empty() {
                    return Some("Name is required".into());
                }
                if sanitize_branch_name(effective).trim().is_empty() {
                    return Some("Name contains no usable characters".into());
                }
            }
            BranchType::Existing if self.selected_branch.is_empty() => {
                return Some("Select a branch".into());
            }
            BranchType::Existing => {}
        }
        if self.worktree_name.trim().is_empty() {
            return Some("Name is required".into());
        }
        let target = target_path(project.path.as_deref().unwrap_or_default(), &self.worktree_name);
        if target.encode_utf16().count() > MAX_TARGET_PATH {
            return Some("Path too long".into());
        }
        None
    }

    /// The `POST /worktree/create` body (without the progress fields).
    #[must_use]
    pub fn request(&self, project_path: &str) -> CreateRequest {
        CreateRequest {
            project_path: project_path.to_owned(),
            name: self.worktree_name.clone(),
            branch: self.branch(),
            is_new_branch: self.branch_type == BranchType::New,
            start_ref: Some(self.start_ref.clone()).filter(|s| !s.is_empty()),
        }
    }
}

/// `<project>/.termul/worktrees/<name>/`, where a worktree lands.
#[must_use]
pub fn target_path(project_path: &str, name: &str) -> String {
    format!("{project_path}/.termul/worktrees/{name}/")
}

/// The dialog's Path Preview.
#[must_use]
pub fn path_preview(project_path: &str, name: &str) -> String {
    if project_path.is_empty() {
        "<select a project>".to_owned()
    } else {
        target_path(project_path, if name.is_empty() { "<name>" } else { name })
    }
}

/// A `POST /worktree/create` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateRequest {
    pub project_path: String,
    pub name: String,
    pub branch: String,
    pub is_new_branch: bool,
    pub start_ref: Option<String>,
}

impl CreateRequest {
    /// The streamed body: `streamProgress` asks the host for the NDJSON reply.
    #[must_use]
    pub fn body(&self, progress_id: &str) -> Value {
        let mut body = serde_json::json!({
            "projectPath": self.project_path,
            "name": self.name,
            "branch": self.branch,
            "isNewBranch": self.is_new_branch,
            "progressId": progress_id,
            "streamProgress": true,
        });
        if let Some(start) = &self.start_ref {
            body["startRef"] = Value::String(start.clone());
        }
        body
    }
}

/// One `/worktree/branches` entry (`BranchInfo`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    #[serde(default)]
    pub is_remote: bool,
    #[serde(default)]
    pub is_current: bool,
}

/// The dialog's branch list: remotes only when shown, the search as a case-blind substring;
/// local branches first, the current one at the top, then by name.
#[must_use]
pub fn visible_branches<'a>(branches: &'a [Branch], show_remote: bool, search: &str) -> Vec<&'a Branch> {
    let needle = search.to_lowercase();
    let mut out: Vec<&Branch> = branches
        .iter()
        .filter(|b| show_remote || !b.is_remote)
        .filter(|b| needle.is_empty() || b.name.to_lowercase().contains(&needle))
        .collect();
    out.sort_by(|a, b| {
        a.is_remote
            .cmp(&b.is_remote)
            .then_with(|| b.is_current.cmp(&a.is_current))
            .then_with(|| locale_cmp(&a.name, &b.name))
    });
    out
}

/// `localeCompare`'s order for branch names: case-blind first, lowercase before uppercase.
fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// A `/worktree/create` progress op's state (`WorktreeProgressStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Preparing,
    Running,
    Done,
    Error,
}

/// The progress log keeps this many lines; older ones are counted in `dropped`.
pub const MAX_PROGRESS_LINES: usize = 200;
const UPDATING_FILES: &str = "Updating files:";
const ERROR_SENTINEL: &str = "termul:error:";

/// One `git worktree add` in flight (`WorktreeOp`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Op {
    pub branch: Option<String>,
    pub status: Status,
    pub lines: Vec<String>,
    /// The latest `Updating files: N%`, or None before checkout starts.
    pub percent: Option<u32>,
    pub dropped: usize,
    pub error: Option<String>,
}

impl Op {
    /// `begin`.
    #[must_use]
    pub fn begin(branch: Option<String>) -> Op {
        Op { branch, status: Status::Preparing, lines: Vec::new(), percent: None, dropped: 0, error: None }
    }

    /// `appendLine`: git's in-place `Updating files:` counter replaces its previous line.
    pub fn append_line(&mut self, line: &str) {
        if line.starts_with(UPDATING_FILES) && self.lines.last().is_some_and(|l| l.starts_with(UPDATING_FILES)) {
            self.lines.pop();
            self.lines.push(line.to_owned());
        } else {
            self.lines.push(line.to_owned());
            if self.lines.len() > MAX_PROGRESS_LINES {
                let overflow = self.lines.len() - MAX_PROGRESS_LINES;
                self.lines.drain(..overflow);
                self.dropped += overflow;
            }
        }
        if let Some(percent) = updating_percent(line) {
            self.percent = Some(percent);
        }
        if self.status == Status::Preparing {
            self.status = Status::Running;
        }
    }

    /// `finish`: an error message flips the op to error, else done.
    pub fn finish(&mut self, error: Option<String>) {
        match error {
            Some(e) if !e.is_empty() => {
                self.status = Status::Error;
                self.error = Some(e);
            }
            _ => self.status = Status::Done,
        }
    }

    /// `handleEvent`: one streamed line (`preparing`, `done`, a `termul:error:` sentinel or
    /// a git line).
    pub fn handle_line(&mut self, line: &str) {
        if line == "preparing" {
            return;
        }
        if line == "done" {
            self.finish(None);
        } else if let Some(reason) = line.strip_prefix(ERROR_SENTINEL) {
            self.append_line(line);
            self.finish(Some(reason.trim().to_owned()));
        } else {
            self.append_line(line);
        }
    }

    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self.status, Status::Preparing | Status::Running)
    }

    /// What `WorktreeCreationCard` draws for this op.
    #[must_use]
    pub fn card(&self) -> Card {
        let running = self.running();
        let failed = self.status == Status::Error;
        let done = self.status == Status::Done;
        let checkout_started = self.percent.is_some()
            || self.lines.iter().any(|l| l.starts_with(UPDATING_FILES) || l.starts_with("HEAD is now at"));
        let prepare_done = checkout_started || done;
        let copying = self.lines.iter().any(|l| l.starts_with("Copying .worktree-include"));
        let step = |active: bool, finished: bool| {
            if failed {
                if finished { Step::Done } else { Step::Error }
            } else if finished {
                Step::Done
            } else if active {
                Step::Active
            } else {
                Step::Pending
            }
        };
        let mut steps = vec![
            ("Preparing workspace".to_owned(), None, step(running && !prepare_done, prepare_done)),
            (
                "Checking out files".to_owned(),
                self.percent.map(|p| format!("{p}%")),
                step(checkout_started && running, done),
            ),
        ];
        if copying {
            steps.push(("Copying include files".to_owned(), None, step(running, done)));
        }
        let trailing = [self.branch.clone(), self.percent.filter(|_| running).map(|p| format!("{p}%"))]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        Card {
            title: if done { "Worktree created.." } else { "Creating worktree.." }.to_owned(),
            trailing,
            running,
            failed,
            steps,
            error: if failed { self.error.clone() } else { None },
            dropped: self.dropped,
        }
    }
}

fn updating_percent(line: &str) -> Option<u32> {
    let rest = line.find(UPDATING_FILES).map(|at| &line[at + UPDATING_FILES.len()..])?;
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return None;
    }
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || !trimmed[digits.len()..].starts_with('%') {
        return None;
    }
    digits.parse().ok()
}

/// A creation step's state (`StepState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Pending,
    Active,
    Done,
    Error,
}

/// `WorktreeCreationCard`'s content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    /// The branch and, while running, the percent: "chat/ab12 · 40%".
    pub trailing: String,
    pub running: bool,
    pub failed: bool,
    /// Label, detail and state of each step.
    pub steps: Vec<(String, Option<String>, Step)>,
    pub error: Option<String>,
    pub dropped: usize,
}

/// One NDJSON frame of a streamed `/worktree/create` reply.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    /// `{type: "preparing"}`.
    Preparing,
    /// `{type: "progress", line}`.
    Progress(String),
    /// `{type: "result", result}`: the route's `{ success, data | error, code }` envelope.
    Result(Value),
}

impl Frame {
    #[must_use]
    pub fn of(frame: &Value) -> Option<Frame> {
        match frame.get("type").and_then(Value::as_str)? {
            "preparing" => Some(Frame::Preparing),
            "progress" => frame.get("line").and_then(Value::as_str).map(|l| Frame::Progress(l.to_owned())),
            "result" => frame.get("result").cloned().map(Frame::Result),
            _ => None,
        }
    }
}

/// A created worktree (`WorktreeInfo`) or one `/worktree/list` entry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub name: String,
    pub branch: String,
    pub path: String,
    #[serde(default)]
    pub outside_project_root: bool,
    /// Create-only non-fatal warning from the host (#4139); absent on list
    /// entries and on creates that fully succeeded.
    #[serde(default)]
    pub warning: Option<String>,
}

/// cyrb53, as JavaScript computes it over UTF-16 code units.
fn cyrb53(input: &str, seed: u32) -> u64 {
    let mut h1: u32 = 0xdead_beef ^ seed;
    let mut h2: u32 = 0x41c6_ce57 ^ seed;
    for unit in input.encode_utf16() {
        let ch = u32::from(unit);
        h1 = (h1 ^ ch).wrapping_mul(2_654_435_761);
        h2 = (h2 ^ ch).wrapping_mul(1_597_334_677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
    4_294_967_296 * u64::from(2_097_151 & h2) + u64::from(h1)
}

/// `worktreeIdForPath`: the id a listed worktree gets, salted by `attempt` on a collision.
#[must_use]
pub fn worktree_id_for_path(path: &str, attempt: u32) -> String {
    let key = normalize_path(path);
    let salted = if attempt == 0 { key } else { format!("{key}#{attempt}") };
    format!("wt-{:014x}", cyrb53(&salted, 0))
}

/// `mergeWorktrees`: the stored worktrees updated from a successful listing, the project root
/// left out. Kept entries keep their id; new ones get a path-derived id stamped `now`.
#[must_use]
pub fn merge_worktrees(stored: &[Worktree], listed: &[Listed], project_path: &str, now: &str) -> Vec<Worktree> {
    let root = normalize_path(project_path);
    let mut by_key: Vec<(String, &Listed)> = Vec::new();
    for entry in listed {
        let key = normalize_path(&entry.path);
        if key == root || by_key.iter().any(|(k, _)| *k == key) {
            continue;
        }
        by_key.push((key, entry));
    }
    let outside = |w: &mut Worktree, flag: bool| w.outside_project_root = flag.then_some(true);
    let mut out: Vec<Worktree> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for worktree in stored {
        let key = normalize_path(&worktree.path);
        let Some((_, entry)) = by_key.iter().find(|(k, _)| *k == key) else {
            continue;
        };
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let mut next = worktree.clone();
        next.branch.clone_from(&entry.branch);
        next.name.clone_from(&entry.name);
        outside(&mut next, entry.outside_project_root);
        out.push(next);
    }
    for (key, entry) in &by_key {
        if seen.contains(key) {
            continue;
        }
        let mut attempt = 0;
        let mut id = worktree_id_for_path(&entry.path, attempt);
        while out.iter().any(|w| w.id == id) {
            attempt += 1;
            id = worktree_id_for_path(&entry.path, attempt);
        }
        let mut created = Worktree {
            id,
            name: entry.name.clone(),
            branch: entry.branch.clone(),
            path: entry.path.clone(),
            created_at: now.to_owned(),
            outside_project_root: None,
        };
        outside(&mut created, entry.outside_project_root);
        out.push(created);
    }
    out
}

/// `activeWorktreeOf`: the listed worktree the Workspace-switcher pick names, or None for the
/// project folder (no pick, a pruned one or one outside the project root).
#[must_use]
pub fn active_worktree<'a>(project: &'a Project, pick: Option<&str>) -> Option<&'a Worktree> {
    let key = normalize_path(pick?);
    if key.is_empty() {
        return None;
    }
    project
        .client
        .worktrees
        .iter()
        .flatten()
        .find(|w| normalize_path(&w.path) == key && w.outside_project_root != Some(true))
}

/// `worktreeLabel`: the branch, else the name.
#[must_use]
pub fn worktree_label(worktree: &Worktree) -> &str {
    if worktree.branch.is_empty() { &worktree.name } else { &worktree.branch }
}

/// `OUTSIDE_PROJECT_ROOT_REASON`.
pub const OUTSIDE_PROJECT_ROOT_REASON: &str = "Outside the project folder; open it on the desktop app.";

/// Why the launcher's Existing worktree item is unavailable (`existingDisabledReason`).
#[must_use]
pub fn existing_reason(worktrees: &[Worktree]) -> Option<&'static str> {
    if worktrees.is_empty() {
        Some("No worktrees yet")
    } else if worktrees.iter().all(|w| w.outside_project_root == Some(true)) {
        Some(OUTSIDE_PROJECT_ROOT_REASON)
    } else {
        None
    }
}

/// `/worktree/resolve-base-branch` (`BaseBranchInfo`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseInfo {
    pub default_base: String,
    #[serde(default)]
    pub current_branch: Option<String>,
    #[serde(default)]
    pub is_detached: bool,
}

/// `useBaseBranchChoices`' options: the current branch first (marked), the default, the
/// project's branch, then the local branches, each once.
#[must_use]
pub fn base_options(info: Option<&BaseInfo>, project_branch: Option<&str>, branches: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |value: Option<&str>, current: bool| {
        let Some(value) = value.filter(|v| !v.is_empty()) else { return };
        if out.iter().any(|(v, _)| v == value) {
            return;
        }
        let label = if current { format!("{value} (current)") } else { value.to_owned() };
        out.push((value.to_owned(), label));
    };
    add(info.and_then(|i| i.current_branch.as_deref()), true);
    add(info.map(|i| i.default_base.as_str()), false);
    add(project_branch, true);
    for b in branches {
        add(Some(b), false);
    }
    out
}

/// A launch worktree's name and branch: `chat/{id}`, then `-2` on the one collision retry.
#[must_use]
pub fn launch_names(id: &str, retry: bool) -> (String, String) {
    if retry { (format!("{id}-2"), format!("chat/{id}-2")) } else { (id.to_owned(), format!("chat/{id}")) }
}

/// The create refusals a launch retries once under a `-2` name (stale state of a crashed run).
#[must_use]
pub fn is_collision(code: &str) -> bool {
    matches!(code, "WORKTREE_EXISTS" | "BRANCH_EXISTS" | "BRANCH_ALREADY_HAS_WORKTREE")
}

#[cfg(test)]
#[path = "worktrees_tests.rs"]
mod tests;
