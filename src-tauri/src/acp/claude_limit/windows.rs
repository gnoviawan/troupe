//! Which usage windows hold a chat, and until when.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::SessionConfigOption;

use super::decide;
use crate::acp::claude_accounts::live::{reset_seconds, SAME_RESET_SECS};
use crate::acp::claude_accounts::usage::{
    ClaudeAccountUsage, ClaudeRateLimit, ClaudeUsageStatus, ClaudeUsageWindow,
};
use crate::acp::events::{models_from_config_options, SessionModelState};
use crate::acp::AcpManager;

/// The model families a window can be scoped to. A scope or a model that
/// names none of them is in doubt, and its windows count.
const FAMILIES: [&str; 5] = ["opus", "sonnet", "haiku", "fable", "mythos"];

/// The known families `text` names.
fn words(text: &str) -> Vec<String> {
    // `opusplan` runs Opus while planning and Sonnet otherwise.
    let lower = text.to_lowercase().replace("opusplan", "opus sonnet");
    let mut found: Vec<String> = Vec::new();
    for word in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if FAMILIES.contains(&word) && !found.iter().any(|f| f == word) {
            found.push(word.to_string());
        }
    }
    found
}

/// The families of a chat's model; empty when it is not known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ChatModel(Vec<String>);

impl ChatModel {
    pub(super) fn of(id: &str, name: &str) -> Self {
        let mut found = words(id);
        for word in words(name) {
            if !found.contains(&word) {
                found.push(word);
            }
        }
        Self(found)
    }

    /// The model the chat runs. The adapter names the model behind its
    /// `default` entry only in that entry's description.
    pub(super) async fn of_chat(acp: &AcpManager, session_id: &str) -> Self {
        let Some(persistence) = acp.persistence() else {
            return Self::default();
        };
        let Ok(metadata) = persistence.metadata(session_id) else {
            return Self::default();
        };
        let Some(id) = metadata.model_id else {
            return Self::default();
        };
        let model = Self::of(&id, metadata.model_name.as_deref().unwrap_or_default());
        if !model.0.is_empty() || !id.eq_ignore_ascii_case("default") {
            return model;
        }
        let Some(controls) = persistence.session_controls(session_id).await else {
            return model;
        };
        let models = controls
            .models
            .and_then(|models| serde_json::from_value::<SessionModelState>(models).ok())
            .or_else(|| {
                let options: Vec<SessionConfigOption> =
                    serde_json::from_value(controls.config_options?).ok()?;
                models_from_config_options(Some(&options))
            });
        models.map_or(model, |models| Self::behind_default(&models))
    }

    pub(super) fn behind_default(models: &SessionModelState) -> Self {
        let Some(entry) = models
            .available_models
            .iter()
            .find(|m| m.model_id == models.current_model_id)
        else {
            return Self::default();
        };
        let description = entry.description.as_deref().unwrap_or_default();
        // Older adapters describe it as "Opus 4.5 · Most capable ...".
        let named = Self::of(description.split('·').next().unwrap_or_default(), "");
        if named.0.len() == 1 {
            named
        } else {
            Self::default()
        }
    }

    /// Whether `window` limits only other models than this one.
    fn excludes(&self, window: &ClaudeUsageWindow) -> bool {
        let scope = window.scope.as_deref().map(words).unwrap_or_default();
        !self.0.is_empty() && !scope.is_empty() && !scope.iter().any(|w| self.0.contains(w))
    }

    fn names(&self, window: &ClaudeUsageWindow) -> bool {
        window
            .scope
            .as_deref()
            .is_some_and(|scope| words(scope).iter().any(|w| self.0.contains(w)))
    }
}

/// `usage` without the windows that limit only other models than `model`.
pub(super) fn for_model(
    usage: &[ClaudeAccountUsage],
    model: &ChatModel,
) -> Vec<ClaudeAccountUsage> {
    usage
        .iter()
        .map(|u| ClaudeAccountUsage {
            windows: u
                .windows
                .iter()
                .filter(|w| !model.excludes(w))
                .cloned()
                .collect(),
            ..u.clone()
        })
        .collect()
}

