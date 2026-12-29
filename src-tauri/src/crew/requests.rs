//! Durable approval history. Never persist raw tool arguments; the only free
//! text kept is the redacted title, and the text of an edit until it reached
//! the chat. A pending request also holds the member's draft and what is strange
//! in it, and a queued edit the draft it replaces, in memory only. A member that
//! is asked to look again: [`look_again`].
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use troupe_crew_words::talks::Talk;

use super::approvals::GuardContext;
use super::check::{Found, Taught};
use super::draft::{DraftText, MAX_DRAFT_BYTES};
use super::follow_up::FollowUpPrompt;
use super::secrets::contains_secret;
use super::store::now_ms;
use super::CrewError;
use crate::acp::atomic_file;

mod look_again;

pub(crate) use look_again::ToLookAgain;
use look_again::Check;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Pending,
    Answered,
    Expired,
    AutoAllowed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestAnswer {
    pub option_id: Option<String>,
    pub at: u64,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub edited: bool,
    /// When the member was asked to look again, for a no that asks for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_at: Option<u64>,
    /// Only for an edit and a check: whether its prompt reached the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
}

/// What became of the prompt of an edit or a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUp {
    Queued,
    Delivered,
    NotDelivered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub request_id: String,
    pub agent_id: String,
    pub session_id: String,
    /// The turn that began the work the agent asked in: `crew-<turnId>` for a
    /// group's turn or a hand-off. `None` when the host knows of no turn, and
    /// in entries of older hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub member_id: Option<String>,
    pub created_at: u64,
    pub tool_call_id: String,
    pub kind: Option<String>,
    pub title: String,
    pub tool_name: Option<String>,
    pub mcp_server: Option<String>,
    pub options: Vec<Value>,
    pub preview: String,
    /// The exact message a member's tool is about to send, while the request
    /// is pending. Never saved: [`RequestStore::view`] adds it for clients.
    #[serde(skip)]
    pub draft: Option<DraftText>,
    /// The `crew_always_asks` id of the guard that sent this to the user.
    #[serde(default)]
    pub always_asks: Option<String>,
    /// The rule that allowed it. `None` for one the member's own setting
    /// allowed, and in entries of older hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    /// No rule from an offer covers this call, and a yes to it counts toward
    /// none: the host does not recognise it as harmless (`super::harmless`),
    /// or its arguments decide what the tool does. Clients do not get it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beyond_offer: bool,
    /// What is strange in it, while it is pending. Never saved, as `draft`.
    #[serde(skip)]
    pub found: Found,
    /// The member would have done this without asking, if the user had seen in
    /// Troupe what they wrote on their phone in this talk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unseen: Option<Talk>,
    pub state: RequestState,
    pub answer: Option<RequestAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<u64>,
}

impl ApprovalRequest {
    /// Take the draft from the request's own input, for a member's request
    /// that is about to wait for the user. Streamed updates of a call may
    /// carry partial input, so their text is never used, but for those that
    /// `DriverState::fill_in_arguments` puts into the request.
    pub fn attach_draft(&mut self, raw: Option<&Value>) {
        let waits = self.member_id.is_some() && self.state == RequestState::Pending;
        self.draft = raw.filter(|_| waits)
            .and_then(|raw| DraftText::for_call(self.kind.as_deref(), self.tool_name.as_deref(), raw));
    }

    /// Whether a person chose an option that allows it.
    fn is_allowed(&self) -> bool {
        self.is_yes(self.answer.as_ref().and_then(|answer| answer.option_id.as_deref()))
    }

    /// Whether `chosen` is an option that allows it.
    fn is_yes(&self, chosen: Option<&str>) -> bool {
        let chosen = chosen.and_then(|id| self.options.iter().find(|o| o["optionId"] == id));
        chosen.and_then(|o| o["kind"].as_str()).is_some_and(|kind| kind.starts_with("allow"))
    }

    /// The request as clients see it.
    fn view(&self) -> Value {
        let mut view = serde_json::to_value(self).unwrap_or(Value::Null);
        let draft = self.draft.as_ref().filter(|_| self.state == RequestState::Pending);
        view["draft"] = json!(draft.map(DraftText::as_str));
        if let Some(fields) = view.as_object_mut() {
            fields.remove("beyondOffer");
            if self.state == RequestState::Pending { self.found.add_to(fields); }
            if self.can_look_again() { fields.insert("canCheck".into(), json!(true)); }
        }
        view
    }

