//! The git cache of `stores/git-status-store.ts`: per working copy, the status list, the
//! commit context, the diff stat, the stash and branch lists, the diffs the panel read, and
//! the last failure of each read. Every map is keyed by `normalize_path(cwd)`.
//!
//! The store's actions are async chains of `gitApi` calls. Here each action is a task: `step`
//! starts it and returns [`Effect::Call`]s, the app runs each call against the host
//! (`Call::route`), and feeds the answer back as [`Event::Reply`]. A task that ends returns
//! [`Effect::Settled`] with what the TypeScript promise resolved or rejected with.
//!
//! Also here: `refreshTracked` ([`Event::RefreshTracked`], the all-repo refresh pool in
//! `tracked.rs`), the write block for a working copy that is unresolved for its project
//! (`isGitWriteBlocked`, in `write_block.rs`, applied by [`step_in`]) and
//! `updateStoresWithBranch` ([`Effect::BranchSynced`], for the app to copy the new branch name
//! into the project).

pub mod graph;
pub mod selection;
mod selectors;
mod tasks;
mod tracked;
mod write_block;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Level;
use crate::workspace::normalize_path;

pub use selectors::{Counts, changed_file_count, count_statuses, deepest_tracked_key};
use tasks::Task;
pub use tracked::{TRACKED_REFRESH_CONCURRENCY, TRACKED_REFRESH_TIMEOUT_MS};
pub use write_block::{WRITE_BLOCKED_MESSAGE, is_write_blocked};

/// `DIFF_STAT_MIN_INTERVAL_MS`: a watched diff stat is read at most this often.
pub const DIFF_STAT_MIN_INTERVAL_MS: f64 = 30_000.0;
/// The host's ledger verdict for a commit whose `expectedHead` moved.
pub const PRECONDITION_FAILED: &str = "precondition_failed";
/// The `source` of the store's log lines.
pub const LOG_SOURCE: &str = "git-status-store";

/// One changed file (`GitStatusDetail`). A file both staged and unstaged has two entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusDetail {
    pub path: String,
    /// `modified`, `added`, `deleted`, `renamed`, `untracked`, `conflicted`.
    pub status: String,
    pub staged: bool,
}

/// `GitCommitContext`: what the commit footer needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitContext {
    pub branch: Option<String>,
    pub has_upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    pub staged_count: u32,
    pub has_head: bool,
    pub last_subject: String,
    pub last_body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiffStat {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// `GitDiffStat`: the working tree's line totals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffStat {
    pub added: u32,
    pub removed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileDiffStat>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StashInfo {
    pub index: u32,
    pub name: String,
    pub message: String,
    /// The stash commit: which stash this is, wherever it moves in the list. Not from an older host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// `GitStatusErrors`: the last failure of each read, cleared by its next success.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Errors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_stat: Option<String>,
}

impl Errors {
    fn slot(&mut self, field: ErrorField) -> &mut Option<String> {
        match field {
            ErrorField::Status => &mut self.status,
            ErrorField::CommitContext => &mut self.commit_context,
            ErrorField::DiffStat => &mut self.diff_stat,
        }
    }

    fn is_empty(&self) -> bool {
        self.status.is_none() && self.commit_context.is_none() && self.diff_stat.is_none()
    }
}

#[derive(Clone, Copy)]
enum ErrorField {
    Status,
    CommitContext,
    DiffStat,
}

/// The store's data, as the recorder snapshots it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// The first display path seen per key, usable as a cwd.
    pub paths: BTreeMap<String, String>,
    pub statuses: BTreeMap<String, Vec<StatusDetail>>,
    /// By [`diff_key`]. `""` is the sentinel a failed fetch leaves.
    pub diffs: BTreeMap<String, String>,
    pub diff_errors: BTreeMap<String, String>,
    pub commit_contexts: BTreeMap<String, CommitContext>,
    pub diff_stats: BTreeMap<String, DiffStat>,
    pub errors: BTreeMap<String, Errors>,
    pub stashes: BTreeMap<String, Vec<StashInfo>>,
    pub branches: BTreeMap<String, Vec<String>>,
    pub selected_file: Option<String>,
    pub is_fetching_status: bool,
    pub status_fetch_count: u32,
    #[serde(skip)]
    book: Book,
}

