//! The side sheet of an installed app (its state, its sign-in and who can use it), the lines that
//! keep a technical reason one press away, and what Crew draws over its pages.

use model::crew_apps::things;
use model::crew_room_words::name_list;
use model::settings::mcp::Object;
use rune::{El, col, el, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::ButtonVariant;
use ui::overlay::{ConfirmDialog, ConfirmVariant, Sheet};

use super::apps::{AppState, Asking};
use super::apps_view::{NOBODY_USES, SIGN_IN_FAILED, button, cancel_sign_in, line_of, quiet, sign_in, state_mark, tile, waiting, who_can_use, words};
use super::form_rows::{disclosure, pressed, removes};
use super::rule_sheet::part;
use crate::State;
use crate::settings_mcp::id_of;

const SHEET: f32 = 420.0;

/// The app and rule sheets over Crew, and the MCP dialogs wherever Settings is not drawing them:
/// a dialog opened in Crew stays on screen when a shortcut switches to Code.
pub(crate) fn layer(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), layer: &mut Vec<El>) {
    if s.overlays.is_open(crate::settings_view::APP) {
        return;
    }
    if s.crew_apps_open()
        && let Some(server) = s.crew_apps.sheet.as_deref().and_then(|id| s.mcp_servers().iter().find(|server| id_of(server) == id))
    {
        sheet(s, t, server, phone.then_some(window.0), layer);
    }
    crate::settings_mcp_dialog::server_dialog(s, t, phone, window.1, layer);
    crate::settings_mcp_dialog::paste_dialog(s, t, layer);
    crate::mcp_install_view::install_dialog(s, t, phone, window.1, layer);
    super::rule_sheet::layer(s, t, phone.then_some(window.0), layer);
    super::known_addresses_view::layer(s, t, phone.then_some(window.0), layer);
    super::skill_sheet::layer(s, t, phone.then_some(window), layer);
    super::projects::layer(s, t, phone.then_some(window), layer);
    super::another_ai_view::layer(s, t, phone.then_some(window), layer);
}

/// An installed app: its state, its sign-in, and who can use it.
fn sheet(s: &State, t: &'static Tokens, server: &Object, phone: Option<f32>, layer: &mut Vec<El>) {
    let c = &t.colors;
    let touch = phone.is_some();
    let id = id_of(server);
    let name = s.app_title(server);
    let rail = if s.layout.record.rail_expanded { s.layout.record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    // The sheet's title has the name, so the head has only what the app is for.
    let head = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(tile(s, t, &name, Some(id), 32.0))
        .child(quiet(t, touch, line_of(s, server)).wrap().grow(1.0).min_w(0.0));
    let who = part("crew-app-sheet-who").gap(12.0)
        .child(text("Who can use it").font(words(touch, 500.0)).color(c.foreground).role("heading"))
        .child(who_can_use(s, t, id, &name, touch));
    let more = button(t, "crew-app-sheet-settings", "More in Troupe's settings", ButtonVariant::Ghost, false, touch)
        .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE)));
    let off = s.crew_apps_view_only().is_some();
    let remove = removes(t, "Remove app…", off, touch).key("crew-app-remove");
    let remove = pressed(remove, off, |s| s.crew_apps.asking = Some(Asking::Remove));
    Sheet::new("crew-app-sheet", name.clone())
        .pane(phone.unwrap_or(SHEET))
        .touch(touch)
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .child(part("crew-app-sheet-about").gap(12.0).child(head).child(status_line(s, t, server, touch)).children(trouble(s, t, server, &name, touch)))
        .child(who)
        .child(part("crew-app-sheet-remove").items_start().child(remove))
        // Its words start where the page's do.
        .footer(more.ml(if touch { -16.0 } else { -8.0 }))
        .open(true)
        .on_close(State::close_app_sheet)
        .build(t, layer);
    question(s, t, id, &name, touch, layer);
}

/// What the sheet asks before the app goes, or before its sign-in goes, for everybody who has it.
fn question(s: &State, t: &'static Tokens, id: &str, name: &str, phone: bool, layer: &mut Vec<El>) {
    let Some(asking) = s.crew_apps.asking else { return };
    let mut who: Vec<&str> = s.app_users(id).iter().map(|m| m.name.as_str()).collect();
    who.push("your chats in Code");
    let who = name_list(&who);
    let stops = super::routine_app::stops_without(s, id);
    let (title, message, yes) = match asking {
        Asking::Remove => (
            format!("Remove {name}?"),
            format!("This takes it away from {who}. A chat that is open now may still use it for a while.{stops}"),
            "Remove app",
        ),
        Asking::SignOut => (
            format!("Sign out of {name}?"),
            format!("This sign-in is for everybody. It ends for {who}, until you sign in again. A chat that is open now keeps it until it starts again.{stops}"),
            "Sign out",
        ),
    };
    let id = id.to_owned();
    ConfirmDialog::new("crew-app-ask", title, message)
        .variant(ConfirmVariant::Danger)
        .confirm_label(yes)
        .phone(phone)
        .open(true)
        .on_cancel(|s: &mut State| s.crew_apps.asking = None)
        .on_confirm(move |s: &mut State| match asking {
            Asking::Remove => {
                s.close_app_sheet();
                s.remove_mcp_server(&id);
            }
            Asking::SignOut => {
                s.crew_apps.asking = None;
                s.disconnect_mcp(&id);
            }
        })
        .build(t, layer);
}

