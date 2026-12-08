//! Settings → Troupe Connect state and actions (`TroupeConnectSettings.tsx`, `#2386`):
//! sign in with GitHub once to reach linked computers and GitHub repositories
//! from any browser, phone, or desktop client, approve 6-digit headless server
//! requests, enforce the 3-computer Free plan limit notice, and manage Advanced
//! options.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::connect::{
    self, ConnectSession, DEFAULT_CONNECT_URL, TroupeConnectModel,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{ConnectLinkStatus, EnsureGithubRepoReply, GithubReposReply};

use crate::State;
use crate::host::Fetch;

pub use crate::settings_troupe_connect_view::page;

pub const PAGE: &str = connect::PAGE;
pub const ADVANCED_DISCLOSURE: &str = "troupe-connect-advanced";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectFetch {
    HostStatus,
    HostGithubRepos,
    LinkHost,
    UnlinkHost,
    SaveHostSettings,
    EnsureRepoLaunch,
}

pub struct TroupeConnectUi {
    pub model: TroupeConnectModel,
    pub url_edit: TextEdit,
    pub workspace_edit: TextEdit,
    pub name_edit: TextEdit,
    pub token_edit: TextEdit,
    pub dev_login_edit: TextEdit,
    pub approval_codes: BTreeMap<String, TextEdit>,
    #[cfg(test)]
    pub sent: Vec<(ConnectFetch, HttpRequest)>,
}

impl Default for TroupeConnectUi {
    fn default() -> Self {
        Self {
            model: TroupeConnectModel::default(),
            url_edit: TextEdit::new(DEFAULT_CONNECT_URL),
            workspace_edit: TextEdit::new(""),
            name_edit: TextEdit::new(""),
            token_edit: TextEdit::new(""),
            dev_login_edit: TextEdit::new("gnoviawan"),
            approval_codes: BTreeMap::new(),
            #[cfg(test)]
            sent: Vec::new(),
        }
    }
}

impl State {
    fn troupe_connect_send(&mut self, tag: ConnectFetch, request: HttpRequest) {
        #[cfg(test)]
        self.troupe_connect.sent.push((tag.clone(), request.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, Fetch::TroupeConnect(tag));
        }
    }

    pub(crate) fn troupe_connect_opened(&mut self) {
        self.troupe_connect_refresh();
    }

