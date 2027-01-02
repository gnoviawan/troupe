//! Settings → Accounts → Token use: the tokens per day, agent and model that the host sums
//! from the Claude Code, Codex and Pi transcripts (`list_token_usage`). One reply holds the longest
//! range; a shorter one is a slice of it.

use std::collections::BTreeMap;

use serde_json::Value;

use super::account_chip::iso_ms;
use super::accounts::Provider;

/// A range the page offers: its days, and how many of them one bar holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub label: &'static str,
    pub days: usize,
    pub step: usize,
}

/// Every range is a whole number of bars. The last is what the host is asked for. A quarter in
/// days would be bars too thin to read or to press, so it goes by the week.
pub const PERIODS: [Period; 3] = [
    Period { label: "7 days", days: 7, step: 1 },
    Period { label: "30 days", days: 30, step: 1 },
    Period { label: "12 weeks", days: 84, step: 7 },
];

const DAY_MS: f64 = 86_400_000.0;

/// Token counts that do not overlap: cached tokens are not in `input`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub input: f64,
    pub output: f64,
    /// Read from and written to the prompt cache.
    pub cached: f64,
}

impl Tokens {
    #[must_use]
    pub fn total(&self) -> f64 {
        self.input + self.output + self.cached
    }

    fn add(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.cached += other.cached;
    }
}

/// The agent whose chat files a count comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Account(Provider),
    Pi,
}

impl Agent {
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Account(p) => p.id(),
            Self::Pi => "pi",
        }
    }

    #[must_use]
    pub fn heading(self) -> &'static str {
        match self {
            Self::Account(p) => p.heading(),
            Self::Pi => "Pi",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// The day, as its midnight in UTC.
    day: f64,
    agent: Agent,
    model: String,
    tokens: Tokens,
}

/// A `list_token_usage` reply.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    rows: Vec<Row>,
    /// Transcripts and folders the host could not read.
    pub unread_files: usize,
}

/// One model's tokens in a range.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub agent: Agent,
    pub name: String,
    pub total: f64,
    /// Its tokens in each bar.
    pub bars: Vec<f64>,
}

/// One range of a history.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    /// The oldest first; the last one ends today.
    pub bars: Vec<Tokens>,
    pub total: Tokens,
    /// The models by their tokens, the most first.
    pub models: Vec<Model>,
}

fn day_ms(v: &Value) -> Option<f64> {
    iso_ms(Some(&format!("{}T00:00:00Z", v.as_str()?)))
}

impl History {
    /// Reads a reply; `None` when it is not one. A row this client cannot place is left out.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        day_ms(v.get("until")?)?;
        let rows = v.get("rows")?.as_array()?;
        let row = |r: &Value| {
            let count = |key: &str| r.get(key).and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
            Some(Row {
                day: day_ms(r.get("day")?)?,
                agent: match r.get("agent")?.as_str()? {
                    "claude" => Agent::Account(Provider::Claude),
                    "codex" => Agent::Account(Provider::Codex),
                    "pi" => Agent::Pi,
                    _ => return None,
                },
                model: r.get("model")?.as_str()?.to_owned(),
                tokens: Tokens { input: count("input"), output: count("output"), cached: count("cacheRead") + count("cacheWrite") },
            })
        };
        Some(Self {
            rows: rows.iter().filter_map(row).collect(),
            unread_files: v.get("unreadFiles").and_then(Value::as_u64).unwrap_or(0) as usize,
        })
    }

    /// The days of `period`, ending `today` (see [`today`]). A history read yesterday keeps
    /// each count on its own day.
    #[must_use]
    pub fn range(&self, period: Period, today: f64) -> Range {
        let bars = period.days / period.step;
        let mut out = Range { bars: vec![Tokens::default(); bars], total: Tokens::default(), models: Vec::new() };
        let mut models: BTreeMap<(&str, &str), Model> = BTreeMap::new();
        for r in &self.rows {
            let ago = (today - r.day) / DAY_MS;
            if ago < 0.0 || ago >= period.days as f64 {
                continue;
            }
            let bar = bars - 1 - ago as usize / period.step;
            out.bars[bar].add(r.tokens);
            out.total.add(r.tokens);
            let model = models.entry((r.agent.id(), &r.model)).or_insert_with(|| Model { agent: r.agent, name: r.model.clone(), total: 0.0, bars: vec![0.0; bars] });
            model.total += r.tokens.total();
            model.bars[bar] += r.tokens.total();
        }
        out.models = models.into_values().collect();
        out.models.sort_by(|a, b| b.total.total_cmp(&a.total));
        out
    }
}

/// Today on a clock `offset_minutes` east of UTC, as that date's midnight in UTC.
#[must_use]
pub fn today(now_ms: f64, offset_minutes: i32) -> f64 {
    ((now_ms + f64::from(offset_minutes) * 60_000.0) / DAY_MS).floor() * DAY_MS
}

#[cfg(test)]
#[path = "token_usage_tests.rs"]
mod tests;
