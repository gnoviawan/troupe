//! `agy usage --json`: the quota of the host's own login, without a session.
//! The command takes no `--gemini-dir`, so added Accounts use ACP `/usage`.

use serde_json::Value;

use super::report::{bucket_label, clip, iso, meter, without_remaining, QuotaReport};
use crate::acp::antigravity_agent::runtime::Output;

#[derive(Debug, PartialEq)]
pub(super) enum CliUsage {
    Report(QuotaReport),
    SignedOut,
    /// The command failed or its output is unknown.
    Failed,
}

pub(super) fn parse(output: &Output) -> CliUsage {
    let json = output
        .stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .or_else(|| serde_json::from_str::<Value>(output.stdout.trim()).ok());
    if output.ok {
        if let Some(data) = json
            .as_ref()
            .filter(|json| json["command"]["name"] == "usage")
            .and_then(|json| json.pointer("/command/data"))
        {
            return CliUsage::Report(report(data));
        }
        return CliUsage::Failed;
    }
    let said = format!("{}\n{}", output.stderr, output.stdout).to_lowercase();
    if said.contains("please sign in") || said.contains("not signed in") {
        CliUsage::SignedOut
    } else if said.contains("no quota summary is available") {
        CliUsage::Report(QuotaReport::NoMeters(vec![
            "No account quota summary is available for this account.".to_string(),
        ]))
    } else {
        CliUsage::Failed
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn report(data: &Value) -> QuotaReport {
    let mut windows = Vec::new();
    let mut notes = Vec::new();
    for group in list(data, "groups") {
        let name = text(group, "name");
        let buckets = list(group, "buckets");
        if buckets.is_empty() {
            if let Some(about) = text(group, "description") {
                notes.push(clip(&match name {
                    Some(name) => format!("{name}: {about}"),
                    None => about.to_string(),
                }));
            }
            continue;
        }
        for bucket in buckets {
            let id = text(bucket, "id");
            let title = text(bucket, "name")
                .map(without_remaining)
                .or_else(|| text(bucket, "window").map(window_name))
                .or(id)
                .unwrap_or("Limit");
            let label = bucket_label(name, title);
            let reset = text(bucket, "reset_time")
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .and_then(|at| iso(at.to_utc()));
            let left = bucket.get("remaining_fraction").and_then(Value::as_f64);
            if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
                notes.push(clip(&format!("{label}: disabled")));
            } else if let Some(left) = left.filter(|left| (0.0..=1.0).contains(left)) {
                // The CLI prints f32 values; one decimal drops their noise.
                let used = ((1.0 - left) * 1000.0).round() / 10.0;
                windows.push(meter(&label, id.unwrap_or(&label), used, reset));
            } else if let Some(amount) = bucket.get("remaining_amount").filter(|v| !v.is_null()) {
                let amount = amount
                    .as_str()
                    .map_or_else(|| amount.to_string(), str::to_string);
                let reset = reset
                    .map(|at| format!(" (resets {at})"))
                    .unwrap_or_default();
                notes.push(clip(&format!("{label}: {amount} remaining{reset}")));
            }
        }
    }
    QuotaReport::new(windows, notes)
}

fn window_name(window: &str) -> &str {
    match window {
        "weekly" => "Weekly Limit",
        "5h" => "Five Hour Limit",
        "daily" => "Daily Limit",
        "monthly" => "Monthly Limit",
        other => other,
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
