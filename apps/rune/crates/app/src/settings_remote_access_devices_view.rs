//! Remote access → Devices (build contract 2026-12-18, mockup `Settings.dc.html`) and the Add a
//! device sheet.
//!
//! One card, in this order: Ask before a new device joins; the writes conflict line while
//! devices can only watch; each device asking to join (Allow, full control · View only · Deny)
//! or to make changes; the active devices, each with its access menu; one row for the devices
//! not seen in 30 days; one row for the devices on an old access link; the History link to the
//! removed ones. `model::device_groups` splits the list. The device list, approvals and pairing
//! are device trust's (`device_trust`, `device_trust_access`, `device_trust_allow`); this file
//! only draws them. "Let my devices make changes" lives in Advanced ([`writes_row`]).

use model::device_groups::group_devices;
use model::device_trust::{
    DeviceDisplayState, DeviceTrustErrorKind, RemotePolicy, device_display_state, format_device_last_seen_with,
    is_compat_device,
};
use model::remote_access::{anchor, copy, fill, fill_text, joined_label, shown_device_access};
use ui::overlay::FieldMenu as _;
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::{DeviceAccess, DeviceOrigin, DevicePublic};
use ui::overlay::{ConfirmDialog, ConfirmVariant, Dialog, Menu, MenuItem, Placement};
use ui::settings::{Tone, card, toned_notice, toned_notice_with};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::settings_remote_access::{ADD_DEVICE, AddChoice, STALE_CONFIRM};
use crate::settings_remote_access_view::{conflict, glyph, icon_tile, muted, row_with, stacked, tag, url_line};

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

/// An xs button that runs `press` unless `disabled` (a disabled element still takes presses).
fn small<F: Fn(&mut State) + 'static>(t: &'static Tokens, label: &str, variant: ButtonVariant, disabled: bool, key: String, press: F) -> El {
    let button = Button::new(label).variant(variant).size(ButtonSize::Xs).disabled(disabled).build(t).key(key);
    if disabled { button } else { button.on_press(press) }
}

/// Advanced → "Let my devices make changes": the host-wide switch every remote peer's writes
/// pass through (`allow_remote_writes`); a device's own Full control does nothing while it is
/// off. It applies live (`POST /server/remote-writes`, H1).
pub(crate) fn writes_row(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let policy = s.device_trust_policy();
    let unrestricted = policy == RemotePolicy::Unrestricted;
    let writes = s.troupe_connect.notice_host_writes;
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
    if let Some(error) = &s.troupe_connect.full_control_error {
        lines.push(toned_notice(t, "remote-access-writes-error", Tone::Danger, error));
    }
    let toggle = ui::Switch::new(checked).label(copy("devices.writes")).disabled(disabled).build(t).key("remote-access-device-writes-switch");
    let toggle = if disabled { toggle } else { toggle.on_press(move |s: &mut State| s.troupe_connect_set_full_control(!checked)) };
    row_with(s, t, anchor::DEVICE_WRITES, copy("devices.writes"), None, lines, Some(toggle))
}

/// While devices can only watch: why, and (unless the administrator set it) a Change link to
/// "Let my devices make changes" in Advanced.
fn writes_conflict(s: &State, t: &'static Tokens) -> Option<El> {
    if s.remote_access_writes() != Some(false) {
        return None;
    }
    let (reason, cause) = if s.device_trust_policy() == RemotePolicy::ViewOnly {
        (copy("devices.writes.adminViewOnly"), None)
    } else {
        (copy("devices.writes.offCaption"), Some(anchor::DEVICE_WRITES))
    };
    Some(conflict(t, "remote-access-devices-writes", reason, cause).w_full().px(16.0).py(10.0))
}

/// The device's 6-digit code to compare, bold: the live `device.paired` one, else an input
/// for the code the device shows.
fn code_slot(s: &State, t: &'static Tokens, device: &DevicePublic, label: String) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    if let Some(code) = s.device_trust.list.pending_approval_codes.get(&id) {
        return text(model::device_changes::format_approval_code(code))
            .key(format!("remote-access-request-code-{id}"))
            .font(mono(12.0, 600.0, 16.0))
            .color(c.foreground);
    }
    let empty = rune::TextEdit::new("");
    let edit = s.device_trust.manual_codes.get(&id).unwrap_or(&empty);
    let edit_id = id.clone();
    let change_id = id.clone();
    text_input(edit, mono(12.0, 400.0, 16.0))
        .single_line()
        .align_y(rune::Align::Center)
        .key(format!("device-manual-code-{id}"))
        .label(label)
        .placeholder("6-digit code".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w(128.0)
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.input)
        .disabled(s.device_trust.list.is_busy(&id))
        .on_edit_menu(move |s: &mut State| s.manual_code_edit(&edit_id))
        .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&change_id))
}

