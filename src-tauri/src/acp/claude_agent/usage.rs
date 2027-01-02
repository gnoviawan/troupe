//! Claude Account usage: a cached read of each Account's usage windows through
//! the Claude Agent SDK that ships with the managed Claude ACP package. The
//! probe runs Claude with the Account's own config dir, so Claude Code reads
//! and refreshes its own login; Troupe never sees a token.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::future::{BoxFuture, FutureExt, Shared};

use super::{ClaudeAgentService, ClaudeAuthMode};
use crate::acp::claude_accounts::usage::auth as usage_auth;
use crate::acp::claude_accounts::usage::{
    parse_probe_output, ClaudeAccountUsage, ClaudeUsageStatus,
};
use crate::acp::config::resolve_runtime_executable;

/// A cached read is reused for this long.
const USAGE_MAX_AGE: Duration = Duration::from_secs(5 * 60);
/// A forced refresh still reuses a read this young.
const USAGE_MIN_AGE: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Asks the SDK for the plan limits only (`skipBehaviors`), with no session
/// file, no MCP servers, and no user settings. Prints one JSON line with the
/// limits and the plan type — never the account email.
const PROBE_SCRIPT: &str = r#"
import { pathToFileURL } from 'node:url'
const out = (value) => { process.stdout.write(JSON.stringify(value) + '\n'); process.exit(0) }
setTimeout(() => out({ error: 'Claude usage timed out' }), 25000).unref()
try {
  const { query } = await import(pathToFileURL(process.env.TERMUL_CLAUDE_SDK).href)
  const idle = (async function* () { await new Promise(() => {}) })()
  const q = query({ prompt: idle, options: { persistSession: false, mcpServers: {}, strictMcpConfig: true, settingSources: [] } })
  await q.initializationResult()
  const usage = await q.usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET({ skipBehaviors: true })
  const limits = usage?.rate_limits
  out({
    subscription_type: usage?.subscription_type ?? null,
    rate_limits_available: usage?.rate_limits_available ?? null,
    rate_limits: limits ? {
      limits: limits.limits ?? null,
      five_hour: limits.five_hour ?? null,
      seven_day: limits.seven_day ?? null,
      seven_day_opus: limits.seven_day_opus ?? null,
      seven_day_sonnet: limits.seven_day_sonnet ?? null,
      model_scoped: limits.model_scoped ?? null
    } : null
  })
} catch (error) {
  out({ error: String(error?.message ?? error) })
}
"#;

/// Runs the usage probe for one config dir (`None` = the host's own) and
/// returns its raw stdout.
#[async_trait::async_trait]
pub(crate) trait ClaudeUsageProbe: Send + Sync {
    async fn probe(&self, config_dir: Option<&Path>) -> Result<String, String>;

    /// Whether the CLI confirms a login, asked when a read looks signed out.
    async fn logged_in(&self, _config_dir: Option<&Path>) -> Option<bool> {
        None
    }

    /// Why this install can read no usage at all.
    fn unsupported(&self) -> Option<&'static str> {
        None
    }
}

/// One usage read of `config_dir`, with a signed-out verdict confirmed.
pub(super) async fn read_usage(
    probe: &dyn ClaudeUsageProbe,
    account_id: &str,
    config_dir: Option<&Path>,
    checked_at: i64,
) -> ClaudeAccountUsage {
    if let Some(reason) = probe.unsupported() {
        return usage_auth::unavailable(account_id, reason, checked_at);
    }
    let probed = std::panic::AssertUnwindSafe(probe.probe(config_dir))
        .catch_unwind()
        .await
        .unwrap_or_else(|_| {
            log::error!("[claude-accounts] the usage probe panicked");
            Err(PROBE_STOPPED.to_string())
        });
    let usage = match probed {
        Ok(output) => parse_probe_output(account_id, &output, checked_at),
        Err(message) => ClaudeAccountUsage::error(account_id, message, checked_at),
    };
    if usage.status != ClaudeUsageStatus::SignedOut {
        return usage;
    }
    usage_auth::confirm_signed_out(usage, probe.logged_in(config_dir).await)
}

/// The probe over `node` and the SDK inside the managed Claude ACP install.
pub(super) struct SystemClaudeUsageProbe {
    pub(super) install_root: Option<PathBuf>,
}

#[async_trait::async_trait]
impl ClaudeUsageProbe for SystemClaudeUsageProbe {
    async fn logged_in(&self, config_dir: Option<&Path>) -> Option<bool> {
        super::cli::json_login_state(self.install_root.as_deref(), config_dir).await
    }

