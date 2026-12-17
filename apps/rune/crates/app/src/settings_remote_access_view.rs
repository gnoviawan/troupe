//! Settings → Remote access view (#2840 spec section 2; React `RemoteAccessSettings.tsx`):
//! the status card, Account, This computer, Devices (`settings_remote_access_devices_view`),
//! Your computers, How devices connect (`settings_remote_access_connection_view`) and the
//! collapsed Advanced disclosure, in that order. Every string comes from
//! `model::remote_access`, React's table.
//!
//! Design: semantic tokens only, no coloured left bars, neutral selection; the status card holds
//! the page's single default button (D12).

use model::connect::{DEFAULT_MAX_HOSTS, plan_summary_label};
use model::remote_access::{Card, Lamp, anchor, computer_order, copy, fill};
use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::{Tone, card, described, group_with_meta, toned_notice, toned_notice_with};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::settings_remote_access::ADVANCED;

pub(crate) fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// A status lamp (`docs/design/status.md`): a 6 px dot, or a muted spinner while connecting.
pub(crate) fn lamp(t: &Tokens, lamp: Lamp) -> Option<El> {
    let c = &t.colors;
    let dot = |color: rune::Color| el().key("lamp").w(6.0).h(6.0).radius(3.0).fill(color).a11y_hidden();
    match lamp {
        Lamp::Connection => Some(dot(c.connection)),
        Lamp::Warning => Some(dot(c.warning)),
        Lamp::Muted => Some(dot(c.muted_foreground.alpha(0.6))),
        Lamp::Spinner => Some(Spinner::new().size(12.0).decorative().build(c.muted_foreground, false).key("lamp")),
        Lamp::None => None,
    }
}

/// A `variant="link"` `size="xs"` button.
pub(crate) fn link(t: &'static Tokens, label: &str, key: impl Into<String>) -> El {
    Button::new(label).variant(ButtonVariant::Link).size(ButtonSize::Xs).build(t).key(key.into())
}

fn small(t: &'static Tokens, label: &str, variant: ButtonVariant, key: impl Into<String>) -> El {
    Button::new(label).variant(variant).size(ButtonSize::Xs).build(t).key(key.into())
}

/// "Continue to GitHub" while a web poll sign-in waits on a GitHub tab the browser blocked
/// (React `ContinueToGithub`): the tap opens it inside its own gesture.
pub(crate) fn continue_to_github(s: &State, t: &'static Tokens, key: &str) -> Option<El> {
    s.troupe_connect.oauth_poll.as_ref()?;
    s.troupe_connect.oauth_continue_url.as_ref()?;
    Some(
        small(t, copy("account.continueToGithub"), ButtonVariant::Secondary, key.to_owned())
            .on_press(|s: &mut State, tx: &mut Tx| s.troupe_connect_continue_sign_in(tx)),
    )
}

/// A muted 12 px line.
pub(crate) fn muted(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).wrap()
}

/// [`muted`] with each `backtick` span drawn as inline code, a command to run (React
/// `CopyWithCode`).
pub(crate) fn muted_with_code(t: &Tokens, words: &str) -> El {
    let c = &t.colors;
    let mut plain = String::with_capacity(words.len());
    let mut spans = Vec::new();
    for (i, part) in words.split('`').enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if i % 2 == 1 {
            spans.push(rune::Span::new(start, plain.len()).mono().color(c.foreground).bg(c.muted, 2.0));
        }
    }
    muted(t, plain).spans(spans)
}

/// A conflict shown in place (spec section 4): one muted line with the reason and, when another
/// control on this page causes it, a **Change** link that scrolls to it, focuses it and rings it.
pub(crate) fn conflict(t: &'static Tokens, key: &str, reason: &str, cause: Option<&'static str>) -> El {
    let mut line = row().key(format!("{key}-conflict")).gap(6.0).items_center().flex_wrap().child(muted(t, reason));
    if let Some(cause) = cause {
        line = line.child(
            link(t, copy("conflict.change"), format!("{key}-change"))
                .on_press(move |s: &mut State| s.remote_access_focus(cause)),
        );
    }
    line
}

