//! The composer's account chips (`ClaudeAccountChip`, `CodexAccountChip`,
//! `AntigravityAccountChip`, `use-project-*-account.ts`, the chip helpers of
//! `lib/*-usage-format.ts` and `chatSwitchToast`): which Account a chat or Project runs, the
//! readings the chip shows, the words of each menu row, and what a switch says.
//! Snapshots and usage reads stay JSON as the host sends them.

use serde_json::Value;

use super::accounts::{Provider, Readiness, UsageTone, claude_window_label, codex_window_label, plan_label, usage_tone};

/// `CLAUDE_AGENT_CONFIG_ID`, `CODEX_AGENT_CONFIG_ID`, `ANTIGRAVITY_AGENT_CONFIG_ID`.
pub const CLAUDE_CONFIG_ID: &str = "acp-registry:claude-acp";
pub const CODEX_CONFIG_ID: &str = "acp-registry:codex-acp";
pub const ANTIGRAVITY_CONFIG_ID: &str = "acp-registry:antigravity-acp";

/// The provider whose Accounts a managed agent config runs on.
#[must_use]
pub fn provider_for_config(config_id: &str) -> Option<Provider> {
    match config_id {
        CLAUDE_CONFIG_ID => Some(Provider::Claude),
        CODEX_CONFIG_ID => Some(Provider::Codex),
        ANTIGRAVITY_CONFIG_ID => Some(Provider::Antigravity),
        _ => None,
    }
}

/// The agent config a provider's chats run.
#[must_use]
pub fn config_for(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => CLAUDE_CONFIG_ID,
        Provider::Codex => CODEX_CONFIG_ID,
        Provider::Antigravity => ANTIGRAVITY_CONFIG_ID,
    }
}

fn accounts(snapshot: &Value) -> &[Value] {
    snapshot.get("accounts").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The Account with `id`, when the host still lists it.
#[must_use]
pub fn find_account<'a>(snapshot: &'a Value, id: &str) -> Option<&'a Value> {
    accounts(snapshot).iter().find(|a| a.get("id").and_then(Value::as_str) == Some(id))
}

/// `ownChatAccountId`: the chat's own Account, when its entry names an Account the host has.
#[must_use]
pub fn own_chat_account(snapshot: &Value, session_id: &str) -> Option<String> {
    let id = snapshot.get("chatAccounts")?.get(session_id)?.as_str()?;
    find_account(snapshot, id).map(|_| id.to_owned())
}

/// The Project's explicit choice (`projectAccounts[projectId]`).
#[must_use]
pub fn project_choice(snapshot: &Value, project_id: &str) -> Option<String> {
    snapshot.get("projectAccounts")?.get(project_id)?.as_str().map(str::to_owned)
}

/// `claudeAccountFor` (and its Codex and Antigravity twins): the chat's own choice, else its
/// Project's, else the Default Account.
#[must_use]
pub fn account_for(snapshot: &Value, project_id: &str, session_id: Option<&str>) -> Option<String> {
    session_id
        .and_then(|s| own_chat_account(snapshot, s))
        .or_else(|| project_choice(snapshot, project_id))
        .or_else(|| snapshot.get("defaultAccountId").and_then(Value::as_str).map(str::to_owned))
}

/// One window as the chip shows it: `5h 42%`, read out as "5-hour 42%".
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub short: String,
    pub label: String,
    pub percent: i64,
    pub tone: UsageTone,
}

impl Reading {
    /// `spoken`: "5-hour 42% used" (Claude and Codex lower the first letter).
    #[must_use]
    pub fn spoken(&self, provider: Provider) -> String {
        let label = match provider {
            Provider::Antigravity => self.label.clone(),
            _ => {
                let mut chars = self.label.chars();
                chars.next().map_or_else(String::new, |c| c.to_lowercase().collect::<String>() + chars.as_str())
            }
        };
        format!("{label} {}% used", self.percent)
    }
}