/// The state in words, and the one thing to do about it.
fn status_line(s: &State, t: &'static Tokens, server: &Object, phone: bool) -> El {
    let id = id_of(server).to_owned();
    let acp = &s.session.chat.acp;
    let state = s.app_state(server);
    let off = s.crew_apps_view_only().is_some();
    let mut out = row().key("crew-app-sheet-status").w_full().min_h(28.0).gap(8.0).items_center();
    if state == AppState::Waiting {
        return out.child(waiting(t, phone)).child(el().grow(1.0)).child(cancel_sign_in(t, &id, phone));
    }
    out = out.child(state_mark(t, state, phone));
    if state == AppState::On
        && let Some(tools) = acp.mcp_tools.get(&id).and_then(Value::as_array)
    {
        let users = s.app_users(&id);
        let line = match users.as_slice() {
            [] => NOBODY_USES.to_owned(),
            [only] => format!("{} can do {} with it", only.name, things(tools.len())),
            _ => format!("Your crew can do {} with it", things(tools.len())),
        };
        out = out.child(quiet(t, phone, line).key("crew-app-things").wrap().shrink().min_w(0.0));
    }
    out = out.child(el().grow(1.0));
    match state {
        AppState::SignIn => out.child(sign_in(s, t, &id, phone)),
        AppState::Off => out.child(button(t, "crew-app-turn-on", "Turn on", ButtonVariant::Secondary, off, phone).on_press(move |s: &mut State| s.toggle_mcp_server(&id, true))),
        AppState::Unreachable => {
            out.child(button(t, "crew-app-check", "Try again", ButtonVariant::Secondary, off, phone).on_press(move |s: &mut State| s.acp_step(model::acp::Event::ProbeMcpServer(id.clone()))))
        }
        _ if s.mcp_flag(&acp.mcp_oauth_connected, &id) => {
            let sign_out = button(t, "crew-app-sign-out", "Sign out…", ButtonVariant::Secondary, off, phone);
            out.child(pressed(sign_out, off, |s| s.crew_apps.asking = Some(Asking::SignOut)))
        }
        _ => out,
    }
}

/// What is wrong in plain words, with the server's own words under Details.
fn trouble(s: &State, t: &'static Tokens, server: &Object, name: &str, phone: bool) -> Option<El> {
    let id = id_of(server);
    let (plain, raw) = match s.app_state(server) {
        AppState::SignIn => (SIGN_IN_FAILED.to_owned(), s.mcp_ui.sign_in_errors.get(id)?.as_str()),
        AppState::Unreachable => {
            let raw = s.session.chat.acp.mcp_probe_error.get(id).and_then(Value::as_str).unwrap_or_default();
            (no_answer(s, id, name).unwrap_or_else(|| format!("{name} does not answer.")), raw)
        }
        _ => return None,
    };
    Some(problem(s, t, id, plain, raw, phone))
}

/// What the last check of `app` came to when it did not get to the computer. The app was not asked then,
/// so nothing is said of it.
pub(super) fn no_answer(s: &State, id: &str, app: &str) -> Option<String> {
    s.mcp_ui.unasked.contains(id).then(|| format!("Your computer did not answer, so {app} is not checked."))
}

/// `plain` in red, and `raw`, the technical reason, one press away.
pub(super) fn problem(s: &State, t: &'static Tokens, of: &str, plain: String, raw: &str, phone: bool) -> El {
    let line = text(plain).key("crew-app-problem").role("alert").font(words(phone, 400.0)).color(t.colors.destructive).wrap();
    let more = (!raw.is_empty()).then(|| {
        let body = quiet(t, phone, raw).wrap_anywhere().key("crew-app-raw");
        details(s, t, &format!("problem {of}"), "Details", false, body, phone)
    });
    col().w_full().gap(4.0).child(line).children(more)
}

/// A line that shows `body` when it is pressed. `of` tells one from another.
pub(super) fn details(s: &State, t: &'static Tokens, of: &str, label: &str, at_first: bool, body: El, phone: bool) -> El {
    let open = s.details_open(of, at_first);
    let key = of.to_owned();
    let head = disclosure(t, "crew-app-details", label, open, phone).on_press(move |s: &mut State| s.set_details(&key, !open));
    col().w_full().gap(8.0).child(row().w_full().child(head)).children(open.then_some(body))
}