/// A row in a card: label, description, extra lines under them, and the control at the right.
/// The row a "Change" link focused carries a 1.5 s neutral ring.
pub(crate) fn row_with(
    s: &State,
    t: &'static Tokens,
    key: &'static str,
    label: &str,
    lead: Option<El>,
    lines: Vec<El>,
    control: Option<El>,
) -> El {
    let c = &t.colors;
    let mut title = row().gap(8.0).items_center();
    if let Some(lead) = lead {
        title = title.child(lead);
    }
    title = title.child(text(label.to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground));
    let words = col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(title).children(lines);
    let mut r = row()
        .key(key)
        .role("group")
        .label(label.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(24.0)
        .flex_wrap()
        .items_center()
        .child(words)
        .children(control.map(|control| row().key("control").gap(8.0).items_center().child(control)));
    if s.remote_access_pulsing(key) {
        r = r.radius(8.0).border(1.0, c.foreground.alpha(0.12)).fill(c.foreground.alpha(0.02));
    }
    r
}

fn field(t: &'static Tokens, edit: &TextEdit, label: &str, phone: bool) -> El {
    ui::panel_field(t, edit, label, phone).h(if phone { 44.0 } else { 28.0 }).grow(1.0).min_w(0.0)
}

/// Section 1: the status card. One sentence of status and the one next action.
fn status_card(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let state = s.remote_access_card();
    let name = s.remote_access_name();
    let mut title = row().gap(8.0).items_center();
    if let Some(lamp) = lamp(t, state.lamp()) {
        title = title.child(lamp);
    }
    title = title.child(
        text(state.title(&name)).key("remote-access-status-title").font(sans(14.0, 500.0, 20.0)).color(c.foreground).wrap(),
    );
    let mut body = row().gap(6.0).items_center().flex_wrap().child(
        text(state.body()).key("remote-access-status-body").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap(),
    );
    let mut action: Option<El> = None;
    match state {
        Card::NotSetUp => {
            let busy = s.troupe_connect.model.loading || s.troupe_connect.model.linking_host || s.troupe_connect.oauth_poll.is_some();
            action = Some(
                Button::new(copy("status.notSetUp.action"))
                    .size(ButtonSize::Sm)
                    .disabled(busy)
                    .build(t)
                    .key("remote-access-set-up")
                    .on_press(|s: &mut State| s.remote_access_set_up()),
            );
        }
        Card::OnlineViewOnly => {
            body = body.child(
                link(t, copy("status.onlineViewOnly.link"), "remote-access-status-writes-link")
                    .on_press(|s: &mut State| s.remote_access_focus(anchor::DEVICE_WRITES)),
            );
            action = Some(open_on_another_device(t));
        }
        Card::Online | Card::OnlineChanges | Card::OnlineWebOnly { .. } => action = Some(open_on_another_device(t)),
        Card::SignedOut => {
            action = Some(
                Button::new(copy("status.signedOut.action"))
                    .size(ButtonSize::Sm)
                    .disabled(s.troupe_connect.oauth_poll.is_some())
                    .build(t)
                    .key("remote-access-status-sign-in")
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth()),
            );
        }
        Card::LinkLost => {
            action = Some(
                Button::new(copy("status.linkLost.action"))
                    .size(ButtonSize::Sm)
                    .disabled(s.troupe_connect.model.linking_host)
                    .build(t)
                    .key("remote-access-status-link-again")
                    .on_press(|s: &mut State| s.troupe_connect_link()),
            );
        }
        Card::Limit { .. } => {
            body = body.child(
                link(t, copy("status.limit.link"), "remote-access-status-computers-link")
                    .on_press(|s: &mut State| s.remote_access_focus(anchor::COMPUTERS)),
            );
        }
        Card::Connecting | Card::AdminOff => {}
    }
    let mut r = row()
        .key(anchor::STATUS)
        .role("status")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(16.0)
        .flex_wrap()
        .items_center()
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(title).child(body));
    if let Some(action) = action {
        r = r.child(if phone { action.h(44.0) } else { action });
    }
    card(t, "remote-access-status-card", vec![r])
}

