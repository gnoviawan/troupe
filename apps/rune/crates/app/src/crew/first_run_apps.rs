//! First run's last step: which apps each new member may use, the projects the crew knows, then alerts
//! and the phone. It only shows what the host and this device can do.

use model::crew::member_string_list;
use model::settings::mcp;
use rune::{El, col, el, icon, row};
use serde_json::Value;
use theme::Tokens;
use ui::overlay::{Menu, MenuItem};
use ui::settings::{StatusTone, card};
use ui::{Button, ButtonSize, ButtonVariant};

use super::apps_view::{cancel_sign_in, quiet, said, sign_in, sign_in_error, tile, tone_of, waiting};
use super::first_run_view::{button_size, footer, heading, named, note, phone_foot, state_word};
use crate::State;
use crate::notify::Permission;
use crate::push_state::PushStatus;
use crate::settings_mcp::{enabled, id_of};

/// Overlay key of the "who may use it" menu.
const WHO_MENU: &str = "crew-first-run-who";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

pub(super) fn small_button(t: &'static Tokens, key: &str, label: &str, phone: bool, press: impl Fn(&mut State) + 'static) -> El {
    let button = Button::new(label).variant(ButtonVariant::Secondary).size(button_size(phone, ButtonSize::Xs)).build(t).key(key.to_owned());
    button.on_press(move |s: &mut State| press(s))
}

/// The step, and its way on: on a phone that is the page's foot.
pub(super) fn step(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> (El, Option<El>) {
    who_menu(s, t, phone, layer);
    // Moving push from another computer asks first; the settings page that asks is not here.
    crate::push_view::move_confirm(s, t, layer);
    // Adding an app and signing in to one, as on the Apps page.
    crate::settings_mcp_dialog::paste_dialog(s, t, layer);
    crate::mcp_install_view::install_dialog(s, t, phone, s.rail.window_height.get(), layer);
    let head = heading(
        t,
        "Give your crew their apps",
        note(t, "Each of them only sees the apps you give them. Skip any: they ask when they need one.", phone),
    );
    let open = Button::new("Open Crew")
        .size(button_size(phone, ButtonSize::Sm))
        .build(t)
        .key("crew-apps-open")
        .on_press(|s: &mut State| s.finish_crew_first_run());
    let alerts = alert_rows(s, t, phone);
    // From a phone "this computer" is another one.
    let awake = if phone { "Routines need your computer on" } else { "Routines need this computer on" };
    let mut below = col().w_full().gap(8.0);
    if !alerts.is_empty() {
        below = below.child(card(t, "crew-alerts-card", alerts));
    }
    let page = col()
        .gap(18.0)
        .child(head)
        .child(card(t, "crew-apps-card", app_rows(s, t, phone)))
        .children(super::projects::first_run(s, t, phone, layer))
        .child(below.child(note(t, awake, phone).key("crew-alerts-awake").w_full().px(14.0)));
    if phone { (page, Some(phone_foot(t, None, [open]))) } else { (page.child(footer().child(open)), None) }
}

/// Icon or tile, two lines of words, and a control: every row of this step. On a phone the control
/// has the line under the words to itself, so it never lies on them.
pub(super) fn line(key: &str, lead: Option<El>, title: El, detail: Option<El>, end: Option<El>, phone: bool) -> El {
    let words = col().key("words").grow(1.0).min_w(0.0).child(title.w_full()).children(detail.map(El::w_full));
    let first = row().w_full().gap(12.0).items_center().children(lead).child(words);
    let out = if phone {
        col().gap(10.0).justify_center().child(first).children(end.map(El::w_full))
    } else {
        row().gap(12.0).items_center().child(first.w(0.0).grow(1.0)).children(end)
    };
    out.key(key.to_owned()).w_full().min_h(52.0).px(14.0).py(if phone { 12.0 } else { 8.0 })
}

fn app_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let acp = &s.session.chat.acp;
    if !acp.mcp_servers_loaded {
        // A read that ended without the registry failed; until then it is on its way.
        if !acp.mcp_read_pending {
            return vec![line(
                "crew-apps-failed",
                None,
                named(t, "Could not load your apps", phone).wrap(),
                Some(note(t, "You can give them out later from Crew.", phone)),
                Some(small_button(t, "crew-apps-retry", "Try again", phone, |s| s.retry_about_abilities())),
                phone,
            )];
        }
        return vec![row().key("crew-apps-loading").w_full().min_h(52.0).px(14.0).items_center().child(note(t, "Loading the apps…", phone))];
    }
    if let Some(rows) = super::first_run_offers::rows(s, t, phone) {
        return rows;
    }
    acp.mcp_servers.iter().map(|server| app_row(s, t, server, phone)).collect()
}

