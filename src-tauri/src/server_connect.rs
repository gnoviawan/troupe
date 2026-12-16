//! CLI subcommand `troupe-server connect` for linking headless servers and VPS
//! hosts to Troupe Connect (`#2386`).

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use troupe_protocol::ws::ConnectLinkStatus;

use crate::remote::connect_service::{
    clear_pending_headless_if_matching, current_status, link_host, now_ms, poll_headless_link_once,
    start_headless_link_request, unlink_host, HeadlessHostRequestTicket, LinkHostInput,
};
use crate::server_qr::{render_terminal_qr, terminal_color_enabled};
use crate::web::auth::connect_grant::{ConnectConfigFile, PendingHeadlessRequest};

const TRANSIENT_BACKOFF_SECS: &[u64] = &[2, 4, 8, 15];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConnectCli {
    pub state_dir: Option<PathBuf>,
    pub command: ConnectCommand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConnectCommand {
    Status {
        json: bool,
    },
    Link {
        token: String,
        url: Option<String>,
        name: Option<String>,
        e2ee_only: bool,
    },
    /// `troupe-server connect` with no verb, or `connect request`.
    Request {
        github_login: Option<String>,
        url: Option<String>,
        name: Option<String>,
        no_wait: bool,
    },
    Wait,
    Unlink,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ConnectCliParseError {
    Help,
    Message(String),
}

pub fn usage() -> &'static str {
    "USAGE:\n    troupe-server connect [--for <github_login>] [--url <connect_url>] [--name <label>] [--no-wait] [--state-dir <path>]\n        Prints a link; open it, sign in with GitHub and click Link.\n    troupe-server connect status [--json] [--state-dir <path>]\n    troupe-server connect link --token <tcs_token> [--url <connect_url>] [--name <label>] [--e2ee-only] [--state-dir <path>]\n    troupe-server connect request [--for <github_login>] [--url <connect_url>] [--name <label>] [--no-wait] [--state-dir <path>]\n    troupe-server connect wait [--state-dir <path>]\n    troupe-server connect unlink [--state-dir <path>]"
}

pub(crate) fn parse_connect_args(args: &[String]) -> Result<ConnectCli, ConnectCliParseError> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Err(ConnectCliParseError::Help);
    }
    let mut positional = Vec::new();
    let mut state_dir = None;
    let mut json = false;
    let mut token = None;
    let mut url = None;
    let mut name = None;
    let mut target_login = None;
    let mut e2ee_only = false;
    let mut no_wait = false;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--state-dir" => {
                let val = iter.next().ok_or_else(|| {
                    ConnectCliParseError::Message("missing value for --state-dir".into())
                })?;
                state_dir = Some(PathBuf::from(val));
            }
            "--json" => json = true,
            "--token" => {
                let val = iter.next().ok_or_else(|| {
                    ConnectCliParseError::Message("missing value for --token".into())
                })?;
                token = Some(val.clone());
            }
            "--url" => {
                let val = iter.next().ok_or_else(|| {
                    ConnectCliParseError::Message("missing value for --url".into())
                })?;
                url = Some(val.clone());
            }
            "--name" => {
                let val = iter.next().ok_or_else(|| {
                    ConnectCliParseError::Message("missing value for --name".into())
                })?;
                name = Some(val.clone());
            }
            "--for" => {
                let val = iter.next().ok_or_else(|| {
                    ConnectCliParseError::Message("missing GitHub username for --for".into())
                })?;
                target_login = Some(val.clone());
            }
            "--e2ee-only" => e2ee_only = true,
            "--no-wait" => no_wait = true,
            _ if arg.starts_with('-') => {
                return Err(ConnectCliParseError::Message(format!(
                    "unknown option for 'troupe-server connect': {arg}"
                )));
            }
            _ => positional.push(arg.clone()),
        }
    }

    // A bare `connect` starts a link; `connect --json` keeps meaning status.
    let default_verb = if json { "status" } else { "request" };
    let verb = positional
        .first()
        .map(String::as_str)
        .unwrap_or(default_verb);
    let command = match verb {
        "status" => ConnectCommand::Status { json },
        "link" => {
            let Some(token) = token.filter(|t| !t.trim().is_empty()) else {
                return Err(ConnectCliParseError::Message(
                    "connect link requires --token <session_token>".into(),
                ));
            };
            ConnectCommand::Link {
                token,
                url,
                name,
                e2ee_only,
            }
        }
        "request" => {
            let github_login = match target_login {
                Some(login) if login.trim().trim_start_matches('@').is_empty() => {
                    return Err(ConnectCliParseError::Message(
                        "--for needs a GitHub username".into(),
                    ));
                }
                other => other,
            };
            ConnectCommand::Request {
                github_login,
                url,
                name,
                no_wait,
            }
        }
        "wait" => ConnectCommand::Wait,
        "unlink" => ConnectCommand::Unlink,
        other => {
            return Err(ConnectCliParseError::Message(format!(
                "unknown connect subcommand '{other}' (expected status, link, request, wait, or unlink)"
            )));
        }
    };

    Ok(ConnectCli { state_dir, command })
}

