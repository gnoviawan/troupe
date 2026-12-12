//! Settings → Troupe Connect view (`TroupeConnectSettings.tsx`, `#2386`).

use model::connect::{
    DEFAULT_MAX_HOSTS, PRO_MAX_HOSTS, human_fleet_status, plan_summary_label,
    this_computer_status_label,
};
use rune::{El, TextEdit, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use ui::settings::{Tone, card, described, switch_row, switch_row_with, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_troupe_connect::{
    ADVANCED_DISCLOSURE, FULL_CONTROL_DESCRIPTION, FULL_CONTROL_HOST_ONLY, FULL_CONTROL_KEY, FULL_CONTROL_LABEL,
    VIEW_ONLY_NOTICE_BODY, VIEW_ONLY_NOTICE_TITLE,
};

fn field(t: &'static Tokens, edit: &TextEdit, label: &str, phone: bool, width: Option<f32>) -> El {
    let f = ui::panel_field(t, edit, label, phone).h(if phone { 40.0 } else { 32.0 });
    match width {
        Some(w) => f.w(w),
        None => f.grow(1.0).min_w(0.0),
    }
}

fn dot(color: rune::Color) -> El {
    el().w(6.0).h(6.0).radius(3.0).fill(color).a11y_hidden()
}

/// The "Waiting for approval" rows (`pendingRequests`): each headless request with its
/// 6-digit code field and Approve. Settings and the token screen's lobby share them.
pub(crate) fn pending_request_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let c = &t.colors;
    s.troupe_connect
        .model
        .pending_requests
        .iter()
        .map(|req| {
            let req_id = req.request_id.clone();
            let edit = s
                .troupe_connect
                .approval_codes
                .get(&req.request_id)
                .unwrap_or(&s.composer.empty.edit);
            let code_ok = edit.text.trim().len() == 6;
            let input = field(
                t,
                edit,
                &format!("Verification code for {}", req.display_name),
                phone,
                Some(120.0),
            )
            .key(format!("approve-code-{}", req.request_id))
            .on_edit({
                let req_id = req_id.clone();
                move |s: &mut State| {
                    s.troupe_connect
                        .approval_codes
                        .entry(req_id.clone())
                        .or_insert_with(|| TextEdit::new(""))
                }
            });
            let approving = s.troupe_connect.approving_requests.contains(&req_id);
            let approve_btn = Button::new("Approve")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(!code_ok || approving)
                .build(t)
                .key(format!("approve-btn-{}", req.request_id))
                .on_press(move |s: &mut State| {
                    s.troupe_connect_approve_pending(&req_id);
                });
            row()
                .key(format!("pending-{}", req.request_id))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .justify_between()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(req.display_name.clone())
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground),
                        )
                        .child(
                            text(req.host_id.clone())
                                .font(mono(12.0, 400.0, 16.0))
                                .color(c.muted_foreground),
                        ),
                )
                .child(row().gap(8.0).items_center().child(input).child(approve_btn))
        })
        .collect()
}

