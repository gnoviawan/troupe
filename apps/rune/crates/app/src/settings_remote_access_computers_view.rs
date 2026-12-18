//! Remote access → Your computers (build contract 2026-12-18, mockup `Settings.dc.html`): servers
//! asking to join the account, then this computer (always, once, with Rename and Disconnect in
//! its `…` menu), the account's other computers online then offline, and **+ Add a computer**,
//! which opens the shared Add a computer steps (`add_computer_view`) in a dialog.
//!
//! Boundary logs record the action only, never names or codes.

use model::device_trust::RemotePolicy;
use model::remote_access::{Status, anchor, computer_order, copy, fill};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, icon, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_remote_access::ADD_COMPUTER;
use crate::settings_remote_access_view::{field, glyph, icon_tile, lamp, max_hosts, muted, pressable, small, stacked, tag};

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

/// A computer's status line: its lamp, then the words.
fn status_line(t: &Tokens, key: String, status: Status, words: String) -> El {
    let mut line = row().gap(6.0).items_center();
    if let Some(lamp) = lamp(t, status.lamp()) {
        line = line.child(lamp);
    }
    line.child(muted(t, words).key(key))
}

/// " · {n} project(s)" for a computer with repositories.
fn projects(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => " · 1 project".to_owned(),
        n => format!(" · {n} projects"),
    }
}

