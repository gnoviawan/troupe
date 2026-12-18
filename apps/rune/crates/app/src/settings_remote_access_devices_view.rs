//! Remote access → Devices (#2840 spec section 2.3, Section 4) and the Add a device sheet.
//!
//! Row A is the host-wide "Let my devices make changes" switch, which applies live
//! (`POST /server/remote-writes`, H1). Row B lists devices waiting for approval. Each approved
//! device carries a View only | Make changes control capped by the switch; a device on an old
//! access link offers Pair again instead. The device list, approvals and pairing are device
//! trust's (`device_trust`, `device_trust_access`); this file only draws them.

use model::device_trust::{
    DeviceDisplayState, DeviceTrustErrorKind, RemotePolicy, access_change_blocked, device_display_state,
    format_device_last_seen_with, is_compat_device,
};
use model::remote_access::{anchor, copy, fill, joined_label, shown_device_access};
use ui::overlay::FieldMenu as _;
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::{DeviceAccess, DeviceOrigin, DevicePublic};
use ui::overlay::{Dialog, Menu, MenuItem, Placement};
use ui::settings::{Tone, card, segmented, toned_notice, toned_notice_with};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::settings_remote_access::{ADD_DEVICE, AddChoice};
use crate::settings_remote_access_view::{glyph, icon_tile, muted, row_with, tag, url_line};

const QR_SIDE: f32 = 128.0;

/// The icon for a device's platform.
pub(crate) fn platform_glyph(platform: &str) -> &'static str {
    let p = platform.to_ascii_lowercase();
    if p.contains("ipad") || p.contains("tablet") {
        "Tablet"
    } else if p.contains("ios") || p.contains("iphone") || p.contains("android") || p.contains("phone") {
        "Smartphone"
    } else {
        "Monitor"
    }
}

/// Whether the host lets devices make changes, as far as this page knows: `None` until read.
fn host_writes(s: &State) -> Option<bool> {
    s.troupe_connect.notice_host_writes
}

/// Row A: the host-wide switch, always first.
fn writes_row(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let policy = s.device_trust_policy();
    let unrestricted = policy == RemotePolicy::Unrestricted;
    let writes = host_writes(s);
    let checked = s.remote_access_writes() == Some(true);
    // Only this desktop (or a Rune web tab with its host-local credential) may change it
    // (React `writesUnavailable` = `HOST_REMOTE_WRITES_HOST_ONLY`).
    let changeable = s.full_control_changeable();
    let disabled = !changeable || !unrestricted || writes.is_none() || s.troupe_connect.full_control_saving;
    let mut lines = vec![muted(t, copy("devices.writes.description"))];
    let caption = if policy == RemotePolicy::ViewOnly {
        Some(copy("devices.writes.adminViewOnly"))
    } else if writes == Some(false) {
        Some(copy("devices.writes.offCaption"))
    } else {
        None
    };
    let host_only = (!changeable && policy != RemotePolicy::ViewOnly)
        .then_some(crate::settings_troupe_connect::FULL_CONTROL_HOST_ONLY);
    for (key, reason) in [("remote-access-device-writes-caption", caption), ("remote-access-device-writes-host-only", host_only)] {
        let Some(reason) = reason else { continue };
        lines.push(
            row()
                .key(key)
                .pt(4.0)
                .gap(6.0)
                .items_center()
                .child(icon(glyph("Info"), 12.0).color(c.muted_foreground).a11y_hidden())
                .child(muted(t, reason)),
        );
    }
    let toggle = ui::Switch::new(checked).label(copy("devices.writes")).disabled(disabled).build(t).key("remote-access-device-writes-switch");
    let toggle = if disabled { toggle } else { toggle.on_press(move |s: &mut State| s.troupe_connect_set_full_control(!checked)) };
    row_with(s, t, anchor::DEVICE_WRITES, copy("devices.writes"), None, lines, Some(toggle))
}

