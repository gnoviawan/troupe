//! Turns and tokens per agent and model, one event a day for each pair. The
//! running totals live in `agent_usage.json`, so a day that ended while the
//! host was off is sent at the next start.

use std::path::{Path, PathBuf};

use agent_client_protocol::schema::v1::PromptResponse;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::catalog::{AgentKind, TelemetryEvent, Tier};
use super::model_kind::ModelKind;
use super::sender::Queued;
use super::state::InstallId;
use super::{policy, start_of_utc_day, utc_day, write_owner_only, Telemetry};

pub const FILE: &str = "agent_usage.json";
pub const FORCE_ENV: &str = "TROUPE_TELEMETRY_FLUSH_DAY";
/// The ingest Worker rejects a batch that holds an event older than 30 days.
const KEEP_DAYS: i64 = 28;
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

fn tokens_by_model(response: &PromptResponse) -> Vec<(ModelKind, TokenCounts)> {
    let rows = response
        .meta
        .as_ref()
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
    /// `selected` is the session's model. It stands in when the response does
    /// not name the models that ran.
    pub fn new(agent: AgentKind, selected: ModelKind, response: &PromptResponse) -> Self {
        let main_loop = response.usage.as_ref().map(|usage| TokenCounts {
            input: usage.input_tokens,
            output: usage.output_tokens,
            cache: usage
                .cached_read_tokens
                .unwrap_or(0)
                .saturating_add(usage.cached_write_tokens.unwrap_or(0)),
            thought: usage.thought_tokens.unwrap_or(0),
        });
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayUsage {
    pub day: i64,
    pub usage: AgentUsage,
}

impl DayUsage {
    /// The same day, agent and model always make the same event id, so PostHog
    /// keeps one of a send that was repeated after a crash.
    fn queued(&self, install_id: InstallId) -> Queued {
        let key = format!(
            "agent_usage_daily:{}:{}:{}:{}",
            install_id.to_wire(),
            self.day,
            self.usage.agent.as_str(),
            self.usage.model.as_str()
        );
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&Sha256::digest(key.as_bytes())[..16]);
        let noon = start_of_utc_day(self.day) + chrono::Duration::hours(12);
        Queued {
            uuid: uuid::Builder::from_random_bytes(bytes).into_uuid(),
            ..Queued::new(
                TelemetryEvent::AgentUsageDaily(self.usage),
                install_id,
                noon,
            )
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageLog {
    /// The install ID the totals were counted under. Totals of an earlier ID
    /// never leave under a new one.
    pub install_id: Option<InstallId>,
    pub days: Vec<DayUsage>,
    #[serde(skip)]
    unsaved: bool,
}

impl UsageLog {
    fn add(&mut self, install_id: InstallId, day: i64, turn: FinishedTurn) {
        self.prune(Some(install_id), day);
        self.install_id = Some(install_id);
        self.unsaved = true;
        let counted = self.row(day, turn.agent, turn.model);
        counted.turns = counted.turns.saturating_add(1);
        for (model, tokens) in turn.tokens {
            let used = self.row(day, turn.agent, model);
            used.tokens = Some(used.tokens.unwrap_or_default().plus(tokens));
        }
    }

    fn row(&mut self, day: i64, agent: AgentKind, model: ModelKind) -> &mut AgentUsage {
        let known = self
            .days
            .iter()
            .position(|row| row.day == day && row.usage.agent == agent && row.usage.model == model);
        let at = known.unwrap_or_else(|| {
            self.days.push(DayUsage {
                day,
                usage: AgentUsage {
                    agent,
                    model,
                    turns: 0,
                    tokens: None,
                },
            });
            self.days.len() - 1
        });
        &mut self.days[at].usage
    }

    /// Keeps what may still be sent: nothing without an `owner` (usage stats
    /// are off), nothing another install ID counted, no day too old to accept.
    fn prune(&mut self, owner: Option<InstallId>, today: i64) {
        let before = self.days.len();
        if owner.is_none() || self.install_id != owner {
            self.days.clear();
        }
        self.days.retain(|row| row.day >= today - KEEP_DAYS);
        self.unsaved |= self.days.len() != before;
    }

    /// Drops the finished days in `batch`. A total that grew since it was
    /// queued stays and is sent again under the same event id.
    fn forget_sent(&mut self, batch: &[Queued], today: i64) {
        let Some(install_id) = self.install_id else {
            return;
        };
        let before = self.days.len();
        self.days.retain(|row| {
            let sent = row.queued(install_id);
            row.day >= today
                || !batch
                    .iter()
                    .any(|queued| queued.uuid == sent.uuid && queued.event == sent.event)
        });
        self.unsaved |= self.days.len() != before;
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> UsageLog {
    std::fs::read(path(dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, log: &UsageLog) -> std::io::Result<()> {
    if log.days.is_empty() {
        return match std::fs::remove_file(path(dir)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    write_owner_only(dir, FILE, log)
}

impl Telemetry {
    /// `true` when the turn was counted and the totals need a save.
    pub(super) fn count_agent_turn(&self, turn: FinishedTurn, now: DateTime<Utc>) -> bool {
        let state = self.state.lock();
        if !policy::allowed(Tier::Usage, &state, &self.env.lock()) {
            return false;
        }
        self.agent_usage
            .lock()
            .add(state.install_id, utc_day(now), turn);
        true
    }

    pub(super) fn prune_agent_usage(&self, now: DateTime<Utc>) {
        let state = self.state.lock();
        let owner =
            policy::allowed(Tier::Usage, &state, &self.env.lock()).then_some(state.install_id);
        self.agent_usage.lock().prune(owner, utc_day(now));
        drop(state);
        self.save_agent_usage();
    }

    /// Queues the totals of every finished day. They follow the ping's spread
    /// over the first hour, so hosts do not all send at 00:00 UTC.
    pub(super) fn queue_agent_usage(&self, now: DateTime<Utc>) {
        self.prune_agent_usage(now);
        let forced = self
            .agent_usage_forced
            .swap(false, std::sync::atomic::Ordering::Relaxed);
        let today = utc_day(now);
        let state = self.state.lock();
        if !policy::allowed(Tier::Usage, &state, &self.env.lock()) {
            return;
        }
        let log = self.agent_usage.lock();
        if log.install_id != Some(state.install_id) {
            return;
        }
        let mut pending = self.pending.lock();
        let due = pending.ping_due.is_none_or(|(_, due)| now >= due);
        for row in &log.days {
            let queued = row.queued(state.install_id);
            let wanted = forced || (due && row.day < today);
            if wanted && !pending.queue.iter().any(|other| other.uuid == queued.uuid) {
                pending.queue.push(queued);
            }
        }
    }

    pub(super) fn forget_sent_agent_usage(&self, batch: &[Queued], now: DateTime<Utc>) {
        self.agent_usage.lock().forget_sent(batch, utc_day(now));
        self.save_agent_usage();
    }

    /// Writes the newest totals once, whoever calls. The file lock is held over
    /// the copy and the write, so an older copy never lands on a newer one.
    pub(super) fn save_agent_usage(&self) {
        let _file = self.agent_usage_file.lock();
        let log = {
            let mut log = self.agent_usage.lock();
            if !std::mem::take(&mut log.unsaved) {
                return;
            }
            log.clone()
        };
        if let Err(error) = save(&self.dir, &log) {
            self.agent_usage.lock().unsaved = true;
            tracing::warn!(target: "telemetry", %error, "could not write agent_usage.json");
        }
    }
}
