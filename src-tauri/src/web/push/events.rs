//! Privacy-safe host events shared by every agent transport.
use std::sync::{Arc, Weak, OnceLock};
use parking_lot::Mutex;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind { TurnFinished, PermissionNeeded, QuestionWaiting, DevicePaired }
#[derive(Clone, Debug)]
pub struct Event {
    pub id: String,
    pub chat: Option<String>,
    pub kind: Kind,
    pub created: u64,
    pub excluded_device: Option<String>,
}
pub trait Listener: Send + Sync { fn event(&self, event: Event); }
fn listeners() -> &'static Mutex<Vec<Weak<dyn Listener>>> {
    static LISTENERS: OnceLock<Mutex<Vec<Weak<dyn Listener>>>> = OnceLock::new();
    LISTENERS.get_or_init(Mutex::default)
}
pub fn register(listener: &Arc<dyn Listener>) { listeners().lock().push(Arc::downgrade(listener)); }
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis().min(u64::MAX as u128) as u64
}
pub fn publish(event: Event) {
    let targets: Vec<_> = { let mut all = listeners().lock(); all.retain(|l| l.strong_count() > 0); all.iter().filter_map(Weak::upgrade).collect() };
    for target in targets { target.event(event.clone()); }
}
pub fn agent(sid: Option<&str>, name: &str, payload: &serde_json::Value) {
    let (kind, key) = match name {
        "acp:prompt_complete" if payload["stopReason"] != "cancelled" => (Kind::TurnFinished, "turnId"),
        "acp:permission_request" => (Kind::PermissionNeeded, "requestId"),
        "acp:question_request" => (Kind::QuestionWaiting, "questionId"),
        _ => return,
    };
    let id = payload[key].as_str().map(str::to_owned).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    publish(Event { id, chat: sid.map(str::to_owned), kind, created: now(), excluded_device: None });
}
