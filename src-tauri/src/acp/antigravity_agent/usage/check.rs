use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use parking_lot::Mutex;
use tokio::sync::watch;

use super::cli::{self, CliUsage};
use super::report::{parse_usage_reply, QuotaReport};
use super::CheckRun;
use crate::acp::antigravity_accounts::usage::{AntigravityAccountUsage, AntigravityUsageStatus};
use crate::acp::antigravity_accounts::BUILTIN_ACCOUNT_ID;
use crate::acp::antigravity_agent::{runtime, ANTIGRAVITY_ACP_CONFIG_ID};
use crate::acp::antigravity_cli::{gemini_dir_arg, is_cli_launch};
use crate::acp::config::{AgentConfig, AgentId};
use crate::acp::events;
use crate::acp::manager::{AcpManager, SessionCreationContext, ACP_AUTH_REQUIRED_PREFIX};
use crate::acp::session::ToolAllowlist;
use crate::web::sink::{AcpEvent, EventSink};

const USAGE_COMMAND: &str = "usage";
const SCRATCH_DIR: &str = "antigravity-usage-check";
const COMMANDS_WAIT: Duration = Duration::from_secs(10);
/// Covers the agent's own start: up to 120 s on Windows (see
/// `manager::timeouts::ANTIGRAVITY_INIT_TIMEOUT`), then a session and `/usage`.
const CHECK_BUDGET: Duration = Duration::from_secs(180);
const CLI_BUDGET: Duration = Duration::from_secs(45);
const MAX_REPLY_BYTES: usize = 64 * 1024;

const SIGN_IN_AGAIN: &str = "Antigravity asks this account to sign in again.";

const NO_USAGE_COMMAND: &str =
    "This version of Antigravity has no /usage command. Update the Antigravity agent, then check again.";

pub async fn check_antigravity_usage(
    acp: &Arc<AcpManager>,
    account_id: &str,
    config: AgentConfig,
) -> Result<AntigravityAccountUsage, String> {
    if config.config_id.as_deref() != Some(ANTIGRAVITY_ACP_CONFIG_ID) {
        return Err("Usage checks run only on the Antigravity agent".to_string());
    }
    let service = acp.antigravity_agent();
    if !service.has_account(account_id)? {
        return Err("That Antigravity account does not exist".to_string());
    }
    service.note_agent(&config);
    let scratch = service
        .state_dir()
        .map(|dir| dir.join(SCRATCH_DIR))
        .ok_or_else(|| "Antigravity accounts are not available on this host".to_string())?;
    let run = run_check(Arc::clone(acp), account_id.to_string(), config, scratch);
    Ok(service.usage_book().join_or_start(account_id, run).await)
}

async fn run_check(
    acp: Arc<AcpManager>,
    account_id: String,
    config: AgentConfig,
    scratch: PathBuf,
) -> CheckRun {
    let began = Instant::now();
    log::info!("[antigravity-usage] check started");
    let mut session_tier = None;
    let login = signed_in(&acp, &account_id).await;
    let by_cli = if login != Some(false) && reads_by_cli(&account_id, &config) {
        match read_by_cli(&config).await {
            Err(Failure::Failed(_)) if login == Some(true) => {
                log::warn!("[antigravity-usage] `agy usage` failed; asking over ACP");
                None
            }
            outcome => Some(outcome),
        }
    } else {
        None
    };
    // The CLI says itself when the login is missing.
    let outcome = match (by_cli, login) {
        (Some(outcome), _) => outcome,
        (None, Some(true)) => {
            match tokio::time::timeout(
                CHECK_BUDGET,
                run_usage_command(&acp, &account_id, config, scratch, &mut session_tier),
            )
            .await
            {
                Ok(outcome) => outcome.map(|reply| parse_usage_reply(&reply)),
                Err(_) => Err(Failure::TimedOut),
            }
        }
        (None, Some(false)) => Err(Failure::SignedOut(
            "This account is not signed in. Sign in to it, then check again.".to_string(),
        )),
        (None, None) => Err(Failure::Failed(
            "The sign-in of this account could not be read.".to_string(),
        )),
    };
    let now = chrono::Utc::now().timestamp_millis();
    if matches!(outcome, Err(Failure::SignedOut(_))) {
        acp.antigravity_agent().forget_login_state();
    }
    let usage = match outcome {
        Ok(report) => report.into_usage(&account_id, now),
        Err(failure) => failure.into_usage(&account_id, now),
    };
    log::info!(
        "[antigravity-usage] check finished: status={:?}, {} window(s) in {} ms",
        usage.status,
        usage.windows.len(),
        began.elapsed().as_millis()
    );
    CheckRun {
        usage,
        session_tier,
    }
}

