//! The sign-in agent of an Antigravity Account: its start, its bounded
//! `authenticate`, and the code flow.

use std::future::Future;

use super::*;
use crate::acp::antigravity_agent::sign_in::{self, SignIn};
use crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID;

impl AcpManager {
    /// Spawn the Antigravity ACP agent against one Account's home without the
    /// signed-out gate. The client then calls `authenticate` with a Google
    /// sign-in method. `host_auth_ready` is false so that call is not skipped.
    /// A resent `command_id` returns the agent already stamped with it.
    ///
    /// With `link`, `authenticate` runs the code flow when the agent has one.
    /// The bool says whether it does.
    pub async fn spawn_antigravity_sign_in(
        &self,
        mut config: AgentConfig,
        account_id: &str,
        command_id: Option<String>,
        link: bool,
    ) -> Result<(SpawnOutcome, bool), String> {
        if let Some(command_id) = command_id.as_deref() {
            if let Some(outcome) = self.spawn_outcome_by_command_id(command_id) {
                log::info!(
                    "[antigravity-accounts] sign-in spawn reused the agent for this command"
                );
                let link = self
                    .antigravity_agent
                    .sign_in(&outcome.agent_id)
                    .is_some_and(|sign_in| sign_in.link);
                return Ok((outcome, link));
            }
        }
        crate::acp::factory_key::normalize_launch_args(&mut config);
        crate::acp::factory_key::inject(&mut config)?;
        self.antigravity_agent
            .prepare_sign_in_config(&mut config, account_id)
            .await?;
        let outcome = self
            .spawn_with_sinks(
                config.clone(),
                false,
                self.sinks.clone(),
                command_id,
                SubagentSessions::Advertise,
            )
            .await?;
        self.antigravity_agent
            .add_sign_in(&outcome.agent_id, account_id, config, link, |id| {
                self.agents.lock().contains_key(id)
            });
        let link = self
            .antigravity_agent
            .sign_in(&outcome.agent_id)
            .is_some_and(|sign_in| sign_in.link);
        Ok((outcome, link))
    }

    /// `authenticate` of a sign-in agent. It ends when the agent is stopped
    /// or the time limit passes.
    pub(super) async fn authenticate_sign_in(
        &self,
        agent_id: &AgentId,
        sign_in: &SignIn,
        method_id: String,
        credential: Option<AuthCredential>,
    ) -> Result<(), String> {
        let run = async {
            if sign_in.link && method_id == sign_in::GOOGLE_METHOD {
                sign_in
                    .run_code_flow(|url| sign_in.announce(&self.sinks, agent_id, url))
                    .await
            } else {
                self.authenticate_agent(agent_id, method_id, credential)
                    .await
                    .map_err(sign_in::explain)
            }
        };
        let result = bounded(sign_in, run, sign_in::SIGN_IN_LIMIT).await;
        if result
            .as_ref()
            .is_err_and(|error| error == sign_in::TIMED_OUT)
        {
            log::warn!("[antigravity-accounts] sign-in passed its time limit");
            self.kill_detached(agent_id);
        }
        self.antigravity_agent.login_changed(&sign_in.account_id);
        if result.is_ok() {
            self.forget_antigravity_limits(&sign_in.account_id);
        }
        result
    }

    /// `logout` before a new sign-in.
    pub(super) async fn logout_sign_in(
        &self,
        agent_id: &AgentId,
        sign_in: &SignIn,
    ) -> Result<(), String> {
        if sign_in.old_server && gate_logout(&self.capabilities(agent_id)?).is_err() {
            log::info!("[antigravity-accounts] the old server has no logout; signing in over it");
            return Ok(());
        }
        let result = self.logout_agent(agent_id).await;
        self.antigravity_agent.login_changed(&sign_in.account_id);
        result
    }

    /// An ordinary Antigravity agent signed in or out.
    pub(super) fn antigravity_login_touched(&self, agent_id: &AgentId) {
        if self.agent_config_id(agent_id).as_deref() == Some(ANTIGRAVITY_ACP_CONFIG_ID) {
            self.antigravity_agent.forget_login_state();
        }
    }

    /// Limits seen on an earlier login of `account_id` no longer apply.
    pub(crate) fn forget_antigravity_limits(&self, account_id: &str) {
        if let Some(limit) = self.antigravity_limit() {
            limit.forget_limits(account_id);
        }
    }
}

async fn bounded(
    sign_in: &SignIn,
    run: impl Future<Output = Result<(), String>>,
    limit: std::time::Duration,
) -> Result<(), String> {
    tokio::select! {
        biased;
        result = run => {
            if result.is_err() && sign_in.cancelled.is_cancelled() {
                Err(sign_in::CANCELLED.to_string())
            } else {
                result
            }
        }
        () = sign_in.cancelled.cancelled() => Err(sign_in::CANCELLED.to_string()),
        () = tokio::time::sleep(limit) => Err(sign_in::TIMED_OUT.to_string()),
    }
}

#[cfg(test)]
#[path = "antigravity_sign_in_tests.rs"]
mod tests;
