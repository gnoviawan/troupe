//! The Computer Use settings pages (`ComuPolicySettings.tsx`): `ComuAppPolicy` on Settings →
//! Computer Use with the host's OS permissions (`useComuPermissions`), and `ComuProjectPolicy` on
//! the project settings window. Edits save as they are made, through [`crate::settings_policy`].

use client::http::{HttpError, HttpRequest, Method};
use model::settings::comu::{
    AppPolicy, Permissions, ProjectPolicy, permissions_description, permissions_label,
};
use model::settings::policy::{Failure, Resource, Settled};
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::settings::{card, described, notice};
use ui::type_::mono;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host::Fetch;
use crate::settings_policy::{Kind, Which, failure_of};
use crate::settings_policy_view::{self as pv, Editor, Entry, SWITCH};

pub const PAGE: &str = "comu";
pub const APP_ALLOW: &str = "comu-app-allowed-apps";
pub const PROJECT_ALLOW: &str = "comu-project-allowed-apps";
const APP_DRAFT: &str = "comu-app-allowed-app";
const PROJECT_DRAFT: &str = "comu-project-allowed-app";
const LOADING: &str = "Loading Computer Use rules…";
const PLACEHOLDER: &str = "com.apple.Simulator or Calculator";

/// `useComuPermissions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PermissionsUi {
    pub status: Option<Permissions>,
    pub error: Option<Failure>,
    /// Requests out; `loading` while any is.
    pub out: u32,
    /// Whether the check ran since the page opened (it runs once the policy is ready).
    pub checked: bool,
}

/// The tag of a permissions read or request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionsFetch {
    Check,
    Request(&'static str),
}

impl State {
    pub(crate) fn comu_page_opened(&mut self) {
        self.comu_perms.checked = false;
        self.policy_open(Kind::Comu, Which::App);
    }

    pub(crate) fn comu_project_opened(&mut self) {
        self.policy_open(Kind::Comu, Which::Project);
    }

    pub(crate) fn comu_settled(&mut self, which: Which, settled: &Settled) {
        let added = settled.op.get("op").and_then(Value::as_str) == Some("add_app");
        let key = if which == Which::App {
            APP_DRAFT
        } else {
            PROJECT_DRAFT
        };
        // A draft typed while the add was out stays.
        let sent = settled.op.get("app").and_then(Value::as_str);
        if settled.failure.is_none() && added && sent == Some(self.policies.draft(key).trim()) {
            self.policies.clear_draft(key);
        }
    }

    /// `useComuPermissions(state.status === 'ready')`: the first ready policy checks once.
    pub(crate) fn comu_policy_ready(&mut self) {
        if !self.comu_perms.checked
            && self
                .policies
                .scope(Kind::Comu, Which::App)
                .policy()
                .is_some()
        {
            self.comu_perms.checked = true;
            self.comu_recheck();
        }
    }

    fn comu_permissions_send(&mut self, request: HttpRequest, tag: PermissionsFetch) {
        self.comu_perms.out += 1;
        #[cfg(test)]
        self.policies
            .sent
            .push((request.path.clone(), request.body.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, Fetch::ComuPermissions(tag));
        }
    }

    pub(crate) fn comu_recheck(&mut self) {
        self.comu_permissions_send(
            HttpRequest::get("/host/comu/permissions"),
            PermissionsFetch::Check,
        );
    }

    pub(crate) fn comu_request_permission(&mut self, kind: &'static str) {
        let request = HttpRequest {
            method: Method::Post,
            path: "/host/comu/permissions/request".into(),
            body: Some(json!({ "kind": kind })),
            command_id: None,
        };
        self.comu_permissions_send(request, PermissionsFetch::Request(kind));
    }

    pub(crate) fn comu_permissions_fetched(
        &mut self,
        tag: PermissionsFetch,
        result: Result<Value, HttpError>,
    ) {
        self.comu_perms.out = self.comu_perms.out.saturating_sub(1);
        match result.map_err(failure_of).and_then(|v| {
            serde_json::from_value::<Permissions>(v).map_err(|_| {
                Failure::new(
                    "BAD_REPLY",
                    "The host sent a permissions status this version can't read.",
                )
            })
        }) {
            Ok(status) => {
                self.comu_perms.status = Some(status);
                self.comu_perms.error = None;
            }
            Err(failure) => {
                let what = match tag {
                    PermissionsFetch::Check => "comu permissions check".to_owned(),
                    PermissionsFetch::Request(kind) => format!("comu permission request ({kind})"),
                };
                log::warn!(
                    "[use-comu-policy] {what} failed: code={} reason={}",
                    failure.code,
                    model::settings::comu::reason(&failure)
                );
                self.comu_perms.error = Some(failure);
            }
        }
    }
}