/// A `…` menu keyed `menu_key` on a ghost icon button (`trigger_key`) labelled "More for {name}".
/// The Remote popover's saved computers use it too.
pub(crate) fn more_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>, (menu_key, trigger_key): (String, String), name: &str, disabled: bool, items: Vec<MenuItem>) -> El {
    let trigger = Button::icon_only(glyph("MoreHorizontal"), fill("home.menu.more", &[("name", name)]), ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .disabled(disabled)
        .build(t)
        .key(trigger_key);
    let open_key = menu_key.clone();
    let trigger = pressable(trigger, disabled, move |s: &mut State| s.overlays.open(open_key.clone()));
    let close_key = menu_key.clone();
    let mut menu = Menu::new(menu_key.clone())
        .width(220.0)
        .placement(Placement::BottomEnd)
        .open(s.overlays.is_open(&menu_key))
        .on_close(move |s: &mut State| s.close(&close_key));
    for item in items {
        menu = menu.item(item);
    }
    menu.build(t, layer, trigger)
}

/// This computer's name as an input with Save and Cancel; Enter saves, Escape cancels.
fn rename_form(s: &State, t: &'static Tokens, phone: bool) -> (El, El) {
    let input = field(t, &s.troupe_connect.name_edit, copy("thisComputer.name"), phone)
        .key("remote-access-name-input")
        .autofocus()
        .on_edit(|s: &mut State| &mut s.troupe_connect.name_edit)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.remote_access_rename_save())
        .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            if key.key == Key::Escape {
                s.remote_access_rename_cancel();
                return true;
            }
            false
        });
    let buttons = row()
        .gap(6.0)
        .items_center()
        .child({
            let unchanged = s.remote_access_rename_ready().is_none();
            let save = Button::new(copy("thisComputer.save"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(unchanged)
                .build(t)
                .key("remote-access-save-name");
            pressable(save, unchanged, |s: &mut State| s.remote_access_rename_save())
        })
        .child(small(t, copy("account.cancel"), ButtonVariant::Ghost, "remote-access-cancel-rename").on_press(|s: &mut State| s.remote_access_rename_cancel()));
    (row().w_full().max_w(320.0).child(input), buttons)
}

/// This computer, first and once: its name (or the rename input), This computer tag, lock while
/// end-to-end encrypted only, and its status with its projects.
fn this_computer_row(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let name = s.remote_access_name();
    let host = m.host_status.as_ref();
    let linked = host.is_some_and(|h| h.linked);
    let repos = host.and_then(|h| m.fleet_hosts.iter().find(|f| f.host_id == h.host_id)).map_or(0, |f| f.repos.len());
    let status = s.remote_access_this_status();
    let status = status_line(t, "remote-access-this-computer-status".into(), status, format!("{}{}", status.word(), projects(repos)));
    let (title, actions) = if s.remote_access.renaming {
        rename_form(s, t, phone)
    } else {
        let mut title = row()
            .gap(8.0)
            .items_center()
            .child(text(name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate())
            .child(tag(t, "remote-access-this-computer-tag", copy("thisComputer.tag")));
        if host.is_some_and(|h| h.e2ee_only) {
            title = title.child(icon(glyph("Lock"), 12.0).color(c.muted_foreground).label(copy("computers.lock")));
        }
        let menu_key = "remote-access-this-computer-menu".to_owned();
        let rename_key = menu_key.clone();
        let mut items = vec![MenuItem::new(copy("devices.menu.rename")).on_select(move |s: &mut State| {
            s.close(&rename_key);
            s.remote_access_rename_start();
        })];
        if linked {
            let disconnect_key = menu_key.clone();
            items.push(MenuItem::new(copy("computers.disconnect")).destructive().disabled(m.linking_host).on_select(move |s: &mut State| {
                s.close(&disconnect_key);
                log::info!("[remote-access] disconnecting this computer from the account");
                s.troupe_connect_unlink();
            }));
        }
        let keys = (menu_key, "remote-access-this-computer-more".to_owned());
        (title, more_menu(s, t, layer, keys, &name, false, items))
    };
    row()
        .key(anchor::NAME)
        .role("group")
        .label(name)
        .w_full()
        .px(16.0)
        .py(if phone { 14.0 } else { 12.0 })
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .child(icon_tile(t, "Monitor"))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(title).child(status))
        .child(actions)
}

/// Another computer on the account: Open while online, Disconnect in its `…` menu. Offline, why
/// and when it was last seen.
fn computer_row(s: &State, t: &'static Tokens, host: &model::connect::FleetHostRecord, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let id = host.host_id.clone();
    let status = s.remote_access_host_status(host);
    let mut title = row().gap(8.0).items_center().child(text(host.display_name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate());
    if host.e2ee_only {
        title = title.child(icon(glyph("Lock"), 12.0).color(c.muted_foreground).label(copy("computers.lock")));
    }
    let detail = if host.online {
        format!("{}{}", status.word(), projects(host.repos.len()))
    } else {
        let mut detail = format!("{} · {}", status.word(), copy("popover.open.offline"));
        if host.last_seen_at_ms > 0 {
            let rel = model::device_trust::format_device_last_seen_with(host.last_seen_at_ms, s.device_trust_now_ms(), |ms| crate::ids::short_date_with_year(ms as f64));
            detail = format!("{detail} · {}", fill("devices.lastSeen", &[("rel", &rel)]));
        }
        detail
    };
    let mut actions = row().gap(6.0).items_center();
    if host.online {
        let open_id = id.clone();
        actions = actions.child(
            small(t, copy("computers.open"), ButtonVariant::Secondary, format!("remote-access-computer-open-{id}"))
                .on_press(move |s: &mut State| s.troupe_connect_switch_to_host(&open_id)),
        );
    }
    let menu_key = format!("remote-access-computer-menu-{id}");
    let (select_key, remove_id) = (menu_key.clone(), id.clone());
    let disconnect = MenuItem::new(copy("computers.disconnect")).destructive().on_select(move |s: &mut State| {
        s.close(&select_key);
        s.troupe_connect_remove_fleet_host(&remove_id);
    });
    let removing = s.troupe_connect.removing_hosts.contains(&id);
    let keys = (menu_key, format!("remote-access-computer-more-{id}"));
    actions = actions.child(more_menu(s, t, layer, keys, &host.display_name, removing, vec![disconnect]));
    let tile = if host.managed_hostname.is_none() && host.repos.is_empty() && !host.online { "Server" } else { "Monitor" };
    row()
        .key(format!("remote-access-computer-{id}"))
        .w_full()
        .px(16.0)
        .py(if phone { 14.0 } else { 12.0 })
        .gap(12.0)
        .items_center()
        .child(icon_tile(t, tile))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(status_line(t, format!("remote-access-computer-status-{id}"), status, detail)))
        .child(actions)
}

/// Your computers: shown unless an administrator turned remote access off.
pub(crate) fn computers(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if s.device_trust_policy() == RemotePolicy::Off {
        return None;
    }
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let this_id = m.host_status.as_ref().map(|h| h.host_id.as_str());
    let mut rows = join_rows(s, t, phone);
    rows.push(this_computer_row(s, t, phone, layer));
    if m.session.is_none() {
        rows.push(col().key("remote-access-computers-signed-out").w_full().px(16.0).py(10.0).child(muted(t, copy("popover.open.signedOut"))));
    }
    let others: Vec<&model::connect::FleetHostRecord> = m.fleet_hosts.iter().filter(|h| this_id != Some(h.host_id.as_str())).collect();
    let keyed: Vec<(bool, bool, &str)> = others.iter().map(|h| (false, h.online, h.display_name.as_str())).collect();
    for index in computer_order(&keyed) {
        rows.push(computer_row(s, t, others[index], phone, layer));
    }
    let add = Button::new(copy("popover.addComputer"))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .icon(glyph("Plus"))
        .build(t)
        .key("remote-access-add-computer-button")
        .on_press(|s: &mut State| s.remote_access_add_computer_open());
    rows.push(row().key("remote-access-add-computer-row").w_full().px(10.0).py(8.0).child(add));
    let meta = if m.session.is_some() {
        fill("computers.meta", &[("n", &m.fleet_hosts.len().to_string()), ("max", &max_hosts(s).to_string())])
    } else {
        String::new()
    };
    let mut list = ui::settings::card(t, anchor::COMPUTERS, rows);
    if s.remote_access_pulsing(anchor::COMPUTERS) {
        list = list.border(1.0, c.foreground.alpha(0.24));
    }
    Some(stacked(t, "remote-access-computers-group", copy("computers.title"), &meta, vec![list]))
}

/// The Add a computer dialog: what it does for this computer, the free spots left, and the
/// shared steps (It has a screen, It's a server, I have a link).
pub(crate) fn add_computer_dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.remote_access.add_computer_open {
        return;
    }
    let m = &s.troupe_connect.model;
    let mut body = col().key("remote-access-add-computer-body").w_full().gap(16.0);
    if m.session.is_some() {
        let max = max_hosts(s);
        let left = max.saturating_sub(u32::try_from(m.fleet_hosts.len()).unwrap_or(u32::MAX));
        body = body.child(muted(t, fill("addComputer.spots", &[("left", &left.to_string()), ("max", &max.to_string())])).key("remote-access-add-computer-spots"));
    }
    body = body.child(crate::add_computer_view::add_computer_steps(s, t, phone));
    Dialog::new(ADD_COMPUTER, copy("addComputer.title"))
        .description(fill("addComputer.body", &[("name", &s.remote_access_name())]))
        .child(body)
        .footer(
            Button::new(copy("addComputer.close"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("remote-access-add-computer-close")
                .on_press(|s: &mut State| s.remote_access_add_computer_close()),
        )
        .open(s.overlays.is_open(ADD_COMPUTER))
        .on_close(|s: &mut State| s.remote_access_add_computer_close())
        .build(t, layer);
}
