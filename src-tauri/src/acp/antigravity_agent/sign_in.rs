//! The sign-in agents of Antigravity Accounts, and the sign-in with a pasted
//! code.
//!
//! The code flow runs `agy acp --login` for the Account's home. That command
//! prints a Google link and reads the code the page shows, so it works on a
//! host without a browser and for a client on another machine. Neither the
//! link nor the code is logged.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{runtime, AntigravityAgentService};
use crate::acp::config::{AgentConfig, AgentId};
use crate::acp::events;

/// The one Google sign-in of `agy acp`.
pub(crate) const GOOGLE_METHOD: &str = "oauth-personal";
/// How long a sign-in may wait for the user.
pub(crate) const SIGN_IN_LIMIT: Duration = Duration::from_secs(600);
pub(crate) const TIMED_OUT: &str = "The sign-in took too long and stopped. Try again.";
pub(crate) const CANCELLED: &str = "The sign-in was cancelled.";
const NO_LINK: &str =
    "Antigravity did not start the sign-in. Update the Antigravity agent, then try again.";
const REFUSED: &str =
    "Antigravity did not accept that code. Start the sign-in again and paste the new code.";
const LINK_WAIT: Duration = Duration::from_secs(30);
const EXCHANGE_WAIT: Duration = Duration::from_secs(60);
const MAX_CODE_CHARS: usize = 4096;
const MAX_OUTPUT: u64 = 64 * 1024;

/// What `agy acp` answers when it cannot open a browser.
const NO_BROWSER: &str = "No browser is available here";

/// A clearer message for a host that cannot open a browser.
pub(crate) fn explain(error: String) -> String {
    if error.contains(NO_BROWSER) {
        "Antigravity cannot open a browser on this host. Sign in with a code instead.".to_string()
    } else {
        error
    }
}

/// One live sign-in agent.
pub(crate) struct SignIn {
    pub account_id: String,
    /// The prepared config, which names the Account's home.
    config: AgentConfig,
    /// Whether the code flow replaces ACP `authenticate`.
    pub link: bool,
    /// Whether the agent is the older `agy_acp_server`.
    pub old_server: bool,
    pub cancelled: CancellationToken,
    code: Mutex<Option<oneshot::Sender<String>>>,
}

#[derive(Default)]
pub(super) struct SignIns(Mutex<HashMap<AgentId, Arc<SignIn>>>);

/// `acp:browser_open_request` for a page that shows a code to paste back.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PasteCodeEvent<'a> {
    pub agent_id: &'a AgentId,
    pub url: &'a str,
    pub paste_code: bool,
    pub agent_name: &'a str,
}

impl AntigravityAgentService {
    /// Remember a sign-in agent. Entries of agents that are gone are dropped.
    pub(crate) fn add_sign_in(
        &self,
        agent_id: &AgentId,
        account_id: &str,
        config: AgentConfig,
        link: bool,
        live: impl Fn(&AgentId) -> bool,
    ) {
        let old_server = !crate::acp::antigravity_cli::is_cli_launch(&config);
        let link = link && !old_server;
        let mut sign_ins = self.sign_ins.0.lock();
        sign_ins.retain(|id, sign_in| {
            let keep = live(id);
            if !keep {
                sign_in.cancelled.cancel();
            }
            keep
        });
        sign_ins.insert(
            agent_id.clone(),
            Arc::new(SignIn {
                account_id: account_id.to_string(),
                config,
                link,
                old_server,
                cancelled: CancellationToken::new(),
                code: Mutex::new(None),
            }),
        );
    }

    pub(crate) fn sign_in(&self, agent_id: &AgentId) -> Option<Arc<SignIn>> {
        self.sign_ins.0.lock().get(agent_id).cloned()
    }

    /// The sign-in agent stops: end its sign-in.
    pub(crate) fn end_sign_in(&self, agent_id: &AgentId) {
        let ended = self.sign_ins.0.lock().remove(agent_id);
        if let Some(sign_in) = ended {
            sign_in.cancelled.cancel();
        }
    }
}

impl SignIn {
    pub(crate) fn announce(
        &self,
        sinks: &[Arc<dyn crate::web::EventSink>],
        agent_id: &AgentId,
        url: &str,
    ) {
        let event = PasteCodeEvent {
            agent_id,
            url,
            paste_code: true,
            agent_name: &self.config.name,
        };
        events::fan_out(sinks, None, events::EVENT_BROWSER_OPEN_REQUEST, &event);
    }