    /// When a queued edit or check is given up; `None` when none is queued.
    pub(super) fn edit_deadline(&self) -> Option<u64> {
        let answer = self.answer.as_ref()?;
        (answer.follow_up == Some(FollowUp::Queued)).then(|| answer.check_at.unwrap_or(answer.at).saturating_add(MAX_EDIT_AGE_MS))
    }

    pub(super) fn resolved_at(&self) -> u64 {
        self.resolved_at.unwrap_or_else(|| self.answer.as_ref().map_or(self.created_at, |answer| answer.at))
    }

    pub fn option(&self, kind: &str) -> Option<String> {
        self.options.iter().find(|o| o["kind"] == kind)
            .and_then(|o| o["optionId"].as_str()).map(str::to_string)
    }
}

/// A call that a chat asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// See [`ApprovalRequest::turn_id`].
    pub(crate) turn: Option<String>,
    pub(crate) call: String,
    /// It may have run. One that was refused, or that nobody answered, did not.
    pub(crate) was_let: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Ledger {
    version: u32,
    requests: Vec<ApprovalRequest>,
    /// The text of each edit whose follow-up is still queued, by request id.
    /// Never part of [`RequestStore::view`]. It is saved so a restart can
    /// send it, unless it may hold a secret: then it stays in memory only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", serialize_with = "without_secrets")]
    edits: BTreeMap<String, String>,
    /// What members are asked to look at again, by request id: from before the
    /// request is answered until the chat took it. See [`look_again`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    checks: BTreeMap<String, Check>,
    /// Each rule offer a person answered, by its id, with the time of the
    /// newest yes it was made from. Older yeses make no offer again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    offers: BTreeMap<String, u64>,
}

/// Most answered offers that are kept, the newest ones.
const MAX_ANSWERED_OFFERS: usize = 500;

fn without_secrets<S: Serializer>(edits: &BTreeMap<String, String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_map(edits.iter().filter(|(_, text)| !contains_secret(text)))
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

pub struct RequestStore {
    path: PathBuf,
    ledger: Mutex<Ledger>,
    writer: Mutex<()>,
    listeners: Mutex<Vec<Listener>>,
    /// The chats that have a task sending their queued edits, and whether the
    /// edit goes before the turns the crew starts there. Locked before
    /// `ledger`, never while holding it.
    sending: Mutex<HashMap<String, bool>>,
    /// By request id, the entry of a group that shows a request of late work
    /// (`rooms::shown_in`). Locked after `ledger`, and not saved: what a stopped
    /// host left waiting is over.
    entries: Mutex<HashMap<String, String>>,
    /// What the host found in the call of a request, by its id, for a rule that
    /// is turned on while it waits (`super::waiting`). Kept like `entries`.
    checks: Mutex<HashMap<String, GuardContext>>,
    /// The draft of each request whose edit is queued, by its id. Not saved:
    /// without it the edit teaches no address (`super::check::Known::edits`).
    drafts: Mutex<HashMap<String, DraftText>>,
}

const LEDGER_VERSION: u32 = 1;

/// How long after its answer an edit may still be sent.
pub(super) const MAX_EDIT_AGE_MS: u64 = 24 * 60 * 60 * 1000;

/// Most draft text all pending requests hold together, as JSON. Every change
/// sends every pending request to every watcher.
const MAX_PENDING_DRAFT_BYTES: usize = 8 * MAX_DRAFT_BYTES;

/// Add an entry, without its draft when the pending ones hold enough text.
fn push(ledger: &mut Ledger, mut request: ApprovalRequest) {
    let held = ledger.requests.iter().filter_map(|r| r.draft.as_ref())
        .map(DraftText::wire_bytes).fold(0, usize::saturating_add);
    if request.draft.as_ref().is_some_and(|draft| held.saturating_add(draft.wire_bytes()) > MAX_PENDING_DRAFT_BYTES) {
        log::info!("[crew-approvals] draft left out; pending drafts are at their size limit");
        request.draft = None;
    }
    ledger.requests.push(request);
}

fn empty() -> Ledger {
    Ledger { version: LEDGER_VERSION, requests: vec![], edits: BTreeMap::new(), checks: BTreeMap::new(), offers: BTreeMap::new() }
}

/// Load the ledger. It is history only, so it never blocks delivery: a file
/// that cannot be read, parsed or understood is set aside and a fresh,
/// writable ledger starts.
fn load(path: &Path) -> Ledger {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return empty(),
        Err(_) => {
            let aside = path.with_file_name(format!("crew-requests.json.unreadable-{}", now_ms()));
            if std::fs::rename(path, &aside).is_ok() {
                log::warn!("[crew-approvals] unreadable ledger moved aside; starting fresh");
            } else {
                log::warn!("[crew-approvals] unreadable ledger could not be moved aside; starting fresh");
            }
            return empty();
        }
    };
    match serde_json::from_slice::<Ledger>(&bytes) {
        Ok(ledger) if ledger.version == LEDGER_VERSION => ledger,
        _ => {
            if atomic_file::backup_corrupt(path, &bytes).is_ok() {
                // Left in place, an edited text in it would outlast the copy.
                if std::fs::remove_file(path).is_err() { log::warn!("[crew-approvals] the backed up ledger could not be removed"); }
                log::warn!("[crew-approvals] corrupt or unknown-version ledger backed up; starting fresh");
            } else {
                log::warn!("[crew-approvals] corrupt or unknown-version ledger could not be backed up; starting fresh");
            }
            empty()
        }
    }
}

