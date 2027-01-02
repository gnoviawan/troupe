//! A chat at or near its Account's usage limit (`use-claude-limit.ts`, `use-codex-limit.ts`,
//! `use-antigravity-limit.ts`, `use-project-*-account.ts`' `rank*Alternatives` and
//! `*-account-switch.ts`' `chatSwitchNotice`): the limit the composer shows, the Accounts a
//! chat can go on with, and the words of the near-limit warning and the at-limit notice.
//! Snapshots, usage reads and the live `rateLimit` stay JSON as the host sends them.

use serde_json::Value;

use super::account_chip::{iso_ms, most_used, ok_windows};
use super::accounts::{Provider, Readiness, UsageTone, usage_tone};

/// `ClaudeRateLimit` (the shape every provider's live limit and display limit share).
#[derive(Clone, Debug, PartialEq)]
pub struct RateLimit {
    /// `allowed`, `allowed_warning` or `rejected`.
    pub status: String,
    /// The window's reset, in seconds since the epoch.
    pub resets_at: Option<f64>,
    /// `five_hour`, `seven_day`, `seven_day_opus`, `session`, `weekly`…
    pub kind: Option<String>,
    pub percent: Option<f64>,
    /// Paid overage carries the turn past a Claude window.
    pub overage_in_use: bool,
}