/// The reads of one kind, by working copy: how many started, and the newest that brought a value.
#[derive(Clone, Debug, Default)]
struct Requests(HashMap<String, (u64, u64)>);

impl Requests {
    fn start(&mut self, key: &str) -> u64 {
        let entry = self.0.entry(key.to_owned()).or_default();
        entry.0 += 1;
        entry.0
    }

    /// Whether a newer read already brought its value: this answer is old then.
    fn outdated(&self, key: &str, token: u64) -> bool {
        self.0.get(key).is_some_and(|(_, brought)| *brought > token)
    }

    fn brought(&mut self, key: &str, token: u64) {
        self.0.entry(key.to_owned()).or_default().1 = token;
    }

    /// A write changed what they read: the reads started so far are old.
    fn outdate(&mut self, key: &str) {
        let entry = self.0.entry(key.to_owned()).or_default();
        entry.1 = entry.0 + 1;
    }
}

/// What the store keeps outside its state: request tokens, the HEAD each commit expects,
/// the diff-stat watchers and throttle, and the running tasks.
#[derive(Clone, Debug, Default)]
struct Book {
    status_requests: HashMap<String, u64>,
    context_requests: HashMap<String, u64>,
    diff_stat_requests: Requests,
    stash_requests: Requests,
    branch_requests: Requests,
    diff_versions: HashMap<String, u64>,
    /// `Some("")`: unborn branch. `None`: HEAD could not be read.
    known_heads: HashMap<String, Option<String>>,
    watchers: HashMap<String, u32>,
    last_fetch: HashMap<String, f64>,
    trailing: HashSet<String>,
    tasks: BTreeMap<TaskId, Task>,
    next_task: TaskId,
    tracked: tracked::Tracked,
    /// Bumped whenever `diffs` changes, so a reader rebuilds only then.
    diff_revision: u64,
    /// Bumped whenever a status list, a diff stat or a read error is stored.
    status_revision: u64,
}

pub type TaskId = u64;

/// `fetchDiff`'s options: `notify: false` keeps the cache empty and skips the toast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct FetchDiffOptions {
    #[serde(default)]
    pub notify: Option<bool>,
}

/// A failed host call: the message, and the ledger code when the host gave one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Failure {
    pub fn new(message: impl Into<String>) -> Failure {
        Failure { message: message.into(), code: None }
    }

    /// `String(error)`: the error's name, then its message.
    #[must_use]
    pub fn shown(&self) -> String {
        let name = if self.code.is_some() { "AcpTransportError" } else { "Error" };
        format!("{name}: {}", self.message)
    }

    fn is_precondition_failed(&self) -> bool {
        self.code.as_deref() == Some(PRECONDITION_FAILED)
    }
}

/// What a task's promise settled with: `Ok(None)` resolved with nothing.
pub type Outcome = Result<Option<Value>, Failure>;

