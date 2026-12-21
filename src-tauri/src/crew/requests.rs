//! Durable approval history. Never persist raw tool arguments or free text values.
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::store::now_ms;
use super::CrewError;
use crate::acp::atomic_file;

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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub request_id: String,
    pub agent_id: String,
    pub session_id: String,
    pub member_id: Option<String>,
    pub created_at: u64,
    pub tool_call_id: String,
    pub kind: Option<String>,
    pub title: String,
    pub tool_name: Option<String>,
    pub mcp_server: Option<String>,
    pub options: Vec<Value>,
    pub preview: String,
    pub state: RequestState,
    pub answer: Option<RequestAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<u64>,
}

impl ApprovalRequest {
    fn resolved_at(&self) -> u64 {
        self.resolved_at.unwrap_or_else(|| self.answer.as_ref().map_or(self.created_at, |answer| answer.at))
    }

    pub fn option(&self, kind: &str) -> Option<String> {
        self.options.iter().find(|o| o["kind"] == kind)
            .and_then(|o| o["optionId"].as_str()).map(str::to_string)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Ledger {
    version: u32,
    requests: Vec<ApprovalRequest>,
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

pub struct RequestStore {
    path: PathBuf,
    ledger: Mutex<Ledger>,
    writer: Mutex<()>,
    listeners: Mutex<Vec<Listener>>,
    read_only: bool,
}

impl RequestStore {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("crew-requests.json");
        let (mut ledger, read_only) = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Ledger>(&bytes) {
                Ok(ledger) if ledger.version == 1 => (ledger, false),
                _ => {
                    log::warn!("[crew-approvals] unreadable or newer ledger kept read-only");
                    (Ledger { version: 1, requests: vec![] }, true)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Ledger { version: 1, requests: vec![] }, false),
            Err(_) => {
                log::warn!("[crew-approvals] ledger cannot be read; refusing writes");
                (Ledger { version: 1, requests: vec![] }, true)
            }
        };
        let mut expired = 0;
        for entry in &mut ledger.requests {
            if entry.state == RequestState::Pending {
                entry.state = RequestState::Expired;
                entry.resolved_at = Some(now_ms());
                expired += 1;
            }
        }
        let store = Self { path, ledger: Mutex::new(ledger), writer: Mutex::new(()), listeners: Mutex::new(vec![]), read_only };
        if expired > 0 {
            if store.change(|_| Ok(())).is_err() {
                log::warn!("[crew-approvals] boot expiry could not be saved");
            }
            log::info!("[crew-approvals] expired {expired} requests at boot");
        }
        store
    }

    pub fn on_change(&self, listener: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    pub fn view(&self) -> Value {
        let ledger = self.ledger.lock();
        let pending = ledger.requests.iter().filter(|r| r.state == RequestState::Pending);
        let resolved = ledger.requests.iter().rev().filter(|r| r.state != RequestState::Pending).take(50);
        json!({"requests": pending.chain(resolved).collect::<Vec<_>>()})
    }

    pub fn pending(&self, id: &str) -> Result<ApprovalRequest, CrewError> {
        self.ledger.lock().requests.iter().find(|r| r.request_id == id && r.state == RequestState::Pending)
            .cloned().ok_or_else(|| CrewError::Invalid("unknown or non-pending requestId".into()))
    }

    pub fn expire(&self, ids: &[String]) -> Result<(), CrewError> {
        if ids.is_empty() { return Ok(()); }
        let expire = |ledger: &mut Ledger| {
            for request in &mut ledger.requests {
                if matches!(request.state, RequestState::Pending | RequestState::AutoAllowed) && ids.contains(&request.request_id) {
                    request.state = RequestState::Expired;
                    request.resolved_at = Some(now_ms());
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

    pub fn is_expired(&self, id: &str) -> bool {
        self.ledger.lock().requests.iter().any(|r| r.request_id == id && r.state == RequestState::Expired)
    }

    pub fn insert(&self, request: ApprovalRequest) -> Result<(), CrewError> {
        self.change(|ledger| {
            ledger.requests.push(request);
            Ok(())
        })
    }

    pub fn answer(&self, id: &str, option: Option<String>, device: Option<(String, Option<String>)>, edited: bool) -> Result<(), CrewError> {
        if !self.ledger.lock().requests.iter().any(|r| r.request_id == id) { return Ok(()); }
        let update = |ledger: &mut Ledger| {
            if let Some(request) = ledger.requests.iter_mut().find(|r| r.request_id == id) {
                if request.state == RequestState::Pending {
                    let at = now_ms();
                    request.state = RequestState::Answered;
                    request.resolved_at = Some(at);
                    request.answer = Some(RequestAnswer { option_id: option.clone(), at, device_id: None, device_name: None, edited });
                }
                if let Some(answer) = &mut request.answer {
                    if let Some((id, name)) = &device {
                        answer.device_id = Some(id.clone());
                        answer.device_name = name.clone();
                    }
                    answer.edited |= edited;
                }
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
            ledger.requests.sort_by_key(ApprovalRequest::resolved_at);
        }
        let view = self.view();
        for listener in self.listeners.lock().iter() { listener(&view); }
    }

    fn change(&self, change: impl FnOnce(&mut Ledger) -> Result<(), CrewError>) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        if self.read_only { return Err(CrewError::Io("approval ledger is read-only".into())); }
        let mut next = self.ledger.lock().clone();
        change(&mut next)?;
        // Keep all pending and the newest 500 resolved entries for at most seven days.
        let mut resolved = 0;
        let cutoff = now_ms().saturating_sub(7 * 24 * 60 * 60 * 1000);
        next.requests.sort_by_key(ApprovalRequest::resolved_at);
        next.requests.reverse();
        next.requests.retain(|r| {
            if r.state == RequestState::Pending { return true; }
            resolved += 1;
            resolved <= 500 && (resolved <= 50 || r.resolved_at() >= cutoff)
        });
        next.requests.reverse();
        let bytes = serde_json::to_vec(&next).map_err(|_| CrewError::Io("encoding approvals failed".into()))?;
        let durable = match atomic_file::replace_tracked(&self.path, &bytes) {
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

/// Shape-only preview: arbitrary string values may contain credentials, even
/// under innocuous keys. Keep field structure and sizes, never their contents.
pub fn preview(raw: Option<&Value>) -> String {
    fn summarize(v: &Value, depth: usize) -> Value {
        if depth > 3 { return json!("[nested]"); }
        match v {
            Value::Object(map) => Value::Array(map.iter().filter(|(k, _)| {
                let k = k.to_ascii_lowercase();
                !["token", "password", "key", "secret", "authorization", "credential"].iter().any(|s| k.contains(s))
            }).take(12).map(|(k, v)| json!({"fieldBytes": k.len(), "value": summarize(v, depth + 1)})).collect()),
            Value::Array(values) => json!({"items": values.len()}),
            Value::String(s) => json!(format!("[text: {} bytes]", s.len())),
            _ => json!("[scalar]"),
        }
    }
    let mut text = raw.map(|v| summarize(v, 0).to_string()).unwrap_or_default();
    let mut end = text.len().min(2048);
    while !text.is_char_boundary(end) { end -= 1; }
    text.truncate(end);
    text
}
