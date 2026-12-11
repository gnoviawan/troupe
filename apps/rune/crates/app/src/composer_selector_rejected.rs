//! Option values an agent refused (`useRejectedOptionValues`, `persistRejection` in
//! `use-option-values.ts`). A footer or Context value the selector set and the agent refused is
//! hidden, or shown disabled while it is still the current value, and saved per agent config
//! (`agents/rejected-option-values/<config>`) with one read-merge-write on the wire per config.
//! An open panel reads the record again whenever its agent changes, as it opens too. A save whose
//! read failed writes nothing, so it cannot replace the stored record; its refusals wait for the
//! next refusal or panel read. A set whose outcome is unknown (the link dropped, timed out, or the
//! host lost it) says nothing about the value and is not recorded.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::sync::{Pending, stored_value};

/// `PersistenceKeys.agentRejectedOptionValues`.
fn rejected_key(config_id: &str) -> String {
    format!("agents/rejected-option-values/{config_id}")
}

/// What a rejected-values store call is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RejectedCall {
    /// The panel's read as it opens.
    Load,
    /// `persistRejection`'s read before its write.
    Read,
    Write,
}

/// A selector set on its way (`trySet`): the agent, option and value it sets.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrySet {
    config_id: String,
    option_id: String,
    value: String,
}

/// One config's `rejectionWriteQueues` entry: refusals waiting for the next write, and whether a
/// read or write is on the wire.
#[derive(Default)]
struct WriteQueue {
    busy: bool,
    waiting: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct RejectedValues {
    /// (option, value) pairs by agent config: the saved record and this run's refusals.
    by_config: BTreeMap<String, BTreeSet<(String, String)>>,
    /// The selector's sets on the wire, by call.
    sets: BTreeMap<client::CallId, TrySet>,
    writes: BTreeMap<String, WriteQueue>,
    /// The agent config each open panel last read the record of.
    loaded: BTreeMap<Host, String>,
}

impl RejectedValues {
    /// The pairs `config` refused.
    pub(crate) fn of(&self, config_id: Option<&str>) -> BTreeSet<(String, String)> {
        config_id.and_then(|c| self.by_config.get(c)).cloned().unwrap_or_default()
    }