/// The store's actions, and the host's answers to the calls they made.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    SetSelectedFile(Option<String>),
    RefreshStatus(String),
    RefreshDiffStat(String),
    /// A ref-counted opt-in to diff-stat reads for the working copy.
    WatchDiffStat(String),
    /// Releases one [`Event::WatchDiffStat`].
    UnwatchDiffStat(String),
    RefreshWorkingCopy(String),
    FetchDiff(String, String, bool, #[serde(default)] Option<FetchDiffOptions>),
    FetchCommitContext(String),
    FetchStashes(String),
    FetchBranches(String),
    StageFile(String, String),
    UnstageFile(String, String),
    DiscardFile(String, String),
    StageFiles(String, Vec<String>),
    UnstageFiles(String, Vec<String>),
    DiscardFiles(String, Vec<String>),
    StageHunk(String, String, String),
    UnstageHunk(String, String, String),
    Commit(String, String, String, bool),
    Push(String),
    StashSave(String, #[serde(default)] Option<String>, #[serde(default)] Option<bool>),
    StashApply(String, u32),
    StashPop(String, u32),
    StashDrop(String, u32),
    /// Drops the stash at this index only while it is still this commit.
    StashDropExact(String, u32, String),
    BranchSwitch(String, String),
    BranchCreate(String, String),
    /// `refreshTracked`: every tracked working copy, a few at a time.
    RefreshTracked,
    /// The host answered a task's [`Call`].
    #[serde(skip)]
    Reply(TaskId, Result<Value, Failure>),
    /// The trailing diff-stat read [`Effect::ScheduleDiffStat`] asked for came due.
    #[serde(skip)]
    DiffStatDue(String),
    /// The timeout [`Effect::ScheduleTrackedTimeout`] asked for came due.
    #[serde(skip)]
    TrackedTimeout(TaskId),
}

/// One `gitApi` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Status { cwd: String },
    DiffStat { cwd: String },
    Diff { cwd: String, path: String, staged: bool },
    CommitContext { cwd: String },
    /// `getLog(cwd, 1)`: the HEAD sha a commit expects.
    Head { cwd: String },
    Stage { cwd: String, path: String },
    Unstage { cwd: String, path: String },
    Discard { cwd: String, path: String },
    StageHunk { cwd: String, path: String, hunk_patch: String },
    UnstageHunk { cwd: String, path: String, hunk_patch: String },
    Commit { cwd: String, summary: String, description: String, amend: bool, expected_head: String },
    Push { cwd: String },
    StashList { cwd: String },
    BranchList { cwd: String },
    StashSave { cwd: String, message: Option<String>, include_untracked: Option<bool> },
    StashApply { cwd: String, index: u32 },
    StashPop { cwd: String, index: u32 },
    StashDrop { cwd: String, index: u32, hash: Option<String> },
    BranchSwitch { cwd: String, name: String },
    CreateBranch { cwd: String, name: String },
}

/// A ledgered call's identity in the host's command ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ledger {
    pub kind: &'static str,
    pub entity: String,
    /// Never reuse an unresolved id: the body carries content the key cannot name.
    pub fresh: bool,
}

/// An HTTP route of `webServerGit`.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub post: bool,
    pub path: String,
    pub body: Option<Value>,
}

impl Call {
    /// The `gitApi` method and its arguments, as the recorder's mock saw them.
    #[must_use]
    pub fn api(&self) -> (&'static str, Vec<Value>) {
        match self {
            Call::Status { cwd } => ("getStatus", vec![json!(cwd)]),
            Call::DiffStat { cwd } => ("getDiffStat", vec![json!(cwd)]),
            Call::Diff { cwd, path, staged } => ("getDiff", vec![json!(cwd), json!(path), json!(staged)]),
            Call::CommitContext { cwd } => ("getCommitContext", vec![json!(cwd)]),
            Call::Head { cwd } => ("getLog", vec![json!(cwd), json!(1)]),
            Call::Stage { cwd, path } => ("stage", vec![json!(cwd), json!(path)]),
            Call::Unstage { cwd, path } => ("unstage", vec![json!(cwd), json!(path)]),
            Call::Discard { cwd, path } => ("discard", vec![json!(cwd), json!(path)]),
            Call::StageHunk { cwd, path, hunk_patch } => ("stageHunk", vec![json!(cwd), json!(path), json!(hunk_patch)]),
            Call::UnstageHunk { cwd, path, hunk_patch } => ("unstageHunk", vec![json!(cwd), json!(path), json!(hunk_patch)]),
            Call::Commit { cwd, summary, description, amend, expected_head } => (
                "commit",
                vec![json!(cwd), json!(summary), json!(description), json!(amend), json!(expected_head)],
            ),
            Call::Push { cwd } => ("push", vec![json!(cwd)]),
            Call::StashList { cwd } => ("stashList", vec![json!(cwd)]),
            Call::BranchList { cwd } => ("branchList", vec![json!(cwd)]),
            Call::StashSave { cwd, message, include_untracked } => {
                ("stashSave", vec![json!(cwd), json!(message), json!(include_untracked)])
            }
            Call::StashApply { cwd, index } => ("stashApply", vec![json!(cwd), json!(index)]),
            Call::StashPop { cwd, index } => ("stashPop", vec![json!(cwd), json!(index)]),
            Call::StashDrop { cwd, index, hash } => {
                ("stashDrop", [json!(cwd), json!(index)].into_iter().chain(hash.as_ref().map(|h| json!(h))).collect())
            }
            Call::BranchSwitch { cwd, name } => ("branchSwitch", vec![json!(cwd), json!(name)]),
            Call::CreateBranch { cwd, name } => ("createBranch", vec![json!(cwd), json!(name)]),
        }
    }

