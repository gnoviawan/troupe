//! Codex Account usage: a cached read of each Account's plan windows through
//! `codex app-server` on stdio. The child runs with that Account's
//! `CODEX_HOME`. The credentials in `STRIPPED_CREDENTIALS` are removed, so an
//! API key on the host is not treated as the ChatGPT login. Troupe never
//! reads or logs a token, and it never logs an Account id.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::{CodexAgentService, CodexLaunchAuth};
use crate::acp::codex_accounts::quota::{extras_from_quota, merge_live};
use crate::acp::codex_accounts::usage::{
    usage_from_verdict, verdict_from_rpc_error, windows_from_quota, CodexAccountUsage,
    CodexUsageStatus, CodexUsageWindow, ProbeVerdict,
};
use crate::acp::codex_accounts::CodexAccountStore;
use crate::acp::AgentId;

/// A cached read is reused for this long.
const USAGE_MAX_AGE: Duration = Duration::from_secs(5 * 60);
/// A forced refresh still reuses a read this young.
const USAGE_MIN_AGE: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs the usage probe for one Codex home (`None` = the host's own) and
/// returns the verdict. The home directory must already exist.
#[async_trait::async_trait]
pub(crate) trait CodexUsageProbe: Send + Sync {
    async fn probe(&self, codex_home: &Path) -> ProbeVerdict;
}

/// The probe over the Codex CLI (`codex app-server`).
pub(super) struct SystemCodexUsageProbe;

#[async_trait::async_trait]
impl CodexUsageProbe for SystemCodexUsageProbe {
    async fn probe(&self, codex_home: &Path) -> ProbeVerdict {
        let resolved = crate::acp::commands::resolve_codex_program(None, None);
        probe_app_server(&resolved.program, &resolved.prepend_args, codex_home).await
    }
}

/// A cached read plus the time of the last probe, including a failed one.
/// `usage.checked_at` stays on the windows that are shown. `attempted_at`
/// is the throttle: a new probe waits 60 seconds after the last attempt.
pub(super) struct CachedUsage {
    usage: CodexAccountUsage,
    attempted_at: i64,
}

impl CachedUsage {
    pub(super) fn usage(&self) -> CodexAccountUsage {
        self.usage.clone()
    }
}

/// Latest read per Account id. Shared with in-flight probes so a cancelled
/// caller still leaves the completed read in the cache.
pub(super) type UsageCache = Arc<parking_lot::Mutex<HashMap<String, CachedUsage>>>;

/// In-flight usage probes, shared by concurrent callers of one account.
pub(super) type UsageInflight = std::sync::Arc<
    parking_lot::Mutex<HashMap<String, tokio::sync::watch::Receiver<Option<CodexAccountUsage>>>>,
>;

impl CodexAgentService {
    /// Usage of every Account, in list order. Reads younger than 5 minutes
    /// come from the cache; `force` refreshes reads older than 60 seconds.
    /// A failed or unavailable read does not replace a previous good read.
    pub async fn accounts_usage(&self, force: bool) -> Result<Vec<CodexAccountUsage>, String> {
        let store = self.account_store()?;
        let snapshot = store.snapshot()?;
        let now = chrono::Utc::now().timestamp_millis();
        let max_age = if force { USAGE_MIN_AGE } else { USAGE_MAX_AGE };
        let max_age_ms = i64::try_from(max_age.as_millis()).unwrap_or(i64::MAX);
        let min_age_ms = i64::try_from(USAGE_MIN_AGE.as_millis()).unwrap_or(i64::MAX);
        let stale: Vec<(String, Option<PathBuf>)> = {
            let cache = self.usage_cache.lock();
            snapshot
                .profiles
                .iter()
                .filter(|row| {
                    cache.get(&row.id).is_none_or(|entry| {
                        now.saturating_sub(entry.attempted_at) >= min_age_ms
                            && now.saturating_sub(entry.usage.checked_at) >= max_age_ms
                    })
                })
                .map(|row| {
                    let home = store
                        .config_dir(&row.id)
                        .or_else(CodexAccountStore::host_shared_dir);
                    (row.id.clone(), home)
                })
                .collect()
        };
        if !stale.is_empty() {
            let mut waiters = Vec::with_capacity(stale.len());
            let mut started = Vec::new();
            {
                let mut inflight = self.usage_inflight.lock();
                for (id, home) in stale {
                    if let Some(receiver) = inflight.get(&id) {
                        waiters.push(receiver.clone());
                        continue;
                    }
                    let (sender, receiver) = tokio::sync::watch::channel(None);
                    inflight.insert(id.clone(), receiver.clone());
                    waiters.push(receiver);
                    started.push((id, home, sender));
                }
            }
            for (id, home, sender) in started {
                let probe = Arc::clone(&self.usage_probe);
                let inflight = Arc::clone(&self.usage_inflight);
                let cache = Arc::clone(&self.usage_cache);
                tokio::spawn(async move {
                    let checked_at = chrono::Utc::now().timestamp_millis();
                    let verdict = match &home {
                        Some(home) => match ensure_home(home) {
                            Ok(()) => probe.probe(home).await,
                            Err(message) => ProbeVerdict::Failed(message),
                        },
                        None => ProbeVerdict::Unavailable,
                    };
                    let usage = usage_from_verdict(&id, verdict, checked_at);
                    remember(&mut cache.lock(), usage.clone());
                    inflight.lock().remove(&id);
                    let _ = sender.send(Some(usage));
                });
            }
            let mut reads = Vec::with_capacity(waiters.len());
            for mut receiver in waiters {
                loop {
                    if let Some(usage) = receiver.borrow().clone() {
                        reads.push(usage);
                        break;
                    }
                    if receiver.changed().await.is_err() {
                        break;
                    }
                }
            }
            let unavailable = reads
                .iter()
                .filter(|usage| usage.status == CodexUsageStatus::Unavailable)
                .count();
            let signed_out = reads
                .iter()
                .filter(|usage| usage.status == CodexUsageStatus::SignedOut)
                .count();
            let failed = reads
                .iter()
                .filter(|usage| usage.status == CodexUsageStatus::Error)
                .count();
            log::info!(
                "[codex-accounts] usage read for {} profiles ({unavailable} unavailable, {signed_out} signed out, {failed} failed)",
                reads.len()
            );
            let mut cache = self.usage_cache.lock();
            for usage in reads {
                remember(&mut cache, usage);
            }
        }
        let cache = self.usage_cache.lock();
        Ok(snapshot
            .profiles
            .iter()
            .filter_map(|row| cache.get(&row.id).map(|entry| entry.usage.clone()))
            .collect())
    }

    /// Replace the usage probe. Tests use this to report fixed windows.
    #[cfg(test)]
    pub(crate) fn set_usage_probe_for_test(&mut self, probe: Arc<dyn CodexUsageProbe>) {
        self.usage_probe = probe;
    }
}

/// Two reports of one window can name reset times a little apart.
const SAME_RESET_SECS: i64 = 60;

/// Whether `a` and `b` are known to be readings of the same window before the
/// same reset. Two readings that name no reset are not: the window can have
/// started again between them.
fn same_window(a: &CodexUsageWindow, b: &CodexUsageWindow) -> bool {
    let at = |w: &CodexUsageWindow| {
        w.resets_at
            .as_deref()
            .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
            .map(|time| time.timestamp())
    };
    a.kind == b.kind
        && match (at(a), at(b)) {
            (Some(a), Some(b)) => (a - b).abs() <= SAME_RESET_SECS,
            _ => false,
        }
}

impl super::CodexAgentService {
    /// Note the Account a running agent was started on, so its quota reports
    /// count for that Account. An agent on an API key or a project's own home
    /// has none.
    pub(crate) fn note_live_agent(&self, agent_id: &AgentId, auth: &CodexLaunchAuth) {
        let mut agents = self.live_agents.lock();
        match auth {
            CodexLaunchAuth::Account(account_id) => {
                agents.insert(agent_id.clone(), account_id.clone());
                drop(agents);
                self.apply_early_login(agent_id, account_id);
            }
            _ => {
                agents.remove(agent_id);
            }
        }
    }

    pub(crate) fn forget_live_agent(&self, agent_id: &AgentId) {
        let account_id = self.live_agents.lock().remove(agent_id);
        self.forget_live_login(agent_id, account_id.as_deref());
    }

    /// Take the quota a running agent reported. Returns the Account's usage
    /// when it changed. An agent can repeat a limit it read before another
    /// agent used more, so a lower share of the same window is not taken.
    pub(crate) fn take_live_quota(
        &self,
        agent_id: &AgentId,
        params: &serde_json::Value,
    ) -> Option<CodexAccountUsage> {
        let account_id = self.live_agents.lock().get(agent_id).cloned()?;
        let mut cache = self.usage_cache.lock();
        let previous = cache.get(&account_id).map(|entry| &entry.usage);
        let plan = previous.and_then(|usage| usage.plan_type.as_deref());
        let mut windows = windows_from_quota(params, plan);
        let live = extras_from_quota(params);
        if windows.is_empty() {
            // A report of credits alone updates the windows already known.
            match previous {
                Some(usage) if usage.status == CodexUsageStatus::Ok && live.credits.is_some() => {
                    windows.clone_from(&usage.windows);
                }
                _ => return None,
            }
        }
        // Read under the lock and never before the read it replaces: clients keep
        // the newest of two reports by this time.
        let now = chrono::Utc::now()
            .timestamp_millis()
            .max(previous.map_or(0, |usage| usage.checked_at + 1));
        let known = previous.map_or(&[][..], |usage| usage.windows.as_slice());
        let windows: Vec<CodexUsageWindow> = windows
            .into_iter()
            .map(|window| {
                known
                    .iter()
                    .find(|old| same_window(old, &window) && old.percent >= window.percent)
                    .cloned()
                    .unwrap_or(window)
            })
            .collect();
        let same_windows = windows == known;
        let extras = merge_live(previous, live, same_windows);
        if same_windows
            && previous.is_some_and(|usage| {
                usage.pool_state == extras.pool_state && usage.credits == extras.credits
            })
        {
            return None;
        }
        let usage = CodexAccountUsage {
            account_id: account_id.clone(),
            status: CodexUsageStatus::Ok,
            plan_type: previous.and_then(|usage| usage.plan_type.clone()),
            windows,
            checked_at: now,
            message: None,
            pool_state: extras.pool_state,
            credits: extras.credits,
        };
        cache.insert(
            account_id,
            CachedUsage {
                usage: usage.clone(),
                attempted_at: now,
            },
        );
        log::info!("[codex-accounts] a running agent reported new plan limits");
        Some(usage)
    }

    /// The fullest plan window of the Account a one-shot of this agent runs on,
    /// in percent, and when it was read (epoch ms); `None` when it cannot be
    /// read.
    pub async fn plan_used(&self) -> Option<(f64, i64)> {
        let account = self
            .resolve_account(None, &crate::acp::claude_agent::LaunchChat::None)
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

    /// Drop the cached usage of one Account, so the next read probes it again.
    /// A sign-in calls this: a read taken before the login would otherwise keep
    /// the Account signed out until the cache expires.
    pub(super) fn forget_usage(&self, account_id: &str) {
        self.usage_cache.lock().remove(account_id);
    }

    /// Drop a cached `signed_out` read of an Account whose login probe now
    /// confirms a sign-in. The read is older than the login.
    pub(super) fn forget_signed_out_usage(&self, account_id: &str) {
        let mut cache = self.usage_cache.lock();
        if cache
            .get(account_id)
            .is_some_and(|entry| entry.usage.status == CodexUsageStatus::SignedOut)
        {
            cache.remove(account_id);
            log::info!("[codex-accounts] dropped a signed-out usage read after a sign-in");
        }
    }
}

/// Keep a good read when a later probe cannot reach Codex, until that read is
/// stale ([`super::usage_keep::still_good`]). A signed-out read
/// replaces it: the login is gone. A result older than the cached read is
/// dropped, so a slow probe cannot overwrite a newer one. A failed attempt
/// still moves `attempted_at`, which is the 60-second probe interval.
pub(super) fn remember(cache: &mut HashMap<String, CachedUsage>, usage: CodexAccountUsage) {
    let attempt = usage.checked_at;
    if let Some(prev) = cache.get_mut(&usage.account_id) {
        if attempt < prev.usage.checked_at {
            return;
        }
        let failed = matches!(
            usage.status,
            CodexUsageStatus::Unavailable | CodexUsageStatus::Error
        );
        if failed && prev.usage.status == CodexUsageStatus::Ok {
            if super::usage_keep::still_good(&prev.usage, &usage) {
                prev.attempted_at = prev.attempted_at.max(attempt);
                return;
            }
            log::info!("[codex-accounts] dropped a stale usage read after a failed probe");
        }
        *prev = CachedUsage {
            usage,
            attempted_at: attempt.max(prev.attempted_at),
        };
        return;
    }
    cache.insert(
        usage.account_id.clone(),
        CachedUsage {
            usage,
            attempted_at: attempt,
        },
    );
}

fn ensure_home(home: &Path) -> Result<(), &'static str> {
    if home.is_dir() {
        return Ok(());
    }
    match std::fs::create_dir_all(home) {
        Ok(()) => Ok(()),
        Err(error) => {
            log::warn!(
                "[codex-accounts] could not create Codex home before usage read: {:?}",
                error.kind()
            );
            Err("Could not create the Codex home folder")
        }
    }
}

/// Speak initialize, then `account/rateLimits/read`, then stop.
///
/// `program` is the Codex executable (or a test double). Missing program,
/// a handshake that does not complete, and a result this host does not
/// understand are [`ProbeVerdict::Unavailable`].
pub(crate) async fn probe_app_server(
    program: &str,
    prepend_args: &[String],
    codex_home: &Path,
) -> ProbeVerdict {
    if let Err(message) = ensure_home(codex_home) {
        return ProbeVerdict::Failed(message);
    }
    let Some(home) = codex_home.to_str() else {
        log::warn!("[codex-accounts] account home is not valid Unicode");
        return ProbeVerdict::Failed("The Codex account folder path is not supported");
    };
    let mut command = Command::new(program);
    crate::process_util::background_command_hygiene(&mut command);
    command
        .args(prepend_args)
        .arg("app-server")
        .env("CODEX_HOME", home)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    super::credentials::strip_command(command.as_std_mut());
    let mut path_env = HashMap::new();
    crate::pty::env_refresh::apply_fresh_path(&mut path_env);
    if let Some(path) = path_env
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("path"))
        .map(|(_, value)| value.clone())
    {
        command.env("PATH", &path);
        #[cfg(windows)]
        command.env("Path", &path);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return ProbeVerdict::Unavailable;
        }
        Err(error) => {
            log::warn!(
                "[codex-accounts] usage probe could not start ({:?})",
                error.kind()
            );
            return ProbeVerdict::Unavailable;
        }
    };
    let result = tokio::time::timeout(PROBE_TIMEOUT, exchange(&mut child)).await;
    let _ = child.kill().await;
    match result {
        Ok(verdict) => verdict,
        Err(_) => {
            log::warn!("[codex-accounts] usage probe timed out");
            ProbeVerdict::Failed("Codex usage timed out")
        }
    }
}

