//! Settings → Accounts → Token use: the tokens per day, agent and model that the host sums
//! from the Claude Code and Codex transcripts (`list_token_usage`). One reply holds the longest
//! range; a shorter one is a slice of it.

use std::collections::BTreeMap;

use serde_json::Value;

use super::account_chip::iso_ms;
use super::accounts::Provider;

/// The ranges the page offers, in days. The last is what the host is asked for.
pub const RANGES: [usize; 3] = [7, 30, 90];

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

#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Days before the last day of the history.
    ago: usize,
    agent: Provider,
    model: String,
    tokens: Tokens,
}

/// A `list_token_usage` reply.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    rows: Vec<Row>,
    /// Transcripts the host could not read.
    pub unread_files: usize,
}

/// One range of a history.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    /// One entry a day, the oldest first and today last.
    pub days: Vec<Tokens>,
    pub total: Tokens,
    /// The models by their tokens, the most first.
    pub models: Vec<(Provider, String, f64)>,
}

fn day_ms(v: &Value) -> Option<f64> {
    iso_ms(Some(&format!("{}T00:00:00Z", v.as_str()?)))
}

impl History {
    /// Reads a reply; `None` when it is not one. A row this client cannot place is left out.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let until = day_ms(v.get("until")?)?;
        let rows = v.get("rows")?.as_array()?;
        let row = |r: &Value| {
            let count = |key: &str| r.get(key).and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
            let ago = (until - day_ms(r.get("day")?)?) / DAY_MS;
            Some(Row {
                ago: (ago >= 0.0).then_some(ago.round() as usize)?,
                agent: match r.get("agent")?.as_str()? {
                    "claude" => Provider::Claude,
                    "codex" => Provider::Codex,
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

    /// The last `days` days.
    #[must_use]
    pub fn range(&self, days: usize) -> Range {
        let mut out = Range { days: vec![Tokens::default(); days], total: Tokens::default(), models: Vec::new() };
        let mut models: BTreeMap<(&str, &str), (Provider, f64)> = BTreeMap::new();
        for r in self.rows.iter().filter(|r| r.ago < days) {
            out.days[days - 1 - r.ago].add(r.tokens);
            out.total.add(r.tokens);
            models.entry((r.agent.id(), &r.model)).or_insert((r.agent, 0.0)).1 += r.tokens.total();
        }
        out.models = models.into_iter().map(|((_, model), (agent, tokens))| (agent, model.to_owned(), tokens)).collect();
        out.models.sort_by(|a, b| b.2.total_cmp(&a.2));
        out
    }
}

/// Minutes east of UTC of the clock whose day starts at `day_start_ms`.
#[must_use]
pub fn utc_offset_minutes(day_start_ms: f64) -> i32 {
    let west = day_start_ms.rem_euclid(DAY_MS) / 60_000.0;
    // Zones run from 12 hours west to 14 hours east.
    (if west > 720.0 { 1440.0 - west } else { -west }).round() as i32
}

#[cfg(test)]
#[path = "token_usage_tests.rs"]
mod tests;