fn resolve_state_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }
    crate::onboard::OnboardAnswers::defaults()
        .to_server_config()
        .service_account_state_dir()
}

pub(crate) async fn wait_for_pending_approval(
    state_dir: &Path,
    connect_url: &str,
    request_id: &str,
    display_name: Option<&str>,
    expires_at_ms: u64,
) -> ExitCode {
    let mut transient_streak: usize = 0;
    while now_ms() < expires_at_ms {
        let delay_secs = if transient_streak == 0 {
            2
        } else {
            TRANSIENT_BACKOFF_SECS[(transient_streak - 1).min(TRANSIENT_BACKOFF_SECS.len() - 1)]
        };
        let remaining_ms = expires_at_ms.saturating_sub(now_ms()).max(1);
        tokio::time::sleep(
            Duration::from_secs(delay_secs).min(Duration::from_millis(remaining_ms)),
        )
        .await;
        if ConnectConfigFile::load_or_default(state_dir).linked
            && PendingHeadlessRequest::load(state_dir).is_none()
        {
            println!("{}", linked_line(&current_status(state_dir)));
            return ExitCode::SUCCESS;
        }
        match poll_headless_link_once(state_dir, connect_url, request_id, display_name).await {
            Ok(Some(st)) => {
                println!("{}", linked_line(&st));
                return ExitCode::SUCCESS;
            }
            Ok(None) => transient_streak = 0,
            Err((code, _)) if code == "CONNECT_TRANSIENT" => {
                transient_streak = transient_streak.saturating_add(1);
            }
            Err((code, msg)) => {
                eprintln!("troupe-server connect request ended ({code}): {msg}");
                return ExitCode::from(1);
            }
        }
    }
    clear_pending_headless_if_matching(state_dir, request_id);
    eprintln!("troupe-server connect: the link expired before anyone confirmed it. Run `troupe-server connect` again for a new one.");
    ExitCode::from(1)
}

/// Human output of `troupe-server connect status`.
pub(crate) fn status_text(st: &ConnectLinkStatus) -> String {
    if st.linked && st.link_lost {
        format!(
            "Link lost: Troupe Connect ({}) no longer has this computer linked\n  Computer: {} ({})\n  Workspace: {}\n  Run `troupe-server connect` to link it again, or turn Reachable through Troupe Connect off and on in Settings -> Remote access.",
            st.connect_url, st.display_name, st.host_id, st.workspace_root
        )
    } else if st.linked {
        format!(
            "Linked to Troupe Connect ({})\n  Account: @{}\n  Computer: {} ({})\n  Workspace: {}",
            st.connect_url,
            st.github_login.as_deref().unwrap_or("unknown"),
            st.display_name,
            st.host_id,
            st.workspace_root
        )
    } else {
        format!(
            "Not linked to Troupe Connect ({})\n  Computer: {} ({})",
            st.connect_url, st.display_name, st.host_id
        )
    }
}

fn linked_line(st: &ConnectLinkStatus) -> String {
    match st.github_login.as_deref() {
        Some(login) => format!("Linked to @{login}"),
        None => format!("Linked '{}' to Troupe Connect", st.display_name),
    }
}

/// What the terminal shows while a link request waits. Never logged: the link is a bearer secret.
fn link_instructions(
    ticket: &HeadlessHostRequestTicket,
    target_login: Option<&str>,
    qr: Option<&str>,
) -> String {
    let minutes = ticket
        .expires_at_ms
        .saturating_sub(now_ms())
        .div_ceil(60_000);
    let mut out = String::new();
    match (&ticket.link_url, target_login) {
        (Some(link), _) => {
            out.push_str(&format!("Open this link to add this computer to your Troupe Connect account:\n\n    {link}\n\n"));
            if let Some(qr) = qr {
                out.push_str(qr);
                out.push('\n');
            }
            if let Some(login) = target_login {
                out.push_str(&format!(
                    "Only @{login} can confirm it. Or approve code {} in Troupe Settings -> Troupe Connect.\n",
                    ticket.code
                ));
            }
            out.push_str(&format!(
                "Waiting for you to click Link (expires in {minutes} min)..."
            ));
        }
        (None, Some(login)) => {
            out.push_str(&format!(
                "Approve this computer in Troupe Settings -> Troupe Connect for @{login}:\n\n    Verification code: {}\n",
                ticket.code
            ));
        }
        (None, None) => out.push_str("Troupe Connect returned no link."),
    }
    out
}

