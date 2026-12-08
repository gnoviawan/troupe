//! The host-owned policy scopes behind the Browser and Computer Use settings pages
//! (`use-browser-policy.ts`, `use-comu-policy.ts`): the app scope, and the scope of the project
//! the project settings window shows. [`model::settings::policy::Scope`] holds the state; this
//! sends its requests and hands back the replies. Logs carry the op, the code and the reason,
//! never a project id, an origin or an app name.

use client::http::{HttpError, HttpRequest, Method};
use model::settings::policy::{Failure, Request, Scope, Settled};
use rune::TextEdit;
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

/// Which policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Browser,
    Comu,
}

/// The app rules, or the shown project's rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    App,
    Project,
}

/// The tag of a policy read or apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyFetch {
    pub kind: Kind,
    pub which: Which,
    /// The project the request was for (project scope only).
    pub project: Option<String>,
    /// `Some((generation, for_edit))` for a read, `None` for an apply.
    pub read: Option<(u64, bool)>,
    /// Which project scope the request was for: a scope made again for the same project
    /// (A, then B, then A) drops the replies of the one before. `0` for the app scope.
    pub epoch: u64,
}

#[derive(Default)]
pub struct PoliciesUi {
    pub browser_app: Scope,
    pub browser_project: Scope,
    pub comu_app: Scope,
    pub comu_project: Scope,
    /// The project the project scopes hold.
    pub project_id: Option<String>,
    /// Counts the project scopes made; tags each project request.
    pub epoch: u64,
    /// Text drafts by input key.
    drafts: Vec<(&'static str, TextEdit)>,
    /// The picked action index by select key.
    picks: Vec<(&'static str, usize)>,
    /// What was sent, for tests: the path and the body.
    #[cfg(test)]
    pub sent: Vec<(String, Option<Value>)>,
}

impl PoliciesUi {
    #[must_use]
    pub fn scope(&self, kind: Kind, which: Which) -> &Scope {
        match (kind, which) {
            (Kind::Browser, Which::App) => &self.browser_app,
            (Kind::Browser, Which::Project) => &self.browser_project,
            (Kind::Comu, Which::App) => &self.comu_app,
            (Kind::Comu, Which::Project) => &self.comu_project,
        }
    }

    fn scope_mut(&mut self, kind: Kind, which: Which) -> &mut Scope {
        match (kind, which) {
            (Kind::Browser, Which::App) => &mut self.browser_app,
            (Kind::Browser, Which::Project) => &mut self.browser_project,
            (Kind::Comu, Which::App) => &mut self.comu_app,
            (Kind::Comu, Which::Project) => &mut self.comu_project,
        }
    }

    #[must_use]
    pub fn draft(&self, key: &str) -> &str {
        self.drafts
            .iter()
            .find(|(k, _)| *k == key)
            .map_or("", |(_, d)| d.text.as_str())
    }

    #[must_use]
    pub fn draft_edit(&self, key: &str) -> Option<&TextEdit> {
        self.drafts.iter().find(|(k, _)| *k == key).map(|(_, d)| d)
    }

    pub fn draft_mut(&mut self, key: &'static str) -> &mut TextEdit {
        if let Some(i) = self.drafts.iter().position(|(k, _)| *k == key) {
            return &mut self.drafts[i].1;
        }
        self.drafts.push((key, TextEdit::new("")));
        &mut self.drafts.last_mut().expect("just pushed").1
    }

    pub fn clear_draft(&mut self, key: &str) {
        self.drafts.retain(|(k, _)| *k != key);
    }

    #[must_use]
    pub fn pick(&self, key: &str) -> usize {
        self.picks
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0, |(_, i)| *i)
    }

    pub fn set_pick(&mut self, key: &'static str, index: usize) {
        self.picks.retain(|(k, _)| *k != key);
        self.picks.push((key, index));
    }

    /// The project scopes now hold another project: its editors start empty, as React's
    /// remount under `key={projectId}` does. Project input keys carry `-project-`.
    fn clear_project_inputs(&mut self) {
        self.drafts.retain(|(k, _)| !k.contains("-project-"));
        self.picks.retain(|(k, _)| !k.contains("-project-"));
    }

    /// The project scopes hold the project the window now edits.
    #[must_use]
    pub fn holds(&self, project: Option<&str>) -> bool {
        project.is_some() && self.project_id.as_deref() == project
    }
}

fn base(kind: Kind) -> &'static str {
    match kind {
        Kind::Browser => "/host/browser-policy",
        Kind::Comu => "/host/comu/policy",
    }
}

fn log_source(kind: Kind) -> &'static str {
    match kind {
        Kind::Browser => "browser-policy-api",
        Kind::Comu => "comu-policy-api",
    }
}

/// The GET path of a scope.
#[must_use]
pub fn read_path(kind: Kind, project: Option<&str>) -> String {
    match project {
        Some(id) => format!(
            "{}/project?projectId={}",
            base(kind),
            ui::composer::encode_query(id)
        ),
        None => format!("{}/app", base(kind)),
    }
}

/// `HttpError` as the `IpcResult` failure React would hold.
#[must_use]
pub fn failure_of(error: HttpError) -> Failure {
    match error {
        HttpError::Refused { code, message, .. } => Failure::new(code, message),
        HttpError::Network(message) => Failure::new("NETWORK_ERROR", message),
        HttpError::InProgress => Failure::new(
            "COMMAND_IN_PROGRESS",
            "The first run of this command is still going",
        ),
    }
}

/// How a page words a failure, and the reason a log may carry.
pub fn describe(kind: Kind, failure: &Failure) -> String {
    match kind {
        Kind::Browser => model::settings::browser::describe(failure),
        Kind::Comu => model::settings::comu::describe(failure),
    }
}