    fn add(&mut self, config_id: &str, option_id: &str, value: &str) {
        self.by_config.entry(config_id.to_owned()).or_default().insert((option_id.to_owned(), value.to_owned()));
    }
}

/// A stored record (`PersistedRejectedOptionValues`): option id to its refused values.
fn record_of(stored: Option<Value>) -> Map<String, Value> {
    stored.and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn values_of(record: &Map<String, Value>, option_id: &str) -> Vec<String> {
    record.get(option_id).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

impl State {
    /// `trySet`: an option the selector's footer or Edit flyout sets. Thinking and Fast mode go
    /// through `onEffort` and `onToggleFast`, whose refusals mark nothing.
    pub(crate) fn selector_try_set(&mut self, host: &Host, option_id: &str, value: Value) {
        let tried = self.try_set_target(host, option_id, &value);
        let before = self.sync.last_call();
        self.selector_set_option(host, option_id, value);
        let call = self.sync.last_call();
        if let Some(set) = tried.filter(|_| call != before) {
            self.composer.selector.rejected.sets.insert(call, set);
        }
    }

    fn try_set_target(&self, host: &Host, option_id: &str, value: &Value) -> Option<TrySet> {
        let Host::Chat(_) = host else { return None };
        let ctx = self.selector_ctx(host);
        let controls = ctx.controls();
        let id_of = |o: &Option<Value>| o.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str).map(str::to_owned);
        if [id_of(&controls.thought_level), id_of(&controls.fast_mode)].iter().flatten().any(|id| id == option_id) {
            return None;
        }
        // A boolean cannot be hidden per value: only a select's value is recorded.
        Some(TrySet { config_id: ctx.effective()?.to_owned(), option_id: option_id.to_owned(), value: value.as_str()?.to_owned() })
    }

    /// The host's answer to a set command: a selector set the agent refused marks its value.
    pub(crate) fn selector_set_settled(&mut self, call: client::CallId, result: &Result<Option<Value>, WsError>) {
        let Some(set) = self.composer.selector.rejected.sets.remove(&call) else { return };
        let Err(e) = result else { return };
        if crate::chat::is_outcome_uncertain(e) {
            return;
        }
        log::info!("[composer] the agent refused an option value; hiding it");
        self.composer.selector.rejected.add(&set.config_id, &set.option_id, &set.value);
        let queue = self.composer.selector.rejected.writes.entry(set.config_id.clone()).or_default();
        queue.waiting.push((set.option_id, set.value));
        if !queue.busy {
            self.read_rejected(&set.config_id, RejectedCall::Read);
        }
    }

    /// The panel opens, or its agent changes: read that agent's saved refusals again, and try
    /// again a save whose read failed.
    pub(crate) fn load_rejected(&mut self, host: &Host) {
        let Some(config_id) = self.selector_ctx(host).effective().map(str::to_owned) else { return };
        self.composer.selector.rejected.loaded.insert(host.clone(), config_id.clone());
        self.read_rejected(&config_id, RejectedCall::Load);
        if self.composer.selector.rejected.writes.get(&config_id).is_some_and(|q| !q.busy && !q.waiting.is_empty()) {
            log::info!("[composer] saving refused option values again after a failed read");
            self.read_rejected(&config_id, RejectedCall::Read);
        }
    }

    /// `useRejectedOptionValues`' effect on `agentConfigId`: an open panel whose agent changed
    /// (an armed switch, the launcher's pick) reads the new agent's refusals.
    pub(crate) fn selector_rejected_tick(&mut self) {
        let open = self.open_selector_hosts();
        self.composer.selector.rejected.loaded.retain(|host, _| open.contains(host));
        for host in open {
            let effective = self.selector_ctx(&host).effective().map(str::to_owned);
            if effective.is_some() && self.composer.selector.rejected.loaded.get(&host) != effective.as_ref() {
                self.load_rejected(&host);
            }
        }
    }

    fn read_rejected(&mut self, config_id: &str, kind: RejectedCall) {
        if kind == RejectedCall::Read {
            self.composer.selector.rejected.writes.entry(config_id.to_owned()).or_default().busy = true;
        }
        let key = self.device_key(&rejected_key(config_id));
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::RejectedValues(config_id.to_owned(), kind));
    }

    pub(crate) fn rejected_values_replied(&mut self, config_id: String, kind: RejectedCall, result: Result<Option<Value>, WsError>) {
        match kind {
            RejectedCall::Load => match result {
                Ok(reply) => {
                    let record = record_of(stored_value(reply));
                    for option_id in record.keys() {
                        for value in values_of(&record, option_id) {
                            self.composer.selector.rejected.add(&config_id, option_id, &value);
                        }
                    }
                }
                Err(e) => log::warn!("[composer] reading the refused option values failed: {}", e.code),
            },
            RejectedCall::Read => {
                let reply = match result {
                    Ok(reply) => reply,
                    Err(e) => {
                        // Writing the waiting values alone would replace the stored record.
                        log::warn!("[composer] reading the refused option values before a save failed: {}; saving later", e.code);
                        if let Some(queue) = self.composer.selector.rejected.writes.get_mut(&config_id) {
                            queue.busy = false;
                        }
                        return;
                    }
                };
                let mut record = record_of(stored_value(reply));
                let waiting = self.composer.selector.rejected.writes.get_mut(&config_id).map(|q| std::mem::take(&mut q.waiting)).unwrap_or_default();
                for (option_id, value) in waiting {
                    let mut values = values_of(&record, &option_id);
                    if !values.contains(&value) {
                        values.push(value);
                    }
                    record.insert(option_id, json!(values));
                }
                self.write(&rejected_key(&config_id), Value::Object(record), Pending::RejectedValues(config_id, RejectedCall::Write));
            }
            RejectedCall::Write => {
                if result.is_err() {
                    log::warn!("[composer] failed to persist a rejected option value (details withheld)");
                }
                let queue = self.composer.selector.rejected.writes.entry(config_id.clone()).or_default();
                queue.busy = false;
                if !queue.waiting.is_empty() {
                    self.read_rejected(&config_id, RejectedCall::Read);
                }
            }
        }
    }
}