/// `agy usage` reads the host's own login only. A launch that names another
/// home or backend keeps the ACP path.
fn reads_by_cli(account_id: &str, config: &AgentConfig) -> bool {
    let host_override = std::env::var_os(crate::acp::antigravity_agent::GEMINI_HOME_ENV)
        .is_some_and(|dir| !dir.is_empty());
    account_id == BUILTIN_ACCOUNT_ID
        && is_cli_launch(config)
        && !host_override
        && gemini_dir_arg(&config.args).is_none()
        && !config
            .env
            .contains_key(crate::acp::antigravity_agent::GEMINI_HOME_ENV)
        && !config
            .args
            .iter()
            .any(|arg| arg.contains("cloud_code_endpoint"))
}

async fn read_by_cli(config: &AgentConfig) -> Result<QuotaReport, Failure> {
    let command = runtime::cli_command(config, &["usage", "--json"]);
    let output = runtime::run(command, CLI_BUDGET)
        .await
        .ok_or_else(|| Failure::Failed("the Antigravity CLI did not answer.".to_string()))?;
    match cli::parse(&output) {
        CliUsage::Report(report) => Ok(report),
        CliUsage::SignedOut => Err(Failure::SignedOut(SIGN_IN_AGAIN.to_string())),
        CliUsage::Failed => Err(Failure::Failed(
            "the Antigravity CLI could not read the quota. Try again later.".to_string(),
        )),
    }
}

async fn signed_in(acp: &AcpManager, account_id: &str) -> Option<bool> {
    let snapshot = acp.antigravity_agent().profile_list().await.ok()?;
    snapshot
        .profiles
        .iter()
        .find(|row| row.id == account_id)?
        .signed_in
}

#[derive(Debug)]
enum Failure {
    SignedOut(String),
    NoUsageCommand,
    TimedOut,
    Failed(String),
}

impl Failure {
    fn from_error(error: String) -> Self {
        if let Some(message) = crate::acp::antigravity_accounts::strip_signed_out_tag(&error) {
            return Self::SignedOut(message.to_string());
        }
        if error.starts_with(ACP_AUTH_REQUIRED_PREFIX) {
            return Self::SignedOut(SIGN_IN_AGAIN.to_string());
        }
        Self::Failed(error)
    }

    fn into_usage(self, account_id: &str, checked_at: i64) -> AntigravityAccountUsage {
        let (status, message) = match self {
            // Readiness comes from the login probe only, so a signed-out
            // answer is a message on this check, not a login state.
            Self::SignedOut(message) => (AntigravityUsageStatus::Error, message),
            Self::NoUsageCommand => (
                AntigravityUsageStatus::Unavailable,
                NO_USAGE_COMMAND.to_string(),
            ),
            Self::TimedOut => (
                AntigravityUsageStatus::Error,
                format!(
                    "Antigravity did not answer /usage within {} seconds.",
                    CHECK_BUDGET.as_secs()
                ),
            ),
            Self::Failed(error) => (
                AntigravityUsageStatus::Error,
                format!("Could not run Antigravity's /usage: {error}"),
            ),
        };
        log::warn!("[antigravity-usage] check did not read quota: {status:?}");
        AntigravityAccountUsage::status_only(account_id, status, message, checked_at)
    }
}