/// Remove set-aside copies of the ledger that may still hold the text of an
/// edit, once no edit in them could be sent any more. The other copies stay,
/// but not one that cannot be read: it may hold such a text.
fn drop_old_copies(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        let is_copy = path.file_name().and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("crew-requests.json.corrupt-") || name.starts_with("crew-requests.json.unreadable-"));
        if !is_copy { continue; }
        let age = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok()
            .and_then(|written| now.duration_since(written).ok());
        if age.is_none_or(|age| age.as_millis() < u128::from(MAX_EDIT_AGE_MS)) { continue; }
        let holds_edits = std::fs::read(&path).ok()
            .is_none_or(|bytes| String::from_utf8_lossy(&bytes).contains("\"edits\""));
        if !holds_edits { continue; }
        match std::fs::remove_file(&path) {
            Ok(()) => log::info!("[crew-approvals] removed an old ledger copy that held edited text"),
            Err(_) => log::warn!("[crew-approvals] an old ledger copy that held edited text could not be removed"),
        }
    }
}

/// Ledgers of earlier builds were created readable by other users.
fn make_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let shared = std::fs::symlink_metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o077 != 0);
        if shared && std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).is_err() {
            log::warn!("[crew-approvals] ledger permissions could not be tightened");
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Keep all pending entries and queued edits, and the newest 500 other
/// resolved entries for at most seven days. A resolved entry loses its draft
/// and what was found in it, and an edit its text once its follow-up is no longer queued.
fn prune(ledger: &mut Ledger) {
    for request in &mut ledger.requests {
        if request.state != RequestState::Pending { (request.draft, request.found) = (None, Found::default()); }
    }
    let mut resolved = 0;
    let cutoff = now_ms().saturating_sub(7 * 24 * 60 * 60 * 1000);
    ledger.requests.sort_by_key(ApprovalRequest::resolved_at);
    ledger.requests.reverse();
    ledger.requests.retain(|r| {
        if r.state == RequestState::Pending || r.edit_deadline().is_some() { return true; }
        resolved += 1;
        resolved <= 500 && (resolved <= 50 || r.resolved_at() >= cutoff)
    });
    ledger.requests.reverse();
    while ledger.offers.len() > MAX_ANSWERED_OFFERS {
        let Some(oldest) = ledger.offers.iter().min_by_key(|(_, at)| **at).map(|(id, _)| id.clone()) else { break };
        ledger.offers.remove(&oldest);
    }
    let Ledger { requests, edits, checks, .. } = ledger;
    edits.retain(|id, _| requests.iter().any(|r| r.request_id == *id && r.edit_deadline().is_some()));
    checks.retain(|id, _| requests.iter().any(|r| r.request_id == *id && r.keeps_check()));
}

/// Boot: a queued edit whose text was not kept, or whose time is over, will
/// not be sent any more. Returns how many.
fn give_up_edits(ledger: &mut Ledger, now: u64) -> usize {
    let mut lost = 0;
    let Ledger { requests, edits, checks, .. } = ledger;
    for request in requests {
        let Some(deadline) = request.edit_deadline() else { continue };
        let has_text = edits.contains_key(&request.request_id) || checks.contains_key(&request.request_id);
        if deadline > now && has_text { continue; }
        if let Some(answer) = &mut request.answer {
            answer.follow_up = Some(FollowUp::NotDelivered);
            lost += 1;
        }
    }
    lost
}

impl RequestStore {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("crew-requests.json");
        make_private(&path);
        drop_old_copies(dir, SystemTime::now());
        let mut ledger = load(&path);
        let mut expired = 0;
        let Ledger { requests, checks, .. } = &mut ledger;
        for entry in requests {
            if entry.state == RequestState::Pending {
                entry.run_out(checks);
                expired += 1;
            }
        }
        let lost = give_up_edits(&mut ledger, now_ms());
        let store = Self { path, ledger: Mutex::new(ledger), writer: Mutex::new(()), listeners: Mutex::new(vec![]), sending: Mutex::new(HashMap::new()), entries: Mutex::default(), checks: Mutex::default(), drafts: Mutex::default() };
        if expired > 0 || lost > 0 {
            if store.change(|_| Ok(())).is_err() {
                log::warn!("[crew-approvals] boot expiry could not be saved");
            }
            log::info!("[crew-approvals] boot: expired {expired} requests, gave up {lost} follow-ups");
        }
        store
    }

    /// See [`drop_old_copies`].
    pub(super) fn drop_old_copies(&self) {
        if let Some(dir) = self.path.parent() { drop_old_copies(dir, SystemTime::now()); }
    }

    /// Call `listener` with the new view after every change. The writer stays
    /// locked meanwhile, so a listener must not change this store.
    pub fn on_change(&self, listener: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    pub fn view(&self) -> Value {
        let ledger = self.ledger.lock();
        let pending = ledger.requests.iter().filter(|r| r.state == RequestState::Pending);
        let resolved = ledger.requests.iter().rev().filter(|r| r.state != RequestState::Pending).take(50);
        let entries = self.entries.lock();
        let requests = pending.chain(resolved).map(|request| {
            let mut view = request.view();
            if let Some(entry) = entries.get(&request.request_id) { view["entryId"] = json!(entry); }
            view
        });
        json!({"requests": requests.collect::<Vec<_>>()})
    }

    /// The entry `entry` of a group shows the request `id`, which is recorded
    /// next.
    pub fn show_in(&self, id: &str, entry: String) {
        let ledger = self.ledger.lock();
        let mut entries = self.entries.lock();
        // Not every time: another request may be about to be recorded.
        if entries.len() >= 100 { entries.retain(|id, _| ledger.requests.iter().any(|r| r.request_id == *id)); }
        entries.insert(id.to_string(), entry);
    }

    /// The request `id`, which is recorded next, was checked with `checks`.
    pub fn keep_checks(&self, id: &str, checks: GuardContext) {
        let ledger = self.ledger.lock();
        let mut kept = self.checks.lock();
        if kept.len() >= 100 { kept.retain(|id, _| ledger.requests.iter().any(|r| r.request_id == *id)); }
        kept.insert(id.to_string(), checks);
    }

    /// The requests that wait, oldest first, with their checks.
    pub(super) fn waiting(&self) -> Vec<(ApprovalRequest, GuardContext)> {
        let ledger = self.ledger.lock();
        let kept = self.checks.lock();
        let pending = ledger.requests.iter().filter(|r| r.state == RequestState::Pending);
        pending.filter_map(|r| Some((r.clone(), kept.get(&r.request_id)?.clone()))).collect()
    }

    /// The host answered the request `id` because of the rule `rule`, and no
    /// person did.
    pub(super) fn let_through(&self, id: &str, rule: &str) {
        let update = |ledger: &mut Ledger| {
            let request = ledger.requests.iter_mut().find(|r| r.request_id == id);
            // A handoff that failed is over.
            if let Some(request) = request.filter(|r| r.state != RequestState::Expired) {
                request.state = RequestState::AutoAllowed;
                request.rule_id = Some(rule.to_string());
                request.answer = None;
                request.resolved_at = Some(now_ms());
            }
        };
        if self.change(|ledger| { update(ledger); Ok(()) }).is_err() {
            self.apply_live(update);
            log::warn!("[crew-approvals] that a rule let a waiting request through could not be saved");
        }
    }

    /// The pending entry, without its draft and its findings: a caller may outlive the wait.
    pub fn pending(&self, id: &str) -> Result<ApprovalRequest, CrewError> {
        self.ledger.lock().requests.iter().find(|r| r.request_id == id && r.state == RequestState::Pending)
            .map(|r| ApprovalRequest { draft: None, found: Found::default(), ..r.clone() })
            .ok_or_else(|| CrewError::Invalid("unknown or non-pending requestId".into()))
    }

    /// Reads the waiting request `id`, with all that [`Self::pending`] leaves
    /// out. `None` when it does not wait.
    pub(super) fn read_waiting<T>(&self, id: &str, read: impl FnOnce(&ApprovalRequest) -> T) -> Option<T> {
        let ledger = self.ledger.lock();
        ledger.requests.iter().find(|r| r.request_id == id && r.state == RequestState::Pending).map(read)
    }

    /// The draft of the waiting request `id`. An answer takes it away.
    pub fn waiting_draft(&self, id: &str) -> Option<DraftText> {
        self.read_waiting(id, |request| request.draft.clone()).flatten()
    }

    /// Whether a yes to the request `id` counts only where its whole card is
    /// seen. `false` says nothing else about it.
    pub fn needs_screen(&self, id: &str) -> bool {
        self.read_waiting(id, |request| request.found.needs_screen()).unwrap_or(false)
    }

    /// Whether `option` is a yes to the request `id` that does not count from
    /// somebody who has not seen its card.
    pub fn is_blind_yes(&self, id: &str, option: &str) -> bool {
        self.read_waiting(id, |request| request.found.needs_screen() && request.is_yes(Some(option))).unwrap_or(false)
    }

    /// The chat of the waiting request `id`, and what `option` as its answer
    /// makes known. `None` when that is no yes.
    pub(super) fn taught_by(&self, id: &str, option: Option<&str>) -> Option<(String, Arc<Taught>)> {
        let taught = |r: &ApprovalRequest| r.is_yes(option).then(|| (r.session_id.clone(), r.found.taught()));
        self.read_waiting(id, taught).flatten()
    }

    pub fn expire(&self, ids: &[String]) -> Result<(), CrewError> {
        if ids.is_empty() { return Ok(()); }
        let expire = |ledger: &mut Ledger| {
            let Ledger { requests, checks, .. } = ledger;
            for request in requests {
                if matches!(request.state, RequestState::Pending | RequestState::AutoAllowed) && ids.contains(&request.request_id) {
                    request.run_out(checks);
                }
            }
        };
        let result = self.change(|ledger| { expire(ledger); Ok(()) });
        if result.is_err() {
            // Responders are already dead: publish truthful live state even
            // when disk sync fails. Boot expiry repairs the durable copy.
            self.apply_live(expire);
        }
        result
    }

    /// Whether [`Self::expire`] has anything to do for one of `ids`.
    pub fn holds_open(&self, ids: &[String]) -> bool {
        self.ledger.lock().requests.iter()
            .any(|r| matches!(r.state, RequestState::Pending | RequestState::AutoAllowed) && ids.contains(&r.request_id))
    }

    /// Run `f` while the ledger file is busy, as on a slow disk.
    #[cfg(test)]
    pub(crate) fn while_writing<R>(&self, f: impl FnOnce() -> R) -> R {
        let _writer = self.writer.lock();
        f()
    }

    /// The turn the request `id` was raised for. `None` when it is not here.
    pub fn turn_of(&self, id: &str) -> Option<Option<String>> {
        let ledger = self.ledger.lock();
        ledger.requests.iter().find(|r| r.request_id == id).map(|r| r.turn_id.clone())
    }

    /// Reads the entries, oldest first, and the answered offers.
    pub(super) fn read<T>(&self, read: impl FnOnce(&[ApprovalRequest], &BTreeMap<String, u64>) -> T) -> T {
        let ledger = self.ledger.lock();
        read(&ledger.requests, &ledger.offers)
    }

    /// Whether a person refused something that was asked in the turn `turn`.
    /// An edit is not a refusal, and neither is a check.
    pub(super) fn refused_in(&self, turn: &str) -> bool {
        let refused = |r: &ApprovalRequest| r.answer.as_ref().is_some_and(|answer| !answer.edited && answer.check_at.is_none() && !r.is_allowed());
        self.ledger.lock().requests.iter().any(|r| r.turn_id.as_deref() == Some(turn) && refused(r))
    }

    /// What the chat `session` asked for, and whether each was let through. An
    /// edit counts as one that was: its text went out another way.
    pub(super) fn asked_in(&self, session: &str) -> Vec<Asked> {
        let asked = |r: &ApprovalRequest| Asked {
            turn: r.turn_id.clone(),
            call: r.tool_call_id.clone(),
            was_let: r.state == RequestState::AutoAllowed || r.is_allowed() || r.answer.as_ref().is_some_and(|answer| answer.edited),
        };
        self.ledger.lock().requests.iter().filter(|r| r.session_id == session).map(asked).collect()
    }

    /// Notes that a person answered these offers: their ids, each with the
    /// time of its newest yes.
    pub(super) fn answer_offers(&self, answered: BTreeMap<String, u64>) -> Result<(), CrewError> {
        self.change(|ledger| { ledger.offers.extend(answered); Ok(()) })
    }

    pub fn is_expired(&self, id: &str) -> bool {
        self.ledger.lock().requests.iter().any(|r| r.request_id == id && r.state == RequestState::Expired)
    }

    /// Add an entry. A failed write still keeps it in memory and tells
    /// watchers, so a disk problem never hides a request from the user.
    pub fn insert(&self, request: ApprovalRequest) -> Result<(), CrewError> {
        let id = request.request_id.clone();
        let live = request.clone();
        let result = self.change(|ledger| {
            push(ledger, request);
            Ok(())
        });
        if result.is_err() {
            // A landed-but-unsynced write already holds the entry.
            self.apply_live(|ledger| {
                if !ledger.requests.iter().any(|r| r.request_id == id) { push(ledger, live); }
            });
        }
        result
    }

    /// Record a request the user is about to see. Never fails: delivery must
    /// not depend on this ledger. `still_pending` re-checks, after the write,
    /// that the responder was not drained meanwhile; a drain that ran before
    /// the entry existed could not expire it, so it is expired here.
    pub fn record_delivery(&self, request: ApprovalRequest, still_pending: impl FnOnce() -> bool) {
        let id = request.request_id.clone();
        if self.insert(request).is_err() {
            log::warn!("[crew-approvals] request kept in memory only; ledger write failed");
        }
        if !still_pending() && self.expire(std::slice::from_ref(&id)).is_err() {
            log::warn!("[crew-approvals] drained request expiry could not be saved");
        }
    }

    /// The chats that have an edit still to be sent.
    pub(super) fn chats_with_queued_edits(&self) -> BTreeSet<String> {
        self.ledger.lock().requests.iter().filter(|r| r.edit_deadline().is_some())
            .map(|r| r.session_id.clone()).collect()
    }

    /// Become the one task that sends the queued edits of chat `session`.
    /// False while another one is: it takes an edit queued before this call.
    pub(super) fn claim_edits(&self, session: &str) -> bool {
        match self.sending.lock().entry(session.to_string()) {
            Entry::Occupied(_) => false,
            Entry::Vacant(free) => { free.insert(true); true }
        }
    }

    /// Whether a turn the crew starts, for a group, a routine or an idea, has
    /// to wait for an edit of chat `session`: the edit belongs to the work the
    /// chat just did, and a queue that is woken by each free chat would always
    /// be there first.
    pub(super) fn edit_goes_first(&self, session: &str) -> bool {
        self.sending.lock().get(session).copied().unwrap_or(false)
    }

    /// Chat `session` refused its edit for another reason than a running
    /// turn: the crew's turns no longer wait for that one.
    pub(super) fn edit_refused(&self, session: &str) {
        if let Some(goes_first) = self.sending.lock().get_mut(session) { *goes_first = false; }
    }

    /// The edit or check of chat `session` that was answered first, with its
    /// prompt. The claim ends with the last one.
    pub(super) fn next_edit(&self, session: &str) -> Option<(ApprovalRequest, FollowUpPrompt)> {
        let mut sending = self.sending.lock();
        let ledger = self.ledger.lock();
        let next = ledger.requests.iter().filter(|r| r.session_id == session)
            .filter_map(|r| Some((r.edit_deadline()?, r, ledger.prompt_of(r)?)))
            .min_by_key(|(deadline, ..)| *deadline)
            .map(|(_, request, prompt)| (request.clone(), prompt));
        if next.is_none() {
            sending.remove(session);
        } else if let Some(goes_first) = sending.get_mut(session) {
            *goes_first = true;
        }
        next
    }

    /// The text the user sent instead of what the request `id` had.
    pub(super) fn edit_of(&self, id: &str) -> Option<String> {
        self.ledger.lock().edits.get(id).cloned()
    }

    /// The request `id`, whose edit was just recorded, had `draft`.
    pub fn keep_draft(&self, id: &str, draft: DraftText) {
        let ledger = self.ledger.lock();
        let mut drafts = self.drafts.lock();
        drafts.insert(id.to_string(), draft);
        drafts.retain(|id, _| ledger.edits.contains_key(id));
    }

    /// See [`Self::keep_draft`]. The turn of the edit asks once.
    pub(super) fn take_draft(&self, id: &str) -> Option<DraftText> {
        self.drafts.lock().remove(id)
    }

    /// Chat `session` was deleted: its queued edits are given up, and their
    /// text with them.
    pub fn chat_deleted(&self, session: &str) {
        let queued = |r: &ApprovalRequest| r.session_id == session && r.edit_deadline().is_some();
        let count = self.ledger.lock().requests.iter().filter(|r| queued(r)).count();
        if count == 0 { return; }
        let give_up = |ledger: &mut Ledger| {
            for request in ledger.requests.iter_mut().filter(|r| queued(r)) {
                if let Some(answer) = &mut request.answer { answer.follow_up = Some(FollowUp::NotDelivered); }
            }
        };
        if self.change(|ledger| { give_up(ledger); Ok(()) }).is_err() {
            self.apply_live(give_up);
            log::warn!("[crew-approvals] the edits of a deleted chat could not be removed from the saved ledger");
        }
        log::info!("[crew-approvals] gave up {count} edited follow-up(s) of a deleted chat");
    }

    /// Note what became of the prompt that `entry` had queued. Its text is
    /// dropped with the write unless it is still queued, or a check that can be
    /// tried again.
    pub(super) fn set_follow_up(&self, entry: &ApprovalRequest, state: FollowUp) {
        let update = |ledger: &mut Ledger| {
            if let Some(answer) = ledger.requests.iter_mut().find(|r| r.is_same_follow_up(entry)).and_then(|r| r.answer.as_mut()) {
                answer.follow_up = Some(state);
            }
        };
        if self.change(|ledger| { update(ledger); Ok(()) }).is_err() {
            self.apply_live(update);
            log::warn!("[crew-approvals] follow-up state could not be saved");
        }
    }

    /// Record an answer. `edit` is the text that replaces the draft; it is
    /// kept in the same write that says its follow-up is queued. A no to a
    /// request whose member was to look again asks for that ([`look_again`]).
    pub fn answer(&self, id: &str, option: Option<String>, device: Option<(String, Option<String>)>, edit: Option<&str>) -> Result<(), CrewError> {
        if !self.ledger.lock().requests.iter().any(|r| r.request_id == id) { return Ok(()); }
        let edited = edit.is_some();
        if edit.is_some_and(contains_secret) {
            log::info!("[crew-approvals] edited text not saved; it may hold a secret");
        }
        let update = |ledger: &mut Ledger| {
            if let Some(request) = ledger.requests.iter_mut().find(|r| r.request_id == id) {
                if request.state == RequestState::Pending {
                    let check = ledger.checks.get(id).filter(|_| !request.is_yes(option.as_deref()));
                    request.take_answer(option.clone(), check);
                }
                if let Some(answer) = &mut request.answer {
                    if let Some((id, name)) = &device {
                        answer.device_id = Some(id.clone());
                        answer.device_name = name.clone();
                    }
                    if edited {
                        answer.edited = true;
                        // Their own words go out instead of a check.
                        if answer.check_at.take().is_some() || answer.follow_up.is_none() {
                            answer.follow_up = Some(FollowUp::Queued);
                        }
                    }
                }
                if let Some(text) = edit { ledger.edits.insert(id.to_string(), text.to_string()); }
            }
        };
        let result = self.change(|ledger| { update(ledger); Ok(()) });
        if result.is_err() { self.apply_live(update); }
        result
    }

    /// Reflect an irreversible responder outcome even if storage is unavailable.
    fn apply_live(&self, update: impl FnOnce(&mut Ledger)) {
        let _writer = self.writer.lock();
        {
            let mut ledger = self.ledger.lock();
            update(&mut ledger);
            prune(&mut ledger);
        }
        let view = self.view();
        for listener in self.listeners.lock().iter() { listener(&view); }
    }

    fn change(&self, change: impl FnOnce(&mut Ledger) -> Result<(), CrewError>) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.ledger.lock().clone();
        change(&mut next)?;
        prune(&mut next);
        let bytes = serde_json::to_vec(&next).map_err(|_| CrewError::Io("encoding approvals failed".into()))?;
        let durable = match atomic_file::replace_private_tracked(&self.path, &bytes) {
            Ok(()) => true,
            Err(error) if error.landed => {
                log::warn!("[crew-approvals] replacement visible but sync failed");
                false
            }
            Err(_) => {
                log::warn!("[crew-approvals] ledger write failed");
                return Err(CrewError::Io("saving approvals failed".into()));
            }
        };
        *self.ledger.lock() = next;
        let view = self.view();
        for listener in self.listeners.lock().iter() { listener(&view); }
        if durable { Ok(()) } else { Err(CrewError::Io("approval replacement could not be synced".into())) }
    }
}

