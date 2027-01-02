//! Project settings → Accounts (`ProjectProviderSettings.tsx`, `CodexProjectAccountSettings.tsx`,
//! `AntigravityProjectAccountSettings.tsx` and the `use-project-*-account-draft.ts` hooks): the
//! project's account choice per provider as a draft the window's Save writes, which accounts may
//! be chosen, and the words under each option. Snapshots and usage stay JSON as the host sends
//! them.

use serde_json::Value;

use super::accounts::{AccountTone, Provider, Readiness, claude_primary, claude_status, format_reset, usage_tone, UsageTone};

/// The `id` of the "Follow default" option; account ids are hex, so it cannot collide.
pub const FOLLOW_DEFAULT: &str = "follow-default";

/// The agent config whose credentials a saved choice renews (`*_AGENT_CONFIG_ID`).
#[must_use]
pub fn config_id(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "acp-registry:claude-acp",
        Provider::Codex => "acp-registry:codex-acp",
        Provider::Antigravity => "acp-registry:antigravity-acp",
    }
}

/// The project's saved account: `snapshot.projectAccounts[projectId]`, `None` to follow the
/// default.
#[must_use]
pub fn saved(snapshot: Option<&Value>, project: &str) -> Option<String> {
    snapshot?.get("projectAccounts")?.get(project)?.as_str().map(str::to_owned)
}

/// One provider's draft. Untouched, it follows the saved choice; a pick equal to the saved
/// choice is no pick, so the form is clean again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick(Option<Option<String>>);

impl Pick {
    /// The choice the page shows: the pick, else the saved one.
    #[must_use]
    pub fn value(&self, saved: Option<&str>) -> Option<String> {
        match &self.0 {
            Some(v) => v.clone(),
            None => saved.map(str::to_owned),
        }
    }

    #[must_use]
    pub fn dirty(&self, saved: Option<&str>) -> bool {
        self.0.as_ref().is_some_and(|v| v.as_deref() != saved)
    }

    pub fn set(&mut self, next: Option<String>, saved: Option<&str>) {
        self.0 = (next.as_deref() != saved).then_some(next);
    }

    pub fn reset(&mut self) {
        self.0 = None;
    }
}

fn accounts(snapshot: &Value) -> &[Value] {
    snapshot.get("accounts").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn id_of(account: &Value) -> &str {
    account.get("id").and_then(Value::as_str).unwrap_or_default()
}

fn name_of(account: &Value) -> &str {
    account.get("name").and_then(Value::as_str).unwrap_or_default()
}

/// The default account, if the snapshot names one that exists.
#[must_use]
pub fn default_account(snapshot: &Value) -> Option<&Value> {
    let id = snapshot.get("defaultAccountId").and_then(Value::as_str)?;
    accounts(snapshot).iter().find(|a| id_of(a) == id)
}

/// The account `choice` resolves to: the account, or the default for "Follow default".
#[must_use]
pub fn resolve<'a>(snapshot: &'a Value, choice: Option<&str>) -> Option<&'a Value> {
    match choice {
        Some(id) => accounts(snapshot).iter().find(|a| id_of(a) == id),
        None => default_account(snapshot),
    }
}

/// `readinessOf`. Claude reads usage too and passes a choice with no account; Codex and
/// Antigravity read the account alone and hold a missing one back.
#[must_use]
pub fn readiness(p: Provider, snapshot: &Value, usage: &dyn Fn(&str) -> Option<Value>, choice: Option<&str>) -> Readiness {
    match (resolve(snapshot, choice), p) {
        (Some(a), Provider::Claude) => Readiness::of_provider(p, a, usage(id_of(a)).as_ref()),
        (Some(a), _) => Readiness::of(a, None),
        (None, Provider::Claude) => Readiness::Ready,
        (None, _) => Readiness::Unconfirmed,
    }
}

/// The line under "Follow default".
#[must_use]
pub fn follow_default_sub(p: Provider, snapshot: &Value, usage: &dyn Fn(&str) -> Option<Value>) -> String {
    let default = default_account(snapshot);
    if p != Provider::Claude {
        return match default.map(name_of).filter(|n| !n.is_empty()) {
            Some(name) => format!("Uses {name}"),
            None => "Uses the default account".into(),
        };
    }
    let ready = readiness(p, snapshot, usage, None);
    match default {
        Some(a) if ready != Readiness::Ready => {
            format!("Uses {}: {}. Sign in from Manage accounts.", name_of(a), ready.reason().to_lowercase())
        }
        Some(a) => format!("Uses {} now. Changes when you change the default.", name_of(a)),
        None => "Changes when you change the default.".into(),
    }
}