fn reason(kind: Kind, failure: &Failure) -> String {
    match kind {
        Kind::Browser => model::settings::browser::reason(failure),
        Kind::Comu => model::settings::comu::reason(failure),
    }
}

impl State {
    fn policy_project(&self, which: Which) -> Option<String> {
        match which {
            Which::App => None,
            Which::Project => self.policies.project_id.clone(),
        }
    }

    fn policy_send(&mut self, kind: Kind, which: Which, request: Request) {
        let project = self.policy_project(which);
        if which == Which::Project && project.is_none() {
            return;
        }
        let (http, read) = match request {
            Request::Read {
                generation,
                for_edit,
            } => (
                HttpRequest::get(&read_path(kind, project.as_deref())),
                Some((generation, for_edit)),
            ),
            Request::Apply { revision, op } => {
                let mut body = json!({ "expectedRevision": revision, "op": op });
                let path = match &project {
                    Some(id) => {
                        body["projectId"] = json!(id);
                        format!("{}/project", base(kind))
                    }
                    None => format!("{}/app", base(kind)),
                };
                (
                    HttpRequest {
                        method: Method::Post,
                        path,
                        body: Some(body),
                        command_id: None,
                    },
                    None,
                )
            }
        };
        let epoch = if which == Which::Project {
            self.policies.epoch
        } else {
            0
        };
        #[cfg(test)]
        self.policies
            .sent
            .push((http.path.clone(), http.body.clone()));
        if let Some(host) = &mut self.host {
            host.request(
                http,
                Fetch::Policy(PolicyFetch {
                    kind,
                    which,
                    project,
                    read,
                    epoch,
                }),
            );
        }
    }

    /// A page showing `kind`'s `which` scope opened: show loading and read.
    pub(crate) fn policy_open(&mut self, kind: Kind, which: Which) {
        if which == Which::Project {
            let id = self.settings_project().map(|p| p.id.clone());
            if self.policies.project_id != id {
                self.policies.project_id = id;
                self.policies.epoch += 1;
                self.policies.browser_project = Scope::default();
                self.policies.comu_project = Scope::default();
                self.policies.clear_project_inputs();
            }
            if self.policies.project_id.is_none() {
                return;
            }
        }
        let request = self.policies.scope_mut(kind, which).open();
        self.policy_send(kind, which, request);
    }

    /// Re-read the opened scopes of `kind` that `change` names; `None` (a resync) names all.
    pub(crate) fn policy_changed(&mut self, kind: Kind, change: Option<&Value>) {
        let (app, project) = match change {
            None => (true, true),
            Some(value) => {
                let Some(_revision) = value.get("revision").and_then(Value::as_u64) else {
                    log::warn!(
                        "[{}] ignored a policy change event with an unexpected shape",
                        log_source(kind)
                    );
                    return;
                };
                match value.get("scope").and_then(Value::as_str) {
                    Some("app") => (true, false),
                    Some("project") => {
                        let id = value.get("projectId").and_then(Value::as_str);
                        (
                            false,
                            id.is_some() && id == self.policies.project_id.as_deref(),
                        )
                    }
                    _ => {
                        log::warn!(
                            "[{}] ignored a policy change event with an unexpected shape",
                            log_source(kind)
                        );
                        return;
                    }
                }
            }
        };
        for (which, wanted) in [(Which::App, app), (Which::Project, project)] {
            if wanted && self.policies.scope(kind, which).opened() {
                let request = self.policies.scope_mut(kind, which).reload();
                self.policy_send(kind, which, request);
            }
        }
    }

    /// Queue `op` from the control `slot`.
    pub(crate) fn policy_edit(&mut self, kind: Kind, which: Which, slot: &'static str, op: Value) {
        if let Some(request) = self.policies.scope_mut(kind, which).edit(slot, op) {
            self.policy_send(kind, which, request);
        }
    }

    pub(crate) fn policy_fetched(&mut self, tag: PolicyFetch, result: Result<Value, HttpError>) {
        let PolicyFetch {
            kind,
            which,
            project,
            read,
            epoch,
        } = tag;
        if which == Which::Project
            && (project != self.policies.project_id || epoch != self.policies.epoch)
        {
            return;
        }
        let result = result.map_err(failure_of);
        let describe = move |f: &Failure| describe(kind, f);
        let scope = self.policies.scope_mut(kind, which);
        let (next, settled) = match read {
            Some((generation, for_edit)) => {
                if !for_edit && let Err(f) = &result {
                    log::warn!(
                        "[{}] read {} policy failed: code={} reason={}",
                        log_source(kind),
                        scope_word(which),
                        f.code,
                        reason(kind, f)
                    );
                }
                scope.read_replied(generation, for_edit, result, describe)
            }
            None => scope.apply_replied(result, describe),
        };
        if let Some(settled) = settled {
            self.policy_settled(kind, which, &settled);
        }
        if (kind, which) == (Kind::Comu, Which::App) {
            self.comu_policy_ready();
        }
        if let Some(next) = next {
            self.policy_send(kind, which, next);
        }
    }

    fn policy_settled(&mut self, kind: Kind, which: Which, settled: &Settled) {
        if let Some(f) = &settled.failure {
            let op = settled
                .op
                .get("op")
                .and_then(Value::as_str)
                .unwrap_or("edit");
            log::warn!(
                "[{}] {} policy {op} failed: code={} reason={}",
                log_source(kind),
                scope_word(which),
                f.code,
                reason(kind, f)
            );
        }
        match kind {
            Kind::Browser => self.browser_settled(which, settled),
            Kind::Comu => self.comu_settled(which, settled),
        }
    }
}

fn scope_word(which: Which) -> &'static str {
    match which {
        Which::App => "app",
        Which::Project => "project",
    }
}
