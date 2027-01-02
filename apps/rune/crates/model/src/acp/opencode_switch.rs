//! An agent switch to OpenCode gets a process of its own. OpenCode shares MCP servers among
//! the sessions of one process and folder, so the warm session the switch prepared must not
//! sit beside the switched chat.

use super::*;

impl State {
    /// Takes over the answer to a switch that asked for an agent without saying it brings a
    /// chat. `Some` hands the answer back untouched.
    pub(super) fn opencode_switch_agent(
        &mut self,
        mut waiter: Waiter,
        outcome: Result<Option<String>, HostError>,
        fx: &mut Vec<Effect>,
    ) -> Option<(Waiter, Result<Option<String>, HostError>)> {
        let agent = match &outcome {
            Ok(Some(agent)) if waiter.options.holder.is_none() && self.opencode_agent(agent).is_some() => agent.clone(),
            _ => return Some((waiter, outcome)),
        };
        let shared = self.agent_holder(&agent).is_some();
        if !shared {
            self.hold_agent(&agent, Holder::Chat);
            return Some((waiter, outcome));
        }
        fx.push(Effect::info(SOURCE, format!("[acp-opencode] agent {agent} holds another session; the switch takes its own process")));
        waiter.options.holder = Some(Holder::Chat);
        let cwd = parse_reuse_key(&waiter.reuse_key).cwd.to_owned();
        self.ensure_live_agent(&waiter.config_id, &cwd, waiter.options, waiter.caller, fx);
        None
    }
}

#[cfg(test)]
#[path = "opencode_switch_tests.rs"]
mod tests;