fn open_on_another_device(t: &'static Tokens) -> El {
    Button::new(copy("status.openOnAnotherDevice"))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .icon(glyph("QrCode"))
        .build(t)
        .key("remote-access-open-on-another-device")
        .on_press(|s: &mut State| s.remote_access_open_sheet())
}

/// The plan's computer cap.
pub(crate) fn max_hosts(s: &State) -> u32 {
    let m = &s.troupe_connect.model;
    m.entitlement
        .as_ref()
        .map(|e| e.max_hosts)
        .or_else(|| m.meta.as_ref().map(|meta| meta.default_max_hosts))
        .unwrap_or(DEFAULT_MAX_HOSTS)
}

/// Section 2: Account.
fn account(s: &State, t: &'static Tokens) -> El {
    let m = &s.troupe_connect.model;
    let max = max_hosts(s);
    let mut content = Vec::new();
    let r = if s.troupe_connect.oauth_poll.is_some() {
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            copy("account.signingIn"),
            Some(Spinner::new().size(12.0).decorative().build(t.colors.muted_foreground, false)),
            vec![],
            Some(
                row()
                    .gap(8.0)
                    .items_center()
                    .children(continue_to_github(s, t, "remote-access-continue-to-github"))
                    .child(small(t, copy("account.cancel"), ButtonVariant::Ghost, "remote-access-cancel-sign-in").on_press(|s: &mut State| s.remote_access_cancel_sign_in())),
            ),
        )
    } else if let Some(session) = &m.session {
        let login = session.user.as_ref().map_or("github", |u| u.github_login.as_str());
        let active = m.entitlement.as_ref().map_or(m.fleet_hosts.len() as u32, |e| e.active_hosts);
        let plan = m.entitlement.as_ref().map_or("free", |e| e.plan.as_str());
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            &fill("account.login", &[("login", login)]),
            Some(icon(glyph("Github"), 14.0).color(t.colors.muted_foreground).a11y_hidden()),
            vec![muted(t, plan_summary_label(plan, active, max))],
            Some(
                small(t, copy("account.signOut"), ButtonVariant::Ghost, "remote-access-sign-out")
                    .disabled(m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_out()),
            ),
        )
    } else {
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            copy("account.signIn"),
            Some(icon(glyph("Github"), 14.0).color(t.colors.muted_foreground).a11y_hidden()),
            vec![muted(t, fill("account.signIn.description", &[("max", &max.to_string())]))],
            Some(
                small(t, copy("account.signIn"), ButtonVariant::Secondary, "remote-access-sign-in")
                    .disabled(m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth()),
            ),
        )
    };
    content.push(card(t, "remote-access-account-card", vec![r]));
    if m.session.is_none() && m.error.is_some() && s.troupe_connect.oauth_poll.is_none() && m.host_status.as_ref().is_none_or(|h| !h.linked) {
        let retry = small(t, copy("account.tryAgain"), ButtonVariant::Secondary, "remote-access-sign-in-retry")
            .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth());
        content.push(toned_notice_with(t, "remote-access-account-error", Tone::Danger, copy("account.error"), Some(retry)));
    }
    described(t, "remote-access-account-group", copy("account.title"), copy("account.description"), vec![], content)
}