pub(crate) fn ok_windows(usage: Option<&Value>) -> Vec<Value> {
    usage
        .filter(|u| u.get("status").and_then(Value::as_str) == Some("ok"))
        .and_then(|u| u.get("windows"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn percent(w: &Value) -> f64 {
    w.get("percent").and_then(Value::as_f64).unwrap_or(0.0)
}

fn kind(w: &Value) -> &str {
    w.get("kind").and_then(Value::as_str).unwrap_or_default()
}

fn str_of<'a>(w: &'a Value, key: &str) -> Option<&'a str> {
    w.get(key).and_then(Value::as_str)
}

/// The most used window, the first one on a tie (`reduce` with `>`).
pub(crate) fn most_used(windows: &[&Value]) -> Option<usize> {
    let mut top: Option<usize> = None;
    for (i, w) in windows.iter().enumerate() {
        if top.is_none_or(|t| percent(w) > percent(windows[t])) {
            top = Some(i);
        }
    }
    top
}

/// `Math.round` of a non-negative percent.
fn rounded(p: f64) -> i64 {
    (p + 0.5).floor() as i64
}

fn claude_reading(w: &Value) -> Reading {
    let label = claude_window_label(kind(w), str_of(w, "scope"));
    let short = if kind(w) == "session" {
        "5h".to_owned()
    } else if str_of(w, "group") == Some("weekly") || kind(w).starts_with("weekly") {
        "Wk".to_owned()
    } else {
        label.clone()
    };
    let percent = rounded(percent(w));
    Reading { short, label, percent, tone: usage_tone(percent as f64) }
}

/// The live `_claude/rateLimit` kinds as the windows they report on.
fn live_window(kind: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    Some(match kind {
        "five_hour" => ("session", "session", None),
        "seven_day" => ("weekly_all", "weekly", None),
        "seven_day_opus" => ("weekly_scoped", "weekly", Some("Opus")),
        "seven_day_sonnet" => ("weekly_scoped", "weekly", Some("Sonnet")),
        _ => return None,
    })
}

/// `fiveHourUsage`: the 5-hour window first, with the most used other window beside it. A live
/// limit replaces its window's polled value until that window resets. `(main, other)`.
#[must_use]
pub fn five_hour_usage(usage: Option<&Value>, live: Option<&Value>, now_ms: f64) -> Option<(Reading, Option<Reading>)> {
    let mut windows = ok_windows(usage);
    let live_percent = live.and_then(|l| l.get("percent")).and_then(Value::as_f64);
    let reset = live
        .and_then(|l| l.get("resetsAt"))
        .and_then(Value::as_f64)
        .is_some_and(|at| at * 1000.0 <= now_ms);
    if let (Some(p), false) = (live_percent, reset) {
        let live_kind = live.and_then(|l| l.get("kind")).and_then(Value::as_str);
        let (k, group, scope) = match live_kind.and_then(live_window) {
            Some((k, g, s)) => (k.to_owned(), Some(g), s),
            None => (live_kind.unwrap_or("usage").to_owned(), None, None),
        };
        let fresh = serde_json::json!({ "kind": k, "group": group, "scope": scope, "percent": p, "resetsAt": null });
        match windows.iter().position(|w| kind(w) == k && str_of(w, "scope") == scope) {
            Some(same) => windows[same] = fresh,
            None => windows.push(fresh),
        }
    }
    let refs: Vec<&Value> = windows.iter().collect();
    let Some(session) = refs.iter().position(|w| kind(w) == "session") else {
        return most_used(&refs).map(|i| (claude_reading(refs[i]), None));
    };
    let others: Vec<&Value> = refs.iter().enumerate().filter(|(i, _)| *i != session).map(|(_, w)| *w).collect();
    let other = most_used(&others).map(|i| claude_reading(others[i]));
    Some((claude_reading(refs[session]), other))
}

fn codex_reading(w: &Value) -> Reading {
    let percent = rounded(percent(w));
    let short = match kind(w) {
        "weekly" => "Wk",
        "monthly" => "Mo",
        _ => "5h",
    };
    Reading {
        short: short.to_owned(),
        label: codex_window_label(kind(w)).to_owned(),
        percent,
        tone: usage_tone(percent as f64),
    }
}

/// `codexChipUsage`: the 5-hour window first, the longer one (weekly, or monthly on some plans;
/// the fuller of both) beside it when it is not calm.
#[must_use]
pub fn codex_chip_usage(usage: Option<&Value>) -> Option<(Reading, Option<Reading>)> {
    let windows = ok_windows(usage);
    let session = windows.iter().find(|w| kind(w) == "session");
    let longer: Vec<&Value> = windows.iter().filter(|w| kind(w) != "session").collect();
    let weekly = most_used(&longer).map(|i| longer[i]);
    let main = session.or(weekly).or(windows.first())?;
    let other = if session.is_some() { weekly } else { None }
        .map(codex_reading)
        .filter(|r| r.tone != UsageTone::Normal);
    Some((codex_reading(main), other))
}

/// ISO time in ms, `None` when it does not parse.
pub(crate) fn iso_ms(text: Option<&str>) -> Option<f64> {
    let text = text?;
    chrono_like_parse(text)
}

/// A minimal ISO-8601 (`YYYY-MM-DDTHH:MM:SS[.fff](Z|±HH:MM)`) parse to epoch ms.
fn chrono_like_parse(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    // Byte checks only: the slices below must not cut a multi-byte character.
    if b.len() < 19 || !b[..19].is_ascii() || b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') {
        return None;
    }
    let num = |s: &str| s.parse::<i64>().ok();
    let (y, mo, d) = (num(&text[0..4])?, num(&text[5..7])?, num(&text[8..10])?);
    let (h, mi, s) = (num(&text[11..13])?, num(&text[14..16])?, num(&text[17..19])?);
    let mut rest = &text[19..];
    let mut frac = 0.0;
    if let Some(after) = rest.strip_prefix('.') {
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        frac = format!("0.{digits}").parse::<f64>().ok()?;
        rest = &after[digits.len()..];
    }
    let offset_min = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = if rest.starts_with('-') { -1 } else { 1 };
            let r = rest.get(1..)?.replace(':', "");
            sign * (num(r.get(0..2)?)? * 60 + num(r.get(2..4).unwrap_or("00"))?)
        }
    };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + s - offset_min * 60;
    Some((secs as f64 + frac) * 1000.0)
}