/// Row B: one device waiting for approval, or (H2) an approved view-only device that signed in
/// through Troupe Connect and asks to make changes (warning tint, word and icon).
fn request_row(s: &State, t: &'static Tokens, device: &DevicePublic) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    // A change request asks for full control; a new device keeps the access it was paired with.
    let change_request = device_display_state(device) == DeviceDisplayState::Approved;
    let busy = s.device_trust.list.is_busy(&id);
    let code = s.device_trust.list.pending_approval_codes.get(&id);
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(icon(glyph("AlertTriangle"), 14.0).color(c.warning).a11y_hidden())
                .child(text(fill("devices.request.title", &[("device", &device.name)])).font(sans(12.0, 500.0, 16.0)).color(c.foreground).wrap()),
        );
    let check = match code {
        // "Check that {device} shows {code}." with the code bold.
        Some(code) => {
            let line = copy("devices.request.code");
            let (before, after) = line.split_once("{code}").unwrap_or((line, ""));
            row()
                .key(format!("remote-access-request-code-{id}"))
                .gap(4.0)
                .items_center()
                .flex_wrap()
                .child(muted(t, fill_text_device(before, &device.name)))
                .child(text(model::device_changes::format_approval_code(code)).font(mono(12.0, 600.0, 16.0)).color(c.foreground))
                .child(muted(t, after.to_owned()))
        }
        None => {
            let empty = rune::TextEdit::new("");
            let edit = s.device_trust.manual_codes.get(&id).unwrap_or(&empty);
            let edit_id = id.clone();
            let change_id = id.clone();
            text_input(edit, mono(12.0, 400.0, 16.0))
                .single_line()
                .align_y(rune::Align::Center)
                .key(format!("device-manual-code-{id}"))
                .label(if change_request {
                    model::device_changes::changes_code_label(&device.name)
                } else {
                    format!("Approval code for {}", device.name)
                })
                .placeholder("6-digit code".to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w(128.0)
                .h(28.0)
                .px(8.0)
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.input)
                .disabled(busy)
                .on_edit_menu(move |s: &mut State| s.manual_code_edit(&edit_id))
                .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&change_id))
        }
    };
    words = words.child(check);
    if let Some((_, message)) = s.device_trust.list.action_error.as_ref().filter(|(err_id, _)| *err_id == id) {
        words = words.child(text(*message).role("alert").font(sans(12.0, 400.0, 16.0)).color(c.destructive).wrap());
    }
    let ready = s.effective_approval_code(&id).len() == 6;
    let access = if change_request { DeviceAccess::FullControl } else { device.access };
    let approve_id = id.clone();
    let deny_id = id.clone();
    row()
        .key(format!("remote-access-request-{id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .fill(c.warning.alpha(0.06))
        .child(words)
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    Button::new(copy("devices.request.approve"))
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .disabled(busy || !ready)
                        .build(t)
                        .key(format!("device-approve-{id}"))
                        .on_press(move |s: &mut State| s.approve_device(&approve_id, access)),
                )
                .child(
                    Button::new(copy("devices.request.deny"))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .disabled(busy)
                        .build(t)
                        .key(format!("device-reject-{id}"))
                        .on_press(move |s: &mut State| s.reject_device(&deny_id)),
                ),
        )
}

fn fill_text_device(words: &str, device: &str) -> String {
    model::remote_access::fill_text(words, &[("device", device)])
}

/// "{platform} · {how it joined} · Last seen {rel}" (React `deviceMetaLine`).
pub(crate) fn device_meta(s: &State, device: &DevicePublic, now_ms: u64) -> String {
    let rel = format_device_last_seen_with(device.last_seen, now_ms, |ms| crate::ids::short_date_with_year(ms as f64));
    let last_seen = fill("devices.lastSeen", &[("rel", &rel)]);
    if is_compat_device(device) {
        // A legacy token keeps whatever access it was granted, Make changes included.
        let access = if device.access == DeviceAccess::FullControl {
            copy("devices.access.makeChanges")
        } else {
            copy("devices.access.viewOnly")
        };
        format!("{} · {} · {access} · {last_seen}", device.platform, copy("devices.legacy.meta"))
    } else {
        let login = s.remote_access_login();
        let joined = joined_label(device.origin == DeviceOrigin::Connect, login.as_deref());
        format!("{} · {joined} · {last_seen}", device.platform)
    }
}

