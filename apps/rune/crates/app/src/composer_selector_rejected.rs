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
    /// The panel's read when it opens, or when its agent or advertised options change.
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

/// One config's `rejectionWriteQueues` entry: refusals waiting for the next write, the values a
/// write on the wire carries, and whether a read or write is on the wire.
#[derive(Default)]
struct WriteQueue {
    busy: bool,
    waiting: Vec<(String, String)>,
    /// The refusals the write on the wire carries: a failed write puts them back in `waiting`.
    sent: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct RejectedValues {
    /// (option, value) pairs by agent config: the saved record and this run's refusals.
    by_config: BTreeMap<String, BTreeSet<(String, String)>>,
    /// The selector's sets on the wire, by call.
    sets: BTreeMap<client::CallId, TrySet>,
    writes: BTreeMap<String, WriteQueue>,
    /// The agent config and advertised option ids each open panel last read the record of
    /// (React's effect deps, `agentConfigId` and `genericOptions`).
    loaded: BTreeMap<Host, (String, Vec<String>)>,
}

impl RejectedValues {
    /// The pairs `config` refused.
    pub(crate) fn of(&self, config_id: Option<&str>) -> BTreeSet<(String, String)> {
        config_id.and_then(|c| self.by_config.get(c)).cloned().unwrap_or_default()
    }

    fn add(&mut self, config_id: &str, option_id: &str, value: &str) {
        self.by_config.entry(config_id.to_owned()).or_default().insert((option_id.to_owned(), value.to_owned()));
    }

    /// The configs with refusals waiting to be saved and no call on the wire: a new link tries
    /// them again.
    pub(crate) fn queued(&self) -> Vec<String> {
        self.writes.iter().filter(|(_, q)| !q.busy && !q.waiting.is_empty()).map(|(config_id, _)| config_id.clone()).collect()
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
        let before = self.session.sync.last_call();
        self.selector_set_option(host, option_id, value);
        let call = self.session.sync.last_call();
        if let Some(set) = tried.filter(|_| call != before) {
            self.session.composer.selector.rejected.sets.insert(call, set);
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
        let Some(set) = self.session.composer.selector.rejected.sets.remove(&call) else { return };
        let Err(e) = result else { return };
        if crate::chat::is_outcome_uncertain(e) {
            return;
        }
        log::info!("[composer] the agent refused an option value; hiding it");
        self.session.composer.selector.rejected.add(&set.config_id, &set.option_id, &set.value);
        let queue = self.session.composer.selector.rejected.writes.entry(set.config_id.clone()).or_default();
        queue.waiting.push((set.option_id, set.value));
        if !queue.busy {
            self.read_rejected(&set.config_id, RejectedCall::Read);
        }
    }

    /// The panel opens, its agent changes or its advertised option list changes: read that
    /// agent's saved refusals again, and try again a save whose read failed.
    pub(crate) fn load_rejected(&mut self, host: &Host) {
        let Some(config_id) = self.rejected_agent_id(host) else { return };
        self.record_rejected_load(host, &config_id);
        self.read_rejected(&config_id, RejectedCall::Load);
        if self.session.composer.selector.rejected.writes.get(&config_id).is_some_and(|q| !q.busy && !q.waiting.is_empty()) {
            log::info!("[composer] saving refused option values again after a failed read");
            self.read_rejected(&config_id, RejectedCall::Read);
        }
    }

    /// `useRejectedOptionValues`' effect: an open panel whose agent or advertised options
    /// changed (an armed switch, the launcher's pick, a new option list) reads that agent's
    /// refusals again. The agent id and the option ids are read cheaply, without building the
    /// whole selector context on every poll.
    pub(crate) fn selector_rejected_tick(&mut self) {
        let open = self.open_selector_hosts();
        self.session.composer.selector.rejected.loaded.retain(|host, _| open.contains(host));
        for host in open {
            let Some(config_id) = self.rejected_agent_id(&host) else { continue };
            let signature = (config_id.clone(), self.rejected_option_ids(&host, &config_id));
            if self.session.composer.selector.rejected.loaded.get(&host) != Some(&signature) {
                self.load_rejected(&host);
            }
        }
    }

    /// The agent the panel shows (`effectiveId`), without the full selector context.
    fn rejected_agent_id(&self, host: &Host) -> Option<String> {
        match host {
            Host::Chat(id) => self.armed_config(id).or_else(|| self.chat_config_id(id)),
            Host::Launcher(_) | Host::Group(_) | Host::Today => self.shown_agent_id(host),
        }
    }

    /// The option ids the agent's panel advertises (`genericOptions`), the effect's other dep.
    fn rejected_option_ids(&self, host: &Host, config_id: &str) -> Vec<String> {
        let ids = |options: Vec<Value>| -> Vec<String> {
            options.iter().filter_map(|option| option.get("id").and_then(Value::as_str).map(str::to_owned)).collect()
        };
        let options = match host {
            Host::Chat(id) => {
                let armed = self.armed_config(id);
                let target = self.session.chat.acp.switch_target_session(id);
                match (armed.as_deref(), target) {
                    // An armed target not warmed yet: the list it last advertised.
                    (Some(armed), None) => self.cached_options(armed).0,
                    _ => target
                        .or_else(|| self.session.chat.acp.sessions.get(id))
                        .and_then(|session| session.rest.get("configOptions"))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default(),
                }
            }
            Host::Group(_) | Host::Today => Vec::new(),
            Host::Launcher(_) => {
                let cwd = self.selector_cwd(host);
                self.known_options(config_id, &cwd).0
            }
        };
        ids(options)
    }

    fn record_rejected_load(&mut self, host: &Host, config_id: &str) {
        let signature = (config_id.to_owned(), self.rejected_option_ids(host, config_id));
        self.session.composer.selector.rejected.loaded.insert(host.clone(), signature);
    }

    pub(crate) fn read_rejected(&mut self, config_id: &str, kind: RejectedCall) {
        if kind == RejectedCall::Read {
            self.session.composer.selector.rejected.writes.entry(config_id.to_owned()).or_default().busy = true;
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
                            self.session.composer.selector.rejected.add(&config_id, option_id, &value);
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
                        if let Some(queue) = self.session.composer.selector.rejected.writes.get_mut(&config_id) {
                            queue.busy = false;
                        }
                        return;
                    }
                };
                let mut record = record_of(stored_value(reply));
                let waiting = self.session.composer.selector.rejected.writes.get_mut(&config_id).map(|q| std::mem::take(&mut q.waiting)).unwrap_or_default();
                if let Some(queue) = self.session.composer.selector.rejected.writes.get_mut(&config_id) {
                    queue.sent.clone_from(&waiting);
                }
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
                let failed = result.is_err();
                if failed {
                    log::warn!("[composer] failed to persist a rejected option value (details withheld)");
                }
                let queue = self.session.composer.selector.rejected.writes.entry(config_id.clone()).or_default();
                queue.busy = false;
                if failed {
                    // The values this write carried go back: a failed write must not drop them
                    // (`saveQueuedRejections`' requeue). They go with the next refusal or panel
                    // read, not in an immediate retry loop.
                    let sent = std::mem::take(&mut queue.sent);
                    for pair in sent {
                        if !queue.waiting.contains(&pair) {
                            queue.waiting.push(pair);
                        }
                    }
                } else {
                    queue.sent.clear();
                }
                let retry = !failed && !queue.waiting.is_empty();
                if retry {
                    self.read_rejected(&config_id, RejectedCall::Read);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "composer_selector_rejected_props_tests.rs"]
mod props_tests;