/// `antigravityWindowOpen` / the Codex twin: a window whose reset is still ahead, or unknown.
fn window_open(w: &Value, now_ms: f64) -> bool {
    match iso_ms(str_of(w, "resetsAt")) {
        Some(at) => (at / 1000.0).floor() * 1000.0 > now_ms,
        None => true,
    }
}

/// `primaryAntigravityWindow`: the most used model that has not reset.
#[must_use]
pub fn primary_antigravity_window(usage: Option<&Value>, now_ms: f64) -> Option<Value> {
    let windows = ok_windows(usage);
    let open: Vec<&Value> = windows.iter().filter(|w| window_open(w, now_ms)).collect();
    most_used(&open).map(|i| open[i].clone())
}

/// `antigravityWindowLabel`: the bucket's label, else its model id.
#[must_use]
pub fn antigravity_window_label(w: &Value) -> String {
    str_of(w, "label").filter(|l| !l.is_empty()).or_else(|| str_of(w, "modelId")).unwrap_or_default().to_owned()
}

/// `antigravityChipUsage`: the most used model.
#[must_use]
pub fn antigravity_chip_usage(usage: Option<&Value>, now_ms: f64) -> Option<Reading> {
    let w = primary_antigravity_window(usage, now_ms)?;
    let label = antigravity_window_label(&w);
    let percent = rounded(percent(&w));
    Some(Reading { short: label.clone(), label, percent, tone: usage_tone(percent as f64) })
}

/// What a chip shows of the Account it runs: its readings, the dot's tone and whether it is
/// signed in. The Claude chip shows the other window only when it is not calm.
#[must_use]
pub fn chip_readings(provider: Provider, account: &Value, usage: Option<&Value>, live: Option<&Value>, now_ms: f64) -> (Vec<Reading>, bool) {
    if Readiness::of_provider(provider, account, usage) != Readiness::Ready {
        return (Vec::new(), true);
    }
    let segments = match provider {
        Provider::Claude => five_hour_usage(usage, live, now_ms)
            .map(|(main, other)| std::iter::once(main).chain(other.filter(|o| o.tone != UsageTone::Normal)).collect())
            .unwrap_or_default(),
        Provider::Codex => codex_chip_usage(usage).map(|(main, other)| std::iter::once(main).chain(other).collect()).unwrap_or_default(),
        Provider::Antigravity => antigravity_chip_usage(usage, now_ms).into_iter().collect(),
    };
    (segments, false)
}

