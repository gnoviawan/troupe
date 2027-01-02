//! What the host and the adapter tell each other about one OpenCode process:
//! what it is started for, before it starts, and what is in effect after.

use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::config::Limits;
use crate::acp::config::AgentConfig;

/// Carries the key of a [`Plan`] to the adapter, which takes it out.
pub(super) const TICKET: &str = "TROUPE_OPENCODE_PLAN";

/// What a private process is started for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Plan {
    Headless(Limits),
    /// A sub-agent run. `asks`: its profile asks in the chat.
    Run {
        asks: bool,
    },
}

static PLANS: LazyLock<Mutex<HashMap<String, Plan>>> = LazyLock::new(Mutex::default);

/// Keeps a plan for the process that starts with the config it was put on.
pub(crate) struct Ticket(String);

impl Drop for Ticket {
    fn drop(&mut self) {
        PLANS.lock().remove(&self.0);
    }
}

/// Start the process of `config` for `plan`. Hold the ticket until it started.
pub(crate) fn plan(config: &mut AgentConfig, plan: Plan) -> Option<Ticket> {
    if !super::super::is_opencode(config) {
        return None;
    }
    let key = uuid::Uuid::new_v4().simple().to_string();
    config.env.insert(TICKET.into(), key.clone());
    PLANS.lock().insert(key.clone(), plan);
    Some(Ticket(key))
}

pub(super) fn planned(key: &str) -> Option<Plan> {
    PLANS.lock().get(key).cloned()
}

/// What the driver says of a session it opens (`OPEN_META`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Opening {
    /// A helper or a model probe of a client.
    pub helper: bool,
    /// A crew member's chat.
    pub crew: bool,
    /// A sub-agent run that asks in the chat.
    pub asks: bool,
    pub limits: Option<Limits>,
}

impl Opening {
    pub(crate) fn wire(&self) -> Value {
        let mut wire = json!({ "safety": 1 });
        for (key, on) in [
            ("helper", self.helper),
            ("crew", self.crew),
            ("asks", self.asks),
        ] {
            if on {
                wire[key] = json!(true);
            }
        }
        if let Some(limits) = &self.limits {
            wire["limits"] = limits.wire();
        }
        wire
    }

    pub(super) fn of(wire: &Value) -> Option<Self> {
        wire.get("safety")?;
        let on = |key: &str| wire[key] == true;
        Some(Self {
            helper: on("helper"),
            crew: on("crew"),
            asks: on("asks"),
            limits: wire.get("limits").and_then(Limits::of),
        })
    }
}

/// What is in effect in one process.
#[derive(Debug, Clone, Default)]
struct Effect {
    /// Sessions held to a dedicated agent, with that agent.
    held: HashMap<String, String>,
    /// The process offers the asking agent Troupe defined.
    asks: bool,
    /// No saved approvals and no commands of the user's.
    strict: bool,
}

static EFFECTS: LazyLock<Mutex<HashMap<String, Effect>>> = LazyLock::new(Mutex::default);

pub(super) struct Shared(String);

impl Shared {
    pub(super) fn new(agent: &str) -> Self {
        Self(agent.to_string())
    }

    pub(super) fn hold(&self, session: &str, mode: &str) {
        let mut all = EFFECTS.lock();
        let effect = all.entry(self.0.clone()).or_default();
        effect.held.insert(session.to_string(), mode.to_string());
    }

    pub(super) fn release(&self, session: &str) {
        if let Some(effect) = EFFECTS.lock().get_mut(&self.0) {
            effect.held.remove(session);
        }
    }

    pub(super) fn offers_ask(&self, asks: bool, strict: bool) {
        let mut all = EFFECTS.lock();
        let effect = all.entry(self.0.clone()).or_default();
        effect.asks = asks;
        effect.strict = strict;
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        EFFECTS.lock().remove(&self.0);
    }
}

/// Whether `session` runs in the dedicated agent of a headless run.
pub(crate) fn confined(agent: &str, session: &str) -> bool {
    EFFECTS
        .lock()
        .get(agent)
        .and_then(|e| e.held.get(session))
        .is_some_and(|mode| mode == super::config::RUN_MODE)
}

/// Whether the process offers the asking agent that Troupe defined.
pub(crate) fn offers_ask(agent: &str) -> bool {
    EFFECTS.lock().get(agent).is_some_and(|e| e.asks)
}

/// Whether the asking agent of the process runs without saved approvals.
pub(crate) fn strict(agent: &str) -> bool {
    EFFECTS.lock().get(agent).is_some_and(|e| e.strict)
}