/// The refusal of the last action on this device, if any.
fn action_error(s: &State, t: &'static Tokens, id: &str) -> Option<El> {
    let (_, message) = s.device_trust.list.action_error.as_ref().filter(|(err_id, _)| err_id == id)?;
    Some(text(*message).role("alert").font(sans(12.0, 400.0, 16.0)).color(t.colors.destructive).wrap())
}

/// A request row: warning wash, the words, then its buttons.
fn request(t: &'static Tokens, id: &str, words: El, buttons: Vec<El>) -> El {
    row()
        .key(format!("remote-access-request-{id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .fill(t.colors.warning.alpha(0.06))
        .child(words)
        .child(row().gap(6.0).items_center().children(buttons))
}

/// A device asking to join: "{device} wants to join. It should show {code}.", then Allow, full
/// control · View only · Deny. Allow waits for the six digits; an administrator view-only
/// policy leaves only View only.
fn join_row(s: &State, t: &'static Tokens, device: &DevicePublic) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let busy = s.device_trust.list.is_busy(&id);
    let line = copy("request.line");
    let (before, after) = line.split_once("{code}").unwrap_or((line, ""));
    let vars = [("device", device.name.as_str())];
    let words_line = row()
        .key(format!("remote-access-request-line-{id}"))
        .gap(4.0)
        .items_center()
        .flex_wrap()
        .child(icon(glyph("AlertTriangle"), 14.0).color(c.warning).a11y_hidden())
        .child(text(fill_text(before, &vars).trim_end().to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).wrap())
        .child(code_slot(s, t, device, format!("Approval code for {}", device.name)))
        .child(text(fill_text(after, &vars)).font(sans(12.0, 500.0, 16.0)).color(c.foreground));
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(words_line).children(action_error(s, t, &id));
    let ready = s.effective_approval_code(&id).len() == 6;
    let admin_view_only = s.device_trust_policy() == RemotePolicy::ViewOnly;
    let (full_id, view_id, deny_id) = (id.clone(), id.clone(), id.clone());
    let buttons = vec![
        small(t, copy("request.allowFull"), ButtonVariant::Secondary, busy || !ready || admin_view_only, format!("device-allow-full-{id}"), move |s: &mut State| {
            s.allow_device(&full_id, DeviceAccess::FullControl)
        }),
        small(t, copy("request.allowView"), ButtonVariant::Secondary, busy || !ready, format!("device-allow-view-{id}"), move |s: &mut State| {
            s.allow_device(&view_id, DeviceAccess::ViewOnly)
        }),
        small(t, copy("request.deny"), ButtonVariant::Ghost, busy, format!("device-reject-{id}"), move |s: &mut State| s.reject_device(&deny_id)),
    ];
    request(t, &id, words, buttons)
}

/// (H2) An approved view-only device that signed in through Troupe Connect and asks to make
/// changes: "Check that {device} shows {code}.", then Approve (full control) or Deny.
fn change_row(s: &State, t: &'static Tokens, device: &DevicePublic) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let busy = s.device_trust.list.is_busy(&id);
    let title = row()
        .gap(6.0)
        .items_center()
        .child(icon(glyph("AlertTriangle"), 14.0).color(c.warning).a11y_hidden())
        .child(text(fill("devices.request.title", &[("device", &device.name)])).font(sans(12.0, 500.0, 16.0)).color(c.foreground).wrap());
    let line = copy("devices.request.code");
    let (before, after) = line.split_once("{code}").unwrap_or((line, ""));
    let vars = [("device", device.name.as_str())];
    let check = row()
        .gap(4.0)
        .items_center()
        .flex_wrap()
        .child(muted(t, fill_text(before, &vars)))
        .child(code_slot(s, t, device, model::device_changes::changes_code_label(&device.name)))
        .child(muted(t, after.to_owned()));
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(check).children(action_error(s, t, &id));
    let ready = s.effective_approval_code(&id).len() == 6;
    let (approve_id, deny_id) = (id.clone(), id.clone());
    let buttons = vec![
        small(t, copy("devices.request.approve"), ButtonVariant::Secondary, busy || !ready, format!("device-approve-{id}"), move |s: &mut State| {
            s.approve_device(&approve_id, DeviceAccess::FullControl)
        }),
        small(t, copy("devices.request.deny"), ButtonVariant::Ghost, busy, format!("device-reject-{id}"), move |s: &mut State| s.reject_device(&deny_id)),
    ];
    request(t, &id, words, buttons)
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

/// A device's access menu: its access as a button, opening Full control and View only. Off
/// while devices can only watch; Full control is off under an administrator view-only policy.
/// Lowering this device to View only still asks first (`request_device_access_change`).
fn access_menu(s: &State, t: &'static Tokens, device: &DevicePublic, layer: &mut Vec<El>) -> El {
    let id = &device.id;
    let writes = s.remote_access_writes();
    let shown = shown_device_access(device.access, writes);
    let word = copy(if shown == DeviceAccess::FullControl { "approve.full" } else { "approve.view" });
    let menu_key = format!("remote-access-device-access-{id}");
    let disabled = s.device_trust.list.is_busy(id) || writes != Some(true);
    let open_key = menu_key.clone();
    let trigger = small(t, word, ButtonVariant::Secondary, disabled, format!("device-access-{id}"), move |s: &mut State| s.overlays.open(open_key.clone()))
        .child(icon(glyph("ChevronDown"), 12.0).color(t.colors.foreground).a11y_hidden())
        .label(format!("Access for {}: {word}", device.name));
    let admin_view_only = s.device_trust_policy() == RemotePolicy::ViewOnly;
    let choice = |access: DeviceAccess, label: &str, description: &str| {
        let target = device.clone();
        let close_key = menu_key.clone();
        MenuItem::new(copy(label))
            .description(copy(description))
            .checked(shown == access)
            .disabled(access == DeviceAccess::FullControl && admin_view_only)
            .on_select(move |s: &mut State| {
                s.close(&close_key);
                if target.access != access {
                    s.request_device_access_change(target.clone());
                }
            })
    };
    let close_key = menu_key.clone();
    Menu::new(menu_key.clone())
        .name(format!("Access for {}", device.name))
        .width(280.0)
        .placement(Placement::BottomEnd)
        .open(s.overlays.is_open(&menu_key))
        .on_close(move |s: &mut State| s.close(&close_key))
        .item(choice(DeviceAccess::FullControl, "approve.full", "approve.full.description"))
        .item(choice(DeviceAccess::ViewOnly, "approve.view", "approve.view.description"))
        .build(t, layer, trigger)
}

/// One approved device: icon, name, This device tag, meta line, access menu and `…` menu.
fn device_row(s: &State, t: &'static Tokens, device: &DevicePublic, layer: &mut Vec<El>, phone: bool) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let now_ms = s.device_trust_now_ms();
    let is_current = s.device_trust.list.current_device_id.as_deref() == Some(id.as_str());
    let busy = s.device_trust.list.is_busy(&id);
    let mut title = row().gap(8.0).items_center().child(text(device.name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate());
    if is_current {
        title = title.child(tag(t, format!("device-this-{id}"), copy("devices.thisDevice")));
    }
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(muted(t, device_meta(s, device, now_ms)).key(format!("remote-access-device-meta-{id}")));
    // A device asking to make changes shows its error on its request row instead (React).
    if !device.changes_requested {
        words = words.children(action_error(s, t, &id));
    }
    let menu_key = format!("remote-access-device-menu-{id}");
    let trigger = Button::icon_only(glyph("MoreHorizontal"), format!("More for {}", device.name), ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .disabled(busy)
        .build(t)
        .key(format!("remote-access-device-more-{id}"));
    let trigger = if busy {
        trigger
    } else {
        let menu_key = menu_key.clone();
        trigger.on_press(move |s: &mut State| s.overlays.open(menu_key.clone()))
    };
    let close_key = menu_key.clone();
    let select_key = menu_key.clone();
    let target = device.clone();
    let more = Menu::new(menu_key.clone())
        .width(176.0)
        .placement(Placement::BottomEnd)
        .open(s.overlays.is_open(&menu_key))
        .on_close(move |s: &mut State| s.close(&close_key))
        .item(MenuItem::new(copy("devices.menu.remove")).destructive().on_select(move |s: &mut State| {
            s.close(&select_key);
            s.request_revoke_device(target.clone());
        }))
        .build(t, layer, trigger);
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
        .child(row().gap(6.0).items_center().child(access_menu(s, t, device, layer)).child(more))
}

/// "{n} devices not seen in 30 days" with Show (the devices under it, for this visit) and
/// Remove all (asks first; History can restore them). While the list is folded, a device that
/// failed to go says why under the row; shown, its own row does.
fn stale_rows(s: &State, t: &'static Tokens, stale: &[DevicePublic], layer: &mut Vec<El>, phone: bool) -> Vec<El> {
    if stale.is_empty() {
        return Vec::new();
    }
    let n = stale.len().to_string();
    let shown = s.remote_access.stale_shown;
    let mut actions = row().gap(6.0).items_center();
    if !shown {
        actions = actions.child(small(t, copy("devices.stale.show"), ButtonVariant::Ghost, false, "remote-access-devices-stale-show".into(), |s: &mut State| {
            s.remote_access_show_stale()
        }));
    }
    let busy = stale.iter().any(|d| s.device_trust.list.is_busy(&d.id));
    let remove_all = fill("devices.stale.removeAll", &[("n", &n)]);
    ConfirmDialog::new(STALE_CONFIRM, format!("{remove_all}?"), copy("devices.removed.body"))
        .variant(ConfirmVariant::Danger)
        .confirm_label(remove_all.clone())
        .cancel_label("Cancel")
        .open(s.overlays.is_open(STALE_CONFIRM))
        .on_cancel(|s: &mut State| s.remote_access_cancel_remove_stale())
        .on_confirm(|s: &mut State| s.remote_access_confirm_remove_stale())
        .build(t, layer);
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(text(fill("devices.stale", &[("n", &n)])).font(sans(12.0, 500.0, 16.0)).color(t.colors.foreground).wrap());
    let failed = s.device_trust.list.action_error.as_ref().filter(|(id, _)| !shown && stale.iter().any(|d| &d.id == id));
    if let Some((_, message)) = failed {
        words = words.child(text(*message).key("remote-access-devices-stale-error").role("alert").font(sans(12.0, 400.0, 16.0)).color(t.colors.destructive).wrap());
    }
    actions = actions.child(small(t, &remove_all, ButtonVariant::Secondary, busy, "remote-access-devices-stale-remove-all".into(), |s: &mut State| {
        s.remote_access_remove_stale()
    }));
    let head = row()
        .key("remote-access-devices-stale")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .child(words)
        .child(actions);
    let mut rows = vec![head];
    if shown {
        rows.extend(stale.iter().map(|d| device_row(s, t, d, layer, phone)));
    }
    rows
}

/// "{n} devices still use an old access link", warning-tinted, with Rotate token where this
/// client reaches the host's listeners (the host's own window).
fn legacy_row(s: &State, t: &'static Tokens, legacy: &[DevicePublic]) -> Option<El> {
    if legacy.is_empty() {
        return None;
    }
    let c = &t.colors;
    let rotation = &s.remote_access.rotation;
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(fill("devices.legacyGroup.title", &[("n", &legacy.len().to_string())])).font(sans(12.0, 500.0, 16.0)).color(c.warning).wrap())
        .child(muted(t, copy("devices.legacyGroup.body")));
    if let Some(error) = &rotation.error {
        words = words.child(toned_notice(t, "remote-access-rotate-token-error", Tone::Danger, error));
    }
    let mut r = row()
        .key("remote-access-devices-legacy")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .fill(c.warning.alpha(0.06))
        .child(words);
    if s.lan_row_shown() {
        r = r.child(small(t, copy("devices.legacyGroup.action"), ButtonVariant::Secondary, rotation.saving, "remote-access-rotate-token".into(), |s: &mut State| {
            s.rotate_server_token()
        }));
    }
    Some(r)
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

fn empty_state(t: &Tokens) -> El {
    let c = &t.colors;
    col()
        .key("device-trust-empty")
        .w_full()
        .px(24.0)
        .py(24.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph("Smartphone"), 20.0).color(c.muted_foreground).a11y_hidden())
        .child(text(copy("devices.empty.title")).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
        .child(muted(t, copy("devices.empty.body")).align(rune::Align::Center).max_w(384.0))
}

/// Devices: one card (see the module docs), "{n} active" beside the title once the list loads.
pub(crate) fn devices(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let policy = s.device_trust_policy();
    let list = &s.device_trust.list;
    let policy_off = policy == RemotePolicy::Off || list.error_kind == Some(DeviceTrustErrorKind::PolicyOff);
    let title = copy("devices.title");
    if policy_off {
        let notice = toned_notice(t, "device-trust-policy-off", Tone::Info, copy("devices.adminOff"));
        return stacked(t, anchor::DEVICES, title, "", vec![notice]);
    }
    if policy == RemotePolicy::Unresolved {
        let body = card(t, "remote-access-devices-unresolved", vec![spinner_row(t, "device-trust-policy-unresolved", model::device_trust::copy::CHECKING_REMOTE_POLICY)]);
        return stacked(t, anchor::DEVICES, title, "", vec![body]);
    }
    let sorted = list.sorted_devices();
    let groups = group_devices(&sorted, s.device_trust_now_ms(), list.current_device_id.as_deref());
    let approved = |d: &&DevicePublic| device_display_state(d) == DeviceDisplayState::Approved;

    let mut rows = vec![crate::settings_remote_access_approval::approval_row(s, t)];
    rows.extend(writes_conflict(s, t));
    let mut after = Vec::new();
    if list.loading {
        rows.push(spinner_row(t, "device-trust-loading", "Loading paired devices"));
    } else if let Some(message) = list.error_message {
        let retry = (list.error_kind != Some(DeviceTrustErrorKind::NotAllowed))
            .then(|| small(t, "Try again", ButtonVariant::Secondary, false, "device-trust-retry".into(), |s: &mut State| s.refresh_devices()));
        after.push(col().key("device-trust-error").w_full().child(toned_notice_with(t, "device-trust-error-notice", Tone::Danger, message, retry)));
    } else {
        let pending = groups.active.iter().filter(|d| device_display_state(d) == DeviceDisplayState::Pending);
        rows.extend(pending.map(|d| join_row(s, t, d)));
        rows.extend(groups.active.iter().filter(approved).filter(|d| d.changes_requested).map(|d| change_row(s, t, d)));
        rows.extend(groups.active.iter().filter(approved).map(|d| device_row(s, t, d, layer, phone)));
        rows.extend(stale_rows(s, t, &groups.stale, layer, phone));
        rows.extend(legacy_row(s, t, &groups.legacy));
        rows.extend(crate::device_trust_removed::history_rows(s, t, &sorted));
        if groups.active.is_empty() && groups.stale.is_empty() && groups.legacy.is_empty() && groups.removed_count == 0 {
            rows.push(empty_state(t));
        }
    }
    let mut content = vec![card(t, "remote-access-devices-card", rows)];
    content.extend(after);
    content.extend(crate::settings_remote_access_approval::approval_error(s, t));
    let loaded = list.has_loaded && !list.loading && list.error_message.is_none();
    let meta = if loaded { fill("devices.active", &[("n", &groups.active.iter().filter(approved).count().to_string())]) } else { String::new() };
    stacked(t, anchor::DEVICES, title, &meta, content)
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
    // The conflict line sits under the card, not in it: Rune swallows presses under a disabled
    // ancestor, and a radio's children are presentational to assistive technology.
    let mut conflict = None;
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
        conflict = Some(line);
    } else if s.remote_access_pairing_shown() {
        pair_body.push(col().key("remote-access-pair-panel").w_full().child(crate::device_trust_view::pairing_panel(s, t, phone)));
    }
    let mut pair = choice_card(t, "remote-access-add-pair", pair_title, choice == Some(AddChoice::Pair), blocked.is_some(), pair_body);
    if blocked.is_none() {
        pair = pair.on_press(|s: &mut State| s.remote_access_choose(AddChoice::Pair));
    }

    let mut body = col().key("remote-access-add-device-body").w_full().gap(10.0).child(github).child(pair);
    if let Some(line) = conflict {
        body = body.child(line);
    }
    Dialog::new(ADD_DEVICE, copy("addDevice.title"))
        .child(body)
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
