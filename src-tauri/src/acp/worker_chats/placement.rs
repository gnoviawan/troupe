//! Where an Antigravity worker chat goes. Antigravity gives no usage to rank
//! by, so the caller's Account comes first and the others share by load.

use std::collections::HashMap;
use std::time::SystemTime;

use parking_lot::Mutex;

use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::antigravity_limit::decide::worker_account;
use crate::acp::antigravity_limit::ModelGroup;
use crate::acp::claude_limit::decide::Candidate;
use crate::acp::config::SessionId;
use crate::acp::manager::LaunchRecipe;
use crate::acp::AcpManager;

/// Accounts picked for worker chats that are still starting, so chats
/// started together do not all take the same one.
#[derive(Default)]
pub(super) struct Placing(Mutex<HashMap<String, usize>>);

/// A pick that counts as load until it drops.
pub(super) struct Placed<'a> {
    placing: &'a Placing,
    account: String,
}

impl Drop for Placed<'_> {
    fn drop(&mut self) {
        let mut placing = self.placing.0.lock();
        if let Some(count) = placing.get_mut(&self.account) {
            *count -= 1;
            if *count == 0 {
                placing.remove(&self.account);
            }
        }
    }
}

impl Placing {
    /// Pick an Account and hold it as load.
    pub(super) fn pick(
        &self,
        candidates: &[Candidate],
        caller: Option<&str>,
        limited_until: &HashMap<String, SystemTime>,
        mut load: HashMap<String, usize>,
    ) -> Option<(String, Placed<'_>)> {
        let mut placing = self.0.lock();
        for (account, count) in placing.iter() {
            *load.entry(account.clone()).or_default() += count;
        }
        let account = worker_account(candidates, caller, limited_until, &load, SystemTime::now())?;
        *placing.entry(account.clone()).or_default() += 1;
        let how = if Some(account.as_str()) == caller {
            "the caller's account"
        } else {
            "the least loaded account"
        };
        log::info!("[worker-chats] Antigravity worker chat goes to {how}");
        Some((
            account.clone(),
            Placed {
                placing: self,
                account,
            },
        ))
    }
}

/// The Account for a worker of the caller on `recipe`. `group` is the model
/// group of the caller, whose model the worker most likely shares.
pub(super) async fn place<'a>(
    placing: &'a Placing,
    acp: &AcpManager,
    recipe: &LaunchRecipe,
    candidates: &[Candidate],
    group: Option<ModelGroup>,
) -> Option<(String, Placed<'a>)> {
    let limited = acp
        .antigravity_limit()
        .map(|limit| limit.limited_for(group))
        .unwrap_or_default();
    let caller = match &recipe.launch.antigravity {
        AntigravityLaunchAuth::Account(id) => Some(id.as_str()),
        _ => None,
    };
    let load = live_chats(acp).await;
    placing.pick(candidates, caller, &limited, load)
}

/// How many live chats each Antigravity Account holds.
async fn live_chats(acp: &AcpManager) -> HashMap<String, usize> {
    let mut load = HashMap::new();
    for agent in acp.list_agents() {
        let Some(AntigravityLaunchAuth::Account(account)) =
            acp.agent_launch(&agent).map(|launch| launch.antigravity)
        else {
            continue;
        };
        let mut count = 0;
        for session in acp.agent_session_ids(&agent).await.unwrap_or_default() {
            if !acp
                .is_ephemeral_session(&agent, SessionId(session))
                .await
                .unwrap_or(true)
            {
                count += 1;
            }
        }
        *load.entry(account).or_default() += count;
    }
    load
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
