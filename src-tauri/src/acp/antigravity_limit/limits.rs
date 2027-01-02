//! The limits the supervisor saw, per account and model group. Antigravity
//! keeps one quota for its Gemini models and another for third-party models.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::telemetry::model_kind::ModelKind;

/// The models that share one quota of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ModelGroup {
    Gemini,
    ThirdParty,
}

const THIRD_PARTY_FAMILIES: [&str; 7] = [
    "claude",
    "anthropic",
    "gpt",
    "openai",
    "opus",
    "sonnet",
    "haiku",
];

impl ModelGroup {
    /// The group of a model id or name; `None` when it names no known family.
    pub(crate) fn of_model(model: &str) -> Option<Self> {
        let lower = model.to_ascii_lowercase();
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .find_map(|word| {
                if word.starts_with("gemini") {
                    Some(Self::Gemini)
                } else if THIRD_PARTY_FAMILIES.contains(&word) {
                    Some(Self::ThirdParty)
                } else {
                    None
                }
            })
    }

    pub(crate) fn of_kind(kind: ModelKind) -> Option<Self> {
        match kind {
            ModelKind::Default | ModelKind::Auto | ModelKind::Custom => None,
            kind => Some(Self::of_model(kind.as_str()).unwrap_or(Self::ThirdParty)),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::ThirdParty => "third_party",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Gemini, Self::ThirdParty]
            .into_iter()
            .find(|group| group.as_str() == text)
    }
}

/// The group of the model saved for a chat, for a model the turn's own
/// record does not know.
pub(crate) fn saved_group(
    acp: &crate::acp::AcpManager,
    session_id: &crate::acp::config::SessionId,
) -> Option<ModelGroup> {
    let metadata = acp.persistence()?.metadata(&session_id.0).ok()?;
    group_of_saved(metadata.model_id.as_deref(), metadata.model_name.as_deref())
}

pub(crate) fn group_of_saved(id: Option<&str>, name: Option<&str>) -> Option<ModelGroup> {
    [id, name]
        .into_iter()
        .flatten()
        .find_map(ModelGroup::of_model)
}

/// The `data` key of the model group in a plan-limit `agent_error`.
pub(crate) const MODEL_GROUP_KEY: &str = "modelGroup";

/// Accounts at a limit, until the reset. A limit with no group holds for
/// every group, and a lookup with no group sees every limit.
#[derive(Default)]
pub(crate) struct GroupLimits(
    parking_lot::Mutex<HashMap<(String, Option<ModelGroup>), SystemTime>>,
);

impl GroupLimits {
    /// Mark the account limited until `until`, unless a later limit is known.
    pub(crate) fn mark(&self, account_id: &str, group: Option<ModelGroup>, until: SystemTime) {
        let mut limits = self.0.lock();
        let known = limits
            .entry((account_id.to_string(), group))
            .or_insert(until);
        *known = (*known).max(until);
    }

    pub(crate) fn forget(&self, account_id: &str) -> bool {
        let mut limits = self.0.lock();
        let before = limits.len();
        limits.retain(|(account, _), _| account != account_id);
        limits.len() != before
    }

    /// When each account's limit for `group` ends.
    pub(crate) fn snapshot(&self, group: Option<ModelGroup>) -> HashMap<String, SystemTime> {
        let mut latest: HashMap<String, SystemTime> = HashMap::new();
        for ((account, held), until) in self.0.lock().iter() {
            if group.is_some() && held.is_some() && *held != group {
                continue;
            }
            let entry = latest.entry(account.clone()).or_insert(*until);
            *entry = (*entry).max(*until);
        }
        latest
    }

    /// The latest end of each account whose limit still holds at `now`.
    pub(crate) fn active(&self, now: SystemTime) -> HashMap<String, SystemTime> {
        let mut latest = self.snapshot(None);
        latest.retain(|_, until| *until > now);
        latest
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