/// Longest stored preview, in UTF-8 bytes.
const MAX_PREVIEW_BYTES: usize = 2048;
/// Most fields a preview lists of one object.
const MAX_PREVIEW_FIELDS: usize = 12;

fn more_fields(count: usize) -> Value {
    json!({"…": format!("{count} more field{}", if count == 1 { "" } else { "s" })})
}

/// Shape-only preview: arbitrary string values may contain credentials, even
/// under innocuous keys. Keep field structure and sizes, never their contents.
/// Always valid JSON (empty without input): fields left out of an object are
/// counted by one `{"…": "N more fields"}` entry, and the fields of the input
/// itself that are left out for their names by a last `{"hidden": N}`.
pub fn preview(raw: Option<&Value>) -> String {
    fn shown(key: &str) -> bool {
        let key = key.to_ascii_lowercase();
        !["token", "password", "key", "secret", "authorization", "credential"].iter().any(|s| key.contains(s))
    }
    fn summarize(v: &Value, depth: usize) -> Value {
        if depth > 3 { return json!("[nested]"); }
        match v {
            Value::Object(map) => {
                let mut fields: Vec<Value> = map.iter().filter(|(k, _)| shown(k)).take(MAX_PREVIEW_FIELDS)
                    .map(|(k, v)| json!({"fieldBytes": k.len(), "value": summarize(v, depth + 1)})).collect();
                let more = map.keys().filter(|key| shown(key)).count() - fields.len();
                if more > 0 { fields.push(more_fields(more)); }
                Value::Array(fields)
            }
            Value::Array(values) => json!({"items": values.len()}),
            Value::String(s) => json!(format!("[text: {} bytes]", s.len())),
            _ => json!("[scalar]"),
        }
    }
    let Some(raw) = raw else { return String::new(); };
    let Value::Object(map) = raw else { return summarize(raw, 0).to_string(); };
    let mut fields = match summarize(raw, 0) { Value::Array(fields) => fields, _ => vec![] };
    let total = map.keys().filter(|key| shown(key)).count();
    let told = |mut fields: Vec<Value>| {
        fields.push(json!({"hidden": map.len() - total}));
        Value::Array(fields).to_string()
    };
    let text = told(fields.clone());
    if text.len() <= MAX_PREVIEW_BYTES { return text; }
    loop {
        fields.pop();
        let more = total.saturating_sub(fields.len());
        let mut cut = fields.clone();
        cut.push(more_fields(more));
        let text = told(cut);
        if text.len() <= MAX_PREVIEW_BYTES || fields.is_empty() { return text; }
    }
}
