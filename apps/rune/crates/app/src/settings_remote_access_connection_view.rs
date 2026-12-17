//! Remote access → How devices connect (#2840 spec section 2.3, Section 6): End-to-end
//! encrypted only directly above Web address, so the conflict between them shows in place
//! (D7). The Web address row is the old Tunnel address card (`settings_tunnel` keeps its
//! state and requests); saving while an address runs restarts only the address.
//!
//! Same Wi-Fi follows Web address on the desktop (`settings_lan`): its state comes from the
//! host-local share read and its switch sends `listeners_set_lan`.

use model::device_trust::RemotePolicy;
use model::remote_access::{anchor, copy, fill};
use rune::{El, col, icon, row};
use serde_json::json;
use theme::Tokens;
use ui::overlay::FieldMenu as _;
use ui::settings::{Tone, card, described, toned_notice};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_remote_access_view::{conflict, glyph, link, muted, row_with, url_line};
use crate::settings_tunnel::MANAGED;

const SELECT: &str = "remote-access-web-address";

fn e2ee_row(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let on = m.host_status.as_ref().is_some_and(|h| h.e2ee_only);
    let signed_out = m.session.is_none();
    let mut lines = vec![muted(t, copy("connection.e2ee.description"))];
    if signed_out && !on {
        lines.push(
            row()
                .key("remote-access-e2ee-signed-out")
                .gap(6.0)
                .items_center()
                .child(muted(t, copy("conflict.signedOut")))
                .child(link(t, copy("thisComputer.reachable.signIn"), "remote-access-e2ee-sign-in").on_press(|s: &mut State| s.troupe_connect_sign_in_oauth())),
        );
    }
    let disabled = m.host_status.is_none() || (signed_out && !on);
    let toggle = ui::Switch::new(on).label(copy("connection.e2ee")).disabled(disabled).build(t).key("remote-access-e2ee-only-switch");
    let toggle = if disabled {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| {
            log::info!("[remote-access] end-to-end encrypted only (on={})", !on);
            s.troupe_connect_update_settings(json!({ "e2eeOnly": !on }));
        })
    };
    let lock = icon(glyph("Lock"), 14.0).color(c.muted_foreground).a11y_hidden();
    row_with(s, t, anchor::E2EE_ONLY, copy("connection.e2ee"), Some(lock), lines, Some(toggle))
}