impl RateLimit {
    /// The live `rateLimit` of a chat's usage, when it is an object with a status.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let status = v.get("status")?.as_str()?.to_owned();
        Some(Self {
            status,
            resets_at: v.get("resetsAt").and_then(Value::as_f64),
            kind: v.get("kind").and_then(Value::as_str).map(str::to_owned),
            percent: v.get("percent").and_then(Value::as_f64),
            overage_in_use: v.get("overageInUse").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// The window has reset since, so the limit says nothing about now.
    #[must_use]
    pub fn passed(&self, now_ms: f64) -> bool {
        self.resets_at.is_some_and(|at| at * 1000.0 <= now_ms)
    }

    fn rejected(&self) -> bool {
        self.status == "rejected"
    }
}

/// `windowName`: "5-hour", "weekly", "Opus weekly", "Sonnet weekly", else "usage".
#[must_use]
pub fn window_name(provider: Provider, limit: &RateLimit) -> &'static str {
    let kind = limit.kind.as_deref().unwrap_or_default();
    let named = match (provider, kind) {
        (_, "five_hour") => Some("5-hour"),
        (_, "seven_day") => Some("weekly"),
        (Provider::Claude, "seven_day_opus") => Some("Opus weekly"),
        (Provider::Claude, "seven_day_sonnet") => Some("Sonnet weekly"),
        (Provider::Codex | Provider::Antigravity, "session") => Some("5-hour"),
        (Provider::Codex | Provider::Antigravity, "weekly") => Some("weekly"),
        (Provider::Codex, "monthly") => Some("monthly"),
        _ => None,
    };
    named.unwrap_or("usage")
}

/// `isNearLimit`: a calm warning from 80%.
#[must_use]
pub fn is_near_limit(limit: &RateLimit) -> bool {
    limit.status == "allowed_warning" || (limit.status == "allowed" && limit.percent.unwrap_or(0.0) >= 80.0)
}

/// `isAtLimit`: rejected, and (Claude) no paid overage covers the window. Codex and
/// Antigravity have no overage that carries the turn.
#[must_use]
pub fn is_at_limit(provider: Provider, limit: &RateLimit) -> bool {
    limit.rejected() && (provider != Provider::Claude || !limit.overage_in_use)
}

/// `codexResetSeconds`.
fn reset_seconds(window: &Value) -> Option<f64> {
    iso_ms(window.get("resetsAt").and_then(Value::as_str)).map(|ms| (ms / 1000.0).floor())
}

fn percent(w: &Value) -> f64 {
    w.get("percent").and_then(Value::as_f64).unwrap_or(0.0)
}

/// `primaryCodexWindow`: the most used window that has not reset (the first on a tie).
#[must_use]
pub fn primary_codex_window(usage: Option<&Value>, now_ms: f64) -> Option<Value> {
    let windows = ok_windows(usage);
    let open: Vec<&Value> = windows.iter().filter(|w| reset_seconds(w).is_none_or(|at| at * 1000.0 > now_ms)).collect();
    most_used(&open).map(|i| open[i].clone())
}

/// `primaryUsageWindow`: a Claude Account's most used window.
fn primary_claude_window(usage: Option<&Value>) -> Option<Value> {
    let windows = ok_windows(usage);
    let all: Vec<&Value> = windows.iter().collect();
    most_used(&all).map(|i| all[i].clone())
}

/// The limit the composer shows for a chat: Claude's live one; for Codex a rejected turn first,
/// else the usage probe's window from 80% (`codexDisplayLimit`); for Antigravity only a turn
/// the agent rejected (`antigravityDisplayLimit`: a usage check never raises one).
#[must_use]
pub fn display_limit(provider: Provider, live: Option<&Value>, usage: Option<&Value>, now_ms: f64) -> Option<RateLimit> {
    let live = live.and_then(RateLimit::from_value).filter(|l| !l.passed(now_ms));
    match provider {
        Provider::Claude => live,
        Provider::Antigravity => {
            let live = live.filter(RateLimit::rejected)?;
            Some(RateLimit { status: "rejected".into(), percent: Some(live.percent.unwrap_or(100.0)), overage_in_use: false, ..live })
        }
        Provider::Codex => {
            let window = primary_codex_window(usage, now_ms);
            let kind_of = |w: &Value| {
                match w.get("kind").and_then(Value::as_str) {
                    Some("weekly") => "seven_day",
                    Some("monthly") => "monthly",
                    _ => "five_hour",
                }
                .to_owned()
            };
            if let Some(live) = live.filter(RateLimit::rejected) {
                // A reset only from the window the rejection names (or, naming none, the one
                // its kind comes from): never another window's reset.
                let same = window.as_ref().filter(|w| live.kind.as_deref().is_none_or(|k| k == kind_of(w)));
                return Some(RateLimit {
                    status: "rejected".into(),
                    resets_at: live.resets_at.or_else(|| same.and_then(reset_seconds)),
                    kind: live.kind.or_else(|| window.as_ref().map(kind_of)),
                    percent: Some(live.percent.or_else(|| window.as_ref().map(percent)).unwrap_or(100.0)),
                    overage_in_use: false,
                });
            }
            let window = window?;
            let p = percent(&window);
            if p < 80.0 {
                return None;
            }
            Some(RateLimit {
                status: if p >= 100.0 { "rejected" } else { "allowed_warning" }.into(),
                resets_at: reset_seconds(&window),
                kind: Some(kind_of(&window)),
                percent: Some(p),
                overage_in_use: false,
            })
        }
    }
}

/// An Account the chat can go on with (`AccountChoice`).
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// The most used window's share, when the Account has a usage read (`choicePercent`
    /// rounds it). Antigravity choices carry none.
    pub percent: Option<f64>,
}

impl Choice {
    /// `choicePercent`.
    #[must_use]
    pub fn rounded(&self) -> Option<i64> {
        self.percent.map(|p| (p + 0.5).floor() as i64)
    }

    /// `choiceDotTone`.
    #[must_use]
    pub fn tone(&self) -> UsageTone {
        usage_tone(self.percent.unwrap_or(0.0))
    }
}

/// When the limit the host saw an Antigravity Account reach ends, epoch ms, while that is ahead.
fn limited_until(account: &Value, now_ms: f64) -> Option<f64> {
    account.get("limitedUntil").and_then(Value::as_f64).filter(|until| *until > now_ms)
}