/// Nothing is in. `compact` under the place of the list, where the row is as tall as the one to
/// all apps that takes its place.
pub(super) fn nothing_yet(t: &'static Tokens, phone: bool, compact: bool) -> El {
    let beside = phone && compact;
    let detail = (!beside).then(|| note(t, "Add email, chat or a sheet, then choose who may use it.", phone));
    let add = small_button(t, "crew-apps-add", "Add apps", phone, |s| s.finish_crew_for_apps());
    let out = line("crew-apps-empty", None, named(t, "No apps yet", phone).wrap(), detail, Some(add), phone && !beside);
    if beside { out.min_h(64.0) } else { out }
}

pub(super) fn app_row(s: &State, t: &'static Tokens, server: &mcp::Object, phone: bool) -> El {
    let acp = &s.session.chat.acp;
    let id = id_of(server).to_owned();
    let name = s.app_title(server);
    let users: Vec<&str> = s
        .crew
        .members
        .iter()
        .filter(|m| member_string_list(m, "mcpServers").iter().any(|app| *app == id))
        .map(|m| m.name.as_str())
        .collect();
    let who = if users.is_empty() { "No one yet".to_owned() } else { format!("For {}", users.join(", ")) };
    let on = enabled(server);
    let probe = acp.mcp_probe_status.get(&id).and_then(Value::as_str);
    let status = mcp::status(on, s.mcp_flag(&acp.mcp_probing, &id), probe);
    let tone = tone_of(status.tone);
    let mut end = row().key("end").gap(12.0).items_center();
    // A phone's line of buttons has no room for the state, so that stands under the name.
    if phone {
        end = end.child(el().grow(1.0));
    }
    let mut under = note(t, who.clone(), phone).key("who");
    if on && s.mcp_flag(&acp.mcp_oauth_connecting, &id) {
        if phone {
            under = waiting(t, phone);
        } else {
            end = end.child(waiting(t, phone));
        }
        end = end.child(cancel_sign_in(t, &id, phone));
    } else {
        let word = state_word(t, tone, said(&status), status.pending, phone);
        if phone {
            let users = quiet(t, phone, format!("· {who}")).key("who").single_line().truncate().shrink().min_w(0.0);
            under = row().gap(4.0).items_center().child(word.shrink_by(0.0)).child(users);
        } else {
            end = end.child(word);
        }
        if on && probe == Some("authRequired") {
            under = sign_in_error(s, t, &id, phone).unwrap_or(under);
            end = end.child(sign_in(s, t, &id, phone));
        }
    }
    let open = id.clone();
    let pick = small_button(t, &format!("crew-apps-who-{id}"), "Choose who", phone, move |s| {
        s.first_run.crew.app = Some(open.clone());
        s.overlays.open(WHO_MENU);
    })
    .label(format!("Choose who may use {name}"));
    line(
        &format!("crew-apps-{id}"),
        Some(tile(s, t, &name, Some(&id), 24.0)),
        named(t, name, phone).single_line().truncate(),
        Some(under),
        Some(end.child(pick)),
        phone,
    )
}