/// The tone and words under a Claude option (`accountStatus` with the project page's suffixes).
#[must_use]
pub fn claude_option(account: &Value, usage: Option<&Value>) -> (AccountTone, String) {
    let (tone, meta) = claude_status(account, usage, false, 0);
    let words = if Readiness::of_provider(Provider::Claude, account, usage) != Readiness::Ready {
        format!("{meta} · sign in from Manage accounts")
    } else if tone != AccountTone::Ok {
        meta
    } else if meta == "Signed in" {
        meta
    } else {
        format!("{meta} · signed in")
    };
    (tone, words)
}

/// The words under a Codex or Antigravity option.
#[must_use]
pub fn other_option(p: Provider, account: &Value) -> String {
    match Readiness::of(account, None) {
        Readiness::Ready if account.get("builtin").and_then(Value::as_bool) == Some(true) => match p {
            Provider::Antigravity => "Host Antigravity login".into(),
            _ => "Host Codex home".into(),
        },
        Readiness::Ready => "Signed in".into(),
        r => r.reason().into(),
    }
}

/// The critical-limit notice of the Claude group: the title, the line under it, and the
/// account with the most room left to offer instead (its id and name).
#[derive(Clone, Debug, PartialEq)]
pub struct LimitNotice {
    pub title: String,
    pub body: String,
    pub alternative: Option<(String, String)>,
}

/// The notice when the chosen Claude account reached its limit, else `None`.
#[must_use]
pub fn limit_notice(snapshot: &Value, usage: &dyn Fn(&str) -> Option<Value>, choice: Option<&str>, now_ms: f64, parse_iso: impl Fn(&str) -> Option<f64>) -> Option<LimitNotice> {
    let effective = resolve(snapshot, choice).or_else(|| default_account(snapshot))?;
    let own = usage(id_of(effective));
    let (tone, _) = claude_status(effective, own.as_ref(), false, 0);
    let primary = claude_primary(own.as_ref())?;
    if tone != AccountTone::Critical {
        return None;
    }
    let alternative = accounts(snapshot)
        .iter()
        .filter(|a| id_of(a) != id_of(effective))
        .filter_map(|a| {
            let u = usage(id_of(a));
            let (tone, _) = claude_status(a, u.as_ref(), false, 0);
            (tone == AccountTone::Ok).then(|| (a, claude_primary(u.as_ref()).map_or(0.0, |m| m.percent)))
        })
        .min_by(|x, y| x.1.total_cmp(&y.1));
    let reset = format_reset(primary.resets_at.as_deref().and_then(parse_iso), now_ms).unwrap_or_else(|| "Resets soon".into());
    let rest = match alternative {
        Some((a, percent)) => format!(" {} has the most room left ({}% used).", name_of(a), percent.round()),
        None => " No other account has room left right now.".into(),
    };
    Some(LimitNotice {
        title: format!("{} reached its {} limit", name_of(effective), primary.label),
        body: format!("{reset}.{rest}"),
        alternative: alternative.map(|(a, _)| (id_of(a).to_owned(), name_of(a).to_owned())),
    })
}

/// Whether the chosen Claude account is signed out (the sign-in notice shows).
#[must_use]
pub fn signed_out(snapshot: &Value, usage: &dyn Fn(&str) -> Option<Value>, choice: Option<&str>) -> Option<(String, String)> {
    let effective = resolve(snapshot, choice).or_else(|| default_account(snapshot))?;
    let (tone, _) = claude_status(effective, usage(id_of(effective)).as_ref(), false, 0);
    (tone == AccountTone::SignedOut).then(|| (id_of(effective).to_owned(), name_of(effective).to_owned()))
}

/// The compact usage on the right of a Claude option: `None` before usage arrived (a skeleton),
/// else the words to show and, with a window, its percent.
#[must_use]
pub fn compact_usage(usage: Option<&Value>, signed_out: bool) -> Option<(String, Option<(String, f64, UsageTone)>)> {
    if signed_out {
        return Some(("Sign in to see usage".into(), None));
    }
    let usage = usage?;
    match claude_primary(Some(usage)) {
        Some(m) => Some((String::new(), Some((m.label, m.percent, usage_tone(m.percent))))),
        None if matches!(usage.get("status").and_then(Value::as_str), Some("error" | "signed_out")) => Some(("Usage not available".into(), None)),
        None => Some(("No usage yet".into(), None)),
    }
}

/// The host refused a choice because the account is signed out: its sentence without the
/// transport tag (`toastAccountChoiceError`).
#[must_use]
pub fn signed_out_refusal(code: &str, message: &str) -> Option<String> {
    let codes = ["claude_account_signed_out", "codex_account_signed_out", "antigravity_account_signed_out"];
    let tagged = codes.iter().find(|c| message.starts_with(&format!("{c}: ")));
    if !codes.contains(&code) && tagged.is_none() {
        return None;
    }
    let tag = tagged.copied().unwrap_or(code);
    Some(message.strip_prefix(&format!("{tag}: ")).unwrap_or(message).to_owned())
}

#[cfg(test)]
#[path = "project_accounts_tests.rs"]
mod tests;