    /// The call for a `gitApi` method and its arguments (the inverse of [`Call::api`]); `None`
    /// for a method or arguments this model does not send.
    #[must_use]
    pub fn from_api(op: &str, args: &[Value]) -> Option<Call> {
        let text = |i: usize| args.get(i).and_then(Value::as_str).map(str::to_owned);
        let cwd = text(0)?;
        let index = || args.get(1).and_then(Value::as_u64).and_then(|i| u32::try_from(i).ok());
        Some(match op {
            "getStatus" => Call::Status { cwd },
            "getDiffStat" => Call::DiffStat { cwd },
            "getDiff" => Call::Diff { cwd, path: text(1)?, staged: args.get(2).and_then(Value::as_bool)? },
            "getCommitContext" => Call::CommitContext { cwd },
            "getLog" if args.get(1).and_then(Value::as_u64) == Some(1) => Call::Head { cwd },
            "stage" => Call::Stage { cwd, path: text(1)? },
            "unstage" => Call::Unstage { cwd, path: text(1)? },
            "discard" => Call::Discard { cwd, path: text(1)? },
            "stageHunk" => Call::StageHunk { cwd, path: text(1)?, hunk_patch: text(2)? },
            "unstageHunk" => Call::UnstageHunk { cwd, path: text(1)?, hunk_patch: text(2)? },
            "commit" => Call::Commit {
                cwd,
                summary: text(1)?,
                description: text(2)?,
                amend: args.get(3).and_then(Value::as_bool)?,
                expected_head: text(4)?,
            },
            "push" => Call::Push { cwd },
            "stashList" => Call::StashList { cwd },
            "branchList" => Call::BranchList { cwd },
            "stashSave" => Call::StashSave { cwd, message: text(1), include_untracked: args.get(2).and_then(Value::as_bool) },
            "stashApply" => Call::StashApply { cwd, index: index()? },
            "stashPop" => Call::StashPop { cwd, index: index()? },
            "stashDrop" => Call::StashDrop { cwd, index: index()?, hash: text(2) },
            "branchSwitch" => Call::BranchSwitch { cwd, name: text(1)? },
            "createBranch" => Call::CreateBranch { cwd, name: text(1)? },
            _ => return None,
        })
    }