    pub(crate) fn troupe_connect_refresh(&mut self) {
        self.troupe_connect.model.initialized = true;
        self.troupe_connect.model.loading = true;
        self.troupe_connect_send(ConnectFetch::HostStatus, HttpRequest::get("/connect/status"));
        self.troupe_connect_send(
            ConnectFetch::HostGithubRepos,
            HttpRequest {
                method: Method::Post,
                path: "/github/repos".into(),
                body: Some(json!({})),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_link(&mut self) {
        let Some(session) = self.troupe_connect.model.session.clone() else {
            self.troupe_connect.model.error =
                Some("Sign in with GitHub first to link this computer.".into());
            return;
        };
        self.troupe_connect.model.linking_host = true;
        self.troupe_connect.model.clear_error();
        let display_name = {
            let trimmed = self.troupe_connect.name_edit.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let body = json!({
            "sessionToken": session.session_token,
            "connectUrl": session.connect_url,
            "displayName": display_name,
        });
        self.troupe_connect_send(
            ConnectFetch::LinkHost,
            HttpRequest {
                method: Method::Post,
                path: "/connect/link".into(),
                body: Some(body),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_unlink(&mut self) {
        self.troupe_connect.model.linking_host = true;
        self.troupe_connect.model.clear_error();
        self.troupe_connect_send(
            ConnectFetch::UnlinkHost,
            HttpRequest {
                method: Method::Post,
                path: "/connect/unlink".into(),
                body: Some(json!({})),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_update_settings(&mut self, patch: Value) {
        self.troupe_connect.model.clear_error();
        self.troupe_connect_send(
            ConnectFetch::SaveHostSettings,
            HttpRequest {
                method: Method::Post,
                path: "/connect/settings".into(),
                body: Some(patch),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_sign_in_oauth(&mut self) {
        if self
            .troupe_connect
            .model
            .meta
            .as_ref()
            .is_some_and(|m| m.dev_auth_enabled)
        {
            let login = {
                let raw = self.troupe_connect.dev_login_edit.text.trim();
                if raw.is_empty() {
                    "gnoviawan".to_owned()
                } else {
                    raw.to_owned()
                }
            };
            self.troupe_connect.model.session = Some(ConnectSession {
                connect_url: self.troupe_connect.model.connect_url.clone(),
                session_token: format!("dev:{login}"),
                issuer_public_spki: self
                    .troupe_connect
                    .model
                    .meta
                    .as_ref()
                    .map_or_else(String::new, |m| m.issuer_public_spki.clone()),
                user: Some(connect::ConnectUserSummary {
                    github_user_id: 1,
                    github_login: login,
                    avatar_url: None,
                }),
            });
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(window) = web_sys::window() {
                let origin = window.location().origin().unwrap_or_default();
                let target = format!(
                    "{}/v1/auth/github/start?redirect_uri={}",
                    self.troupe_connect.model.connect_url,
                    url::form_urlencoded::byte_serialize(origin.as_bytes()).collect::<String>()
                );
                let _ = window.location().assign(&target);
            }
        }
    }

    pub(crate) fn troupe_connect_sign_in_token(&mut self) {
        let token = self.troupe_connect.token_edit.text.trim().to_owned();
        if token.is_empty() {
            return;
        }
        self.troupe_connect.token_edit = TextEdit::new("");
        self.troupe_connect.model.clear_error();
        self.troupe_connect.model.session = Some(ConnectSession {
            connect_url: self.troupe_connect.model.connect_url.clone(),
            session_token: token,
            issuer_public_spki: String::new(),
            user: Some(connect::ConnectUserSummary {
                github_user_id: 0,
                github_login: "github".into(),
                avatar_url: None,
            }),
        });
        self.troupe_connect_refresh();
    }

    pub(crate) fn troupe_connect_sign_out(&mut self) {
        self.troupe_connect.model.session = None;
        self.troupe_connect.model.entitlement = None;
        self.troupe_connect.model.fleet_hosts.clear();
        self.troupe_connect.model.pending_requests.clear();
        self.troupe_connect.model.clear_error();
    }

    pub(crate) fn troupe_connect_ensure_repo_for_launch(
        &mut self,
        repo_full_name: &str,
        base_branch: Option<&str>,
    ) {
        let body = json!({
            "repoFullName": repo_full_name,
            "baseBranch": base_branch,
            "createWorktree": false,
        });
        self.troupe_connect_send(
            ConnectFetch::EnsureRepoLaunch,
            HttpRequest {
                method: Method::Post,
                path: "/projects/ensure-repo".into(),
                body: Some(body),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_fetched(
        &mut self,
        tag: ConnectFetch,
        result: Result<Value, HttpError>,
    ) {
        match tag {
            ConnectFetch::HostStatus
            | ConnectFetch::LinkHost
            | ConnectFetch::UnlinkHost
            | ConnectFetch::SaveHostSettings => {
                self.troupe_connect.model.loading = false;
                self.troupe_connect.model.linking_host = false;
                match result {
                    Ok(value) => {
                        if let Ok(status) = serde_json::from_value::<ConnectLinkStatus>(value) {
                            if self.troupe_connect.workspace_edit.text.is_empty() {
                                self.troupe_connect.workspace_edit =
                                    TextEdit::new(&status.workspace_root);
                            }
                            if self.troupe_connect.name_edit.text.is_empty() {
                                self.troupe_connect.name_edit = TextEdit::new(&status.display_name);
                            }
                            self.troupe_connect.model.set_connect_url(&status.connect_url);
                            self.troupe_connect.url_edit =
                                TextEdit::new(&self.troupe_connect.model.connect_url);
                            self.troupe_connect.model.host_status = Some(status);
                        }
                    }
                    Err(err) => {
                        let (code, msg) = http_error_parts(&err);
                        self.troupe_connect
                            .model
                            .record_failure(code.as_deref(), &msg, None);
                    }
                }
            }
            ConnectFetch::HostGithubRepos => {
                self.troupe_connect.model.loading = false;
                if let Ok(value) = result
                    && let Ok(reply) = serde_json::from_value::<GithubReposReply>(value)
                {
                    let existing_remote = self.troupe_connect.model.github_repos.clone();
                    self.troupe_connect
                        .model
                        .merge_github_repos(existing_remote, &reply.repos);
                }
            }
            ConnectFetch::EnsureRepoLaunch => match result {
                Ok(value) => {
                    if let Ok(reply) = serde_json::from_value::<EnsureGithubRepoReply>(value) {
                        self.troupe_connect.model.composer_target_repo = None;
                        self.select_project(&reply.project_id);
                        let host = crate::composer::Host::Launcher(reply.project_id);
                        self.launch_from(&host);
                    }
                }
                Err(err) => {
                    let (_, msg) = http_error_parts(&err);
                    self.toast_error("Failed to prepare GitHub repository", &msg);
                }
            },
        }
    }
}

fn http_error_parts(err: &HttpError) -> (Option<String>, String) {
    match err {
        HttpError::Refused { code, message, .. } => (Some(code.clone()), message.clone()),
        other => (None, other.to_string()),
    }
}