/// When the next limited Account of a snapshot has room again, epoch ms.
#[must_use]
pub fn next_room(snapshot: &Value, now_ms: f64) -> Option<f64> {
    let accounts = snapshot.get("accounts").and_then(Value::as_array)?;
    accounts.iter().filter_map(|a| limited_until(a, now_ms)).reduce(f64::min)
}

/// Whether a snapshot holds any Account beside `current_id`.
#[must_use]
pub fn has_other_accounts(snapshot: &Value, current_id: &str) -> bool {
    let accounts = snapshot.get("accounts").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    accounts.iter().filter_map(|a| a.get("id").and_then(Value::as_str)).any(|id| id != current_id)
}

/// Whether a turn error's `data` reports an Antigravity plan limit.
#[must_use]
pub fn is_antigravity_limit_error(data: Option<&Value>) -> bool {
    let text = |key: &str| data.and_then(|d| d.get(key)).and_then(Value::as_str);
    text("agent") == Some("antigravity") && matches!(text("errorKind"), Some("quota_exhausted" | "rate_limited"))
}

/// `rankAlternatives` and its twins: the other signed-in Accounts. Claude and Codex drop the
/// full ones and put the most room first; Antigravity drops the ones the host saw reach a
/// limit (`limitedUntil`), keeps the list order and shows no usage.
#[must_use]
pub fn alternatives(provider: Provider, snapshot: &Value, usage_of: &dyn Fn(&str) -> Option<Value>, current_id: &str, now_ms: f64) -> Vec<Choice> {
    let accounts = snapshot.get("accounts").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut out: Vec<Choice> = Vec::new();
    for account in accounts {
        let Some(id) = account.get("id").and_then(Value::as_str) else { continue };
        if id == current_id {
            continue;
        }
        let usage = usage_of(id);
        let readiness = match provider {
            Provider::Antigravity => Readiness::of(account, None),
            _ => Readiness::of_provider(provider, account, usage.as_ref()),
        };
        if readiness != Readiness::Ready {
            continue;
        }
        if provider == Provider::Antigravity && limited_until(account, now_ms).is_some() {
            continue;
        }
        let window = match provider {
            Provider::Claude => primary_claude_window(usage.as_ref()),
            Provider::Codex => primary_codex_window(usage.as_ref(), now_ms),
            Provider::Antigravity => None,
        };
        let percent = window.as_ref().map(percent);
        if percent.unwrap_or(0.0) >= 100.0 {
            continue;
        }
        let name = account.get("name").and_then(Value::as_str).unwrap_or(id).to_owned();
        out.push(Choice { id: id.to_owned(), name, percent });
    }
    if provider != Provider::Antigravity {
        // A stable sort, like `Array.prototype.sort`.
        out.sort_by(|a, b| a.percent.unwrap_or(0.0).total_cmp(&b.percent.unwrap_or(0.0)));
    }
    out
}

/// The provider's name in the switch notice.
fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
        Provider::Antigravity => "Antigravity",
    }
}

/// `chatSwitchNotice`: the prompt a chat a person moved off an Account at its limit continues
/// with (sending the last prompt again would make the agent answer it twice).
#[must_use]
pub fn switch_notice(provider: Provider, from: &str, to: &str, window: &str) -> String {
    format!(
        "You moved this chat from {} account {from} to {to} because {from} reached its {window} limit. Continue the task you were working on. Subagents and background commands that were running before the switch were stopped; restart the ones that are still needed.",
        provider_name(provider)
    )
}

/// `${text[0].toUpperCase()}${text.slice(1)}.`
#[must_use]
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The key a dismissed warning is kept under: a new status, window kind or reset shows again.
#[must_use]
pub fn dismiss_key(session_id: &str, limit: &RateLimit) -> String {
    let reset = limit.resets_at.map(|r| format!("{r}")).unwrap_or_default();
    format!("{session_id}:{}:{}:{reset}", limit.status, limit.kind.as_deref().unwrap_or_default())
}