/// One approved device: icon, name, This device tag, meta line, access control and `…` menu.
fn device_row(s: &State, t: &'static Tokens, device: &DevicePublic, layer: &mut Vec<El>, phone: bool) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let now_ms = s.device_trust_now_ms();
    let is_current = s.device_trust.list.current_device_id.as_deref() == Some(id.as_str());
    let busy = s.device_trust.list.is_busy(&id);
    // An old access link (legacy token) offers Pair again; it or a device whose token needs
    // rotating carries the rotate warning (React `DevicesGroup`).
    let legacy = is_compat_device(device);
    let rotate = legacy || device.requires_token_rotation;
    let meta = device_meta(s, device, now_ms);
    let mut title = row().gap(8.0).items_center().child(text(device.name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate());
    if is_current {
        title = title.child(tag(t, format!("device-this-{id}"), copy("devices.thisDevice")));
    }
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(muted(t, meta).key(format!("remote-access-device-meta-{id}")));
    if rotate {
        words = words.child(
            text(copy("devices.legacy.rotate"))
                .key(format!("remote-access-device-rotate-{id}"))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.warning)
                .wrap(),
        );
    }
    // A device asking to make changes shows its error on its Row B request instead (React).
    if let Some((_, message)) =
        s.device_trust.list.action_error.as_ref().filter(|(err_id, _)| *err_id == id && !device.changes_requested)
    {
        words = words.child(text(*message).role("alert").font(sans(12.0, 400.0, 16.0)).color(c.destructive).wrap());
    }

    let mut actions = row().gap(6.0).items_center();
    if legacy {
        actions = actions.child(
            Button::new(copy("devices.legacy.pairAgain"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("remote-access-pair-again-{id}"))
                .on_press(|s: &mut State| s.remote_access_open_sheet()),
        );
    } else {
        let writes = s.remote_access_writes();
        let blocked = access_change_blocked(device.access, s.device_trust_policy());
        let disabled = writes != Some(true) || blocked || busy;
        let chosen = usize::from(shown_device_access(device.access, writes) == DeviceAccess::FullControl);
        let target = device.clone();
        actions = actions.child(segmented(
            t,
            &format!("remote-access-device-access-{id}"),
            &format!("Access for {}", device.name),
            &[(copy("devices.access.viewOnly"), None), (copy("devices.access.makeChanges"), None)],
            chosen,
            false,
            move |index, item| {
                let item = item.key(format!("device-access-{}-{}", target.id, if index == 0 { "view-only" } else { "make-changes" }));
                if disabled {
                    item.disabled(true).opacity(0.45)
                } else if index == chosen {
                    item
                } else {
                    let target = target.clone();
                    item.on_press(move |s: &mut State| s.request_device_access_change(target.clone()))
                }
            },
        ));
    }
    let menu_key = format!("remote-access-device-menu-{id}");
    let trigger = Button::icon_only(glyph("MoreHorizontal"), format!("More for {}", device.name), ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .disabled(busy)
        .build(t)
        .key(format!("remote-access-device-more-{id}"))
        .on_press({
            let menu_key = menu_key.clone();
            move |s: &mut State| s.overlays.open(menu_key.clone())
        });
    let close_key = menu_key.clone();
    let select_key = menu_key.clone();
    let target = device.clone();
    let menu = Menu::new(menu_key.clone())
        .width(176.0)
        .placement(Placement::BottomEnd)
        .open(s.overlays.is_open(&menu_key))
        .on_close(move |s: &mut State| s.close(&close_key))
        .item(MenuItem::new(copy("devices.menu.remove")).destructive().on_select(move |s: &mut State| {
            s.close(&select_key);
            s.request_revoke_device(target.clone());
        }))
        .build(t, layer, trigger);
    actions = actions.child(menu);

    row()
        .key(format!("device-row-{id}"))
        .w_full()
        .px(16.0)
        .py(if phone { 14.0 } else { 12.0 })
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .child(icon_tile(t, platform_glyph(&device.platform)))
        .child(words)
        .child(actions)
}

fn spinner_row(t: &Tokens, key: &str, words: &str) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .w_full()
        .py(24.0)
        .gap(8.0)
        .center()
        .child(Spinner::new().size(14.0).build(c.muted_foreground, false))
        .child(text(words.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground))
}

/// Section 4: Devices.
pub(crate) fn devices(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let policy = s.device_trust_policy();
    let list = &s.device_trust.list;
    let policy_off = policy == RemotePolicy::Off || list.error_kind == Some(DeviceTrustErrorKind::PolicyOff);
    let title = copy("devices.title");
    if policy_off {
        let notice = toned_notice(t, "device-trust-policy-off", Tone::Info, copy("devices.adminOff"));
        return ui::settings::group(t, anchor::DEVICES, title, vec![], vec![notice]);
    }
    if policy == RemotePolicy::Unresolved {
        let body = card(t, "remote-access-devices-unresolved", vec![spinner_row(t, "device-trust-policy-unresolved", model::device_trust::copy::CHECKING_REMOTE_POLICY)]);
        return ui::settings::group(t, anchor::DEVICES, title, vec![], vec![body]);
    }
    let add = Button::new(copy("devices.add"))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(glyph("QrCode"))
        .build(t)
        .key(anchor::ADD_DEVICE)
        .on_press(|s: &mut State| s.remote_access_open_sheet());

    let sorted = list.sorted_devices();
    let pending: Vec<&DevicePublic> = sorted.iter().filter(|d| device_display_state(d) == DeviceDisplayState::Pending).collect();
    // Row B also lists approved devices asking to make changes (H2); each keeps its normal row.
    let asking: Vec<&DevicePublic> =
        sorted.iter().filter(|d| device_display_state(d) == DeviceDisplayState::Approved && d.changes_requested).collect();
    let approved: Vec<&DevicePublic> = sorted.iter().filter(|d| device_display_state(d) == DeviceDisplayState::Approved).collect();

    let mut rows = vec![writes_row(s, t), crate::settings_remote_access_approval::approval_row(s, t)];
    let mut after = Vec::new();
    if list.loading {
        rows.push(spinner_row(t, "device-trust-loading", "Loading paired devices"));
    } else if let Some(message) = list.error_message {
        let retry = (list.error_kind != Some(DeviceTrustErrorKind::NotAllowed)).then(|| {
            Button::new("Try again").variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t).key("device-trust-retry").on_press(|s: &mut State| s.refresh_devices())
        });
        after.push(col().key("device-trust-error").w_full().child(toned_notice_with(t, "device-trust-error-notice", Tone::Danger, message, retry)));
    } else {
        rows.extend(pending.iter().chain(asking.iter()).map(|d| request_row(s, t, d)));
        rows.extend(approved.iter().map(|d| device_row(s, t, d, layer, phone)));
        // Removed devices get their own card below; "No devices yet" beside it would contradict it.
        if pending.is_empty() && approved.is_empty() && !sorted.iter().any(crate::device_trust_removed::is_removed) {
            rows.push(
                col()
                    .key("device-trust-empty")
                    .w_full()
                    .px(24.0)
                    .py(24.0)
                    .gap(6.0)
                    .items_center()
                    .child(icon(glyph("Smartphone"), 20.0).color(c.muted_foreground).a11y_hidden())
                    .child(text(copy("devices.empty.title")).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                    .child(muted(t, copy("devices.empty.body")).align(rune::Align::Center).max_w(384.0)),
            );
        }
    }
    let mut content = vec![card(t, "remote-access-devices-card", rows)];
    if !list.loading && list.error_message.is_none() {
        content.extend(crate::device_trust_removed::removed_card(s, t, &sorted));
    }
    content.extend(after);
    content.extend(crate::settings_remote_access_approval::approval_error(s, t));
    let count = approved.len() + pending.len();
    let meta = if count > 0 { count.to_string() } else { String::new() };
    ui::settings::group_with_meta(t, anchor::DEVICES, title, &meta, vec![add], content)
}

/// One of the sheet's two ways in, a radio card; the chosen card uses the neutral 3 % fill and
/// ring, never blue and never a coloured bar.
fn choice_card(t: &'static Tokens, key: &str, title: El, chosen: bool, disabled: bool, body: Vec<El>) -> El {
    let c = &t.colors;
    let mut card = col()
        .key(key.to_owned())
        .role("radio")
        .checked(chosen)
        .focusable(!disabled)
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(8.0)
        .border(1.0, if chosen { c.foreground.alpha(0.12) } else { c.border })
        .child(title)
        .children(body);
    if chosen {
        card = card.fill(c.foreground.alpha(0.03));
    }
    if disabled {
        card = card.disabled(true);
    }
    card
}

/// The Add a device sheet: Sign in with GitHub on the device (recommended), or Pair without
/// GitHub (the existing single-use pairing QR, with its View only / Make changes choice).
pub(crate) fn add_device_sheet(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.remote_access.sheet_open {
        return;
    }
    let c = &t.colors;
    let choice = s.remote_access.choice;
    let name = s.remote_access_name();

    let github_title = row()
        .gap(8.0)
        .items_center()
        .child(text(copy("addDevice.github")).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
        .child(tag(t, "remote-access-add-recommended", copy("addDevice.github.recommended")));
    // The line under the title is always there (React `addDevice.github.line` / `.signedOut`).
    let login = s.remote_access_login();
    let line = match &login {
        Some(login) => fill("addDevice.github.line", &[("login", login), ("name", &name)]),
        None => copy("addDevice.github.signedOut").to_owned(),
    };
    let mut github_body = vec![muted(t, line)];
    if choice == Some(AddChoice::Github) {
        match s.remote_access_host_link() {
            Some(url) => {
                let mut qr_row = row().w_full().gap(16.0).items_center();
                if let Some((_, qr)) = s.remote_access.github_qr.as_ref().filter(|(built, _)| *built == url) {
                    qr_row = qr_row.child(
                        row().padding(8.0).radius(8.0).fill(rune::Color::WHITE).child(
                            el().key("remote-access-github-qr").role("img").label("Sign-in QR code").w(QR_SIDE).h(QR_SIDE).pixels(qr),
                        ),
                    );
                }
                github_body.push(qr_row.child(muted(t, copy("addDevice.github.hint")).grow(1.0).min_w(0.0)));
                let shown = url.trim_start_matches("https://").to_owned();
                github_body.push(url_line(t, "remote-access-github-link", &shown, copy("addDevice.copy"), |s: &mut State, tx: &mut rune::Tx| {
                    s.remote_access_copy_host_link(tx)
                }));
            }
            None => {
                // React `githubBlock`: signed out points at Account, not linked at Reachable.
                let (reason, cause) = if s.troupe_connect.model.session.is_none() {
                    (copy("conflict.signedOut"), anchor::ACCOUNT)
                } else {
                    (copy("addDevice.github.notReachable"), anchor::REACHABLE)
                };
                github_body.push(
                    row()
                        .key("remote-access-github-blocked-conflict")
                        .gap(6.0)
                        .items_center()
                        .flex_wrap()
                        .child(muted(t, reason))
                        .child(
                            crate::settings_remote_access_view::link(t, copy("conflict.change"), "remote-access-github-blocked-change")
                                .on_press(move |s: &mut State| {
                                    s.remote_access_close_sheet();
                                    s.remote_access_focus(cause);
                                }),
                        ),
                );
            }
        }
    }
    let github = choice_card(t, "remote-access-add-github", github_title, choice == Some(AddChoice::Github), false, github_body)
        .on_press(|s: &mut State| s.remote_access_choose(AddChoice::Github));

    let blocked = s.remote_access_pair_blocked();
    let pair_title = text(copy("addDevice.pair")).font(sans(14.0, 500.0, 20.0)).color(c.foreground);
    let mut pair_body = vec![muted(t, fill("addDevice.pair.description", &[("name", &name)]))];
    if let Some((reason, cause)) = blocked {
        let mut line = row().key("remote-access-pair-blocked-conflict").gap(6.0).items_center().flex_wrap().child(muted(t, reason));
        if reason == crate::settings_remote_access::SERVER_CONFIG_FAILED {
            line = line.child(
                crate::settings_remote_access_view::link(t, "Try again", "remote-access-pair-config-retry")
                    .on_press(|s: &mut State| s.load_server_config()),
            );
        }
        if let Some(cause) = cause {
            line = line.child(
                crate::settings_remote_access_view::link(t, copy("conflict.change"), "remote-access-pair-blocked-change").on_press(move |s: &mut State| {
                    s.remote_access_close_sheet();
                    s.remote_access_focus(cause);
                }),
            );
        }
        pair_body.push(line);
    } else if s.remote_access_pairing_shown() {
        pair_body.push(col().key("remote-access-pair-panel").w_full().child(crate::device_trust_view::pairing_panel(s, t, phone)));
    }
    let mut pair = choice_card(t, "remote-access-add-pair", pair_title, choice == Some(AddChoice::Pair), blocked.is_some(), pair_body);
    if blocked.is_none() {
        pair = pair.on_press(|s: &mut State| s.remote_access_choose(AddChoice::Pair));
    }

    Dialog::new(ADD_DEVICE, copy("addDevice.title"))
        .child(col().key("remote-access-add-device-body").w_full().gap(10.0).child(github).child(pair))
        .footer(
            Button::new(copy("addDevice.done"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("remote-access-add-device-done")
                .on_press(|s: &mut State| s.remote_access_close_sheet()),
        )
        .open(s.overlays.is_open(ADD_DEVICE))
        .on_close(|s: &mut State| s.remote_access_close_sheet())
        .build(t, layer);
}