async fn exchange(child: &mut tokio::process::Child) -> ProbeVerdict {
    let Some(stdin) = child.stdin.as_mut() else {
        return ProbeVerdict::Unavailable;
    };
    let Some(stdout) = child.stdout.take() else {
        return ProbeVerdict::Unavailable;
    };
    let mut reader = BufReader::new(stdout);
    if write_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": { "name": "troupe", "title": "Troupe", "version": "0.0.0" },
                "capabilities": { "experimentalApi": true }
            }
        }),
    )
    .await
    .is_err()
    {
        return ProbeVerdict::Unavailable;
    }
    if rpc_result(&mut reader, 1).await.is_none() {
        return ProbeVerdict::Unavailable;
    }
    if write_line(stdin, &json!({ "jsonrpc": "2.0", "method": "initialized" }))
        .await
        .is_err()
    {
        return ProbeVerdict::Unavailable;
    }
    if write_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "account/rateLimits/read",
            "params": {}
        }),
    )
    .await
    .is_err()
    {
        return ProbeVerdict::Unavailable;
    }
    match rpc_result(&mut reader, 2).await {
        Some(RpcReply::Result(result)) => ProbeVerdict::Limits(result),
        Some(RpcReply::Error(error)) => verdict_from_rpc_error(&error),
        None => ProbeVerdict::Unavailable,
    }
}

enum RpcReply {
    Result(Value),
    Error(Value),
}

async fn write_line(
    stdin: &mut tokio::process::ChildStdin,
    value: &Value,
) -> Result<(), std::io::Error> {
    let mut line = value.to_string();
    line.push('\n');
    stdin.write_all(line.as_bytes()).await?;
    stdin.flush().await
}

/// The JSON-RPC response with `id`, skipping notifications. `None` when the
/// stream ends or a line is not JSON (a handshake this host cannot use).
async fn rpc_result(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    id: i64,
) -> Option<RpcReply> {
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await.ok()?;
        if read == 0 {
            return None;
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            return None;
        };
        if value.get("id").and_then(Value::as_i64) != Some(id) {
            continue;
        }
        if let Some(error) = value.get("error") {
            return Some(RpcReply::Error(error.clone()));
        }
        return Some(RpcReply::Result(value.get("result")?.clone()));
    }
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