    /// Hand the pasted code to the waiting sign-in.
    pub(crate) fn deliver(&self, pasted: &str) -> Result<(), String> {
        let code = clean_code(pasted)?;
        let waiting = self.code.lock().take();
        if waiting.is_some_and(|waiting| waiting.send(code.to_string()).is_ok()) {
            log::info!("[antigravity-accounts] sign-in code received");
            Ok(())
        } else {
            log::warn!("[antigravity-accounts] sign-in code refused: none is awaited");
            Err("This sign-in is not waiting for a code. Start the sign-in again.".to_string())
        }
    }

    /// Run the code flow to its end. Dropping the future stops the command.
    pub(crate) async fn run_code_flow(&self, show: impl FnOnce(&str)) -> Result<(), String> {
        log::info!("[antigravity-accounts] code sign-in started");
        let mut command =
            tokio::process::Command::from(runtime::login_command(&self.config, false));
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|error| {
            log::warn!(
                "[antigravity-accounts] code sign-in did not start: {:?}",
                error.kind()
            );
            NO_LINK.to_string()
        })?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(NO_LINK.to_string());
        };
        let (lines_tx, mut lines) = mpsc::unbounded_channel();
        let _readers = Readers(vec![
            tokio::spawn(read_lines(stdout, lines_tx.clone())),
            tokio::spawn(read_lines(stderr, lines_tx)),
        ]);

        let link = tokio::time::timeout(LINK_WAIT, async {
            while let Some(line) = lines.recv().await {
                if let Some(link) = sign_in_link(&line) {
                    return Some(link);
                }
            }
            None
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            log::warn!("[antigravity-accounts] code sign-in printed no link");
            NO_LINK.to_string()
        })?;

        let (tx, rx) = oneshot::channel();
        *self.code.lock() = Some(tx);
        show(&link);
        let code = tokio::select! {
            code = rx => code.map_err(|_| CANCELLED.to_string())?,
            _ = child.wait() => {
                self.code.lock().take();
                log::warn!("[antigravity-accounts] code sign-in ended before a code came");
                return Err(TIMED_OUT.to_string());
            }
        };
        let sent = async {
            stdin.write_all(format!("{code}\n").as_bytes()).await?;
            stdin.flush().await
        }
        .await;
        if let Err(error) = sent {
            log::warn!(
                "[antigravity-accounts] sign-in code was not delivered: {:?}",
                error.kind()
            );
            return Err(REFUSED.to_string());
        }
        // `stdin` stays open until the command ends.
        let status = tokio::time::timeout(EXCHANGE_WAIT, child.wait()).await;
        drop(stdin);
        match status {
            Ok(Ok(status)) if status.success() => {
                log::info!("[antigravity-accounts] code sign-in finished");
                Ok(())
            }
            Ok(_) => {
                log::warn!("[antigravity-accounts] code sign-in was refused");
                Err(REFUSED.to_string())
            }
            Err(_) => {
                log::warn!("[antigravity-accounts] code sign-in got no answer");
                Err(TIMED_OUT.to_string())
            }
        }
    }
}

struct Readers(Vec<tokio::task::JoinHandle<()>>);

impl Drop for Readers {
    fn drop(&mut self) {
        for reader in &self.0 {
            reader.abort();
        }
    }
}

async fn read_lines(from: impl AsyncRead + Unpin, to: mpsc::UnboundedSender<String>) {
    let mut reader = BufReader::new(from.take(MAX_OUTPUT));
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line).await, Ok(n) if n > 0) {
        if to
            .send(String::from_utf8_lossy(&line).into_owned())
            .is_err()
        {
            return;
        }
        line.clear();
    }
}

/// The Google sign-in link in one output line.
fn sign_in_link(line: &str) -> Option<String> {
    line.split_whitespace().find_map(|word| {
        let url = reqwest::Url::parse(word).ok()?;
        let host = url.host_str()?;
        let google = host == "google.com" || host.ends_with(".google.com");
        (url.scheme() == "https" && google).then(|| word.to_string())
    })
}

/// A pasted code, or the https address of the page that shows it, as one
/// line without spaces.
fn clean_code(pasted: &str) -> Result<&str, String> {
    let code = pasted.trim();
    if code.is_empty() {
        return Err("Paste the code from the Google sign-in page.".to_string());
    }
    let plain = code.chars().count() <= MAX_CODE_CHARS
        && !code.chars().any(|c| c.is_whitespace() || c.is_control());
    let address_ok =
        !code.contains("://") || reqwest::Url::parse(code).is_ok_and(|url| url.scheme() == "https");
    if plain && address_ok {
        Ok(code)
    } else {
        Err("That is not a sign-in code. Copy the code from the Google sign-in page.".to_string())
    }
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;