fn terminal_qr(link: &str) -> Option<String> {
    if !std::io::stdout().is_terminal() {
        return None;
    }
    render_terminal_qr(link, terminal_color_enabled(false)).ok()
}

pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse_connect_args(args) {
        Ok(cli) => cli,
        Err(ConnectCliParseError::Help) => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        Err(ConnectCliParseError::Message(msg)) => {
            eprintln!("error: {msg}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };

    let state_dir = resolve_state_dir(parsed.state_dir.as_deref());
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        eprintln!("troupe-server connect: failed to initialize async runtime");
        return ExitCode::from(1);
    };

    rt.block_on(async move {
        match parsed.command {
            ConnectCommand::Status { json } => {
                let st = current_status(&state_dir);
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&st).unwrap_or_else(|_| "{}".into())
                    );
                } else {
                    println!("{}", status_text(&st));
                }
                ExitCode::SUCCESS
            }
            ConnectCommand::Link {
                token,
                url,
                name,
                e2ee_only,
            } => match link_host(
                &state_dir,
                None,
                LinkHostInput {
                    session_token: token,
                    connect_url: url,
                    display_name: name,
                    e2ee_only: Some(e2ee_only),
                    workspace_root: None,
                },
            )
            .await
            {
                Ok(st) => {
                    println!(
                        "Linked '{}' to @{} on {}",
                        st.display_name,
                        st.github_login.as_deref().unwrap_or("github"),
                        st.connect_url
                    );
                    ExitCode::SUCCESS
                }
                Err((code, msg)) => {
                    eprintln!("troupe-server connect link failed ({code}): {msg}");
                    ExitCode::from(1)
                }
            },
            ConnectCommand::Request {
                github_login,
                url,
                name,
                no_wait,
            } => {
                let (resolved_url, ticket) = match start_headless_link_request(
                    &state_dir,
                    url.as_deref(),
                    github_login.as_deref(),
                    name.as_deref(),
                )
                .await
                {
                    Ok(v) => v,
                    Err((code, msg)) => {
                        eprintln!("troupe-server connect failed ({code}): {msg}");
                        return ExitCode::from(1);
                    }
                };
                let target = github_login.as_deref().map(|l| l.trim().trim_start_matches('@'));
                let qr = ticket.link_url.as_deref().and_then(terminal_qr);
                println!("{}", link_instructions(&ticket, target, qr.as_deref()));
                if no_wait {
                    println!(
                        "Request ID: {}\nRun `troupe-server connect wait` to finish linking (or leave `troupe-server` running to complete automatically once approved).",
                        ticket.request_id
                    );
                    return ExitCode::SUCCESS;
                }
                wait_for_pending_approval(
                    &state_dir,
                    &resolved_url,
                    &ticket.request_id,
                    name.as_deref(),
                    ticket.expires_at_ms,
                )
                .await
            }
            ConnectCommand::Wait => {
                if let Some(pending) = PendingHeadlessRequest::load(&state_dir) {
                    if now_ms() >= pending.expires_at_ms {
                        clear_pending_headless_if_matching(&state_dir, &pending.request_id);
                        eprintln!("troupe-server connect wait: pending link request has expired");
                        return ExitCode::from(1);
                    }
                    match (&pending.link_url, &pending.target_github_login) {
                        (Some(link), _) => println!("Waiting for you to click Link at:\n\n    {link}\n"),
                        (None, Some(login)) => println!(
                            "Waiting for approval of request {} (code: {}) for @{login}...",
                            pending.request_id, pending.code
                        ),
                        (None, None) => println!("Waiting for request {}...", pending.request_id),
                    }
                    wait_for_pending_approval(
                        &state_dir,
                        &pending.connect_url,
                        &pending.request_id,
                        pending.display_name.as_deref(),
                        pending.expires_at_ms,
                    )
                    .await
                } else {
                    let st = current_status(&state_dir);
                    if st.linked {
                        println!(
                            "Already linked '{}' to @{}",
                            st.display_name,
                            st.github_login.as_deref().unwrap_or("github")
                        );
                        ExitCode::SUCCESS
                    } else {
                        eprintln!(
                            "troupe-server connect wait: no pending link request found (run `troupe-server connect` first)"
                        );
                        ExitCode::from(1)
                    }
                }
            }
            ConnectCommand::Unlink => match unlink_host(&state_dir).await {
                Ok(_) => {
                    println!("Unlinked computer from Troupe Connect.");
                    ExitCode::SUCCESS
                }
                Err((code, msg)) => {
                    eprintln!("troupe-server connect unlink failed ({code}): {msg}");
                    ExitCode::from(1)
                }
            },
        }
    })
}

#[cfg(test)]
#[path = "server_connect_tests.rs"]
mod tests;