/// Section 3: This computer: its one name, and whether Troupe Connect reaches it.
fn this_computer(s: &State, t: &'static Tokens, phone: bool) -> El {
    let m = &s.troupe_connect.model;
    let name = s.remote_access_name();
    let saved = m.host_status.as_ref().map(|h| h.display_name.trim().to_owned()).unwrap_or_default();
    let typed = s.troupe_connect.name_edit.text.trim().to_owned();
    let mut name_control = row().gap(8.0).items_center().w(if phone { 200.0 } else { 280.0 }).child(
        field(t, &s.troupe_connect.name_edit, copy("thisComputer.name"), phone)
            .key("remote-access-name-input")
            .on_edit(|s: &mut State| &mut s.troupe_connect.name_edit),
    );
    if !typed.is_empty() && typed != saved {
        name_control = name_control.child(
            small(t, copy("thisComputer.save"), ButtonVariant::Secondary, "remote-access-save-name").on_press(|s: &mut State| {
                let name = s.troupe_connect.name_edit.text.trim().to_owned();
                log::info!("[remote-access] renaming this computer");
                s.troupe_connect_update_settings(json!({ "displayName": name }));
            }),
        );
    }
    let name_row = row_with(s, t, anchor::NAME, copy("thisComputer.name"), None, vec![muted(t, copy("thisComputer.name.description"))], Some(name_control));

    let linked = m.host_status.as_ref().is_some_and(|h| h.linked);
    let signed_in = m.session.is_some();
    let limit = m.quota_exceeded.as_ref().filter(|_| !linked);
    let mut lines = Vec::new();
    if !signed_in && !linked {
        lines.push(
            row().gap(6.0).items_center().child(muted(t, copy("thisComputer.reachable.signedOut"))).child(
                link(t, copy("thisComputer.reachable.signIn"), "remote-access-reachable-sign-in")
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth()),
            ),
        );
    } else {
        lines.push(muted(t, fill("thisComputer.reachable.on", &[("name", &name)])));
    }
    if linked && let Some(status) = &m.host_status {
        let word = match (status.link_lost, status.relay_connected) {
            (true, _) => model::remote_access::Status::LinkLost,
            (false, true) => model::remote_access::Status::Online,
            (false, false) => model::remote_access::Status::Connecting,
        };
        let route = match s.about.tunnel.status.as_ref().and_then(|v| v["tunnel"].as_str()).filter(|_| s.about.tunnel.running) {
            Some(url) => fill("thisComputer.route.url", &[("url", url)]),
            None => copy("thisComputer.route.connect").to_owned(),
        };
        let mut status_line = row().key("remote-access-reachable-status").gap(6.0).items_center();
        if let Some(lamp) = lamp(t, word.lamp()) {
            status_line = status_line.child(lamp);
        }
        lines.push(status_line.child(muted(t, format!("{} · {route}", word.word()))));
    }
    let disabled = m.linking_host || (!signed_in && !linked) || limit.is_some() || m.host_status.is_none();
    let toggle = ui::Switch::new(linked && limit.is_none())
        .label(copy("thisComputer.reachable"))
        .disabled(disabled)
        .build(t)
        .key("remote-access-reachable-switch");
    let toggle = if disabled {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| if linked { s.troupe_connect_unlink() } else { s.troupe_connect_link() })
    };
    let reachable = row_with(s, t, anchor::REACHABLE, copy("thisComputer.reachable"), None, lines, Some(toggle));

    let mut content = vec![card(t, anchor::THIS_COMPUTER, vec![name_row, reachable])];
    if let Some(quota) = limit {
        let show = link(t, copy("status.limit.link"), "remote-access-limit-show-computers")
            .on_press(|s: &mut State| s.remote_access_focus(anchor::COMPUTERS));
        content.push(toned_notice_with(
            t,
            "remote-access-limit-notice",
            Tone::Warning,
            &fill("thisComputer.reachable.limit", &[("n", &quota.active_hosts.to_string()), ("max", &quota.max_hosts.to_string())]),
            Some(show),
        ));
    } else if let Some(error) = m.error.as_ref().filter(|_| signed_in || linked) {
        content.push(toned_notice(t, "remote-access-error", Tone::Danger, error));
    }
    if let Some(error) = &s.troupe_connect.full_control_error {
        content.push(toned_notice(t, "remote-access-writes-error", Tone::Danger, error));
    }
    described(t, "remote-access-this-computer-group", copy("thisComputer.title"), "", vec![], content)
}