    /// How the host ledgers this call (`LEDGERED_ROUTES` in `lib/ipc/http.ts`): its command
    /// kind, the entity key a retry of the same intent is journaled under, and whether every
    /// send takes a new id. `None` for a route the host does not ledger.
    #[must_use]
    pub fn ledger(&self) -> Option<Ledger> {
        let key = |fields: &[&str]| serde_json::to_string(fields).unwrap_or_default();
        let (kind, entity, fresh) = match self {
            Call::Discard { cwd, path } => ("git_discard", key(&[cwd, path]), false),
            Call::StageHunk { cwd, path, .. } => ("git_stage_hunk", key(&[cwd, path]), true),
            Call::UnstageHunk { cwd, path, .. } => ("git_unstage_hunk", key(&[cwd, path]), true),
            Call::Commit { cwd, .. } => ("git_commit", cwd.clone(), true),
            Call::CreateBranch { cwd, name } => ("git_create_branch", key(&[cwd, name, ""]), false),
            Call::StashSave { cwd, .. } => ("git_stash_save", cwd.clone(), true),
            Call::StashApply { cwd, index } => ("git_stash_apply", key(&[cwd, &index.to_string()]), false),
            Call::StashPop { cwd, index } => ("git_stash_pop", key(&[cwd, &index.to_string()]), false),
            Call::StashDrop { cwd, index, hash: None } => ("git_stash_drop", key(&[cwd, &index.to_string()]), false),
            Call::StashDrop { cwd, index, hash: Some(hash) } => ("git_stash_drop", key(&[cwd, &index.to_string(), hash]), false),
            _ => return None,
        };
        Some(Ledger { kind, entity, fresh })
    }

    /// The server route `webServerGit` sends this call to.
    #[must_use]
    pub fn route(&self) -> Route {
        let post = |path: &str, body: Value| Route { post: true, path: path.to_owned(), body: Some(body) };
        let get = |path: &str, cwd: &str| Route {
            post: false,
            path: format!("{path}?cwd={}", encode_component(cwd)),
            body: None,
        };
        match self {
            Call::Status { cwd } => post("/git/status", json!({ "cwd": cwd })),
            Call::DiffStat { cwd } => post("/git/diff-stat", json!({ "cwd": cwd })),
            Call::Diff { cwd, path, staged } => post("/git/diff", json!({ "cwd": cwd, "path": path, "staged": staged })),
            Call::CommitContext { cwd } => post("/git/commit-context", json!({ "cwd": cwd })),
            Call::Head { cwd } => post("/git/log", json!({ "cwd": cwd, "limit": 1 })),
            Call::Stage { cwd, path } => post("/git/stage", json!({ "cwd": cwd, "path": path })),
            Call::Unstage { cwd, path } => post("/git/unstage", json!({ "cwd": cwd, "path": path })),
            Call::Discard { cwd, path } => post("/git/discard", json!({ "cwd": cwd, "path": path })),
            Call::StageHunk { cwd, path, hunk_patch } => {
                post("/git/stage-hunk", json!({ "cwd": cwd, "path": path, "hunkPatch": hunk_patch }))
            }
            Call::UnstageHunk { cwd, path, hunk_patch } => {
                post("/git/unstage-hunk", json!({ "cwd": cwd, "path": path, "hunkPatch": hunk_patch }))
            }
            Call::Commit { cwd, summary, description, amend, expected_head } => post(
                "/git/commit",
                json!({ "cwd": cwd, "summary": summary, "description": description, "amend": amend, "expectedHead": expected_head }),
            ),
            Call::Push { cwd } => post("/git/push", json!({ "cwd": cwd })),
            Call::StashList { cwd } => get("/git/stash-list", cwd),
            Call::BranchList { cwd } => get("/git/branch-list", cwd),
            Call::StashSave { cwd, message, include_untracked } => {
                let mut body = json!({ "cwd": cwd });
                if let Some(message) = message {
                    body["message"] = json!(message);
                }
                if let Some(include) = include_untracked {
                    body["includeUntracked"] = json!(include);
                }
                post("/git/stash-save", body)
            }
            Call::StashApply { cwd, index } => post("/git/stash-apply", json!({ "cwd": cwd, "index": index })),
            Call::StashPop { cwd, index } => post("/git/stash-pop", json!({ "cwd": cwd, "index": index })),
            Call::StashDrop { cwd, index, hash: None } => post("/git/stash-drop", json!({ "cwd": cwd, "index": index })),
            Call::StashDrop { cwd, index, hash: Some(hash) } => {
                post("/git/stash-drop", json!({ "cwd": cwd, "index": index, "expectedHash": hash }))
            }
            Call::BranchSwitch { cwd, name } => post("/git/branch-switch", json!({ "cwd": cwd, "name": name })),
            Call::CreateBranch { cwd, name } => post("/git/create-branch", json!({ "cwd": cwd, "branch": name })),
        }
    }
}