    fn unsupported(&self) -> Option<&'static str> {
        self.install_root
            .as_deref()
            .is_some_and(super::bundled::has_standalone)
            .then_some("Usage needs the npm install of Claude Agent ACP")
    }

    async fn probe(&self, config_dir: Option<&Path>) -> Result<String, String> {
        let sdk = self
            .install_root
            .as_ref()
            .map(|root| {
                root.join("claude-acp")
                    .join("node_modules")
                    .join("@anthropic-ai")
                    .join("claude-agent-sdk")
                    .join("sdk.mjs")
            })
            .filter(|path| path.is_file())
            .ok_or_else(|| "Install Claude Agent ACP to read usage".to_string())?;
        let path = crate::acp::config::runtime_resolution_path();
        let node = resolve_runtime_executable("node", &path)
            .ok_or_else(|| "Node.js is not installed".to_string())?;
        let mut command = std::process::Command::new(node);
        crate::process_util::background_command_hygiene(&mut command);
        super::cli::scope_env(
            &mut command,
            config_dir,
            super::auth_env::StripScope::of_dir(config_dir.is_some()),
        );
        let mut command = tokio::process::Command::from(command);
        command
            .args(["--input-type=module", "-e", PROBE_SCRIPT])
            .current_dir(std::env::temp_dir())
            .env("PATH", path)
            .env("TERMUL_CLAUDE_SDK", sdk)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let child = command
            .spawn()
            .map_err(|_| "Could not start the Claude usage check".to_string())?;
        match tokio::time::timeout(PROBE_TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(output)) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
            Ok(Err(_)) => Err("The Claude usage check stopped unexpectedly".to_string()),
            Err(_) => Err("Claude usage timed out".to_string()),
        }
    }
}

type RunningRead = Shared<BoxFuture<'static, ClaudeAccountUsage>>;

/// The read shown for an Account, and when a probe last ran for it. A failed
/// probe keeps the last good read and only moves `attempted_at`.
struct CachedRead {
    usage: ClaudeAccountUsage,
    attempted_at: i64,
    /// When the probe behind `usage` ran. Live reports move `checked_at` only.
    probed_at: i64,
}

#[derive(Default)]
struct Entry {
    last: Option<CachedRead>,
    /// The number of the running probe, and the future every caller joins.
    running: Option<(u64, RunningRead)>,
    /// Windows running agents reported while the probe ran.
    live: Vec<crate::acp::claude_accounts::usage::ClaudeUsageWindow>,
}

/// The usage reads of every Account. One probe runs per Account at a time.
#[derive(Default)]
pub(super) struct UsageBook {
    entries: parking_lot::Mutex<HashMap<String, Entry>>,
    started: std::sync::atomic::AtomicU64,
}

impl UsageBook {
    /// Drop what is known of an Account whose login changed. A probe running
    /// now still answers its callers, but its result is not kept.
    pub(super) fn forget(&self, account_id: &str) {
        self.entries.lock().remove(account_id);
    }

    /// Drop a `signed_out` read of an Account whose login probe now confirms a
    /// sign-in. The read is older than the login.
    pub(super) fn forget_signed_out(&self, account_id: &str) {
        let mut entries = self.entries.lock();
        let signed_out = entries
            .get(account_id)
            .and_then(|entry| entry.last.as_ref())
            .is_some_and(|read| read.usage.status == ClaudeUsageStatus::SignedOut);
        if signed_out {
            entries.remove(account_id);
            log::info!("[claude-accounts] dropped a signed-out usage read after a sign-in");
        }
    }

    fn is_stale(&self, account_id: &str, now: i64, max_age_ms: i64) -> bool {
        self.entries
            .lock()
            .get(account_id)
            .and_then(|entry| entry.last.as_ref())
            .is_none_or(|read| {
                now.saturating_sub(read.attempted_at) >= millis(USAGE_MIN_AGE)
                    && now.saturating_sub(read.probed_at) >= max_age_ms
            })
    }

    fn read(&self, account_id: &str) -> Option<ClaudeAccountUsage> {
        let entries = self.entries.lock();
        let read = entries.get(account_id)?.last.as_ref()?;
        Some(read.usage.clone())
    }

