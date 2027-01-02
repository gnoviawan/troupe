//! A short shared cache of the login probes behind the Account list. Every
//! client that lists the Accounts shares one `codex login status` per home.
//!
//! Only the list reads through it. The spawn gate and an Account choice still
//! probe the home itself. A sign-in, a logout and a removal drop the entry,
//! and so does a change of the home's `auth.json` (its size and time only;
//! the file is never read here).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::time::Instant;

use super::CodexAgentService;
use crate::acp::codex_accounts::CodexAccountStore;
use crate::acp::AgentId;

/// How long a probe answers later lists. A login kept in the OS keyring
/// changes no file, so this bounds how late such a change shows.
const LOGIN_MAX_AGE: Duration = Duration::from_secs(10);

/// Size and modification time of a home's `auth.json`; `None` without one.
type Stamp = Option<(u64, Option<SystemTime>)>;

fn stamp(home: Option<&Path>) -> Stamp {
    let meta = std::fs::metadata(home?.join("auth.json")).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

#[derive(Clone, Copy)]
struct Read {
    state: Option<bool>,
    at: Instant,
    stamp: Stamp,
}

impl Read {
    fn fresh(&self, now: Stamp) -> bool {
        self.stamp == now && self.at.elapsed() < LOGIN_MAX_AGE
    }
}

/// One Account's entry. Dropping it from the map retires it: a probe that
/// still runs for it answers its own callers and fills nothing newer.
#[derive(Default)]
struct Slot {
    /// Held while a probe runs, so later callers wait for its answer.
    probing: tokio::sync::Mutex<()>,
    read: parking_lot::Mutex<Option<Read>>,
}

impl Slot {
    fn fresh(&self, now: Stamp) -> Option<Option<bool>> {
        let read = (*self.read.lock())?;
        read.fresh(now).then_some(read.state)
    }
}

/// What one live agent last reported about its login.
#[derive(Default)]
struct Reported {
    signed_in: Option<bool>,
    /// The agent speaks `auth/status_update`, so its legacy twin is ignored.
    standard: bool,
    /// The report came before the host recorded the agent's Account.
    early: bool,
}

#[derive(Default)]
pub(super) struct LoginCache {
    slots: parking_lot::Mutex<HashMap<String, Arc<Slot>>>,
    reported: parking_lot::Mutex<HashMap<AgentId, Reported>>,
    /// Agents spawned only to sign an Account in.
    sign_ins: parking_lot::Mutex<std::collections::HashSet<AgentId>>,
}

impl LoginCache {
    async fn get_or_probe<F, Fut>(
        &self,
        account_id: &str,
        home: Option<&Path>,
        probe: F,
    ) -> Result<Option<bool>, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Option<bool>, String>>,
    {
        let slot = Arc::clone(self.slots.lock().entry(account_id.to_string()).or_default());
        if let Some(state) = slot.fresh(stamp(home)) {
            return Ok(state);
        }
        let _probing = slot.probing.lock().await;
        // Taken before the probe: a change during it makes the read stale.
        let before = stamp(home);
        if let Some(state) = slot.fresh(before) {
            return Ok(state);
        }
        let state = probe().await?;
        *slot.read.lock() = Some(Read {
            state,
            at: Instant::now(),
            stamp: before,
        });
        Ok(state)
    }

    fn forget(&self, account_id: &str) -> bool {
        self.slots.lock().remove(account_id).is_some()
    }

    fn forget_all(&self) -> bool {
        let mut slots = self.slots.lock();
        let any = !slots.is_empty();
        slots.clear();
        any
    }

    /// Drop the entry unless it holds `signed_in`. An entry whose probe still
    /// runs goes too: that probe may have read the old state.
    fn forget_unless(&self, account_id: &str, signed_in: bool) -> bool {
        let mut slots = self.slots.lock();
        let agrees = slots.get(account_id).is_none_or(|slot| {
            slot.read
                .lock()
                .is_some_and(|read| read.state == Some(signed_in))
        });
        if !agrees {
            slots.remove(account_id);
        }
        !agrees
    }
}

/// The login an `auth/status_update` (or legacy `_auth/status_update`)
/// reports. `None` when it says nothing about a login: `unknown`,
/// `not_required`, or a value this host does not know.
fn reported_login(params: &serde_json::Value, legacy: bool) -> Option<bool> {
    if legacy {
        return match params.pointer("/authStatus/kind")?.as_str()? {
            "none" => Some(false),
            "account" | "api_key" | "gateway" | "external" => Some(true),
            _ => None,
        };
    }
    match params.get("state")?.as_str()? {
        "authenticated" => Some(true),
        "unauthenticated" => Some(false),
        _ => None,
    }
}

impl CodexAgentService {
    /// The home whose `auth.json` stamps an Account's cached login.
    fn stamped_home(store: &CodexAccountStore, dir: Option<&Path>) -> Option<PathBuf> {
        match dir {
            Some(dir) => Some(dir.to_path_buf()),
            None => Some(store.shared_dir().to_path_buf()),
        }
    }

    /// The login state of one Account for the list, from the shared cache.
    pub(super) async fn listed_login(
        &self,
        store: &CodexAccountStore,
        account_id: &str,
        dir: Option<&Path>,
    ) -> Result<Option<bool>, String> {
        let home = Self::stamped_home(store, dir);
        self.auth
            .logins
            .get_or_probe(account_id, home.as_deref(), || {
                self.login_probe.login_status(dir, None, None)
            })
            .await
    }

    /// Drop the cached login of one Account, so the next list probes it.
    /// Every flow that signs an Account in or out calls this when it ends.
    pub fn forget_login(&self, account_id: &str) {
        if self.auth.logins.forget(account_id) {
            log::info!("[codex-accounts] dropped a cached login state");
        }
    }

    /// A fresh probe of `account_id` answered `state`.
    pub(super) fn note_fresh_login(&self, account_id: &str, state: &Result<Option<bool>, String>) {
        if let Ok(Some(signed_in)) = state {
            self.auth.logins.forget_unless(account_id, *signed_in);
        }
    }

    /// An ACP `authenticate` or `logout` of a Codex agent ended. An agent
    /// with no recorded Account may have changed any home.
    pub(crate) fn agent_login_changed(&self, agent_id: &AgentId) {
        let account_id = self.live_agents.lock().get(agent_id).cloned();
        match account_id {
            Some(account_id) => self.forget_login(&account_id),
            None => {
                if self.auth.logins.forget_all() {
                    log::info!("[codex-accounts] dropped every cached login state");
                }
            }
        }
    }

    /// Record an agent spawned to sign `account_id` in.
    pub(crate) fn note_sign_in_agent(&self, agent_id: &AgentId, account_id: &str) {
        self.auth.logins.sign_ins.lock().insert(agent_id.clone());
        self.note_live_agent(
            agent_id,
            &super::CodexLaunchAuth::Account(account_id.to_string()),
        );
    }

    /// Take the login a live agent reported. Its first report drops the
    /// cached state only when the two differ; a later change always does.
    /// The report itself is never served: an agent can count an API key from
    /// its env, which `codex login status` does not.
    pub(crate) fn take_live_login(
        &self,
        agent_id: &AgentId,
        params: &serde_json::Value,
        legacy: bool,
    ) {
        let (account_id, previous, signed_in) = {
            // Held together, so `note_live_agent` cannot pass between the
            // lookup and the early mark.
            let agents = self.live_agents.lock();
            let account_id = agents.get(agent_id).cloned();
            let mut reported = self.auth.logins.reported.lock();
            let entry = reported.entry(agent_id.clone()).or_default();
            if legacy && entry.standard {
                return;
            }
            entry.standard |= !legacy;
            let Some(signed_in) = reported_login(params, legacy) else {
                return;
            };
            let previous = entry.signed_in.replace(signed_in);
            entry.early = account_id.is_none();
            (account_id, previous, signed_in)
        };
        let Some(account_id) = account_id else {
            return;
        };
        match previous {
            Some(previous) if previous == signed_in => {}
            Some(_) => {
                log::info!("[codex-accounts] a running agent reported a login change");
                self.forget_login(&account_id);
            }
            None => self.compare_first_login(&account_id, signed_in),
        }
    }

    fn compare_first_login(&self, account_id: &str, signed_in: bool) {
        if self.auth.logins.forget_unless(account_id, signed_in) {
            log::info!(
                "[codex-accounts] a running agent's login differs from the cached state; dropped it"
            );
        }
    }

    /// The agent's Account is recorded now: apply a report that came before.
    pub(super) fn apply_early_login(&self, agent_id: &AgentId, account_id: &str) {
        let early = {
            let mut reported = self.auth.logins.reported.lock();
            reported.get_mut(agent_id).and_then(|entry| {
                let early = std::mem::take(&mut entry.early);
                entry.signed_in.filter(|_| early)
            })
        };
        if let Some(signed_in) = early {
            self.compare_first_login(account_id, signed_in);
        }
    }

    pub(super) fn forget_live_login(&self, agent_id: &AgentId, account_id: Option<&str>) {
        self.auth.logins.reported.lock().remove(agent_id);
        if self.auth.logins.sign_ins.lock().remove(agent_id) {
            if let Some(account_id) = account_id {
                self.forget_login(account_id);
            }
        }
    }
}

#[cfg(test)]
#[path = "login_cache_tests.rs"]
mod tests;
#[cfg(test)]
pub(crate) use tests::CountingLogins;