const KINDS: [&str; 5] = [
    "five_hour",
    "seven_day",
    "seven_day_opus",
    "seven_day_sonnet",
    "seven_day_overage_included",
];

fn is_scoped(window: &ClaudeUsageWindow) -> bool {
    window.scope.is_some() || window.kind == "weekly_scoped"
}

/// Whether `window` is the one a limit of `kind` names.
fn is_kind(window: &ClaudeUsageWindow, kind: &str) -> bool {
    let scope = window.scope.as_deref().map(words).unwrap_or_default();
    match kind {
        "five_hour" => window.kind == "session" || window.group.as_deref() == Some("session"),
        "seven_day" => window.kind == "weekly_all",
        "seven_day_opus" => scope.iter().any(|w| w == "opus"),
        "seven_day_sonnet" => scope.iter().any(|w| w == "sonnet"),
        "seven_day_overage_included" => is_scoped(window),
        _ => false,
    }
}

/// The name the adapter gives the window, for notices.
fn kind_of(window: &ClaudeUsageWindow) -> Option<String> {
    KINDS[..4]
        .iter()
        .copied()
        .find(|kind| is_kind(window, kind))
        .map(str::to_string)
}

/// When the chat can run again, and the window that holds it until then.
///
/// A weekly window can still be exhausted after the 5-hour window resets, so
/// the wait lasts until the latest exhausted window clears. The limit's own
/// reset stands for the window it names. A model's window extends that wait
/// only when it is known to be the chat's model.
pub(super) fn blocking_reset(
    limit: &ClaudeRateLimit,
    usage: Option<&ClaudeAccountUsage>,
    model: &ChatModel,
) -> (Option<i64>, Option<String>) {
    let exhausted = usage
        .filter(|u| u.status == ClaudeUsageStatus::Ok)
        .into_iter()
        .flat_map(|u| &u.windows)
        .filter(|w| w.percent >= 100.0)
        .filter_map(|w| Some((reset_seconds(w.resets_at.as_deref()?)?, w)));
    let Some(own) = limit.resets_at else {
        let reset = exhausted.map(|(at, _)| at).max().or_else(|| {
            decide::most_used(usage)
                .and_then(|(_, reset)| reset)
                .and_then(reset_seconds)
        });
        return (reset, limit.kind.clone());
    };
    let Some(kind) = limit.kind.as_deref().filter(|kind| KINDS.contains(kind)) else {
        return (Some(own), limit.kind.clone());
    };
    let later = exhausted
        .filter(|(at, w)| {
            *at > own.saturating_add(SAME_RESET_SECS)
                && !is_kind(w, kind)
                && (!is_scoped(w) || model.names(w))
        })
        .max_by_key(|(at, _)| *at);
    match later {
        Some((at, window)) => (Some(at), kind_of(window)),
        None => (Some(own), limit.kind.clone()),
    }
}

/// The limit each chat's current turn reached. A turn can report its limit
/// twice, the second time with a later reset.
#[derive(Default)]
pub(super) struct TurnLimits {
    turns: HashMap<String, Option<Handled>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Handled {
    pub account_id: String,
    pub resets_at: Option<i64>,
    /// The resume this limit scheduled.
    pub scheduled: Option<i64>,
}

impl TurnLimits {
    pub(super) fn started(&mut self, session_id: &str) {
        self.turns.insert(session_id.to_string(), None);
    }

    pub(super) fn forget(&mut self, session_id: &str) {
        self.turns.remove(session_id);
    }

    /// What this turn already handled for `account_id`.
    pub(super) fn handled(&self, session_id: &str, account_id: &str) -> Option<Handled> {
        let handled = self.turns.get(session_id)?.as_ref()?;
        (handled.account_id == account_id).then(|| handled.clone())
    }

    /// Only a turn the supervisor saw start is remembered.
    pub(super) fn note(&mut self, session_id: &str, handled: Handled) {
        if let Some(slot) = self.turns.get_mut(session_id) {
            *slot = Some(handled);
        }
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
