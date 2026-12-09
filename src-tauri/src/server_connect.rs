//! CLI subcommand `troupe-server connect` for linking headless servers and VPS
//! hosts to Troupe Connect (`#2386`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use crate::remote::connect_service::{
    current_status, link_host, poll_headless_link_once, start_headless_link_request, unlink_host,
    LinkHostInput,
};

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
    Request {
        github_login: String,
        url: Option<String>,
        name: Option<String>,
        no_wait: bool,
    },
    Unlink,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ConnectCliParseError {
    Help,
    Message(String),
}

pub fn usage() -> &'static str {
    "USAGE:\n    troupe-server connect status [--json] [--state-dir <path>]\n    troupe-server connect link --token <tcs_token> [--url <connect_url>] [--name <label>] [--e2ee-only] [--state-dir <path>]\n    troupe-server connect request --for <github_login> [--url <connect_url>] [--name <label>] [--no-wait] [--state-dir <path>]\n    troupe-server connect unlink [--state-dir <path>]"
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

    let verb = positional.first().map(String::as_str).unwrap_or("status");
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
            let Some(github_login) = target_login.filter(|l| !l.trim().is_empty()) else {
                return Err(ConnectCliParseError::Message(
                    "connect request requires --for <github_login>".into(),
                ));
            };
            ConnectCommand::Request {
                github_login,
                url,
                name,
                no_wait,
            }
        }
        "unlink" => ConnectCommand::Unlink,
        other => {
            return Err(ConnectCliParseError::Message(format!(
                "unknown connect subcommand '{other}' (expected status, link, request, or unlink)"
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
                } else if st.linked {
                    println!(
                        "Linked to Troupe Connect ({})\n  Account: @{}\n  Computer: {} ({})\n  Workspace: {}",
                        st.connect_url,
                        st.github_login.as_deref().unwrap_or("unknown"),
                        st.display_name,
                        st.host_id,
                        st.workspace_root
                    );
                } else {
                    println!(
                        "Not linked to Troupe Connect ({})\n  Computer: {} ({})",
                        st.connect_url, st.display_name, st.host_id
                    );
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
                    &github_login,
                    name.as_deref(),
                )
                .await
                {
                    Ok(v) => v,
                    Err((code, msg)) => {
                        eprintln!("troupe-server connect request failed ({code}): {msg}");
                        return ExitCode::from(1);
                    }
                };
                println!(
                    "Approve this computer in Troupe Settings -> Troupe Connect for @{}:\n\n    Verification code: {}\n",
                    github_login.trim_start_matches('@'),
                    ticket.code
                );
                if no_wait {
                    return ExitCode::SUCCESS;
                }
                for _ in 0..300 {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    match poll_headless_link_once(
                        &state_dir,
                        &resolved_url,
                        &ticket.request_id,
                        name.as_deref(),
                    )
                    .await
                    {
                        Ok(Some(st)) => {
                            println!(
                                "Approved! Linked '{}' to @{}",
                                st.display_name,
                                st.github_login.as_deref().unwrap_or(&github_login)
                            );
                            return ExitCode::SUCCESS;
                        }
                        Ok(None) => continue,
                        Err((code, msg)) => {
                            eprintln!("troupe-server connect request ended ({code}): {msg}");
                            return ExitCode::from(1);
                        }
                    }
                }
                eprintln!("troupe-server connect request timed out waiting for approval");
                ExitCode::from(1)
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
