//! The Browser settings pages (`BrowserPolicySettings.tsx`): `BrowserAppPolicy` on Settings →
//! Browser, and `BrowserProjectPolicy` on the project settings window's Browser page. Edits save
//! as they are made, through [`crate::settings_policy`].

use model::browser::{
    APP_PREAPPROVABLE_ACTIONS, AppBrowserPolicy, BrowserActionClass, PROJECT_PREAPPROVABLE_ACTIONS,
    ProjectBrowserPolicy,
};
use model::settings::browser::clear_message;
use model::settings::policy::{Resource, Settled};
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::ConfirmVariant;
use ui::settings::{card, described, notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_policy::{Kind, Which};
use crate::settings_policy_view::{self as pv, Editor, Entry, SWITCH};

pub const PAGE: &str = "browser";
pub const CLEAR_CONFIRM: &str = "browser-clear-profile";

/// The slots (and group keys) of the editors.
pub const APP_PRE: &str = "browser-app-preapprovals";
pub const PROJECT_ALLOW: &str = "browser-project-allow-list";
pub const PROJECT_PRE: &str = "browser-project-preapprovals";
const CLEAR: &str = "clear";

/// The drafts and selects of the editors.
const APP_PRE_ORIGIN: &str = "browser-app-pre-origin";
const PROJECT_ALLOW_ORIGIN: &str = "browser-project-allow-origin";
const PROJECT_PRE_ORIGIN: &str = "browser-project-pre-origin";
const APP_PRE_ACTION: &str = "browser-app-pre-action";
const PROJECT_PRE_ACTION: &str = "browser-project-pre-action";

const LOADING: &str = "Loading browser rules…";

fn draft_of(slot: &str) -> Option<&'static str> {
    match slot {
        APP_PRE => Some(APP_PRE_ORIGIN),
        PROJECT_ALLOW => Some(PROJECT_ALLOW_ORIGIN),
        PROJECT_PRE => Some(PROJECT_PRE_ORIGIN),
        _ => None,
    }
}

impl State {
    pub(crate) fn browser_page_opened(&mut self) {
        self.policy_open(Kind::Browser, Which::App);
    }

    pub(crate) fn browser_project_opened(&mut self) {
        self.policy_open(Kind::Browser, Which::Project);
    }

    pub(crate) fn browser_settled(&mut self, _which: Which, settled: &Settled) {
        if settled.slot == CLEAR {
            self.close(CLEAR_CONFIRM);
            return;
        }
        let added = settled
            .op
            .get("op")
            .and_then(Value::as_str)
            .is_some_and(|op| op.starts_with("add_"));
        let sent = settled.op.get("origin").and_then(Value::as_str);
        if settled.failure.is_none()
            && added
            && let Some(key) = draft_of(settled.slot)
            // A draft typed while the add was out stays.
            && sent == Some(self.policies.draft(key).trim())
        {
            self.policies.clear_draft(key);
        }
    }

    pub(crate) fn browser_confirm_clear(&mut self) {
        self.policy_edit(
            Kind::Browser,
            Which::App,
            CLEAR,
            json!({ "op": "clear_global_profile" }),
        );
    }
}