/// `encodeURIComponent`.
#[must_use]
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// What a step asks the app to do, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Run `call` and answer with [`Event::Reply`] for `task`.
    Call { task: TaskId, call: Call },
    Log { level: Level, message: String },
    /// `toast.error`.
    Toast { message: String },
    /// `reconcileWorktreeOwnerOf`: re-list the worktrees that own `cwd`.
    ReconcileWorktree { cwd: String },
    /// Send [`Event::DiffStatDue`] at `at` (milliseconds on the step clock).
    ScheduleDiffStat { cwd: String, at: f64 },
    /// Send [`Event::TrackedTimeout`] for `task` at `at` (milliseconds on the step clock): a
    /// tracked refresh still running then gives up its pool slot.
    ScheduleTrackedTimeout { task: TaskId, at: f64 },
    /// `updateStoresWithBranch`: the working copy `cwd` is on branch `name` now; the project
    /// whose folder it is takes the name as its branch.
    BranchSynced { cwd: String, name: String },
    /// An action's task ended.
    Settled { task: TaskId, outcome: Outcome },
}

/// What one step did: the task it started, if any, and the effects.
#[derive(Debug, Default)]
pub struct Step {
    pub task: Option<TaskId>,
    pub effects: Vec<Effect>,
}

/// `diffKey`: the staged and unstaged rows of one file get their own entry.
#[must_use]
pub fn diff_key(cwd: &str, path: &str, staged: bool) -> String {
    format!("{}:{path}:{staged}", normalize_path(cwd))
}

/// Applies one event. `now` is the clock in milliseconds (`Date.now()`).
pub fn step(state: &mut State, event: Event, now: f64) -> Step {
    let mut cx = tasks::Cx { state, effects: Vec::new(), now };
    let task = match event {
        Event::SetSelectedFile(path) => {
            cx.state.selected_file = path;
            None
        }
        Event::WatchDiffStat(cwd) => {
            let key = cx.track(&cwd);
            *cx.state.book.watchers.entry(key).or_default() += 1;
            None
        }
        Event::UnwatchDiffStat(cwd) => {
            let key = normalize_path(&cwd);
            let book = &mut cx.state.book;
            match book.watchers.get(&key).copied().unwrap_or(1) {
                remaining if remaining > 1 => {
                    book.watchers.insert(key, remaining - 1);
                }
                _ => {
                    book.watchers.remove(&key);
                    book.trailing.remove(&key);
                }
            }
            None
        }
        Event::Reply(task, result) => {
            cx.reply(task, result);
            None
        }
        Event::RefreshTracked => {
            cx.refresh_tracked();
            None
        }
        Event::TrackedTimeout(task) => {
            cx.tracked_timeout(task);
            None
        }
        Event::DiffStatDue(cwd) => {
            let key = normalize_path(&cwd);
            if cx.state.book.trailing.remove(&key) {
                cx.start(Task::diff_stat(&cwd), None);
            }
            None
        }
        action => Some(cx.start(Task::of(action), None)),
    };
    Step { task, effects: cx.effects }
}

/// [`step`] with `assertWritable`: a git write in a working copy that is unresolved for its
/// project (a managed worktree folder no listed worktree holds) is refused before any call,
/// its task settling with [`WRITE_BLOCKED_MESSAGE`]. Reads and writes elsewhere step as usual.
pub fn step_in(state: &mut State, event: Event, now: f64, projects: &[crate::projects::Project]) -> Step {
    let Some(cwd) = write_block::write_cwd(&event) else {
        return step(state, event, now);
    };
    if !is_write_blocked(Some(cwd), projects) {
        return step(state, event, now);
    }
    let task = state.book.next_task;
    state.book.next_task += 1;
    let message = format!("[git-status] write blocked for unresolved working copy {}", normalize_path(cwd));
    Step {
        task: Some(task),
        effects: vec![
            Effect::Log { level: Level::Warn, message },
            Effect::Settled { task, outcome: Err(Failure::new(WRITE_BLOCKED_MESSAGE)) },
        ],
    }
}