/// A neutral tag (`This computer`, `This device`).
pub(crate) fn tag(t: &Tokens, key: impl Into<String>, words: &str) -> El {
    let c = &t.colors;
    row()
        .key(key.into())
        .px(6.0)
        .py(1.0)
        .radius(4.0)
        .fill(c.foreground.alpha(0.08))
        .child(text(words.to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line())
}

/// Headless servers asking to join the account (`pendingRequests`), at the top of the list.
fn join_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let c = &t.colors;
    s.troupe_connect
        .model
        .pending_requests
        .iter()
        .map(|req| {
            let id = req.request_id.clone();
            let edit = s.troupe_connect.approval_codes.get(&id).unwrap_or(&s.session.composer.empty.edit);
            let code_ok = edit.text.trim().len() == 6;
            let input = ui::panel_field(t, edit, &format!("Verification code for {}", req.display_name), phone)
                .h(if phone { 44.0 } else { 28.0 })
                .w(120.0)
                .key(format!("remote-access-join-code-{id}"))
                .on_edit({
                    let id = id.clone();
                    move |s: &mut State| s.troupe_connect.approval_codes.entry(id.clone()).or_insert_with(|| TextEdit::new(""))
                });
            let approving = s.troupe_connect.approving_requests.contains(&id);
            let approve = small(t, copy("computers.join.approve"), ButtonVariant::Secondary, format!("remote-access-join-approve-{id}"))
                .disabled(!code_ok || approving)
                .on_press({
                    let id = id.clone();
                    move |s: &mut State| s.troupe_connect_approve_pending(&id)
                });
            row()
                .key(format!("remote-access-join-{id}"))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .fill(c.warning.alpha(0.06))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(row().gap(6.0).items_center().child(icon(glyph("AlertTriangle"), 14.0).color(c.warning).a11y_hidden()).child(
                            text(fill("computers.join.title", &[("server", &req.display_name)])).font(sans(12.0, 500.0, 16.0)).color(c.foreground),
                        ))
                        .child(muted(t, copy("computers.join.body"))),
                )
                .child(row().gap(8.0).items_center().child(input).child(approve))
        })
        .collect()
}

