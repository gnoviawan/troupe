//! The palette's launch rows: `New Terminal: <profile>` opens a saved terminal profile
//! (`handleOpenTerminalProfile`, `openTerminalFromProfile`), `Launch Agent` starts the first
//! built-in CLI agent's TUI (`handleLaunchAgent`, `launchAgentInPane`), and on the desktop app
//! `SSH: <host>` opens a saved host (`handleSSHConnect`), as `use-tab-openers.ts` and
//! `CommandPalette.tsx` do.

use std::collections::BTreeMap;

use model::prefs::REDACTED;
use model::settings::palette::{Category, Row};
use model::settings::profiles::Profile;
use troupe_protocol::terminal::{TerminalKind, TerminalSpawnOptions};

use crate::State;

/// A profile row's id prefix (`terminal-profile-{id}`).
pub(crate) const PROFILE: &str = "terminal-profile-";
/// A saved SSH host's row id prefix (`ssh-{id}`).
pub(crate) const SSH: &str = "ssh-";

/// `BUILT_IN_AGENTS[0]`, the agent Launch Agent starts: its name, which the tab takes, and
/// its program. It takes no base args and no seed prompt here.
const AGENT_NAME: &str = "Claude Code";
const AGENT_PROGRAM: &str = "claude";

/// The `SSH: <name>` rows, desktop app only (`isTauriContext() && sshProfiles`): one per
/// saved host, under Tools.
pub(crate) fn ssh_rows(s: &State) -> Vec<Row> {
    if !s.ssh_available() {
        return Vec::new();
    }
    s.ssh
        .model
        .profiles
        .iter()
        .map(|p| Row {
            id: format!("{SSH}{}", p.id),
            category: Category::Tools,
            label: format!("SSH: {}", p.name),
            description: Some(format!("{}@{}", p.username, p.host)),
            keywords: ["ssh", "remote", "connect", &p.name, &p.host, &p.username].iter().map(|k| (*k).to_owned()).collect(),
            shortcut: None,
        })
        .collect()
}

impl State {
    /// A launch row's action; false when `id` is not one.
    pub(crate) fn run_launch_command(&mut self, id: &str) -> bool {
        if id == "launch-agent" {
            self.launch_agent();
        } else if let Some(profile) = id.strip_prefix(PROFILE) {
            self.open_terminal_profile(profile);
        } else if let Some(host) = id.strip_prefix(SSH).filter(|_| self.ssh_available()) {
            self.ssh_connect(host);
        } else {
            return false;
        }
        true
    }

    /// `handleOpenTerminalProfile`: the profile's folder or else the active working copy, its
    /// shell or else the project's or the app's default, its args and env over the project's.
    pub(crate) fn open_terminal_profile(&mut self, profile_id: &str) {
        let Some(project) = self.active_project().cloned() else { return };
        let Some(profile) = Profile::list(&self.settings.settings).into_iter().find(|p| p.id == profile_id) else {
            log::warn!("[palette] terminal profile not found; nothing opened");
            return;
        };
        let cwd = if profile.cwd.is_empty() {
            match self.working_copy_cwd("Opening a terminal") {
                Ok(cwd) => cwd,
                Err(()) => return,
            }
        } else {
            Some(profile.cwd.clone())
        };
        self.leave_ssh_workspace_if_open();
        self.leave_quick_view("terminal-profile");
        let shell = [Some(profile.shell.clone()), project.client.default_shell.clone(), self.settings.get("defaultShell").as_str().map(str::to_owned)]
            .into_iter()
            .flatten()
            .find(|s| !s.is_empty());
        let mut env = project_env(self, &project);
        env.extend(profile.env.iter().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_owned))));
        // `spawnTerminalInPane`: a program spawn skips the shell's login flag, so only args make one.
        let options = match shell {
            Some(shell) if !profile.args.is_empty() => TerminalSpawnOptions { program: Some(shell), args: Some(profile.args.clone()), ..TerminalSpawnOptions::default() },
            shell => TerminalSpawnOptions { shell, ..TerminalSpawnOptions::default() },
        };
        let options = TerminalSpawnOptions { cwd, env: (!env.is_empty()).then_some(env), kind: Some(TerminalKind::Shell), ..options };
        log::info!("[palette] opening a terminal from a profile");
        if let Some(call) = self.spawn_terminal_options(None, options) {
            self.session.terms.spawn_failures.insert(call, crate::terminal::SpawnFailure::Profile(profile.name.clone()));
            self.session.terms.restored_names.insert(call, profile.name);
        }
    }

    /// `handleLaunchAgent`: the first built-in agent's TUI in the active pane, in the project
    /// folder with the project's env, with no seed prompt; the tab takes the agent's name.
    pub(crate) fn launch_agent(&mut self) {
        let Some(project) = self.active_project().cloned() else { return };
        self.leave_ssh_workspace_if_open();
        self.leave_quick_view("launch-agent");
        let env = project_env(self, &project);
        let options = TerminalSpawnOptions {
            program: Some(AGENT_PROGRAM.to_owned()),
            args: Some(Vec::new()),
            kind: Some(TerminalKind::Agent),
            env: (!env.is_empty()).then_some(env),
            ..TerminalSpawnOptions::default()
        };
        log::info!("[palette] launching the default CLI agent");
        if let Some(call) = self.spawn_terminal_options(None, options) {
            self.session.terms.spawn_failures.insert(call, crate::terminal::SpawnFailure::Agent);
            self.session.terms.restored_names.insert(call, AGENT_NAME.to_owned());
        }
    }
}

/// `passThroughProjectEnv`: the project's variables, blank keys skipped.
/// A secret that is still `[REDACTED]` has not been read from the keychain,
/// unless that text was the value the keychain returned. The placeholder is
/// left out. A loaded secret is passed.
pub(crate) fn project_env(s: &State, project: &model::projects::Project) -> BTreeMap<String, String> {
    project
        .client
        .env_vars
        .iter()
        .flatten()
        .filter(|var| !var.key.trim().is_empty())
        .filter_map(|var| {
            if var.is_secret == Some(true) && var.value == REDACTED {
                let value = s.loaded_project_secret(&project.id, &var.key)?;
                return Some((var.key.clone(), value.to_owned()));
            }
            Some((var.key.clone(), var.value.clone()))
        })
        .collect()
}

#[cfg(test)]
#[path = "palette_launch_tests.rs"]
mod tests;
