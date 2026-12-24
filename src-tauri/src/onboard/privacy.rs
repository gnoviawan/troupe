use std::io::{BufRead, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::telemetry::state::{self, Choice, TelemetryState};

use super::prompt_yesno;

pub(super) const NEVER_IN_PING_OR_USAGE: &str = "The anonymous ping and usage stats never contain your code, prompts, file paths or project names.";
pub(super) const PING: &str = "Version, OS, processor type, release channel and app type, once a day, with a new random ID each time, so pings cannot be linked.";
pub(super) const ERROR_REPORTS: &str = "Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first, but text it does not recognise, such as a name, a key or part of a file, can still get through.";
pub(super) const OFF_SWITCHES: &str =
    "DO_NOT_TRACK=1, TROUPE_TELEMETRY=off or a CI run turns everything off.";
pub(super) const USAGE_QUESTION: &str =
    "Share usage stats (features, agents and models used, and how much, tied to a random install ID)?";
pub(super) const ERRORS_QUESTION: &str = "Send error reports?";

const SERVER_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PrivacyAnswers {
    pub usage: bool,
    pub errors: bool,
}

impl PrivacyAnswers {
    pub(super) const DEFAULT: Self = Self {
        usage: true,
        errors: false,
    };

    fn recorded_or_default(state_dir: &Path) -> Self {
        let path = state::state_path(&state::telemetry_dir(state_dir));
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<TelemetryState>(&text).ok())
            .filter(|recorded| recorded.noticed_at_ms.is_some())
            .map_or(Self::DEFAULT, |recorded| Self {
                usage: recorded.usage != Choice::Denied,
                errors: recorded.errors == Choice::Granted,
            })
    }

    fn change(self) -> serde_json::Value {
        serde_json::json!({
            "noticed": true,
            "usage": Choice::answered(self.usage),
            "errors": Choice::answered(self.errors),
        })
    }
}

pub(super) fn ask<R: BufRead, W: Write>(
    stdin: &mut R,
    stdout: &mut W,
    state_dir: &Path,
) -> PrivacyAnswers {
    let defaults = PrivacyAnswers::recorded_or_default(state_dir);
    writeln!(
        stdout,
        "\nPrivacy\n{NEVER_IN_PING_OR_USAGE}\nAnonymous daily ping. {PING}\n{OFF_SWITCHES}\n"
    )
    .ok();
    let usage = prompt_yesno(stdin, stdout, USAGE_QUESTION, defaults.usage);
    writeln!(stdout, "Error reports. {ERROR_REPORTS}").ok();
    let errors = prompt_yesno(stdin, stdout, ERRORS_QUESTION, defaults.errors);
    PrivacyAnswers { usage, errors }
}

pub(super) fn save_via_server_or_file<W: Write>(
    stdout: &mut W,
    answers: PrivacyAnswers,
    state_dir: &Path,
) {
    let path = state::state_path(&state::telemetry_dir(state_dir));
    let port = crate::server_devices::control_ports(state_dir)
        .ok()
        .and_then(|ports| ports.first().copied());
    if let Some(port) = port {
        let token = crate::web::auth::load_persisted_token(state_dir)
            .ok()
            .flatten();
        let base = format!("http://127.0.0.1:{port}");
        match put_through_server(&base, token.as_ref().map(|t| t.as_str()), answers) {
            Ok(()) => {
                log_saved(answers, "running server");
                writeln!(
                    stdout,
                    "Saved through the running server on port {port}.\n{CHANGE_LATER}"
                )
                .ok();
                return;
            }
            Err(reason) => {
                writeln!(
                    stdout,
                    "warning: the running server on port {port} did not take the privacy answers ({reason}). Writing {} instead; restart the server so it reads them.",
                    path.display()
                )
                .ok();
            }
        }
    }
    match state::save_answers(state_dir, answers.usage, answers.errors) {
        Ok(_) => {
            log_saved(answers, "state file");
            writeln!(stdout, "Saved to {}\n{CHANGE_LATER}", path.display()).ok();
        }
        Err(e) => {
            writeln!(stdout, "warning: cannot write {}: {e}", path.display()).ok();
        }
    }
}

const CHANGE_LATER: &str = "Change it later in Settings, Privacy on any paired device,\nor set TROUPE_TELEMETRY=off to turn everything off.\n";

fn log_saved(answers: PrivacyAnswers, through: &'static str) {
    tracing::info!(
        target: "termul::onboard",
        usage_stats = answers.usage,
        error_reports = answers.errors,
        through,
        "privacy answers saved"
    );
}

#[derive(Deserialize)]
struct Reply {
    success: bool,
    #[serde(default)]
    code: Option<String>,
}

pub(super) fn put_through_server(
    base: &str,
    token: Option<&str>,
    answers: PrivacyAnswers,
) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(SERVER_TIMEOUT)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let mut request = client
            .put(format!("{base}/api/telemetry"))
            .json(&answers.change());
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let reply: Reply = request
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if reply.success {
            Ok(())
        } else {
            Err(reply.code.unwrap_or_else(|| "refused".into()))
        }
    })
}

#[cfg(test)]
#[path = "privacy_tests.rs"]
mod tests;
