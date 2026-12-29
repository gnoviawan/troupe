//! What a job that goes on by itself has to know of its chat beside the turns:
//! whether the person hears of one that ends now, and what the limit of its AI
//! does to it.

use serde_json::Value;

use super::RoomsSink;
use crate::acp::provider_errors::ProviderErrorKind;
use crate::crew::store::now_ms;

/// How long a chat that is to go on by itself is waited for after its time.
const MAX_LATE_MS: u64 = 2 * 60 * 1000;

impl RoomsSink {
    /// Whether a job says when the person hears of the turn that ends in `chat`
    /// now, by `is_a_jobs` of the turn that began that work and whether a person
    /// did. The push and the unread mark ask one after the other and get the
    /// same answer.
    pub(in crate::crew::rooms) fn is_held_back(
        &self,
        chat: &str,
        is_a_jobs: impl FnOnce(&str, bool) -> bool,
    ) -> bool {
        let (turn, root, by_person) = {
            let chats = self.chats.lock();
            let work = chats.works.get(chat).filter(|work| work.is_open());
            let Some(work) = work else {
                return false;
            };
            match &work.held_back {
                Some((turn, is)) if *turn == work.turn => return *is,
                _ => (work.turn.clone(), work.root.clone(), work.by_person),
            }
        };
        // Without the lock: this reads the store.
        let is = is_a_jobs(&root, by_person);
        let mut chats = self.chats.lock();
        if let Some(work) = chats.works.get_mut(chat).filter(|work| work.turn == turn) {
            work.held_back = Some((turn, is));
        }
        is
    }

    /// When `chat`, which reached the limit of its AI, goes on by itself (epoch
    /// ms). Then nobody else begins a turn there.
    pub(in crate::crew::rooms) fn resumes_at(&self, chat: &str) -> Option<u64> {
        let at = self.chats.lock().resumes.get(chat).copied()?;
        (now_ms() < at.saturating_add(MAX_LATE_MS)).then_some(at)
    }

    /// What the host did about the limit that `chat` reached.
    pub(super) fn limit_action(&self, chat: &str, event: &Value) {
        let Some(engine) = self.engine().filter(|engine| engine.is_member_chat(chat)) else {
            return;
        };
        let is_scheduled = event["action"] == "resume_scheduled";
        let at = event["at"].as_u64().filter(|_| is_scheduled);
        {
            let mut chats = self.chats.lock();
            match at {
                Some(at) => chats.resumes.insert(chat.to_string(), at),
                None => chats.resumes.remove(chat),
            };
        }
        engine.wake();
    }

    /// Notes when the limit of the AI ended `turn`, before that end is told.
    pub(super) fn note_limit(&self, chat: &str, turn: Option<&str>, end: &Value) {
        let limits = [
            ProviderErrorKind::QuotaExceeded,
            ProviderErrorKind::SessionLimit,
        ];
        let code = end["error"]["providerCode"].as_str();
        if !limits.iter().any(|limit| code == Some(limit.code())) {
            return;
        }
        let mut chats = self.chats.lock();
        let work = chats.works.get_mut(chat);
        if let Some(work) = work.filter(|work| turn.is_none_or(|turn| turn == work.turn)) {
            work.at_limit = Some(now_ms());
        }
    }
}