async fn run_usage_command(
    acp: &Arc<AcpManager>,
    account_id: &str,
    config: AgentConfig,
    scratch: PathBuf,
    session_tier: &mut Option<Option<String>>,
) -> Result<String, Failure> {
    std::fs::create_dir_all(&scratch).map_err(|error| {
        Failure::Failed(format!(
            "could not create the check folder: {:?}",
            error.kind()
        ))
    })?;
    let cwd = scratch
        .to_str()
        .ok_or_else(|| Failure::Failed("the check folder path is not Unicode".to_string()))?
        .to_string();
    let reader = Arc::new(UsageReader::default());
    let spawned = acp
        .spawn_private(
            config,
            None,
            &crate::acp::claude_agent::LaunchChat::New {
                account_id: account_id.to_string(),
            },
            vec![reader.clone()],
            crate::acp::manager::SubagentSessions::Advertise,
        )
        .await
        .map_err(Failure::from_error)?;
    let agent = AgentGuard {
        acp: Arc::clone(acp),
        agent_id: spawned.agent_id,
    };
    let created = acp
        .new_session_with_context(
            &agent.agent_id,
            cwd,
            Vec::new(),
            SessionCreationContext {
                ephemeral: true,
                quota_probe: true,
                tool_allowlist: Some(ToolAllowlist::default()),
                ..SessionCreationContext::default()
            },
        )
        .await
        .map_err(Failure::from_error)?;
    *session_tier = Some(created.antigravity_tier.clone());
    if !reader.offers_usage(COMMANDS_WAIT).await {
        log::info!("[antigravity-usage] the agent did not advertise /usage");
        return Err(Failure::NoUsageCommand);
    }
    let prompt = vec![ContentBlock::Text(TextContent::new(format!(
        "/{USAGE_COMMAND}"
    )))];
    let started = acp
        .start_prompt(&agent.agent_id, created.session_id, prompt, None, None)
        .await
        .map_err(Failure::from_error)?;
    acp.wait_prompt(started)
        .await
        .map_err(Failure::from_error)?;
    let reply = reader.take_text();
    agent.stop().await;
    Ok(reply)
}

struct AgentGuard {
    acp: Arc<AcpManager>,
    agent_id: AgentId,
}

impl AgentGuard {
    async fn stop(&self) {
        if let Err(error) = self.acp.kill(&self.agent_id).await {
            log::warn!("[antigravity-usage] could not stop the check agent: {error}");
        }
    }
}

impl Drop for AgentGuard {
    fn drop(&mut self) {
        self.acp.kill_detached(&self.agent_id);
    }
}

struct UsageReader {
    /// Latched: set by the first commands update that lists `usage`, and
    /// never cleared by a later one.
    usage_listed: watch::Sender<bool>,
    reply: Mutex<Reply>,
}

#[derive(Default)]
struct Reply {
    text: String,
    /// A chunk did not fit; every later chunk is dropped too, so the text
    /// stays a prefix of the reply.
    full: bool,
}

impl Default for UsageReader {
    fn default() -> Self {
        Self {
            usage_listed: watch::Sender::new(false),
            reply: Mutex::new(Reply::default()),
        }
    }
}

impl UsageReader {
    /// Whether an `available_commands_update` within `wait` lists `usage`.
    /// The agent can send several updates; any of them counts.
    async fn offers_usage(&self, wait: Duration) -> bool {
        let mut receiver = self.usage_listed.subscribe();
        let listed = receiver.wait_for(|listed| *listed);
        let answer = tokio::time::timeout(wait, listed).await;
        matches!(answer, Ok(Ok(_)))
    }

    fn take_text(&self) -> String {
        std::mem::take(&mut self.reply.lock().text)
    }
}

impl EventSink for UsageReader {
    fn emit(&self, event: &AcpEvent) {
        let payload = &event.payload;
        match event.type_ {
            events::EVENT_COMMANDS_UPDATE => {
                let lists_usage = payload["availableCommands"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|command| command["name"] == USAGE_COMMAND);
                if lists_usage {
                    self.usage_listed.send_replace(true);
                }
            }
            events::EVENT_MESSAGE_CHUNK
                if payload["role"] == "agent"
                    && payload["content"]["type"] == "text"
                    && payload.get("parentToolCallId").is_none() =>
            {
                if let Some(chunk) = payload["content"]["text"].as_str() {
                    let mut reply = self.reply.lock();
                    if reply.full || reply.text.len() + chunk.len() > MAX_REPLY_BYTES {
                        reply.full = true;
                    } else {
                        reply.text.push_str(chunk);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