/// The chip's dot tone: the highest reading's.
#[must_use]
pub fn chip_tone(readings: &[Reading]) -> UsageTone {
    usage_tone(readings.iter().map(|r| r.percent).max().unwrap_or(0).max(0) as f64)
}

/// The words under an Account in a chip's menu: its plan (the Antigravity tier) and usage, or
/// why it cannot be picked.
#[must_use]
pub fn row_detail(provider: Provider, account: &Value, usage: Option<&Value>, now_ms: f64) -> String {
    let readiness = Readiness::of_provider(provider, account, usage);
    if readiness != Readiness::Ready {
        return match provider {
            Provider::Claude => format!("{} · sign in from Manage accounts", readiness.reason()),
            _ => readiness.reason().to_owned(),
        };
    }
    if provider == Provider::Claude && super::accounts::claude_usage_contradicts(usage) {
        return "Signed in · usage unavailable".to_owned();
    }
    let plan_key = if provider == Provider::Claude { "subscriptionType" } else { "planType" };
    let plan = plan_label(usage.and_then(|u| u.get(plan_key)).and_then(Value::as_str));
    let readings: Vec<String> = match provider {
        Provider::Claude => five_hour_usage(usage, None, now_ms)
            .map(|(main, other)| std::iter::once(main).chain(other).map(|r| format!("{} {}%", r.label, r.percent)).collect())
            .unwrap_or_default(),
        Provider::Codex => {
            ok_windows(usage).iter().map(|w| format!("{} {}%", codex_reading(w).label, rounded(percent(w)))).collect()
        }
        Provider::Antigravity => primary_antigravity_window(usage, now_ms)
            .map(|w| format!("{} {}%", antigravity_window_label(&w), rounded(percent(&w))))
            .into_iter()
            .collect(),
    };
    let words: Vec<String> = plan.into_iter().chain(readings).filter(|w| !w.is_empty()).collect();
    if words.is_empty() { "Signed in".to_owned() } else { words.join(" · ") }
}

/// What a chat account choice did (`ChatAccountSwitch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatSwitch {
    /// The chat already had that choice; nothing written.
    Unchanged,
    /// The choice resolves to the Account the chat runs, so it keeps its agent.
    Kept,
    /// Another client or the host moved the chat first; nothing restarted.
    Lost,
    Restarted,
    Failed,
    /// A busy chat restarts after its turn.
    Pending,
}

/// The kind of a switch toast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastLevel {
    Success,
    Info,
    Error,
}

/// `chatSwitchToast`: `target` names the Account picked, `None` when the chat follows its
/// Project again.
#[must_use]
pub fn chat_switch_toast(outcome: ChatSwitch, target: Option<&str>) -> Option<(ToastLevel, String, Option<String>)> {
    let now = target.map_or_else(|| "This chat follows the project again".to_owned(), |t| format!("This chat now uses {t}"));
    let to = target.unwrap_or("the project account");
    Some(match outcome {
        ChatSwitch::Unchanged => return None,
        ChatSwitch::Kept | ChatSwitch::Restarted => (ToastLevel::Success, now, None),
        ChatSwitch::Lost => (
            ToastLevel::Info,
            "The account of this chat already changed".to_owned(),
            Some("Troupe or another device switched it first.".to_owned()),
        ),
        ChatSwitch::Pending => (ToastLevel::Info, format!("This chat moves to {to} when its reply ends"), None),
        ChatSwitch::Failed => (
            ToastLevel::Error,
            format!("Could not restart this chat on {to}"),
            Some("Send a message to continue.".to_owned()),
        ),
    })
}

/// The chip's accessible name: "Claude account: Work, 5-hour 42% used. Change account".
#[must_use]
pub fn chip_aria(provider: Provider, chat_only: bool, name: &str, readings: &[Reading]) -> String {
    let subject = match (provider, chat_only) {
        (Provider::Claude, true) => "Claude account for this chat only".to_owned(),
        (p, _) => format!("{} account", p.name()),
    };
    let parts: Vec<String> = std::iter::once(name.to_owned()).chain(readings.iter().map(|r| r.spoken(provider))).collect();
    format!("{subject}: {}. Change account", parts.join(", "))
}

#[cfg(test)]
#[path = "account_chip_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "account_chip_props_tests.rs"]
mod props_tests;