fn trimmed(s: &State, key: &str) -> Option<String> {
    let t = s.policies.draft(key).trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn picked(s: &State, key: &str, actions: &[BrowserActionClass]) -> BrowserActionClass {
    actions
        .get(s.policies.pick(key))
        .copied()
        .unwrap_or(actions[0])
}

fn add_app_pre(s: &State) -> Option<Value> {
    let origin = trimmed(s, APP_PRE_ORIGIN)?;
    let action = picked(s, APP_PRE_ACTION, &APP_PREAPPROVABLE_ACTIONS);
    Some(json!({ "op": "add_preapproval", "action": action.as_str(), "origin": origin }))
}

fn add_project_pre(s: &State) -> Option<Value> {
    let origin = trimmed(s, PROJECT_PRE_ORIGIN)?;
    let action = picked(s, PROJECT_PRE_ACTION, &PROJECT_PREAPPROVABLE_ACTIONS);
    Some(json!({ "op": "add_preapproval", "action": action.as_str(), "origin": origin }))
}

fn add_project_origin(s: &State) -> Option<Value> {
    Some(json!({ "op": "add_origin", "origin": trimmed(s, PROJECT_ALLOW_ORIGIN)? }))
}

fn submit_app_pre(s: &mut State) {
    if let Some(op) = add_app_pre(s) {
        s.policy_edit(Kind::Browser, Which::App, APP_PRE, op);
    }
}

fn submit_project_pre(s: &mut State) {
    if let Some(op) = add_project_pre(s) {
        s.policy_edit(Kind::Browser, Which::Project, PROJECT_PRE, op);
    }
}

fn submit_project_origin(s: &mut State) {
    if let Some(op) = add_project_origin(s) {
        s.policy_edit(Kind::Browser, Which::Project, PROJECT_ALLOW, op);
    }
}

/// The ready policy, or the loading line / failure to show instead.
fn ready<P: serde::de::DeserializeOwned>(s: &State, t: &Tokens, which: Which) -> Result<P, El> {
    match &s.policies.scope(Kind::Browser, which).resource {
        Resource::Loading => Err(pv::loading(t, LOADING)),
        Resource::Error(f) => Err(pv::failure(
            t,
            "browser-error",
            &crate::settings_policy::describe(Kind::Browser, f),
        )),
        Resource::Ready(policy) => serde_json::from_value(policy.clone()).map_err(|_| {
            pv::failure(
                t,
                "browser-error",
                "Troupe could not read the browser rules this host sent.",
            )
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn preapprovals(
    s: &State,
    t: &'static Tokens,
    layer: &mut Vec<El>,
    which: Which,
    slot: &'static str,
    label: &str,
    description: &str,
    entries: &[model::browser::BrowserPreapproval],
    actions: &'static [BrowserActionClass],
    action_key: &'static str,
    origin_key: &'static str,
    add: fn(&State) -> Option<Value>,
    submit: fn(&mut State),
    disabled: bool,
    phone: bool,
) -> El {
    let c = &t.colors;
    let entries = entries
        .iter()
        .map(|p| {
            let words = row()
                .key("words")
                .min_w(0.0)
                .gap(4.0)
                .flex_wrap()
                .child(text(p.action.label()).font(sans(12.0, 400.0, 16.0)).color(c.foreground))
                .child(text("on").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground))
                .child(text(p.origin.clone()).font(mono(12.0, 400.0, 16.0)).color(c.foreground).wrap());
            Entry {
                key: format!("{}|{}", p.action.as_str(), p.origin),
                words,
                remove_label: format!("Remove {} on {}", p.action.label(), p.origin),
                remove: json!({ "op": "remove_preapproval", "action": p.action.as_str(), "origin": p.origin }),
            }
        })
        .collect();
    let labels: Vec<&str> = actions.iter().map(|a| a.label()).collect();
    let select = crate::settings_pages::select_raw(
        s,
        t,
        layer,
        action_key,
        "Action to pre-approve",
        &labels,
        Some(s.policies.pick(action_key)),
        move |s, i| {
            s.policies.set_pick(action_key, i);
        },
    );
    let select = if phone {
        select.w_full()
    } else {
        select.w(240.0)
    };
    let field = pv::draft(
        s,
        t,
        origin_key,
        label.to_owned(),
        "https://example.com",
        disabled,
        phone,
        submit,
    );
    pv::editor(
        s,
        t,
        Editor {
            kind: Kind::Browser,
            which,
            slot,
            label,
            description,
            entries,
            form: vec![select, field],
            add: Some(add),
            disabled,
            phone,
        },
    )
}

/// `BrowserAppPolicy`.
pub fn app_page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let policy: AppBrowserPolicy = match ready(s, t, Which::App) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let scope = s.policies.scope(Kind::Browser, Which::App);
    let locked = policy.read_only;
    let mut out = Vec::new();
    if locked {
        out.push(pv::read_only_notice(t));
    }
    if let Some(error) = scope.error(SWITCH).or_else(|| scope.error(CLEAR)) {
        out.push(pv::failure(t, "browser-switch-error", error));
    }
    let (k, w) = (Kind::Browser, Which::App);
    out.push(described(t, "browser-ask", "Ask first", "", vec![], vec![card(t, "browser-ask-card", vec![
        pv::switch(t, k, w, "browser-site-prompt", "Ask before opening new sites", "On: an agent asks you before it opens a site for the first time. Off: agents open public sites and devices on your local network without asking. Sign-ins, payments, uploads and downloads follow their own rules.", policy.ask_before_opening_sites, locked, |enabled| json!({ "op": "set_ask_before_opening_sites", "enabled": enabled })),
        pv::switch(t, k, w, "browser-password-prompt", "Ask before an agent submits a password", "On: an agent asks you before it signs in to a site.", policy.ask_before_password_submit, locked, |enabled| json!({ "op": "set_ask_before_password_submit", "enabled": enabled })),
    ])]));
    out.push(preapprovals(
        s,
        t,
        layer,
        Which::App,
        APP_PRE,
        "Pre-approved actions in every project",
        "Agents skip the question for these on the shared agent profile. Payment forms always ask.",
        &policy.preapprovals,
        &APP_PREAPPROVABLE_ACTIONS,
        APP_PRE_ACTION,
        APP_PRE_ORIGIN,
        add_app_pre,
        submit_app_pre,
        locked,
        phone,
    ));
    let clear = Button::new("Clear agent profile")
        .variant(ButtonVariant::Secondary)
        .size(if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Xs
        })
        .disabled(locked)
        .build(t)
        .key("clear-agent-profile")
        .color(t.colors.destructive);
    let clear = if locked {
        clear
    } else {
        clear.on_press(|s: &mut State| s.overlays.open(CLEAR_CONFIRM))
    };
    let mut logins = vec![card(
        t,
        "browser-logins-card",
        vec![
            pv::switch(
                t,
                k,
                w,
                "browser-shared-profile",
                "Shared agent profile",
                "On: one agent profile for every project keeps logins between chats. Off: agents always browse logged out.",
                policy.global_profile_enabled,
                locked,
                |enabled| json!({ "op": "set_global_profile", "enabled": enabled }),
            ),
            ui::settings::setting(
                t,
                "browser-clear",
                "Logins and site data",
                "Closes agent browser tabs that use the shared profile and deletes its logins and site data.",
                Some(clear),
            ),
        ],
    )];
    if policy.global_profile_enabled && !policy.effective_global_profile {
        logins.push(notice(t, "browser-no-profile", "This system cannot keep a shared agent profile, so agents browse logged out. It needs macOS 14 or later."));
    }
    out.push(described(t, "browser-logins", "Logins", "", vec![], logins));
    out
}

/// `ProjectBrowserSection`.
pub fn project_page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let Some(project) = s.settings_project().map(|p| p.id.as_str()) else {
        return vec![notice(
            t,
            "browser-no-project",
            "Open a project to set its browser rules.",
        )];
    };
    if !s.policies.holds(Some(project)) {
        return vec![pv::loading(t, LOADING)];
    }
    let policy: ProjectBrowserPolicy = match ready(s, t, Which::Project) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let scope = s.policies.scope(Kind::Browser, Which::Project);
    let locked = policy.read_only;
    let mut out = Vec::new();
    if locked {
        out.push(pv::read_only_notice(t));
    }
    let ephemeral = policy.profile_mode == "ephemeral";
    let mut signin = vec![card(
        t,
        "browser-signin-card",
        vec![pv::switch(
            t,
            Kind::Browser,
            Which::Project,
            "browser-project-ephemeral",
            "Browse logged out in this project",
            "Agent tabs start logged out and everything they save is deleted when the chat ends. Off: agents use the shared agent profile.",
            ephemeral,
            locked,
            |ephemeral| json!({ "op": "set_ephemeral", "ephemeral": ephemeral }),
        )],
    )];
    if policy.profile_mode == "global" && policy.effective_profile_mode == "ephemeral" {
        signin.push(notice(t, "browser-effective-ephemeral", "Agents browse logged out in this project for now: the shared agent profile is off or this system cannot keep one."));
    }
    if let Some(error) = scope.error(SWITCH) {
        signin.push(pv::failure(t, "browser-switch-error", error));
    }
    signin.push(
        text("Changes on this page save as you make them.")
            .key("footnote")
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground),
    );
    out.push(described(
        t,
        "browser-signin",
        "Sign-in",
        "",
        vec![],
        signin,
    ));
    let c = &t.colors;
    let allow = policy
        .allow_list
        .iter()
        .map(|origin| Entry {
            key: origin.clone(),
            words: text(origin.clone())
                .font(mono(12.0, 400.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate(),
            remove_label: format!("Remove {origin}"),
            remove: json!({ "op": "remove_origin", "origin": origin }),
        })
        .collect();
    let field = pv::draft(
        s,
        t,
        PROJECT_ALLOW_ORIGIN,
        "Allowed sites".into(),
        "https://example.com",
        locked,
        phone,
        submit_project_origin,
    );
    out.push(pv::editor(s, t, Editor {
        kind: Kind::Browser,
        which: Which::Project,
        slot: PROJECT_ALLOW,
        label: "Allowed sites",
        description: "Agents open these without asking. Use https://*.example.com for every subdomain.",
        entries: allow,
        form: vec![field],
        add: Some(add_project_origin),
        disabled: locked,
        phone,
    }));
    out.push(preapprovals(
        s,
        t,
        layer,
        Which::Project,
        PROJECT_PRE,
        "Pre-approved actions",
        "Agents skip the question for these when they browse logged out in this project. The shared agent profile uses the list in Preferences.",
        &policy.preapprovals,
        &PROJECT_PREAPPROVABLE_ACTIONS,
        PROJECT_PRE_ACTION,
        PROJECT_PRE_ORIGIN,
        add_project_pre,
        submit_project_pre,
        locked,
        phone,
    ));
    out
}

/// The Clear agent profile confirm.
pub(crate) fn clear_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let impact = s
        .policies
        .scope(Kind::Browser, Which::App)
        .policy()
        .and_then(|p| serde_json::from_value::<AppBrowserPolicy>(p.clone()).ok())
        .map(|p| p.clear_impact)
        .unwrap_or_default();
    let clearing = s.policies.scope(Kind::Browser, Which::App).busy(CLEAR);
    ui::overlay::ConfirmDialog::new(
        CLEAR_CONFIRM,
        "Clear agent profile",
        clear_message(impact.sessions, impact.projects),
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Clear profile")
    .cancel_label("Cancel")
    .loading(clearing)
    .open(s.overlays.is_open(CLEAR_CONFIRM))
    .on_confirm(|s: &mut State| s.browser_confirm_clear())
    .on_cancel(|s: &mut State| s.close(CLEAR_CONFIRM))
    .build(t, layer);
}