/// The open app's members, each with a check. It stays open, so one visit can pick several.
fn who_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(app) = s.first_run.crew.app.clone().filter(|_| s.overlays.is_open(WHO_MENU)) else { return };
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let mut menu = Menu::new(WHO_MENU).name("Who may use it").min_width(200.0).touch(phone).open(true).on_close(|s: &mut State| s.close(WHO_MENU));
    if s.crew.members.is_empty() {
        menu = menu.item(MenuItem::new("No one on your crew yet").disabled(true));
    }
    for m in &s.crew.members {
        let on = member_string_list(m, "mcpServers").contains(&app);
        let (member, entry) = (m.id.clone(), app.clone());
        menu = menu.item(
            MenuItem::new(m.name.clone())
                .checked(on)
                .disabled(locked)
                .on_select(move |s: &mut State| s.toggle_member_list(&member, "mcpServers", &entry, !on)),
        );
    }
    menu.overlay(t, layer, &format!("crew-apps-who-{app}"));
}

fn alert_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let lead = |name: &str| Some(icon(glyph(name), 14.0).color(t.colors.muted_foreground).a11y_hidden());
    let mut rows = Vec::new();
    let notices = match s.push_status() {
        PushStatus::Native => system_notices(s, t, phone),
        // A browser without push has none to allow.
        PushStatus::Unsupported => None,
        push => Some(push_notices(s, t, push, phone)),
    };
    if let Some((detail, end)) = notices {
        rows.push(line("crew-alerts-notify", lead("Bell"), named(t, "Tell me when someone needs me", phone).wrap(), detail.map(|d| note(t, d, phone)), Some(end), phone));
    }
    if !phone && s.remote_controls_allowed() {
        rows.push(line(
            "crew-alerts-phone",
            lead("Smartphone"),
            named(t, "Approve from my phone", phone),
            Some(note(t, "Scan a code with your phone's camera", phone)),
            Some(small_button(t, "crew-alerts-phone-set-up", "Set up", phone, |s| s.finish_crew_for_phone())),
            phone,
        ));
    }
    rows
}

fn asks_once(phone: bool) -> String {
    if phone { "Your phone asks once." } else { "Your computer asks once for permission" }.to_owned()
}

/// What the notifications row says under its title, and its control.
type Notices = (Option<String>, El);

/// The desktop app's own notifications; none until the system answered, or where it shows none.
fn system_notices(s: &State, t: &'static Tokens, phone: bool) -> Option<Notices> {
    let button = |label: &str| small_button(t, "crew-alerts-allow", label, phone, |s| s.allow_needs_you_notices());
    Some(match s.notify.permission? {
        Permission::Unavailable => return None,
        Permission::NotAsked => (Some(asks_once(phone)), button("Allow notifications")),
        Permission::Denied => {
            let device = if phone { "phone" } else { "computer" };
            (Some(format!("Allow Troupe in your {device}'s notification settings")), state_word(t, StatusTone::Muted, "Off", false, phone))
        }
        Permission::Allowed if s.notifies_needs_you() => (None, state_word(t, StatusTone::Success, "On", false, phone)),
        Permission::Allowed => (Some("Turned off in Settings".to_owned()), button("Turn on")),
    })
}

/// A browser's push notifications.
fn push_notices(s: &State, t: &'static Tokens, push: PushStatus, phone: bool) -> Notices {
    let why = push.disabled_reason(s.push.approval).map(str::to_owned).or_else(|| s.push.error.clone());
    let word = |tone, words: &str, pending| state_word(t, tone, words, pending, phone);
    let end = match push {
        PushStatus::Off => small_button(t, "crew-alerts-push", "Allow notifications", phone, |s| s.push_toggle()),
        PushStatus::Subscribing => word(StatusTone::Muted, "Turning on…", true),
        PushStatus::On => word(StatusTone::Success, "On", false),
        PushStatus::Unsubscribing => word(StatusTone::Muted, "Turning off…", true),
        _ => word(StatusTone::Muted, "Off", false),
    };
    (Some(why.unwrap_or_else(|| asks_once(phone))), end)
}