fn ready<P: serde::de::DeserializeOwned>(s: &State, t: &Tokens, which: Which) -> Result<P, El> {
    match &s.policies.scope(Kind::Comu, which).resource {
        Resource::Loading => Err(pv::loading(t, LOADING)),
        Resource::Error(f) => Err(pv::failure(
            t,
            "comu-error",
            &model::settings::comu::describe(f),
        )),
        Resource::Ready(policy) => serde_json::from_value(policy.clone()).map_err(|_| {
            pv::failure(
                t,
                "comu-error",
                "Troupe could not read the Computer Use rules this host sent.",
            )
        }),
    }
}

fn add_app(s: &State) -> Option<Value> {
    let app = s.policies.draft(APP_DRAFT).trim();
    (!app.is_empty()).then(|| json!({ "op": "add_app", "app": app }))
}

fn add_project(s: &State) -> Option<Value> {
    let app = s.policies.draft(PROJECT_DRAFT).trim();
    (!app.is_empty()).then(|| json!({ "op": "add_app", "app": app }))
}

/// The form's submit: `if (!trimmed || disabled || busy) return`.
fn submit(s: &mut State, which: Which, slot: &'static str, build: fn(&State) -> Option<Value>) {
    if s.policies.scope(Kind::Comu, which).busy(slot) {
        return;
    }
    if let Some(op) = build(s) {
        s.policy_edit(Kind::Comu, which, slot, op);
    }
}

#[allow(clippy::too_many_arguments)]
fn allowed_apps(
    s: &State,
    t: &'static Tokens,
    which: Which,
    slot: &'static str,
    draft: &'static str,
    label: &str,
    description: &str,
    apps: &[String],
    disabled: bool,
    phone: bool,
) -> El {
    let c = &t.colors;
    let entries = apps
        .iter()
        .map(|app| Entry {
            key: app.clone(),
            words: text(app.clone())
                .font(if phone {
                    mono(15.0, 400.0, 20.0)
                } else {
                    mono(12.0, 400.0, 16.0)
                })
                .color(c.foreground)
                .single_line()
                .truncate(),
            remove_label: format!("Remove {app}"),
            remove: json!({ "op": "remove_app", "app": app }),
        })
        .collect();
    let (build, on_submit): (fn(&State) -> Option<Value>, fn(&mut State)) = match which {
        Which::App => (add_app, |s| submit(s, Which::App, APP_ALLOW, add_app)),
        Which::Project => (add_project, |s| {
            submit(s, Which::Project, PROJECT_ALLOW, add_project)
        }),
    };
    // The comu field also locks while its edit is out.
    let busy = s.policies.scope(Kind::Comu, which).busy(slot);
    let field = pv::draft(
        s,
        t,
        draft,
        format!("{label} entry"),
        PLACEHOLDER,
        disabled || busy,
        phone,
        on_submit,
    );
    pv::editor(
        s,
        t,
        Editor {
            kind: Kind::Comu,
            which,
            slot,
            label,
            description,
            entries,
            form: vec![field],
            add: Some(build),
            disabled,
            phone,
        },
    )
}