/// The near-limit warning's title: "Personal has used 84% of its 5-hour limit.", without a
/// number when the agent sent none.
#[must_use]
pub fn warning_title(provider: Provider, name: &str, limit: &RateLimit) -> String {
    let window = window_name(provider, limit);
    match limit.percent {
        Some(p) => format!("{name} has used {}% of its {window} limit.", (p + 0.5).floor() as i64),
        None => format!("{name} is close to its {window} limit."),
    }
}

/// The at-limit notice's title: "Personal reached its 5-hour limit."
#[must_use]
pub fn notice_title(provider: Provider, name: &str, limit: &RateLimit) -> String {
    format!("{name} reached its {} limit.", window_name(provider, limit))
}

/// The at-limit notice's line under the title. Claude keeps the draft and picks the Account in
/// a menu; Codex and Antigravity offer the best Account by name (Codex with its usage).
#[must_use]
pub fn notice_body(provider: Provider, reset: Option<&str>, best: Option<&Choice>) -> String {
    let unknown = if provider == Provider::Antigravity { "The reset time is unknown." } else { "It resets soon." };
    let first = reset.map_or_else(|| unknown.to_owned(), sentence);
    let second = match (provider, best) {
        (_, None) => "No other account has room left right now.".to_owned(),
        (Provider::Claude, Some(_)) => "Your draft is kept.".to_owned(),
        (Provider::Codex, Some(b)) => match b.rounded() {
            Some(p) => format!("Switch to {} ({p}% used) and continue?", b.name),
            None => format!("Switch to {} and continue?", b.name),
        },
        (Provider::Antigravity, Some(b)) => format!("Switch to {} and continue?", b.name),
    };
    format!("{first} {second}")
}

/// [`notice_body`] for a provider with one Account only: Antigravity says nothing about other
/// Accounts then.
#[must_use]
pub fn lone_notice_body(provider: Provider, reset: Option<&str>) -> String {
    if provider == Provider::Antigravity {
        return reset.map_or_else(|| "The reset time is unknown.".to_owned(), sentence);
    }
    notice_body(provider, reset, None)
}

/// A turn newer than the one a scheduled continue was for (`turnReplaced`): `scheduled` is the
/// open turn at the schedule, `None` when the turn had ended.
#[must_use]
pub fn turn_replaced(scheduled: Option<&str>, current: Option<&str>) -> bool {
    match scheduled {
        None => current.is_some(),
        Some(s) => current.is_some_and(|c| c != s),
    }
}

/// A host limit action (`ClaudeLimitActionEvent` and its twins).
#[derive(Clone, Debug, PartialEq)]
pub enum LimitAction {
    /// The host continues the chat at this time, epoch ms.
    ResumeScheduled(f64),
    ResumeCancelled,
    Failed(String),
    /// The host moved the chat onto another Account's agent.
    Switched { from_agent: Option<String>, new_agent: String, from_name: String, to_name: String },
    /// The host continued the chat on a fresh agent once its window reset.
    Resumed { from_agent: Option<String>, new_agent: String },
}

impl LimitAction {
    /// Reads an event payload; `None` for an action this client does not know.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let name = |k: &str| v.get(k).and_then(|a| a.get("name")).and_then(Value::as_str).unwrap_or_default().to_owned();
        Some(match v.get("action")?.as_str()? {
            "resume_scheduled" => Self::ResumeScheduled(v.get("at")?.as_f64()?),
            "resume_cancelled" => Self::ResumeCancelled,
            "failed" => Self::Failed(s("reason").unwrap_or_default()),
            "switched" => Self::Switched { from_agent: s("fromAgentId"), new_agent: s("newAgentId")?, from_name: name("from"), to_name: name("to") },
            "resumed" => Self::Resumed { from_agent: s("fromAgentId"), new_agent: s("newAgentId")? },
            _ => return None,
        })
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