impl State {
    /// The cached commit context's branch: `None` on a detached HEAD or with nothing read.
    #[must_use]
    pub fn branch(&self, cwd: &str) -> Option<&str> {
        self.commit_contexts.get(&normalize_path(cwd))?.branch.as_deref()
    }

    #[must_use]
    pub fn commit_context(&self, cwd: &str) -> Option<&CommitContext> {
        self.commit_contexts.get(&normalize_path(cwd))
    }

    #[must_use]
    pub fn statuses(&self, cwd: &str) -> &[StatusDetail] {
        self.statuses.get(&normalize_path(cwd)).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn diff_stat(&self, cwd: &str) -> Option<&DiffStat> {
        self.diff_stats.get(&normalize_path(cwd))
    }

    #[must_use]
    pub fn errors(&self, cwd: &str) -> Errors {
        self.errors.get(&normalize_path(cwd)).cloned().unwrap_or_default()
    }

    #[must_use]
    pub fn stashes(&self, cwd: &str) -> &[StashInfo] {
        self.stashes.get(&normalize_path(cwd)).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn branches(&self, cwd: &str) -> &[String] {
        self.branches.get(&normalize_path(cwd)).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn diff(&self, cwd: &str, path: &str, staged: bool) -> Option<&str> {
        self.diffs.get(&diff_key(cwd, path, staged)).map(String::as_str)
    }

    #[must_use]
    pub fn diff_error(&self, cwd: &str, path: &str, staged: bool) -> Option<&str> {
        self.diff_errors.get(&diff_key(cwd, path, staged)).map(String::as_str)
    }

    /// Changes whenever a cached diff is added, replaced or dropped.
    #[must_use]
    pub fn diff_revision(&self) -> u64 {
        self.book.diff_revision
    }

    /// Whether a task is still waiting on the host.
    #[must_use]
    pub fn running(&self, task: TaskId) -> bool {
        self.book.tasks.contains_key(&task)
    }

    /// Changes whenever a status list, a diff stat or a read error is stored, so a reader of
    /// [`State::statuses`], [`State::diff_stat`] and [`State::errors`] rebuilds only then.
    #[must_use]
    pub fn status_revision(&self) -> u64 {
        self.book.status_revision
    }

    /// Records a change to the statuses, diff stats or errors.
    pub fn bump_status_revision(&mut self) {
        self.book.status_revision += 1;
    }

    fn patch_error(&mut self, key: &str, field: ErrorField, message: Option<String>) {
        self.book.status_revision += 1;
        let mut errors = self.errors.remove(key).unwrap_or_default();
        *errors.slot(field) = message;
        if !errors.is_empty() {
            self.errors.insert(key.to_owned(), errors);
        }
    }

    /// Drops one cached diff and its error, so a caller that only needed it once (the commit
    /// message generation) does not keep a large staged diff alive. A read still in flight
    /// for the key still lands.
    pub fn forget_diff(&mut self, cwd: &str, path: &str, staged: bool) {
        let key = diff_key(cwd, path, staged);
        if self.diffs.remove(&key).is_some() {
            self.book.diff_revision += 1;
        }
        self.diff_errors.remove(&key);
    }

    fn invalidate_file_diffs(&mut self, cwd: &str, path: &str) {
        for staged in [true, false] {
            let key = diff_key(cwd, path, staged);
            *self.book.diff_versions.entry(key.clone()).or_default() += 1;
            if self.diffs.remove(&key).is_some() {
                self.book.diff_revision += 1;
            }
            self.diff_errors.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod refresh_props_tests;
#[cfg(test)]
mod tracked_tests;
#[cfg(test)]
mod write_block_tests;
#[cfg(test)]
mod write_block_props_tests;
