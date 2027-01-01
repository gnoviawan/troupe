//! Settings → Approvals, pure: the host's approval rules, its fixed always-asks list, and
//! which paired devices may approve. Everything is read leniently from host JSON, so a field
//! this build does not know never hides a rule.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use crate::crew_requests::{CHECK_FIRST, RuleMatch};
pub use crate::crew_requests::{Support, unknown_command};

/// One thing a member may do without asking (`ApprovalRule` in the host contract).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub member_id: String,
    pub label: String,
    #[serde(default, rename = "match")]
    pub matcher: RuleMatch,
    #[serde(default)]
    pub created_at: Option<u64>,
    /// The id of the device that allowed it.
    #[serde(default)]
    pub created_by_device: Option<String>,
    #[serde(default)]
    pub uses: Option<u64>,
    #[serde(default)]
    pub last_used_at: Option<i64>,
    #[serde(default)]
    pub enabled: bool,
    /// Made from an offer, so it is narrower than one made by hand.
    #[serde(default)]
    pub offered: bool,
}

/// One category that always reaches the user, whatever the rules say.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AlwaysAsks {
    pub id: String,
    pub label: String,
}

/// The rules in a `{rules}` reply or in the Crew view. None when the value carries no list
/// (an older host's view). An entry this build cannot read is skipped, not the whole list.
#[must_use]
pub fn rules(value: &Value) -> Option<Vec<Rule>> {
    Some(entries(value.get("rules")?.as_array()?))
}

/// The `{rule}` a `crew_rule_from_request` reply carries.
#[must_use]
pub fn rule(value: &Value) -> Option<Rule> {
    Rule::deserialize(value.get("rule")?).ok()
}

/// The `crew_always_asks` reply.
#[must_use]
pub fn always_asks(value: &Value) -> Option<Vec<AlwaysAsks>> {
    Some(entries(value.as_array()?))
}

fn entries<T: serde::de::DeserializeOwned>(list: &[Value]) -> Vec<T> {
    list.iter().filter_map(|v| T::deserialize(v).ok()).collect()
}

/// "Since 12 Dec · used 14 times · last 09:30 · allowed on Dina's iPhone", without the parts the
/// host did not send.
#[must_use]
pub fn meta(since: Option<&str>, uses: Option<u64>, last: Option<&str>, device: Option<&str>) -> String {
    let used = uses.map(|n| match n {
        0 => "not used yet".to_owned(),
        1 => "used 1 time".to_owned(),
        n => format!("used {n} times"),
    });
    [since.map(|d| format!("Since {d}")), used, last.map(|at| format!("last {at}")), device.map(|d| format!("allowed on {d}"))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// What a rule covers and then its [`meta`], on one line: "Covers every command · since 12 Dec".
#[must_use]
pub fn line(covers: Option<String>, meta: String) -> String {
    match covers {
        Some(covers) if meta.is_empty() => covers,
        Some(covers) => match meta.strip_prefix("Since ") {
            Some(rest) => format!("{covers} · since {rest}"),
            None => format!("{covers} · {meta}"),
        },
        None => meta,
    }
}

/// The icon (a `components/icons` export) of an always-asks category.
#[must_use]
pub fn always_icon(id: &str) -> &'static str {
    match id {
        "payments" => "Banknote",
        "mass_messaging" => "Users",
        "delete" => "Trash2",
        "public_posting" => "Megaphone",
        "unassigned_app" => "Plug",
        CHECK_FIRST => "AlertTriangle",
        _ => "Lock",
    }
}

/// The devices a raw `devices.list` reply says may approve. A host leaves `canApprove` out
/// when it is false, so an empty set can mean "nobody" or "this host does not know the field".
#[must_use]
pub fn approvers(list: &Value) -> BTreeSet<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|d| d.get("canApprove").and_then(Value::as_bool) == Some(true))
        .filter_map(|d| d.get("id")?.as_str().map(str::to_owned))
        .collect()
}

/// What a device row offers under "Who can approve".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceControl {
    /// Only its access in words: the host has no such setting, or this client may not change it.
    Label,
    /// The choice, shown but fixed, because it is this very device.
    OwnDevice,
    /// The choice, shown but fixed: a device that can only watch can never approve.
    NeedsFullControl,
    /// The choice.
    Choice,
}

/// The facts [`device_control`] decides from.
#[derive(Clone, Copy, Debug)]
pub struct DeviceFacts {
    pub support: Support,
    /// This client may manage devices.
    pub manages: bool,
    /// A device on an old shared access link, which the host does not gate per device.
    pub compat: bool,
    pub own: bool,
    pub full_control: bool,
}

#[must_use]
pub fn device_control(f: DeviceFacts) -> DeviceControl {
    if f.support != Support::Yes || !f.manages || f.compat {
        DeviceControl::Label
    } else if f.own {
        DeviceControl::OwnDevice
    } else if !f.full_control {
        DeviceControl::NeedsFullControl
    } else {
        DeviceControl::Choice
    }
}

#[cfg(test)]
#[path = "crew_rules_tests.rs"]
mod tests;