    /// Join the Account's running probe, or start one. The probe runs in its
    /// own task, so a caller that goes away still leaves its read behind.
    fn join_or_start(
        self: &Arc<Self>,
        account_id: String,
        dir: Option<PathBuf>,
        probe: Arc<dyn ClaudeUsageProbe>,
    ) -> RunningRead {
        let mut entries = self.entries.lock();
        let entry = entries.entry(account_id.clone()).or_default();
        if let Some((_, running)) = &entry.running {
            return running.clone();
        }
        let number = self
            .started
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let book = Arc::clone(self);
        let id = account_id.clone();
        let task = tokio::spawn(async move {
            let checked_at = chrono::Utc::now().timestamp_millis();
            let usage = read_usage(probe.as_ref(), &id, dir.as_deref(), checked_at).await;
            book.finish(&id, number, usage.clone());
            usage
        });
        let running = async move {
            task.await.unwrap_or_else(|_| {
                let now = chrono::Utc::now().timestamp_millis();
                ClaudeAccountUsage::error(&account_id, PROBE_STOPPED, now)
            })
        }
        .boxed()
        .shared();
        entry.running = Some((number, running.clone()));
        running
    }

    /// Keep a finished read, unless the Account was forgotten while it ran.
    fn finish(&self, account_id: &str, number: u64, usage: ClaudeAccountUsage) {
        let mut entries = self.entries.lock();
        let Some(entry) = entries
            .get_mut(account_id)
            .filter(|entry| entry.running.as_ref().map(|(running, _)| *running) == Some(number))
        else {
            return;
        };
        entry.running = None;
        let attempted_at = usage.checked_at;
        let live = std::mem::take(&mut entry.live);
        let usage = live_usage::with_live(usage, live, entry.last.as_ref());
        match &mut entry.last {
            Some(last)
                if usage.status == ClaudeUsageStatus::Error
                    && last.usage.status == ClaudeUsageStatus::Ok =>
            {
                last.attempted_at = attempted_at;
            }
            last => {
                *last = Some(CachedRead {
                    usage,
                    attempted_at,
                    probed_at: attempted_at,
                });
            }
        }
    }
}

const PROBE_STOPPED: &str = "The Claude usage check stopped unexpectedly";

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

impl ClaudeAgentService {
    /// Usage of every Account, in list order. Reads younger than 5 minutes
    /// come from the cache; `force` refreshes reads older than 60 seconds.
    /// A failed read does not replace an earlier good one, and callers at the
    /// same time share one probe per Account.
    pub async fn accounts_usage(&self, force: bool) -> Result<Vec<ClaudeAccountUsage>, String> {
        let store = self.account_store()?;
        let snapshot = store.snapshot()?;
        let now = chrono::Utc::now().timestamp_millis();
        if self.auth_mode().ok() == Some(ClaudeAuthMode::ApiKey) {
            return Ok(snapshot
                .profiles
                .iter()
                .map(|a| ClaudeAccountUsage {
                    account_id: a.id.clone(),
                    status: ClaudeUsageStatus::Unavailable,
                    subscription_type: None,
                    windows: Vec::new(),
                    checked_at: now,
                    message: Some("API-key mode has no plan limits".to_string()),
                })
                .collect());
        }
        let max_age_ms = millis(if force { USAGE_MIN_AGE } else { USAGE_MAX_AGE });
        let reads: Vec<RunningRead> = snapshot
            .profiles
            .iter()
            .filter(|row| self.usage.is_stale(&row.id, now, max_age_ms))
            .map(|row| {
                self.usage.join_or_start(
                    row.id.clone(),
                    store.config_dir(&row.id),
                    Arc::clone(&self.usage_probe),
                )
            })
            .collect();
        let reads = futures::future::join_all(reads).await;
        if !reads.is_empty() {
            let failed = reads
                .iter()
                .filter(|u| u.status == ClaudeUsageStatus::Error)
                .count();
            log::info!(
                "[claude-accounts] usage read for {} accounts ({failed} failed)",
                reads.len()
            );
        }
        Ok(snapshot
            .profiles
            .iter()
            .filter_map(|row| {
                // A read dropped by a sign-in while it ran is still an answer.
                self.usage
                    .read(&row.id)
                    .or_else(|| reads.iter().find(|u| u.account_id == row.id).cloned())
            })
            .collect())
    }

    /// The fullest plan window of the Account a one-shot of this agent runs on,
    /// in percent, and when it was read (epoch ms); `None` when it cannot be
    /// read.
    pub async fn plan_used(&self) -> Option<(f64, i64)> {
        let account = self
            .resolve_account(None, &super::LaunchChat::None)
            .account_id;
        let usage = self.accounts_usage(false).await.ok()?;
        let read = usage
            .into_iter()
            .find(|usage| usage.account_id == account)?;
        let fullest = read
            .windows
            .iter()
            .map(|window| window.percent)
            .reduce(f64::max)?;
        Some((fullest, read.checked_at))
    }
}

#[path = "live_usage.rs"]
mod live_usage;
pub(crate) use live_usage::LiveChange;

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
