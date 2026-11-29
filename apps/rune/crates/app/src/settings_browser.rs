//! The Browser settings pages (`BrowserPolicySettings`): the app rules in Preferences, the
//! project rules in Project settings, the operation edits against the host's revision, and the
//! reload-and-retry loop of `useBrowserPolicy`. Values are JSON because the host owns validation.

use client::http::{HttpError, HttpRequest, Method};
use model::settings::browser as rules;
use rune::{El, TextEdit, col, row, text, text_input};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::ConfirmVariant;
use ui::settings::{Tone, card, described, setting, switch_row, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host::Fetch;

pub const CLEAR_CONFIRM: &str = "browser-clear-profile";

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserFetch {
    AppRead { generation: u64, job: Option<Box<Job>> },
    ProjectRead { project: String, generation: u64, job: Option<Box<Job>> },
    AppApply(Box<Job>),
    ProjectApply { project: String, job: Box<Job> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub op: Value,
    pub revision: Option<u64>,
    pub conflicts: u8,
}

impl Job {
    fn new(op: Value, revision: Option<u64>) -> Self {
        Self { op, revision, conflicts: 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Resource {
    #[default]
    Empty,
    Loading,
    Ready(Value),
    Error(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolicyUi {
    pub generation: u64,
    pub resource: Resource,
    /// The edit in flight; editors stay enabled, matching React, but a second edit waits until
    /// this one settles so its base revision is meaningful.
    pub queued: Vec<Job>,
    pub active: Option<Job>,
    /// The last switch/clear failure sentence shown above the switches.
    pub error: Option<String>,
}

impl PolicyUi {
    fn ready(&self) -> Option<&Value> {
        match &self.resource { Resource::Ready(policy) => Some(policy), _ => None }
    }
    fn busy(&self) -> bool {
        self.active.is_some() || !self.queued.is_empty()
    }
}

#[derive(Default)]
pub struct BrowserUi {
    pub app: PolicyUi,
    pub project: PolicyUi,
    /// The project whose policy `project` holds.
    pub project_id: Option<String>,
    pub app_origin: TextEdit,
    pub app_pre_origin: TextEdit,
    pub project_origin: TextEdit,
    pub project_pre_origin: TextEdit,
    pub app_action: usize,
    pub project_action: usize,
    /// A switch error and a clear error are separate in React; this is the clear one's.
    pub clear_error: Option<String>,
    pub clearing: bool,
}

fn policy_path(project: Option<&str>) -> String {
    match project {
        Some(id) => format!("/host/browser-policy/project?projectId={}", ui::composer::encode_query(id)),
        None => "/host/browser-policy/app".into(),
    }
}

fn post_policy(project: Option<&str>, revision: u64, op: &Value) -> HttpRequest {
    let mut body = json!({ "expectedRevision": revision, "op": op });
    if let Some(project) = project {
        body["projectId"] = json!(project);
    }
    HttpRequest { method: Method::Post, path: policy_path(project), body: Some(body), command_id: None }
}

fn failure(error: &HttpError) -> String {
    match error {
        HttpError::Refused { code, message, .. } => rules::describe_failure(&rules::failure(code, message)),
        HttpError::Network(_) => rules::describe_failure(&rules::failure("NETWORK_ERROR", "")),
        HttpError::InProgress => "The first run of this command is still going".into(),
    }
}

fn revision(policy: &Value) -> Option<u64> {
    policy.get("revision").and_then(Value::as_u64)
}

fn read_only(policy: &Value) -> bool {
    policy.get("readOnly").and_then(Value::as_bool).unwrap_or(false)
}

impl State {
    pub(crate) fn browser_page_opened(&mut self) {
        self.browser_load_app();
    }

    pub(crate) fn browser_project_opened(&mut self) {
        let id = self.settings_project().map(|p| p.id.clone());
        if self.browser_ui.project_id != id {
            self.browser_ui.project = PolicyUi::default();
            self.browser_ui.project_id = id.clone();
        }
        self.browser_load_project();
    }

    fn browser_load_app(&mut self) {
        let ui = &mut self.browser_ui.app;
        ui.generation += 1;
        ui.resource = Resource::Loading;
        let generation = ui.generation;
        if let Some(host) = &mut self.host {
            host.fetch(policy_path(None), Fetch::Browser(BrowserFetch::AppRead { generation, job: None }));
        }
    }

    fn browser_load_project(&mut self) {
        let Some(project) = self.browser_ui.project_id.clone() else { return };
        let ui = &mut self.browser_ui.project;
        ui.generation += 1;
        ui.resource = Resource::Loading;
        let generation = ui.generation;
        if let Some(host) = &mut self.host {
            host.fetch(policy_path(Some(&project)), Fetch::Browser(BrowserFetch::ProjectRead { project, generation, job: None }));
        }
    }

    /// A `browser_policy_changed` hint or resync: reload the matching loaded scope.
    pub(crate) fn browser_policy_changed(&mut self, payload: Option<Value>) {
        let relevant = match payload {
            None => (true, true),
            Some(value) => {
                let app = value.get("scope").and_then(Value::as_str) == Some("app");
                let project = value.get("scope").and_then(Value::as_str) == Some("project")
                    && value.get("projectId").and_then(Value::as_str) == self.browser_ui.project_id.as_deref();
                (app, project)
            }
        };
        if relevant.0 && !matches!(self.browser_ui.app.resource, Resource::Empty) {
            self.browser_load_app();
        }
        if relevant.1 && !matches!(self.browser_ui.project.resource, Resource::Empty) {
            self.browser_load_project();
        }
    }

    /// Queue one app-policy operation.
    pub(crate) fn browser_edit_app(&mut self, op: Value) {
        Self::queue_browser_edit(&mut self.browser_ui.app, op);
        self.browser_pump_app();
    }

    /// Queue one project-policy operation.
    pub(crate) fn browser_edit_project(&mut self, op: Value) {
        Self::queue_browser_edit(&mut self.browser_ui.project, op);
        self.browser_pump_project();
    }

    fn queue_browser_edit(ui: &mut PolicyUi, op: Value) {
        let revision = ui.ready().and_then(revision);
        ui.queued.push(Job::new(op, revision));
    }

    fn browser_pump_app(&mut self) {
        if self.browser_ui.app.active.is_some() {
            return;
        }
        let Some(mut job) = self.browser_ui.app.queued.first().cloned() else { return };
        if job.revision.is_none() {
            let generation = self.browser_ui.app.generation;
            if let Some(host) = &mut self.host {
                host.fetch(policy_path(None), Fetch::Browser(BrowserFetch::AppRead { generation, job: Some(Box::new(job)) }));
            }
            return;
        }
        job = self.browser_ui.app.queued.remove(0);
        self.browser_ui.app.active = Some(job.clone());
        if let Some(host) = &mut self.host {
            host.request(post_policy(None, job.revision.unwrap_or(0), &job.op), Fetch::Browser(BrowserFetch::AppApply(Box::new(job))));
        }
    }

    fn browser_pump_project(&mut self) {
        if self.browser_ui.project.active.is_some() {
            return;
        }
        let Some(mut job) = self.browser_ui.project.queued.first().cloned() else { return };
        let Some(project) = self.browser_ui.project_id.clone() else { return };
        if job.revision.is_none() {
            let generation = self.browser_ui.project.generation;
            if let Some(host) = &mut self.host {
                host.fetch(policy_path(Some(&project)), Fetch::Browser(BrowserFetch::ProjectRead { project, generation, job: Some(Box::new(job)) }));
            }
            return;
        }
        job = self.browser_ui.project.queued.remove(0);
        self.browser_ui.project.active = Some(job.clone());
        if let Some(host) = &mut self.host {
            host.request(post_policy(Some(&project), job.revision.unwrap_or(0), &job.op), Fetch::Browser(BrowserFetch::ProjectApply { project, job: Box::new(job) }));
        }
    }

    fn browser_read_settled(&mut self, app: bool, generation: u64, job: Option<Box<Job>>, result: Result<Value, HttpError>) {
        let ui = if app { &mut self.browser_ui.app } else { &mut self.browser_ui.project };
        if generation != ui.generation {
            return;
        }
        match (result, job) {
            (Ok(policy), None) => ui.resource = Resource::Ready(policy),
            (Err(e), None) => ui.resource = Resource::Error(failure(&e)),
            (Ok(policy), Some(mut job)) => {
                ui.resource = Resource::Ready(policy.clone());
                job.revision = revision(&policy);
                if let Some(first) = ui.queued.first_mut() {
                    first.revision = job.revision;
                }
            }
            (Err(e), Some(_)) => {
                let message = failure(&e);
                ui.error = Some(message.clone());
                ui.queued.pop_front_like();
            }
        }
        if app { self.browser_pump_app() } else { self.browser_pump_project() }
    }

    pub(crate) fn browser_fetched(&mut self, tag: BrowserFetch, result: Result<Value, HttpError>) {
        match tag {
            BrowserFetch::AppRead { generation, job } => self.browser_read_settled(true, generation, job, result),
            BrowserFetch::ProjectRead { generation, job, .. } => self.browser_read_settled(false, generation, job, result),
            BrowserFetch::AppApply(job) => self.browser_apply_settled(true, None, *job, result),
            BrowserFetch::ProjectApply { project, job } => self.browser_apply_settled(false, Some(project), *job, result),
        }
    }

    fn browser_apply_settled(&mut self, app: bool, project: Option<String>, mut job: Job, result: Result<Value, HttpError>) {
        let conflict = matches!(&result, Err(HttpError::Refused { message, .. }) if rules::failure("invalid_params", message).reason.as_deref() == Some("revision_conflict"));
        if conflict && job.conflicts < 4 {
            {
                let ui = if app { &mut self.browser_ui.app } else { &mut self.browser_ui.project };
                ui.active = None;
                job.conflicts += 1;
                job.revision = None;
                ui.queued.insert(0, job.clone());
            }
            let generation = if app { self.browser_ui.app.generation } else { self.browser_ui.project.generation };
            if let Some(host) = &mut self.host {
                let tag = if app {
                    BrowserFetch::AppRead { generation, job: Some(Box::new(job)) }
                } else {
                    BrowserFetch::ProjectRead { project: project.clone().unwrap_or_default(), generation, job: Some(Box::new(job)) }
                };
                host.fetch(policy_path(project.as_deref()), Fetch::Browser(tag));
            }
            return;
        }
        let clear = job.op.get("op").and_then(Value::as_str) == Some("clear_global_profile");
        let mut clear_error = None;
        let mut clear_ok = false;
        {
            let ui = if app { &mut self.browser_ui.app } else { &mut self.browser_ui.project };
            ui.active = None;
            match result {
                Ok(policy) => {
                    ui.resource = Resource::Ready(policy);
                    ui.error = None;
                    clear_ok = clear;
                }
                Err(e) => {
                    let message = failure(&e);
                    if clear { clear_error = Some(message) } else { ui.error = Some(message) };
                }
            }
        }
        if clear {
            self.browser_ui.clear_error = clear_error;
            if clear_ok { self.browser_ui.clear_error = None; }
            self.browser_ui.clearing = false;
            self.close(CLEAR_CONFIRM);
        }
        if app { self.browser_pump_app() } else { self.browser_pump_project() }
    }

    pub(crate) fn browser_confirm_clear(&mut self) {
        self.browser_ui.clearing = true;
        self.browser_edit_app(json!({ "op": "clear_global_profile" }));
    }
}

trait PopFrontLike {
    fn pop_front_like(&mut self);
}
impl PopFrontLike for Vec<Job> {
    fn pop_front_like(&mut self) {
        if !self.is_empty() { self.remove(0); }
    }
}

fn input(t: &Tokens, edit: &TextEdit, label: String, placeholder: &str) -> El {
    let c = &t.colors;
    text_input(edit, mono(12.0, 400.0, 16.0))
        .single_line()
        .label(label)
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .h(32.0)
        .py(7.0)
        .px(10.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border.alpha(0.6))
        .focus_ring(2.0, -1.0, c.focus_ring)
}

fn small(t: &'static Tokens, label: &str, key: String, disabled: bool) -> El {
    Button::new(label.to_owned()).variant(ButtonVariant::Default).size(ButtonSize::Sm).disabled(disabled).build(t).key(key).h(32.0)
}

fn quiet_remove(t: &'static Tokens, label: String) -> El {
    ui::quiet_icon_button(t, theme::icons::named("X").expect("bundled icon"), label, 32.0, 14.0)
}

fn loading(t: &Tokens) -> El {
    text("Loading browser rules…").font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).role("status")
}

fn read_only_notice(t: &Tokens) -> El {
    toned_notice(t, "browser-readonly", Tone::Warning, "These rules were saved by a newer version of Troupe, or their file is damaged. You can read them but not change them.")
}

fn origin_editor(
    t: &'static Tokens,
    key: &'static str,
    label: &str,
    description: &str,
    entries: Vec<String>,
    draft: &TextEdit,
    disabled: bool,
    busy: bool,
    add_key: &'static str,
    add: fn(&mut State),
    remove: fn(&mut State, String),
) -> El {
    let rows: Vec<El> = entries
        .into_iter()
        .map(|origin| {
            let label = format!("Remove {origin}");
            row().key(format!("origin-{origin}")).w_full().px(16.0).py(8.0).items_center().justify_between().gap(8.0)
                .child(text(origin.clone()).font(mono(12.0, 400.0, 16.0)).color(t.colors.foreground).single_line().truncate())
                .child(quiet_remove(t, label).on_press(move |s: &mut State| remove(s, origin.clone())))
        })
        .collect();
    let add_row = row().key("add").w_full().px(16.0).py(8.0).gap(8.0).items_center()
        .child(input(t, draft, format!("New {label}"), "https://example.com").key(format!("{key}-origin")).grow(1.0).min_w(0.0).on_edit(move |s: &mut State| {
            if key.starts_with("app") { &mut s.browser_ui.app_origin } else { &mut s.browser_ui.project_origin }
        }))
        .child(small(t, "Add", add_key.to_owned(), disabled || busy).on_press(move |s: &mut State| add(s)));
    let mut all = rows;
    all.push(add_row);
    described(t, key, label, description, vec![], vec![card(t, &format!("{key}-card"), all)])
}

fn preapproval_editor(
    s: &State,
    t: &'static Tokens,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &str,
    description: &str,
    project: bool,
    entries: Vec<(String, String)>,
    draft: &TextEdit,
    action_index: usize,
    disabled: bool,
    busy: bool,
) -> El {
    let rows: Vec<El> = entries
        .into_iter()
        .map(|(action, origin)| {
            let words = format!("{} on {}", rules::action_label(&action), origin);
            let label2 = format!("Remove {words}");
            row().key(format!("pre-{action}-{origin}")).w_full().px(16.0).py(8.0).items_center().justify_between().gap(8.0)
                .child(col().key("words").min_w(0.0).gap(2.0)
                    .child(text(rules::action_label(&action)).font(sans(12.0, 500.0, 16.0)).color(t.colors.foreground))
                    .child(text(origin.clone()).font(mono(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).single_line().truncate()))
                .child(quiet_remove(t, label2).on_press(move |s: &mut State| {
                    let op = json!({"op":"remove_preapproval","action":action,"origin":origin});
                    if project { s.browser_edit_project(op) } else { s.browser_edit_app(op) }
                }))
        })
        .collect();
    let actions: Vec<&str> = if project { rules::PROJECT_PREAPPROVABLE.to_vec() } else { rules::APP_PREAPPROVABLE.to_vec() };
    let labels: Vec<&str> = actions.iter().map(|a| rules::action_label(a)).collect();
    let select = crate::settings_pages::select_raw(s, t, layer, key, "Action", &labels, Some(action_index), move |s, i| {
        if project { s.browser_ui.project_action = i } else { s.browser_ui.app_action = i }
    });
    let add_row = row().key("add").w_full().px(16.0).py(8.0).gap(8.0).items_center()
        .child(select)
        .child(input(t, draft, format!("New {label}"), "https://example.com").key(format!("{key}-origin")).grow(1.0).min_w(0.0).on_edit(move |s: &mut State| {
            if project { &mut s.browser_ui.project_pre_origin } else { &mut s.browser_ui.app_pre_origin }
        }))
        .child(small(t, "Add", format!("{key}-add"), disabled || busy).on_press(move |s: &mut State| {
            let (index, origin) = if project { (s.browser_ui.project_action, s.browser_ui.project_pre_origin.text.trim().to_owned()) } else { (s.browser_ui.app_action, s.browser_ui.app_pre_origin.text.trim().to_owned()) };
            let Some(action) = actions.get(index) else { return };
            if origin.is_empty() { return };
            let op = json!({"op":"add_preapproval","action":action,"origin":origin});
            if project {
                s.browser_ui.project_pre_origin = TextEdit::new("");
                s.browser_edit_project(op);
            } else {
                s.browser_ui.app_pre_origin = TextEdit::new("");
                s.browser_edit_app(op);
            }
        }));
    let mut all = rows;
    all.push(add_row);
    described(t, key, label, description, vec![], vec![card(t, &format!("{key}-card"), all)])
}

fn policy_body(s: &State, t: &'static Tokens, layer: &mut Vec<El>, project: bool) -> (Option<Value>, bool, Vec<El>) {
    let ui = if project { &s.browser_ui.project } else { &s.browser_ui.app };
    match &ui.resource {
        Resource::Loading | Resource::Empty => (None, false, vec![loading(t)]),
        Resource::Error(message) => (None, false, vec![toned_notice(t, "browser-error", Tone::Danger, message)]),
        Resource::Ready(policy) => {
            let mut out = Vec::new();
            if read_only(policy) { out.push(read_only_notice(t)); }
            if let Some(error) = &ui.error { out.push(toned_notice(t, "browser-edit-error", Tone::Danger, error)); }
            (Some(policy.clone()), read_only(policy), out)
        }
    }
}

pub fn app_page(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Vec<El> {
    let (policy, locked, mut out) = policy_body(s, t, layer, false);
    let Some(policy) = policy else { return out };
    let ui = &s.browser_ui;
    if let Some(error) = &ui.clear_error { out.push(toned_notice(t, "browser-clear-error", Tone::Danger, error)); }
    let busy = ui.app.busy();
    let ask_sites = rules::bool_at(&policy, "askBeforeOpeningSites");
    let ask_passwords = rules::bool_at(&policy, "askBeforePasswordSubmit");
    let profile_on = rules::bool_at(&policy, "globalProfileEnabled");
    let effective_profile = rules::bool_at(&policy, "effectiveGlobalProfile");
    let ask = card(t, "browser-ask-card", vec![
        setting(t, "browser-site-prompt", "Ask before opening new sites", "On: an agent asks you before it opens a site for the first time. Off: agents open public sites and devices on your local network without asking. Sign-ins, payments, uploads and downloads follow their own rules.", Some(ui::Switch::new(ask_sites).disabled(locked).label("Ask before opening new sites").build(t).key("browser-site-prompt-switch").on_press(move |s: &mut State| s.browser_edit_app(json!({"op":"set_ask_before_opening_sites","enabled":!ask_sites}))))),
        setting(t, "browser-password-prompt", "Ask before an agent submits a password", "On: an agent asks you before it signs in to a site.", Some(ui::Switch::new(ask_passwords).disabled(locked).label("Ask before an agent submits a password").build(t).key("browser-password-prompt-switch").on_press(move |s: &mut State| s.browser_edit_app(json!({"op":"set_ask_before_password_submit","enabled":!ask_passwords}))))),
    ]);
    out.push(described(t, "browser-ask", "Ask first", "", vec![], vec![ask]));
    out.push(preapproval_editor(s, t, layer, "browser-app-pre", "Pre-approved actions in every project", "Agents skip the question for these on the shared agent profile. Payment forms always ask.", false, rules::preapprovals(&policy), &ui.app_pre_origin, ui.app_action, locked, busy));
    let clear = Button::new("Clear agent profile").variant(ButtonVariant::Secondary).size(ButtonSize::Xs).disabled(locked).build(t).key("clear-agent-profile").on_press(|s: &mut State| s.overlays.open(CLEAR_CONFIRM));
    let logins = card(t, "browser-logins-card", vec![
        setting(t, "browser-shared-profile", "Shared agent profile", "On: one agent profile for every project keeps logins between chats. Off: agents always browse logged out.", Some(ui::Switch::new(profile_on).disabled(locked).label("Shared agent profile").build(t).key("browser-shared-profile-switch").on_press(move |s: &mut State| s.browser_edit_app(json!({"op":"set_global_profile","enabled":!profile_on}))))),
        setting(t, "browser-clear-row", "Logins and site data", "Closes agent browser tabs that use the shared profile and deletes its logins and site data.", Some(clear)),
    ]);
    out.push(described(t, "browser-logins", "Logins", "", vec![], vec![logins]));
    if profile_on && !effective_profile {
        out.push(toned_notice(t, "browser-no-profile", Tone::Warning, "This system cannot keep a shared agent profile, so agents browse logged out. It needs macOS 14 or later."));
    }
    out
}

pub fn project_page(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Vec<El> {
    let (policy, locked, mut out) = policy_body(s, t, layer, true);
    let Some(policy) = policy else { return out };
    let ui = &s.browser_ui;
    let busy = ui.project.busy();
    let ephemeral = policy.get("profileMode").and_then(Value::as_str) == Some("ephemeral");
    let effective_ephemeral = policy.get("effectiveProfileMode").and_then(Value::as_str) == Some("ephemeral");
    out.push(described(t, "browser-signin", "Sign-in", "Changes on this page save as you make them.", vec![], vec![card(t, "browser-signin-card", vec![
        setting(t, "browser-project-ephemeral", "Browse logged out in this project", "Agent tabs start logged out and everything they save is deleted when the chat ends. Off: agents use the shared agent profile.", Some(ui::Switch::new(ephemeral).disabled(locked).label("Browse logged out in this project").build(t).key("browser-project-ephemeral-switch").on_press(move |s: &mut State| s.browser_edit_project(json!({"op":"set_ephemeral","ephemeral":!ephemeral})))))
    ])]));
    if !ephemeral && effective_ephemeral {
        out.push(toned_notice(t, "browser-effective-ephemeral", Tone::Warning, "Agents browse logged out in this project for now: the shared agent profile is off or this system cannot keep one."));
    }
    out.push(origin_editor(
        t,
        "project-browser-allow",
        "Allowed sites",
        "Agents open these without asking. Use https://*.example.com for every subdomain.",
        rules::strings_at(&policy, "allowList"),
        &ui.project_origin,
        locked,
        busy,
        "project-browser-origin-add",
        |s: &mut State| {
            let origin = s.browser_ui.project_origin.text.trim().to_owned();
            if origin.is_empty() { return };
            s.browser_ui.project_origin = TextEdit::new("");
            s.browser_edit_project(json!({"op":"add_origin","origin":origin}));
        },
        |s: &mut State, origin| s.browser_edit_project(json!({"op":"remove_origin","origin":origin})),
    ));
    out.push(preapproval_editor(s, t, layer, "browser-project-pre", "Pre-approved actions", "Agents skip the question for these when they browse logged out in this project. The shared agent profile uses the list in Preferences.", true, rules::preapprovals(&policy), &ui.project_pre_origin, ui.project_action, locked, busy));
    out
}

pub(crate) fn clear_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let policy = s.browser_ui.app.ready().cloned().unwrap_or(Value::Null);
    let impact = policy.get("clearImpact").cloned().unwrap_or(Value::Null);
    let sessions = impact.get("sessions").and_then(Value::as_u64).unwrap_or(0);
    let projects = impact.get("projects").and_then(Value::as_u64).unwrap_or(0);
    ui::overlay::ConfirmDialog::new(CLEAR_CONFIRM, "Clear agent profile", rules::clear_message(sessions, projects))
        .variant(ConfirmVariant::Danger)
        .confirm_label("Clear profile")
        .cancel_label("Cancel")
        .loading(s.browser_ui.clearing)
        .open(s.overlays.is_open(CLEAR_CONFIRM))
        .on_confirm(|s: &mut State| s.browser_confirm_clear())
        .on_cancel(|s: &mut State| s.close(CLEAR_CONFIRM))
        .build(t, layer);
}

/// An app allow-list add.
pub(crate) fn add_app_origin(s: &mut State) {
    let origin = s.browser_ui.app_origin.text.trim().to_owned();
    if origin.is_empty() { return };
    s.browser_ui.app_origin = TextEdit::new("");
    s.browser_edit_app(json!({"op":"add_origin","origin":origin}));
}