/// Section 5: Your computers. Signed in only; this computer first and once.
fn computers(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let session = m.session.as_ref()?;
    let this_id = m.host_status.as_ref().map(|h| h.host_id.as_str());
    let max = max_hosts(s);
    let mut rows = join_rows(s, t, phone);
    let keyed: Vec<(bool, bool, &str)> =
        m.fleet_hosts.iter().map(|h| (this_id == Some(h.host_id.as_str()), h.online, h.display_name.as_str())).collect();
    let now_ms = s.device_trust_now_ms();
    for index in computer_order(&keyed) {
        let host = &m.fleet_hosts[index];
        let is_this = keyed[index].0;
        let id = host.host_id.clone();
        let status = s.remote_access_host_status(host);
        let mut title = row().gap(8.0).items_center().child(text(host.display_name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground));
        if is_this {
            title = title.child(tag(t, format!("remote-access-this-computer-tag-{id}"), copy("thisComputer.tag")));
        }
        if host.e2ee_only {
            title = title.child(icon(glyph("Lock"), 12.0).color(c.muted_foreground).label(copy("computers.lock")));
        }
        let mut detail = status.word().to_owned();
        if !host.online && host.last_seen_at_ms > 0 {
            let rel = model::device_trust::format_device_last_seen_with(host.last_seen_at_ms, now_ms, |ms| crate::ids::short_date_with_year(ms as f64));
            detail = format!("{detail} · {}", fill("devices.lastSeen", &[("rel", &rel)]));
        }
        if !host.repos.is_empty() {
            let noun = if host.repos.len() == 1 { "project" } else { "projects" };
            detail = format!("{detail} · {} {noun}", host.repos.len());
        }
        let mut status_line = row().gap(6.0).items_center();
        if let Some(lamp) = lamp(t, status.lamp()) {
            status_line = status_line.child(lamp);
        }
        status_line = status_line.child(muted(t, detail).key(format!("remote-access-computer-status-{id}")));
        let mut actions = row().gap(6.0).items_center();
        if !is_this && host.online {
            let open_id = id.clone();
            actions = actions.child(
                small(t, copy("computers.open"), ButtonVariant::Secondary, format!("remote-access-computer-open-{id}"))
                    .on_press(move |s: &mut State| s.troupe_connect_switch_to_host(&open_id)),
            );
        }
        let menu_key = format!("remote-access-computer-menu-{id}");
        let trigger = Button::icon_only(glyph("MoreHorizontal"), format!("More for {}", host.display_name), ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .disabled(s.troupe_connect.removing_hosts.contains(&id))
            .build(t)
            .key(format!("remote-access-computer-more-{id}"))
            .on_press({
                let menu_key = menu_key.clone();
                move |s: &mut State| s.overlays.open(menu_key.clone())
            });
        let remove_id = id.clone();
        let close_key = menu_key.clone();
        let select_key = menu_key.clone();
        let menu = Menu::new(menu_key.clone())
            .width(220.0)
            .placement(Placement::BottomEnd)
            .open(s.overlays.is_open(&menu_key))
            .on_close(move |s: &mut State| s.close(&close_key))
            .item(MenuItem::new(copy("computers.disconnect")).destructive().on_select(move |s: &mut State| {
                s.close(&select_key);
                s.troupe_connect_remove_fleet_host(&remove_id);
            }))
            .build(t, layer, trigger);
        actions = actions.child(menu);
        let monitor = if host.managed_hostname.is_none() && host.repos.is_empty() && !host.online { "Server" } else { "Monitor" };
        rows.push(
            row()
                .key(format!("remote-access-computer-{id}"))
                .w_full()
                .px(16.0)
                .py(if phone { 14.0 } else { 12.0 })
                .gap(12.0)
                .items_center()
                .child(icon_tile(t, monitor))
                .child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(status_line))
                .child(actions),
        );
    }
    let only_this = m.fleet_hosts.iter().all(|h| this_id == Some(h.host_id.as_str()));
    if only_this {
        let login = session.user.as_ref().map_or("you", |u| u.github_login.as_str());
        rows.push(col().key("remote-access-computers-empty").w_full().px(16.0).py(16.0).child(muted_with_code(t, &fill("computers.empty", &[("login", login)]))));
    }
    let meta = fill("computers.meta", &[("n", &m.fleet_hosts.len().to_string()), ("max", &max.to_string())]);
    let mut list = card(t, anchor::COMPUTERS, rows);
    if s.remote_access_pulsing(anchor::COMPUTERS) {
        list = list.border(1.0, c.foreground.alpha(0.24));
    }
    Some(group_with_meta(t, "remote-access-computers-group", copy("computers.title"), &meta, vec![], vec![list]))
}

/// The 32 px rounded tile a device or computer row leads with.
pub(crate) fn icon_tile(t: &Tokens, name: &str) -> El {
    let c = &t.colors;
    row()
        .w(32.0)
        .h(32.0)
        .radius(6.0)
        .fill(c.foreground.alpha(0.05))
        .center()
        .a11y_hidden()
        .child(icon(glyph(name), 14.0).color(c.muted_foreground))
}

