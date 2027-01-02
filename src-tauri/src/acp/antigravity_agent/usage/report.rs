use crate::acp::antigravity_accounts::usage::{
    AntigravityAccountUsage, AntigravityUsageStatus, AntigravityUsageWindow,
};

/// The heading of the older `agy_acp_server`.
const QUOTA_HEADING: &str = "### Quota Limits";
/// The heading of `agy acp`.
const CLI_QUOTA_HEADING: &str = "### Quota";
const RESET_FORMATS: [&str; 2] = ["%b %d, %Y, %H:%M UTC", "%Y-%m-%d %H:%M UTC"];
const MAX_LINE_CHARS: usize = 300;
const NO_LIMITS: &str = "Antigravity listed no quota limits.";

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum QuotaReport {
    Meters {
        windows: Vec<AntigravityUsageWindow>,
        notes: Vec<String>,
    },
    NoMeters(Vec<String>),
}

impl QuotaReport {
    pub(crate) fn into_usage(self, account_id: &str, checked_at: i64) -> AntigravityAccountUsage {
        let (status, windows, notes) = match self {
            Self::Meters { windows, notes } => (AntigravityUsageStatus::Ok, windows, notes),
            Self::NoMeters(notes) => (AntigravityUsageStatus::Unavailable, Vec::new(), notes),
        };
        AntigravityAccountUsage {
            account_id: account_id.to_string(),
            status,
            plan_type: None,
            windows,
            checked_at,
            message: (!notes.is_empty()).then(|| notes.join("\n")),
        }
    }
}

impl QuotaReport {
    /// Meters, most used first, or the notes alone when there is no meter.
    pub(super) fn new(mut windows: Vec<AntigravityUsageWindow>, mut notes: Vec<String>) -> Self {
        if windows.is_empty() {
            if notes.is_empty() {
                notes.push(NO_LIMITS.to_string());
            }
            return Self::NoMeters(notes);
        }
        windows.sort_by(|a, b| b.percent.total_cmp(&a.percent));
        Self::Meters { windows, notes }
    }
}

#[must_use]
pub(crate) fn parse_usage_reply(text: &str) -> QuotaReport {
    let Some((cli, section)) = quota_section(text) else {
        return QuotaReport::NoMeters(vec![first_line(text)]);
    };
    let mut windows = Vec::new();
    let mut notes = Vec::new();
    let mut group: Option<&str> = None;
    for line in section {
        let indent = line.len() - line.trim_start().len();
        let Some(item) = line.trim().strip_prefix("- ") else {
            continue;
        };
        if item.starts_with('*') && !item.starts_with("**") {
            continue;
        }
        let field = if cli {
            cli_field(item, indent > 0)
        } else {
            bold(item)
        };
        match (indent, field) {
            (0, Some(Bold::Heading(name))) => group = Some(name),
            (0, Some(Bold::Field(name, value))) => notes.push(clip(&format!("{name}: {value}"))),
            (0, None) => notes.push(clip(item)),
            (_, Some(Bold::Field(name, value))) => {
                let label = bucket_label(group, without_remaining(name));
                match window(&label, value, cli) {
                    Some(window) => windows.push(window),
                    None => notes.push(clip(&format!("{}: {value}", bucket_label(group, name)))),
                }
            }
            (_, _) => notes.push(clip(&bucket_label(group, item))),
        }
    }
    QuotaReport::new(windows, notes)
}

/// Whether `agy acp` wrote the quota section, and its lines.
fn quota_section(text: &str) -> Option<(bool, impl Iterator<Item = &str>)> {
    let mut lines = text.lines();
    let heading = lines
        .by_ref()
        .map(str::trim)
        .find(|line| *line == QUOTA_HEADING || *line == CLI_QUOTA_HEADING)?;
    Some((
        heading == CLI_QUOTA_HEADING,
        lines.take_while(|line| !line.trim_start().starts_with("### ")),
    ))
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || "Antigravity sent an empty /usage reply.".to_string(),
            clip,
        )
}

enum Bold<'a> {
    Heading(&'a str),
    Field(&'a str, &'a str),
}

fn bold(item: &str) -> Option<Bold<'_>> {
    let inner = item.strip_prefix("**")?;
    let (name, rest) = inner.split_once("**")?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(Bold::Heading(name.trim()));
    }
    Some(Bold::Field(name.trim().strip_suffix(':')?.trim(), rest))
}

/// `**Group**`, `**Group**: text`, or under a group `Name: value`.
fn cli_field(item: &str, nested: bool) -> Option<Bold<'_>> {
    if nested {
        let (name, value) = item.rsplit_once(": ")?;
        return Some(Bold::Field(name.trim(), value.trim()));
    }
    let (name, rest) = item.strip_prefix("**")?.split_once("**")?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(Bold::Heading(name.trim()));
    }
    Some(Bold::Field(name.trim(), rest.strip_prefix(':')?.trim()))
}

/// The meter shows what is used, so "Weekly Limit Remaining" is "Weekly Limit".
pub(super) fn without_remaining(name: &str) -> &str {
    let name = name.trim();
    let cut = name.len().saturating_sub(" remaining".len());
    match (name.get(..cut), name.get(cut..)) {
        (Some(head), Some(tail))
            if tail.eq_ignore_ascii_case(" remaining") && !head.trim().is_empty() =>
        {
            head.trim_end()
        }
        _ => name,
    }
}

pub(super) fn bucket_label(group: Option<&str>, bucket: &str) -> String {
    match group {
        Some(group) => format!("{group} · {bucket}"),
        None => bucket.to_string(),
    }
}

fn window(label: &str, value: &str, cli: bool) -> Option<AntigravityUsageWindow> {
    let (amount, reset) = match value
        .strip_suffix(')')
        .and_then(|value| value.split_once(" (resets "))
    {
        Some((amount, reset)) => (amount, Some(reset)),
        None => (value, None),
    };
    let suffix = if cli { "%" } else { "% remaining" };
    let remaining: f64 = amount.strip_suffix(suffix)?.trim().parse().ok()?;
    if !(0.0..=100.0).contains(&remaining) {
        return None;
    }
    Some(meter(
        label,
        label,
        100.0 - remaining,
        reset.and_then(reset_iso),
    ))
}

pub(super) fn meter(
    label: &str,
    model_id: &str,
    percent: f64,
    resets_at: Option<String>,
) -> AntigravityUsageWindow {
    AntigravityUsageWindow {
        kind: "model".to_string(),
        label: label.to_string(),
        model_id: model_id.to_string(),
        percent,
        resets_at,
    }
}

fn reset_iso(text: &str) -> Option<String> {
    RESET_FORMATS
        .iter()
        .find_map(|format| chrono::NaiveDateTime::parse_from_str(text.trim(), format).ok())
        .and_then(|at| iso(at.and_utc()))
}

/// A reset at the epoch means the window has not started.
pub(super) fn iso(at: chrono::DateTime<chrono::Utc>) -> Option<String> {
    (at.timestamp() > 0).then(|| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub(super) fn clip(line: &str) -> String {
    line.chars().take(MAX_LINE_CHARS).collect()
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