/// `ComuAppPolicy`.
pub fn app_page(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let policy: AppPolicy = match ready(s, t, Which::App) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let scope = s.policies.scope(Kind::Comu, Which::App);
    let locked = policy.read_only;
    let (k, w) = (Kind::Comu, Which::App);
    let mut out = Vec::new();
    if locked {
        out.push(pv::read_only_notice(t));
    }
    if let Some(error) = scope.error(SWITCH) {
        out.push(pv::failure(t, "comu-switch-error", error));
    }
    out.push(described(t, "comu-general", "General", "", vec![], vec![card(t, "comu-general-card", vec![
        pv::switch(t, k, w, "settings-comu-enabled", "Enable Computer Use (Troupe Comu)", "Let agents inspect and operate native desktop apps on this machine using the comu_* tools. Troupe itself is always off-limits.", policy.enabled, locked, |enabled| json!({ "op": "set_enabled", "enabled": enabled })),
        pv::switch(t, k, w, "settings-comu-cursor", "Show virtual agent cursor", "Draw a click-through agent cursor badge over target windows while an agent clicks, drags, or types.", policy.cursor_enabled, locked || !policy.enabled, |enabled| json!({ "op": "set_cursor_enabled", "enabled": enabled })),
        pv::switch(t, k, w, "settings-comu-screen-indicator", "Show screen-edge indicator", "Glow around every screen edge, with a label naming the agent, while an agent uses this computer.", policy.screen_indicator_enabled, locked || !policy.enabled, |enabled| json!({ "op": "set_screen_indicator_enabled", "enabled": enabled })),
    ])]));
    let perms = &s.comu_perms;
    let loading = perms.out > 0;
    if perms.status.is_some() || perms.error.is_some() || loading {
        let status = perms.status.as_ref();
        let size = if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Xs
        };
        let button = |label: &str, key: &str, variant: ButtonVariant, glyph: &str| {
            Button::new(label.to_owned())
                .variant(variant)
                .size(size)
                .icon(theme::icons::named(glyph).expect("bundled icon"))
                .disabled(loading)
                .build(t)
                .key(key.to_owned())
        };
        let mut actions = row()
            .key("permission-actions")
            .w_full()
            .min_w(0.0)
            .shrink()
            .gap(8.0)
            .flex_wrap()
            .items_center();
        if let Some(p) = status.filter(|p| p.platform == "macos") {
            if !p.accessibility_granted {
                let b = button(
                    "Grant Accessibility",
                    "grant-accessibility",
                    ButtonVariant::Secondary,
                    "ShieldCheck",
                );
                actions = actions.child(if loading {
                    b
                } else {
                    b.on_press(|s: &mut State| s.comu_request_permission("accessibility"))
                });
            }
            if !p.screen_recording_granted {
                let b = button(
                    "Grant Screen Recording",
                    "grant-screen-recording",
                    ButtonVariant::Secondary,
                    "ShieldCheck",
                );
                actions = actions.child(if loading {
                    b
                } else {
                    b.on_press(|s: &mut State| s.comu_request_permission("screen_recording"))
                });
            }
        }
        let recheck = button(
            "Recheck",
            "comu-recheck",
            ButtonVariant::Outline,
            "RefreshCw",
        );
        actions = actions.child(if loading {
            recheck
        } else {
            recheck.on_press(|s: &mut State| s.comu_recheck())
        });
        let description = permissions_description(status, perms.error.as_ref());
        let mut content = vec![card(
            t,
            "comu-permissions-card",
            vec![ui::settings::setting(
                t,
                "comu-permissions-row",
                permissions_label(status),
                &description,
                Some(actions),
            )],
        )];
        if let Some(f) = &perms.error {
            content.push(pv::failure(
                t,
                "comu-permissions-error",
                &model::settings::comu::describe(f),
            ));
        }
        out.push(described(
            t,
            "settings-comu-permissions",
            "System permissions",
            "Operating native apps requires OS-level accessibility and screen capture access on this host.",
            vec![],
            content,
        ));
    }
    out.push(described(t, "comu-ask", "Ask first", "", vec![], vec![card(t, "comu-ask-card", vec![
        pv::switch(t, k, w, "settings-comu-ask-apps", "Ask before operating an app", "On: an agent asks in chat before driving an app that isn't on an allow-list.", policy.ask_before_driving_apps, locked, |enabled| json!({ "op": "set_ask_before_driving_apps", "enabled": enabled })),
        pv::switch(t, k, w, "settings-comu-ask-foreground", "Ask before foreground or full-desktop actions", "On: an agent asks before raising windows to the front, capturing the whole desktop, or moving the real OS cursor.", policy.ask_before_foreground_desktop, locked, |enabled| json!({ "op": "set_ask_before_foreground_desktop", "enabled": enabled })),
        pv::switch(t, k, w, "settings-comu-ask-clipboard", "Ask before reading clipboard text", "On: an agent asks each time it requests plain text from your system clipboard.", policy.ask_before_clipboard_read, locked, |enabled| json!({ "op": "set_ask_before_clipboard_read", "enabled": enabled })),
    ])]));
    out.push(allowed_apps(
        s,
        t,
        Which::App,
        APP_ALLOW,
        APP_DRAFT,
        "Allowed apps in every project",
        "Agents operate these apps without asking across all projects. Troupe itself can never be added.",
        &policy.allowed_apps,
        locked,
        phone,
    ));
    out
}

/// The project window's Computer Use page.
pub fn project_page(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let Some(project) = s.settings_project().map(|p| p.id.as_str()) else {
        return vec![notice(
            t,
            "comu-no-project",
            "Open a project to set its Computer Use rules.",
        )];
    };
    if !s.policies.holds(Some(project)) {
        return vec![pv::loading(t, LOADING)];
    }
    let policy: ProjectPolicy = match ready(s, t, Which::Project) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let mut out = Vec::new();
    if policy.read_only {
        out.push(pv::read_only_notice(t));
    }
    out.push(allowed_apps(
        s,
        t,
        Which::Project,
        PROJECT_ALLOW,
        PROJECT_DRAFT,
        "Allowed apps in this project",
        "Agents operate these apps in this project without asking each chat. Enter a bundle identifier (macOS), AUMID (Windows), or app name.",
        &policy.allowed_apps,
        policy.read_only,
        phone,
    ));
    out
}