pub fn page(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let max_hosts = m
        .entitlement
        .as_ref()
        .map(|e| e.max_hosts)
        .or_else(|| m.meta.as_ref().map(|meta| meta.default_max_hosts))
        .unwrap_or(DEFAULT_MAX_HOSTS);
    let active_count = m
        .entitlement
        .as_ref()
        .map_or(m.fleet_hosts.len() as u32, |e| e.active_hosts);
    let plan_name = m
        .entitlement
        .as_ref()
        .map_or("free", |e| e.plan.as_str());
    let plan_summary = plan_summary_label(plan_name, active_count, max_hosts);

    let mut out = Vec::new();

    // 1. Account group
    let account_card = match &m.session {
        None => {
            let sign_in = Button::new("Sign in with GitHub")
                .size(ButtonSize::Sm)
                .disabled(m.loading)
                .build(t)
                .key("troupe-connect-signin")
                .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth());
            let top = row()
                .key("signin-row")
                .w_full()
                .px(16.0)
                .py(14.0)
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .justify_between()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text("Sign in to Troupe Connect")
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground),
                        )
                        .child(
                            text(format!(
                                "Free includes up to {max_hosts} connected computers. Phones and browsers do not count toward the limit."
                            ))
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap(),
                        ),
                )
                .child(sign_in);
            card(t, "troupe-connect-account", vec![top])
        }
        Some(session) => {
            let login = session
                .user
                .as_ref()
                .map_or("github", |u| u.github_login.as_str());
            let refresh_btn = Button::new("Refresh")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(m.loading)
                .build(t)
                .key("troupe-connect-refresh")
                .on_press(|s: &mut State| s.troupe_connect_refresh());
            let sign_out_btn = Button::new("Sign out")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(m.loading)
                .build(t)
                .key("troupe-connect-signout")
                .on_press(|s: &mut State| s.troupe_connect_sign_out());
            let body = row()
                .key("signed-in-row")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .justify_between()
                .child(
                    col()
                        .gap(2.0)
                        .min_w(0.0)
                        .child(
                            row()
                                .gap(6.0)
                                .items_center()
                                .child(dot(c.success))
                                .child(
                                    text(format!("@{login}"))
                                        .font(sans(14.0, 500.0, 20.0))
                                        .color(c.foreground),
                                ),
                        )
                        .child(
                            text(plan_summary.clone())
                                .font(sans(12.0, 400.0, 16.0))
                                .color(c.muted_foreground),
                        ),
                )
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(refresh_btn)
                        .child(sign_out_btn),
                );
            card(t, "troupe-connect-account", vec![body])
        }
    };

    let mut account_children = vec![account_card];
    if let Some(quota) = &m.quota_exceeded {
        let pro_cap = m
            .meta
            .as_ref()
            .map_or(PRO_MAX_HOSTS, |meta| meta.pro_max_hosts);
        account_children.push(toned_notice(
            t,
            "troupe-connect-quota-warning",
            Tone::Warning,
            &format!(
                "Computer limit reached ({} of {}). {} Disconnect an unused computer below, or upgrade your account to Pro for up to {pro_cap} computers.",
                quota.active_hosts, quota.max_hosts, quota.message
            ),
        ));
    } else if let Some(err) = &m.error {
        account_children.push(toned_notice(
            t,
            "troupe-connect-error",
            Tone::Danger,
            err,
        ));
    }
    let account_meta = m
        .session
        .is_some()
        .then(|| {
            text(plan_summary)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
        })
        .into_iter()
        .collect();
    out.push(described(
        t,
        "troupe-connect-account-group",
        "Account",
        "Sign in once with GitHub to reach your computers and repositories from any browser or phone.",
        account_meta,
        account_children,
    ));

    // 2. Pending 6-digit headless requests
    if m.session.is_some() && !m.pending_requests.is_empty() {
        let rows = pending_request_rows(s, t, phone);
        out.push(described(
            t,
            "troupe-connect-pending-group",
            "Waiting for approval",
            "Enter the 6-digit verification code shown on your server terminal.",
            vec![],
            vec![card(t, "troupe-connect-pending-card", rows)],
        ));
    }

    // 3. This computer
    if let Some(host_status) = &m.host_status {
        let is_linked = host_status.linked;
        let dot_color = if is_linked && host_status.relay_connected {
            c.success
        } else if is_linked {
            c.warning
        } else {
            c.muted_foreground
        };
        let status_text =
            this_computer_status_label(is_linked, host_status.relay_connected, host_status.e2ee_only);
        let subtitle = match &host_status.github_login {
            Some(login) => format!("{} · @{login}", host_status.display_name),
            None => host_status.display_name.clone(),
        };
        let status_row = row()
            .key("this-computer-status")
            .w_full()
            .px(16.0)
            .py(12.0)
            .items_center()
            .justify_between()
            .child(
                col()
                    .gap(2.0)
                    .child(
                        row()
                            .gap(6.0)
                            .items_center()
                            .child(dot(dot_color))
                            .child(
                                text(status_text)
                                    .font(sans(14.0, 400.0, 20.0))
                                    .color(c.foreground),
                            ),
                    )
                    .child(
                        text(subtitle)
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            );
        let link_desc = if m.session.is_some() {
            "Make this computer available whenever Troupe is running."
        } else {
            "Sign in with GitHub above before linking this computer."
        };
        let disabled = m.linking_host || (m.session.is_none() && !is_linked);
        let link_switch = switch_row(
            t,
            "troupe-connect-link-switch",
            "Include this computer in Troupe Connect",
            link_desc,
            is_linked,
            move |e| {
                let e = e.disabled(disabled);
                e.on_press(move |s: &mut State| {
                    if is_linked {
                        s.troupe_connect_unlink();
                    } else {
                        s.troupe_connect_link();
                    }
                })
            },
        );
        let mut computer_rows = vec![status_row, link_switch];
        if is_linked {
            // Host-wide "Allow full control" beside the notice that asks for it (#2840).
            let policy = s.device_trust_policy();
            let unrestricted = policy == model::device_trust::RemotePolicy::Unrestricted;
            let writes = s.troupe_connect.notice_host_writes;
            let admin = s.remote_policy_message();
            // Only this desktop (or a Rune web tab with its host-local credential) may change it.
            let changeable = s.full_control_changeable();
            let description = if !admin.is_empty() {
                admin
            } else if !changeable {
                FULL_CONTROL_HOST_ONLY
            } else {
                FULL_CONTROL_DESCRIPTION
            };
            let checked = unrestricted && writes == Some(true);
            let disabled =
                !changeable || !unrestricted || writes.is_none() || s.troupe_connect.full_control_saving;
            computer_rows.push(switch_row_with(
                t,
                FULL_CONTROL_KEY,
                FULL_CONTROL_LABEL,
                description,
                checked,
                disabled,
                move |e| e.on_press(move |s: &mut State| s.troupe_connect_set_full_control(!checked)),
            ));
        }
        let mut this_computer = vec![card(t, "troupe-connect-this-computer", computer_rows)];
        if let Some(error) = &s.troupe_connect.full_control_error {
            this_computer.push(toned_notice(t, "troupe-connect-full-control-error", Tone::Danger, error));
        }
        if s.troupe_connect_view_only_notice() {
            this_computer.push(toned_notice(
                t,
                "troupe-connect-view-only-notice",
                Tone::Warning,
                &format!("{VIEW_ONLY_NOTICE_TITLE}. {VIEW_ONLY_NOTICE_BODY}"),
            ));
        }
        out.push(described(
            t,
            "troupe-connect-this-computer-group",
            "This computer",
            "Link this Troupe host so your other devices can open its chats and download GitHub projects automatically.",
            vec![],
            this_computer,
        ));
    }

    // 4. Your computers (Fleet)
    if let Some(session) = &m.session {
        let fleet_card = if m.fleet_hosts.is_empty() {
            let login = session
                .user
                .as_ref()
                .map_or("you", |u| u.github_login.as_str());
            card(
                t,
                "troupe-connect-fleet",
                vec![
                    col()
                        .key("fleet-empty")
                        .w_full()
                        .px(16.0)
                        .py(20.0)
                        .child(
                            text(format!(
                                "No computers linked yet. Turn on \"Include this computer in Troupe Connect\" above, or run `troupe-server connect request --for {login}` on a remote server."
                            ))
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap(),
                        ),
                ],
            )
        } else {
            let is_http = crate::remote_hosts::page_protocol().as_deref() == Some("http:");
            let this_id = m.host_status.as_ref().map(|h| h.host_id.as_str());
            let active_remote_id = s.remote_host.as_ref().map(|h| h.id.as_str());
            let rows: Vec<El> = m
                .fleet_hosts
                .iter()
                .map(|host| {
                    let is_here = active_remote_id == Some(host.host_id.as_str())
                        || (active_remote_id.is_none() && this_id == Some(host.host_id.as_str()));
                    let status_word = human_fleet_status(host, is_http);
                    let monitor = theme::icons::named("Monitor").expect("bundled icon");
                    let mut title_row = row().gap(8.0).items_center().child(
                        text(host.display_name.clone())
                            .font(sans(14.0, 500.0, 20.0))
                            .color(c.foreground),
                    );
                    if is_here {
                        title_row = title_row.child(
                            row()
                                .px(6.0)
                                .py(2.0)
                                .radius(4.0)
                                .fill(c.muted)
                                .child(
                                    text("This window")
                                        .font(sans(12.0, 400.0, 16.0))
                                        .color(c.secondary_foreground),
                                ),
                        );
                    }
                    let subtitle = if host.repos.is_empty() {
                        status_word.to_owned()
                    } else {
                        let noun = if host.repos.len() == 1 {
                            "project"
                        } else {
                            "projects"
                        };
                        format!("{status_word} · {} {noun}", host.repos.len())
                    };
                    let host_id = host.host_id.clone();
                    let mut actions = row().gap(6.0).items_center();
                    if !is_here {
                        let open_id = host_id.clone();
                        actions = actions.child(
                            Button::new("Open")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Xs)
                                .disabled(!host.online)
                                .build(t)
                                .key(format!("fleet-open-{host_id}"))
                                .on_press(move |s: &mut State| {
                                    s.troupe_connect_switch_to_host(&open_id);
                                }),
                        );
                    }
                    let removing = s.troupe_connect.removing_hosts.contains(&host_id);
                    let remove_id = host_id.clone();
                    actions = actions.child(
                        Button::new("Disconnect")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .disabled(removing)
                            .build(t)
                            .key(format!("fleet-disconnect-{host_id}"))
                            .on_press(move |s: &mut State| {
                                s.troupe_connect_remove_fleet_host(&remove_id);
                            }),
                    );
                    row()
                        .key(format!("fleet-{}", host.host_id))
                        .w_full()
                        .px(16.0)
                        .py(12.0)
                        .gap(12.0)
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .child(
                            row()
                                .gap(10.0)
                                .items_center()
                                .min_w(0.0)
                                .child(icon(monitor, 14.0).color(c.muted_foreground))
                                .child(
                                    col()
                                        .gap(2.0)
                                        .min_w(0.0)
                                        .child(title_row)
                                        .child(
                                            row()
                                                .gap(6.0)
                                                .items_center()
                                                .child(dot(if host.online {
                                                    c.success
                                                } else {
                                                    c.muted_foreground
                                                }))
                                                .child(
                                                    text(subtitle)
                                                        .font(sans(12.0, 400.0, 16.0))
                                                        .color(c.muted_foreground),
                                                ),
                                        ),
                                ),
                        )
                        .child(actions)
                })
                .collect();
            card(t, "troupe-connect-fleet", rows)
        };
        out.push(described(
            t,
            "troupe-connect-fleet-group",
            "Your computers",
            "Open any linked computer directly in this window or pick it from the chat composer.",
            vec![
                text(format!("{} of {max_hosts}", m.fleet_hosts.len()))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            ],
            vec![fleet_card],
        ));
    }

    // 5. Advanced disclosure (collapsed by default)
    let adv_open = s.settings_ui.open.contains(&ADVANCED_DISCLOSURE) || m.advanced_open;
    let chevron =
        theme::icons::named(if adv_open { "ChevronDown" } else { "ChevronRight" })
            .expect("bundled icon");
    let toggle_row = row()
        .key("troupe-connect-advanced-toggle")
        .role("button")
        .label("Advanced options")
        .expanded(adv_open)
        .focusable(true)
        .w_full()
        .px(16.0)
        .py(12.0)
        .items_center()
        .justify_between()
        .hover(c.foreground.alpha(0.04))
        .child(
            text("Advanced options")
                .font(sans(14.0, 500.0, 20.0))
                .color(c.foreground),
        )
        .child(icon(chevron, 14.0).color(c.muted_foreground))
        .on_press(|s: &mut State| s.toggle_disclosure(ADVANCED_DISCLOSURE));

    let mut adv_rows = vec![toggle_row];
    if adv_open {
        if let Some(host_status) = &m.host_status {
            let e2ee_only = host_status.e2ee_only;
            adv_rows.push(switch_row(
                t,
                "setting-troupe-connect-e2ee-only",
                "End-to-end encrypted relay only",
                "Disable managed cloud hostnames and carry every remote frame through P-256 + AES-256-GCM encrypted relay sockets.",
                e2ee_only,
                move |e| {
                    e.on_press(move |s: &mut State| {
                        s.troupe_connect_update_settings(json!({ "e2eeOnly": !e2ee_only }));
                    })
                },
            ));

            let name_input = field(t, &s.troupe_connect.name_edit, "Computer name", phone, None)
                .key("troupe-connect-name-input")
                .on_edit(|s: &mut State| &mut s.troupe_connect.name_edit);
            let save_name = Button::new("Save")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key("troupe-connect-save-name")
                .on_press(|s: &mut State| {
                    let name = s.troupe_connect.name_edit.text.trim().to_owned();
                    s.troupe_connect_update_settings(json!({ "displayName": name }));
                });
            adv_rows.push(
                col()
                    .key("troupe-connect-name-row")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(8.0)
                    .child(
                        text("Computer name")
                            .font(sans(14.0, 500.0, 20.0))
                            .color(c.foreground),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(name_input)
                            .child(save_name),
                    ),
            );

            let ws_input = field(
                t,
                &s.troupe_connect.workspace_edit,
                "Downloaded repositories folder",
                phone,
                None,
            )
            .key("troupe-connect-workspace-input")
            .on_edit(|s: &mut State| &mut s.troupe_connect.workspace_edit);
            let save_ws = Button::new("Save")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key("troupe-connect-save-workspace")
                .on_press(|s: &mut State| {
                    let root = s.troupe_connect.workspace_edit.text.trim().to_owned();
                    s.troupe_connect_update_settings(json!({ "workspaceRoot": root }));
                });
            adv_rows.push(
                col()
                    .key("troupe-connect-workspace-row")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(6.0)
                    .child(
                        text("Downloaded repositories folder")
                            .font(sans(14.0, 500.0, 20.0))
                            .color(c.foreground),
                    )
                    .child(
                        text("When you start a chat on a GitHub repository that is not on this computer yet, Troupe downloads it here.")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap(),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(ws_input)
                            .child(save_ws),
                    ),
            );
        }

        let url_input = field(
            t,
            &s.troupe_connect.url_edit,
            "Troupe Connect server",
            phone,
            None,
        )
        .key("troupe-connect-url-input")
        .on_edit(|s: &mut State| {
            s.troupe_connect.url_dirty = true;
            &mut s.troupe_connect.url_edit
        });
        let save_url = Button::new("Save")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key("troupe-connect-save-url")
            .on_press(|s: &mut State| s.troupe_connect_save_url());
        adv_rows.push(
            col()
                .key("troupe-connect-url-row")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(6.0)
                .child(
                    text("Troupe Connect server")
                        .font(sans(14.0, 500.0, 20.0))
                        .color(c.foreground),
                )
                .child(
                    text("Use the hosted service or point to your own self-hosted Troupe Connect instance.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(url_input)
                        .child(save_url),
                ),
        );

        if m.session.is_none() {
            let pat_input = field(
                t,
                &s.troupe_connect.token_edit,
                "Sign in with a GitHub token",
                phone,
                None,
            )
            .key("troupe-connect-pat-input")
            .on_edit(|s: &mut State| &mut s.troupe_connect.token_edit);
            let pat_empty = s.troupe_connect.token_edit.text.trim().is_empty();
            let sign_in_pat = Button::new("Sign in")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(pat_empty || m.loading)
                .build(t)
                .key("troupe-connect-pat-signin")
                .on_press(|s: &mut State| s.troupe_connect_sign_in_token());
            adv_rows.push(
                col()
                    .key("troupe-connect-pat-row")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(6.0)
                    .child(
                        text("Sign in with a GitHub token")
                            .font(sans(14.0, 500.0, 20.0))
                            .color(c.foreground),
                    )
                    .child(
                        text("For self-hosted servers without a browser OAuth callback configured.")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap(),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(pat_input)
                            .child(sign_in_pat),
                    ),
            );
        }
    }

    out.push(described(
        t,
        "troupe-connect-advanced-group",
        "Advanced",
        "Encryption posture, folder location for downloaded repositories, and self-hosted server settings.",
        vec![],
        vec![card(t, "troupe-connect-advanced-card", adv_rows)],
    ));

    out
}
