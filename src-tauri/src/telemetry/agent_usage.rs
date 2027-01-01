//! Turns and tokens per agent and model, one event a day for each pair.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::catalog::{AgentKind, TelemetryEvent};
use super::daily::DailyTotals;
use super::model_kind::ModelKind;
use super::Telemetry;

pub const FILE: &str = "agent_usage.json";
/// The ingest Worker rejects a larger integer.
const MAX_WIRE_INTEGER: u64 = (1 << 53) - 1;

/// Input tokens leave out the cached ones, which count in `cache`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache: u64,
    pub thought: u64,
}

impl TokenCounts {
    fn plus(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            cache: self.cache.saturating_add(other.cache),
            thought: self.thought.saturating_add(other.thought),
        }
    }

    /// Leaves out `thought`, which some agents count inside `output`.
    fn total(self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache)
    }

    fn holds(self, part: Self) -> bool {
        self.input >= part.input && self.output >= part.output && self.cache >= part.cache
    }
}

/// One row of `_meta.quota.model_usage` on a prompt response: what one model
/// spent in the turn, sub-agents included when the agent reports them. Its input
/// leaves out the cached tokens, as in the response's own usage.
#[derive(Deserialize)]
struct ModelRow {
    model: String,
    token_count: ModelRowTokens,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ModelRowTokens {
    input_tokens: u64,
    output_tokens: u64,
    cached_input_tokens: u64,
    #[serde(alias = "cacheWriteInputTokens")]
    cached_write_tokens: u64,
    reasoning_output_tokens: u64,
}

/// The `usage` the Claude and Codex adapters put on a prompt response. ACP v1
/// does not define it. A report without one of its totals counts as none.
fn main_loop_tokens(response: &Value) -> Option<TokenCounts> {
    let usage = response.get("usage")?;
    let count = |key| usage.get(key).and_then(Value::as_u64);
    count("totalTokens")?;
    Some(TokenCounts {
        input: count("inputTokens")?,
        output: count("outputTokens")?,
        cache: count("cachedReadTokens")
            .unwrap_or(0)
            .saturating_add(count("cachedWriteTokens").unwrap_or(0)),
        thought: count("thoughtTokens").unwrap_or(0),
    })
}

fn tokens_by_model(response: &Value) -> Vec<(ModelKind, TokenCounts)> {
    let rows = response
        .get("_meta")
        .and_then(|meta| meta.get("quota")?.get("model_usage"))
        .and_then(|rows| Vec::<ModelRow>::deserialize(rows).ok())
        .unwrap_or_default();
    let mut by_model: Vec<(ModelKind, TokenCounts)> = Vec::new();
    for ModelRow { model, token_count } in rows {
        let model = ModelKind::of_model_id(&model);
        let tokens = TokenCounts {
            input: token_count.input_tokens,
            output: token_count.output_tokens,
            cache: token_count
                .cached_input_tokens
                .saturating_add(token_count.cached_write_tokens),
            thought: token_count.reasoning_output_tokens,
        };
        match by_model.iter_mut().find(|(known, _)| *known == model) {
            Some((_, total)) => *total = total.plus(tokens),
            None => by_model.push((model, tokens)),
        }
    }
    by_model
}

/// The model that ran the agent's main loop. The response's own usage covers
/// only that loop, so it is the smallest row that still holds this usage, even
/// when a sub-agent on another model spent more. Without such a row it is the
/// one with the most tokens.
fn main_model(
    by_model: &[(ModelKind, TokenCounts)],
    main_loop: Option<TokenCounts>,
) -> Option<ModelKind> {
    main_loop
        .filter(|used| used.total() > 0)
        .and_then(|used| {
            by_model
                .iter()
                .filter(|(_, tokens)| tokens.holds(used))
                .min_by_key(|(_, tokens)| tokens.total())
        })
        .or_else(|| by_model.iter().max_by_key(|(_, tokens)| tokens.total()))
        .map(|(model, _)| *model)
}

/// A turn the agent ended itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedTurn {
    pub agent: AgentKind,
    /// The model the turn counts under.
    pub model: ModelKind,
    /// Empty when the agent reported no usage.
    pub tokens: Vec<(ModelKind, TokenCounts)>,
}

impl FinishedTurn {
    /// `selected` is the session's model. It stands in when `response`, the
    /// raw `session/prompt` result, does not name the models that ran.
    pub fn new(agent: AgentKind, selected: ModelKind, response: &Value) -> Self {
        let main_loop = main_loop_tokens(response);
        let by_model = tokens_by_model(response);
        match main_model(&by_model, main_loop) {
            Some(model) => Self {
                agent,
                model,
                tokens: by_model,
            },
            None => Self {
                agent,
                model: selected,
                tokens: main_loop.map(|used| (selected, used)).into_iter().collect(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUsage {
    pub agent: AgentKind,
    pub model: ModelKind,
    /// 0 for a model that only helped in turns counted under another one.
    pub turns: u32,
    /// `None` until a turn reported its tokens, so an unknown count never
    /// reads as zero.
    pub tokens: Option<TokenCounts>,
}

impl AgentUsage {
    fn none(agent: AgentKind, model: ModelKind) -> Self {
        Self {
            agent,
            model,
            turns: 0,
            tokens: None,
        }
    }

    pub fn properties(&self) -> Map<String, Value> {
        let mut props = Map::new();
        props.insert("agent".into(), self.agent.as_str().into());
        props.insert("model".into(), self.model.as_str().into());
        props.insert("turns".into(), self.turns.into());
        props.insert("tokens_reported".into(), self.tokens.is_some().into());
        if let Some(tokens) = self.tokens {
            for (key, count) in [
                ("input_tokens", tokens.input),
                ("output_tokens", tokens.output),
                ("cache_tokens", tokens.cache),
            ] {
                props.insert(key.into(), count.min(MAX_WIRE_INTEGER).into());
            }
            // An agent that does not count its thinking apart reports 0.
            if tokens.thought > 0 {
                let thought = tokens.thought.min(MAX_WIRE_INTEGER);
                props.insert("thought_tokens".into(), thought.into());
            }
        }
        props
    }
}

impl DailyTotals for AgentUsage {
    const FILE: &'static str = FILE;

    fn key(&self) -> String {
        format!("{}:{}", self.agent.as_str(), self.model.as_str())
    }

    fn event(&self) -> TelemetryEvent {
        TelemetryEvent::AgentUsageDaily(*self)
    }
}

impl Telemetry {
    /// `true` when the turn was counted and the totals need a save.
    pub(super) fn count_agent_turn(&self, turn: FinishedTurn, now: DateTime<Utc>) -> bool {
        self.count_today(&self.agent_usage, now, |log, today| {
            let counted = log.row(today, AgentUsage::none(turn.agent, turn.model));
            counted.turns = counted.turns.saturating_add(1);
            for (model, tokens) in turn.tokens {
                let used = log.row(today, AgentUsage::none(turn.agent, model));
                used.tokens = Some(used.tokens.unwrap_or_default().plus(tokens));
            }
        })
    }
}