fn web_address_row(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let state = &s.about.tunnel;
    let name = s.remote_access_name();
    let admin = s.remote_policy_message();
    let relay_only = s.web_address_blocked();
    let disabled = !s.tunnel_allowed() || state.loading || state.busy || state.load_failed || relay_only;
    let mut lines = vec![muted(t, fill("connection.webAddress.description", &[("name", &name)]))];
    if relay_only {
        lines.push(conflict(t, "remote-access-web-address", copy("conflict.e2eeWebAddress"), Some(anchor::E2EE_ONLY)));
    } else if !admin.is_empty() {
        lines.push(muted(t, admin));
    }
    let options = state.web_address_options();
    let labels: Vec<&str> = options.iter().map(|(key, _)| copy(key)).collect();
    let select = ui::overlay::Select::new(format!("select-{SELECT}"), &labels)
        .value(Some(state.web_address_index()))
        .label(copy("connection.webAddress"))
        .width(if phone { 200.0 } else { 240.0 })
        .height(if phone { 44.0 } else { 32.0 })
        .text_size(12.0)
        .touch(phone)
        .open(s.settings_ui.select == Some(SELECT))
        .on_open(|s: &mut State| s.open_select(SELECT))
        .on_pick(|s: &mut State, i| {
            s.close_select();
            let t = &s.about.tunnel;
            if s.tunnel_allowed() && !t.busy && !t.loading && !t.load_failed && !s.web_address_blocked() {
                s.about.tunnel.pick_web_address(i);
            }
        })
        .on_close(|s: &mut State| s.close_select())
        .build(t, layer)
        .disabled(disabled);

    // Under the row: the running address, the chosen mode's fields, then Save.
    let mut below = col().key("remote-access-web-address-body").w_full().px(16.0).pb(12.0).gap(8.0);
    let mut has_below = false;
    if let Some(url) = state.running.then(|| state.status.as_ref().and_then(|v| v["tunnel"].as_str())).flatten().filter(|_| !relay_only && !state.dirty) {
        let url = url.to_owned();
        let copied = url.clone();
        below = below.child(url_line(t, "remote-access-web-address-url", &url, copy("connection.webAddress.copy"), move |_s: &mut State, tx: &mut rune::Tx| {
            log::info!("[remote-access] copied the web address");
            tx.copy(copied.clone());
        }));
        has_below = true;
    }
    if state.loading {
        below = below.child(muted(t, "Loading tunnel address"));
        has_below = true;
    }
    if !state.web_address_off() && !relay_only {
        if let Some(reason) = state.connect_unavailable.filter(|_| state.mode == MANAGED) {
            below = below.child(muted(t, reason));
        }
        macro_rules! field {
            ($label:expr, $member:ident) => {
                let control = ui::panel_field(t, &state.$member, $label, phone).disabled(disabled);
                let control = if disabled {
                    control
                } else {
                    control
                        .key(concat!("tunnel-", stringify!($member)))
                        .on_edit_menu(|s: &mut State| &mut s.about.tunnel.$member)
                        .on_input_change(|s: &mut State, _| s.about.tunnel.dirty = true)
                };
                below = below.child(muted(t, $label)).child(control);
            };
        }
        if state.mode == 1 {
            field!("Tunnel ID", id);
            field!("Credentials file path", credentials);
            field!("Hostname", hostname);
            below = below.child(muted(t, "Provision DNS and Cloudflare credentials on the host. Enter only the file path."));
        } else if state.mode == 2 {
            field!("HTTPS URL", url);
            below = below.child(muted(t, "Route this address to the host before saving."));
        }
        if let Some(preview) = state.preview().filter(|_| state.dirty) {
            below = below.child(muted(t, preview));
        }
        if state.dirty {
            let save = Button::new(if state.busy { "Saving…" } else { copy("connection.webAddress.save") })
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(disabled)
                .build(t)
                .key("remote-access-web-address-save")
                .on_press(|s: &mut State| s.save_tunnel());
            let mut foot = row().gap(8.0).items_center().child(save);
            if state.running {
                foot = foot.child(muted(t, copy("connection.webAddress.restartCaption")));
            }
            below = below.child(foot);
        }
        has_below = true;
    }
    // Off picked while an address runs (desktop): Save stops it.
    if state.off_picked && !relay_only {
        let save = Button::new(if state.busy { "Saving…" } else { copy("connection.webAddress.save") })
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .disabled(disabled)
            .build(t)
            .key("remote-access-web-address-save")
            .on_press(|s: &mut State| s.save_tunnel());
        below = below.child(save);
        has_below = true;
    }
    if let Some(error) = &state.error {
        below = below.child(muted(t, error.clone()).color(c.destructive).role("alert"));
        if !state.busy {
            below = below.child(
                Button::new("Try again")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("remote-access-web-address-retry")
                    .on_press(|s: &mut State| s.load_tunnel()),
            );
        }
        has_below = true;
    }
    if state.success {
        below = below.child(muted(t, "Tunnel address saved").role("status"));
        has_below = true;
    }
    let globe = icon(glyph("Globe"), 14.0).color(c.muted_foreground).a11y_hidden();
    let top = row_with(s, t, anchor::WEB_ADDRESS, copy("connection.webAddress"), Some(globe), lines, Some(select));
    if has_below { col().key("remote-access-web-address-row").w_full().child(top).child(below) } else { top }
}

/// Same Wi-Fi (React `ConnectionGroup` `lan`): the description names the LAN address while it
/// runs; a failed change shows under the row until it is tried again.
fn lan_row(s: &State, t: &'static Tokens) -> El {
    let lan = &s.about.tunnel.lan;
    let on = lan.on();
    let line = match &lan.url {
        Some(url) => fill("connection.lan.description", &[("lanUrl", url)]),
        None => copy("connection.lan.descriptionOff").to_owned(),
    };
    let mut lines = vec![muted(t, line)];
    if let Some(error) = &lan.error {
        lines.push(toned_notice(t, "remote-access-lan-error", Tone::Danger, error).role("alert"));
    }
    let toggle = ui::Switch::new(on).label(copy("connection.lan")).disabled(lan.saving).build(t).key("remote-access-lan-switch");
    let toggle = if lan.saving { toggle } else { toggle.on_press(move |s: &mut State| s.set_lan(!on)) };
    row_with(s, t, anchor::LAN, copy("connection.lan"), None, lines, Some(toggle))
}

/// Section 6: How devices connect.
pub(crate) fn connection(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let title = copy("connection.title");
    let description = copy("connection.description");
    if s.device_trust_policy() == RemotePolicy::Off {
        let notice = toned_notice(t, "remote-access-connection-admin-off", Tone::Info, copy("conflict.adminOff"));
        return described(t, anchor::CONNECTION, title, description, vec![], vec![notice]);
    }
    let mut rows = vec![e2ee_row(s, t), web_address_row(s, t, phone, layer)];
    if s.lan_row_shown() {
        rows.push(lan_row(s, t));
    }
    described(t, anchor::CONNECTION, title, description, vec![], vec![card(t, "remote-access-connection-card", rows)])
}
