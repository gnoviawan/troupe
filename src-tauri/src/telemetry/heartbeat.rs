use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalog::{AgentKind, AgentSet, Heartbeat};

pub const FILE: &str = "heartbeat.json";
pub const WEEK_DAYS: i64 = 7;
pub const FORCE_ENV: &str = "TROUPE_TELEMETRY_HEARTBEAT_NOW";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    TerminalOpened,
    SubagentStarted,
    ChatStarted(AgentKind),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub week_started_day: Option<i64>,
    pub terminals: u32,
    pub subagents: u32,
    pub chats: u32,
    pub agents: AgentSet,
}

impl Tally {
    pub fn note(&mut self, tick: Tick) {
        let count = match tick {
            Tick::TerminalOpened => &mut self.terminals,
            Tick::SubagentStarted => &mut self.subagents,
            Tick::ChatStarted(agent) => {
                self.agents.insert(agent);
                &mut self.chats
            }
        };
        *count = count.saturating_add(1);
    }

    pub fn start_week(&mut self, today: i64) -> bool {
        let unstarted = self.week_started_day.is_none();
        if unstarted {
            self.week_started_day = Some(today);
        }
        unstarted
    }

    pub fn due(&self, today: i64, forced: bool) -> bool {
        forced
            || self
                .week_started_day
                .is_some_and(|started| today >= started + WEEK_DAYS)
    }

    pub fn close(&mut self, today: i64, idle_rss_mb: Option<u32>) -> Heartbeat {
        let week = std::mem::replace(
            self,
            Self {
                week_started_day: Some(today),
                ..Self::default()
            },
        );
        Heartbeat {
            terminals: week.terminals,
            subagents: week.subagents,
            chats: week.chats,
            agents: week.agents,
            idle_rss_mb,
        }
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Tally {
    std::fs::read(path(dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, tally: &Tally) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let text = serde_json::to_vec(tally).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path(dir))
}

#[cfg(target_os = "linux")]
pub fn idle_rss_mb() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    u32::try_from(kb / 1024).ok()
}

#[cfg(not(target_os = "linux"))]
pub fn idle_rss_mb() -> Option<u32> {
    None
}