/// Section 7: Advanced, collapsed: your own Troupe Connect server, token sign-in, and the
/// downloaded repositories folder.
fn advanced(s: &State, t: &'static Tokens, phone: bool) -> El {
    let m = &s.troupe_connect.model;
    let name = s.remote_access_name();
    let mut rows = Vec::new();
    let url = row()
        .gap(8.0)
        .items_center()
        .w(if phone { 200.0 } else { 280.0 })
        .child(
            field(t, &s.troupe_connect.url_edit, copy("advanced.serverUrl"), phone)
                .key("remote-access-server-url-input")
                .on_edit(|s: &mut State| {
                    s.troupe_connect.url_dirty = true;
                    &mut s.troupe_connect.url_edit
                }),
        )
        .child(small(t, copy("advanced.save"), ButtonVariant::Secondary, "remote-access-save-server-url").on_press(|s: &mut State| s.troupe_connect_save_url()));
    rows.push(row_with(s, t, anchor::SERVER_URL, copy("advanced.serverUrl"), None, vec![muted(t, copy("advanced.serverUrl.description"))], Some(url)));
    if m.session.is_none() {
        let empty = s.troupe_connect.token_edit.text.trim().is_empty();
        let token = row()
            .gap(8.0)
            .items_center()
            .w(if phone { 200.0 } else { 280.0 })
            .child(
                field(t, &s.troupe_connect.token_edit, copy("advanced.token"), phone)
                    .key("remote-access-token-input")
                    .on_edit(|s: &mut State| &mut s.troupe_connect.token_edit),
            )
            .child(
                small(t, copy("advanced.token.action"), ButtonVariant::Secondary, "remote-access-token-sign-in-button")
                    .disabled(empty || m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_token()),
            );
        rows.push(row_with(s, t, anchor::TOKEN_SIGN_IN, copy("advanced.token"), None, vec![muted(t, copy("advanced.token.description"))], Some(token)));
    }
    if m.host_status.is_some() {
        let folder = row()
            .gap(8.0)
            .items_center()
            .w(if phone { 200.0 } else { 280.0 })
            .child(
                field(t, &s.troupe_connect.workspace_edit, copy("advanced.workspace"), phone)
                    .key("remote-access-workspace-input")
                    .on_edit(|s: &mut State| &mut s.troupe_connect.workspace_edit),
            )
            .child(small(t, copy("advanced.save"), ButtonVariant::Secondary, "remote-access-save-workspace").on_press(|s: &mut State| {
                let root = s.troupe_connect.workspace_edit.text.trim().to_owned();
                s.troupe_connect_update_settings(json!({ "workspaceRoot": root }));
            }));
        rows.push(row_with(
            s,
            t,
            anchor::WORKSPACE_FOLDER,
            copy("advanced.workspace"),
            None,
            vec![muted(t, fill("advanced.workspace.description", &[("name", &name)]))],
            Some(folder),
        ));
    }
    crate::settings_pages::disclosure(s, t, ADVANCED, copy("advanced.title"), "", copy("advanced.summary"), rows)
}

pub fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let mut out = vec![status_card(s, t, phone)];
    ui::settings::after_lead();
    out.push(account(s, t));
    out.push(this_computer(s, t, phone));
    out.push(crate::settings_remote_access_devices_view::devices(s, t, phone, layer));
    out.extend(computers(s, t, phone, layer));
    out.push(crate::settings_remote_access_connection_view::connection(s, t, phone, layer));
    out.push(advanced(s, t, phone));
    out
}

/// The mono URL line with its Copy button (Web address, Add a device).
/// A URL with its Copy button; `label` is the button's words (React uses a key per place).
pub(crate) fn url_line(
    t: &'static Tokens,
    key: &str,
    url: &str,
    label: &'static str,
    on_copy: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(url.to_owned()).font(mono(12.0, 400.0, 16.0)).color(c.foreground).wrap_anywhere().grow(1.0).min_w(0.0))
        .child(
            Button::new(label)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .icon(glyph("Copy"))
                .build(t)
                .key(format!("{key}-copy"))
                .on_press(on_copy),
        )
}
