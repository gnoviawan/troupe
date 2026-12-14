//! A terminal sign-in method's login terminal, from the press until its process exits
//! (`src/renderer/stores/login-terminal-sign-in-store.ts`, spec-acp-terminal-auth). The record
//! is kept apart from the surface that pressed the method: the model selector can close while
//! the login still runs, and its exit must still sign the agent in (issue #1648).
//!
//! One sign-in runs per live agent; a second press from any surface opens nothing. An exit 0
//! asks for the ACP `authenticate` and then for the agent to be prepared again (whatever the
//! authenticate's outcome: the credentials are already written); any other exit is a toast.
//! The caller owns the terminal: it reports the spawned PTY ([`LoginTerminals::attach`], with
//! the exit the PTY already recorded, if any) and each exit ([`LoginTerminals::exited`]).

use std::collections::BTreeMap;

/// Where a login terminal stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The terminal is still spawning.
    Opening,
    /// The terminal runs as `pty`.
    Running { pty: String },
    /// The process exited 0; the ACP `authenticate` runs.
    Authenticating,
}

/// One running terminal sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The live agent that advertised the method.
    pub agent_id: String,
    pub method_id: String,
    pub agent_name: String,
    pub stage: Stage,
}

/// What the caller does after an exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing yet: not this sign-in's PTY, or it was already handled.
    Wait,
    /// Exit 0: send the ACP `authenticate` for the method.
    Authenticate { method_id: String },
    /// Any other exit: the sign-in is over; show the toast.
    Failed { toast: String },
}

/// The running terminal sign-ins by live agent id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoginTerminals {
    by_agent: BTreeMap<String, SignIn>,
}

impl LoginTerminals {
    /// A sign-in starts for `agent_id`. False when one already runs for it: nothing is opened.
    pub fn begin(&mut self, agent_id: &str, method_id: &str, agent_name: &str) -> bool {
        if self.by_agent.contains_key(agent_id) {
            return false;
        }
        self.by_agent.insert(
            agent_id.to_owned(),
            SignIn {
                agent_id: agent_id.to_owned(),
                method_id: method_id.to_owned(),
                agent_name: agent_name.to_owned(),
                stage: Stage::Opening,
            },
        );
        true
    }

    pub fn get(&self, agent_id: &str) -> Option<&SignIn> {
        self.by_agent.get(agent_id)
    }

    /// The method whose login runs for `agent_id` (the sign-in view's busy label).
    pub fn method_of(&self, agent_id: &str) -> Option<&str> {
        self.by_agent.get(agent_id).map(|s| s.method_id.as_str())
    }

    /// Agents whose terminal is still spawning.
    pub fn opening(&self) -> Vec<String> {
        self.with_stage(|s| matches!(s, Stage::Opening)).map(|s| s.agent_id.clone()).collect()
    }

    /// Agents whose terminal runs, with its PTY.
    pub fn running(&self) -> Vec<(String, String)> {
        self.by_agent
            .values()
            .filter_map(|s| match &s.stage {
                Stage::Running { pty } => Some((s.agent_id.clone(), pty.clone())),
                _ => None,
            })
            .collect()
    }

    fn with_stage<'a>(&'a self, keep: impl Fn(&Stage) -> bool + 'a) -> impl Iterator<Item = &'a SignIn> + 'a {
        self.by_agent.values().filter(move |s| keep(&s.stage))
    }

    /// The terminal spawned as `pty`. `exit` is the exit the PTY already recorded (`Some(code)`)
    /// when it ended before this client attached: it is handled now, as the one exit.
    pub fn attach(&mut self, agent_id: &str, pty: &str, exit: Option<Option<i32>>) -> Step {
        let Some(sign) = self.by_agent.get_mut(agent_id).filter(|s| s.stage == Stage::Opening) else {
            return Step::Wait;
        };
        sign.stage = Stage::Running { pty: pty.to_owned() };
        match exit {
            Some(code) => self.exited(agent_id, pty, code),
            None => Step::Wait,
        }
    }

    /// `pty` exited with `code` (`None`: no code was reported). Only the PTY this sign-in runs
    /// counts, and only once.
    pub fn exited(&mut self, agent_id: &str, pty: &str, code: Option<i32>) -> Step {
        let Some(sign) = self.by_agent.get_mut(agent_id) else { return Step::Wait };
        if !matches!(&sign.stage, Stage::Running { pty: running } if running == pty) {
            return Step::Wait;
        }
        if code == Some(0) {
            sign.stage = Stage::Authenticating;
            return Step::Authenticate { method_id: sign.method_id.clone() };
        }
        let toast = match code {
            Some(code) => format!("{} sign-in exited with code {code}.", sign.agent_name),
            None => format!("{} sign-in exited unexpectedly.", sign.agent_name),
        };
        self.by_agent.remove(agent_id);
        Step::Failed { toast }
    }

    /// The terminal never opened, or its tab closed before the process finished: the sign-in is
    /// forgotten without running. False when none was recorded or its `authenticate` already
    /// runs (that settles through [`Self::settled`]).
    pub fn abandon(&mut self, agent_id: &str) -> bool {
        match self.by_agent.get(agent_id) {
            Some(sign) if sign.stage != Stage::Authenticating => self.by_agent.remove(agent_id).is_some(),
            _ => false,
        }
    }

    /// The `authenticate` after an exit 0 settled, either way: the record is dropped and the
    /// agent is prepared again.
    pub fn settled(&mut self, agent_id: &str) -> Option<SignIn> {
        match self.by_agent.get(agent_id) {
            Some(sign) if sign.stage == Stage::Authenticating => self.by_agent.remove(agent_id),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "login_terminal_tests.rs"]
mod tests;
