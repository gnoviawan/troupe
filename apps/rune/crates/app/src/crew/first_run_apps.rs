//! First run's last step: which apps each new member may use, then alerts and the phone. It
//! only shows what the host and this device can do.

use model::crew::member_string_list;
use model::settings::mcp::{self, Tone};
use rune::{El, col, icon, row};
use serde_json::Value;
use theme::Tokens;
use ui::overlay::{Menu, MenuItem};
use ui::settings::{StatusTone, card, letter_tile, status_word};
use ui::{Button, ButtonSize, ButtonVariant};

use super::first_run_view::{heading, named, note};
use crate::State;
use crate::first_run_view::touch;
use crate::notify::Permission;
use crate::push_state::PushStatus;
use crate::settings_mcp::{enabled, id_of, name_of};

/// Overlay key of the "who may use it" menu.
const WHO_MENU: &str = "crew-first-run-who";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn small_button(t: &'static Tokens, key: &str, label: &str, phone: bool, press: impl Fn(&mut State) + 'static) -> El {
    let button = Button::new(label).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t).key(key.to_owned());
    touch(button.on_press(move |s: &mut State| press(s)), phone)
}

pub(super) fn step(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    who_menu(s, t, phone, layer);
    // Moving push from another computer asks first; the settings page that asks is not here.
    crate::push_view::move_confirm(s, t, layer);
    let head = heading(
        t,
        "Give your crew their apps",
        note(t, "Each member only sees the apps you give them. Skip any, they'll ask when they need one.", phone),
    );
    let skip = Button::new("Skip for now")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .build(t)
        .key("crew-apps-skip")
        .on_press(|s: &mut State| s.finish_crew_first_run());
    let open = Button::new("Open Crew")
        .size(ButtonSize::Sm)
        .build(t)
        .key("crew-apps-open")
        .on_press(|s: &mut State| s.finish_crew_first_run());
    col()
        .gap(18.0)
        .child(head)
        .child(card(t, "crew-apps-card", app_rows(s, t, phone)))
        .child(card(t, "crew-alerts-card", alert_rows(s, t, phone)))
        .child(
            row()
                .key("footer")
                .w_full()
                .flex_wrap()
                .gap(8.0)
                .items_center()
                .justify_end()
                .child(touch(skip, phone))
                .child(touch(open, phone)),
        )
}

/// Icon or tile, two lines of words, and a control: every row of this step.
fn line(key: &str, lead: Option<El>, title: El, detail: Option<El>, end: Option<El>) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .flex_wrap()
        .children(lead)
        .child(col().key("words").grow(1.0).min_w(160.0).child(title).children(detail.map(El::w_full)))
        .children(end)
}

fn app_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let acp = &s.session.chat.acp;
    if !acp.mcp_servers_loaded {
        // A read that ended without the registry failed; until then it is on its way.
        if !acp.mcp_read_pending {
            return vec![line(
                "crew-apps-failed",
                None,
                named(t, "Could not load your apps", phone),
                Some(note(t, "You can give them out later from Crew.", phone)),
                Some(small_button(t, "crew-apps-retry", "Try again", phone, |s| s.retry_about_abilities())),
            )];
        }
        return vec![row().key("crew-apps-loading").w_full().min_h(52.0).px(14.0).items_center().child(note(t, "Loading the apps…", phone))];
    }
    if acp.mcp_servers.is_empty() {
        return vec![line(
            "crew-apps-empty",
            None,
            named(t, "No apps yet", phone),
            Some(note(t, "Add email, chat or a sheet, then choose who may use it.", phone)),
            Some(small_button(t, "crew-apps-add", "Add apps", phone, |s| s.finish_crew_for_apps())),
        )];
    }
    acp.mcp_servers.iter().map(|server| app_row(s, t, server, phone)).collect()
}

fn app_row(s: &State, t: &'static Tokens, server: &mcp::Object, phone: bool) -> El {
    let acp = &s.session.chat.acp;
    let id = id_of(server).to_owned();
    let name = name_of(server).to_owned();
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
    let tone = match status.tone {
        Tone::Success => StatusTone::Success,
        Tone::Warning => StatusTone::Warning,
        Tone::Danger => StatusTone::Danger,
        Tone::Muted => StatusTone::Muted,
    };
    let mut end = row().key("end").gap(12.0).items_center().child(status_word(t, "status", tone, status.label, status.pending));
    if on && probe == Some("authRequired") {
        let connecting = s.mcp_flag(&acp.mcp_oauth_connecting, &id);
        let server = id.clone();
        end = end.child(small_button(t, "sign-in", if connecting { "Connecting…" } else { "Sign in" }, phone, move |s| {
            if !s.mcp_flag(&s.session.chat.acp.mcp_oauth_connecting, &server) {
                s.connect_mcp(&server);
            }
        }));
    }
    let open = id.clone();
    let pick = small_button(t, &format!("crew-apps-who-{id}"), "Choose who", phone, move |s| {
        s.first_run.crew.app = Some(open.clone());
        s.overlays.open(WHO_MENU);
    })
    .label(format!("Choose who may use {name}"));
    line(
        &format!("crew-apps-{id}"),
        Some(letter_tile(t, &name, 24.0)),
        named(t, name, phone).single_line().truncate(),
        Some(note(t, who, phone).key("who")),
        Some(end.child(pick)),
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
    let mut rows =
        vec![line("crew-alerts-awake", lead("Clock"), named(t, "Routines need this computer on.", phone), None, None)];
    let notices = match s.push_status() {
        PushStatus::Native => system_notices(s, t, phone),
        // A browser without push has none to allow.
        PushStatus::Unsupported => None,
        push => Some(push_notices(s, t, push, phone)),
    };
    if let Some((detail, end)) = notices {
        rows.push(line("crew-alerts-notify", lead("Bell"), named(t, "Tell me when someone needs me", phone), detail.map(|d| note(t, d, phone)), Some(end)));
    }
    if !phone && s.remote_controls_allowed() {
        rows.push(line(
            "crew-alerts-phone",
            lead("Smartphone"),
            named(t, "Approve from my phone", phone),
            Some(note(t, "Scan a code with your phone's camera", phone)),
            Some(small_button(t, "crew-alerts-phone-set-up", "Set up", phone, |s| s.finish_crew_for_phone())),
        ));
    }
    rows
}

const ASKS_ONCE: &str = "Your computer asks once for permission";

/// What the notifications row says under its title, and its control.
type Notices = (Option<String>, El);

/// The desktop app's own notifications; none until the system answered, or where it shows none.
fn system_notices(s: &State, t: &'static Tokens, phone: bool) -> Option<Notices> {
    let button = |label: &str| small_button(t, "crew-alerts-allow", label, phone, |s| s.allow_needs_you_notices());
    Some(match s.notify.permission? {
        Permission::Unavailable => return None,
        Permission::NotAsked => (Some(ASKS_ONCE.to_owned()), button("Allow notifications")),
        Permission::Denied => {
            (Some("Allow Troupe in your computer's notification settings".to_owned()), status_word(t, "status", StatusTone::Muted, "Off", false))
        }
        Permission::Allowed if s.notifies_needs_you() => (None, status_word(t, "status", StatusTone::Success, "On", false)),
        Permission::Allowed => (Some("Turned off in Settings".to_owned()), button("Turn on")),
    })
}

/// A browser's push notifications.
fn push_notices(s: &State, t: &'static Tokens, push: PushStatus, phone: bool) -> Notices {
    let why = push.disabled_reason(s.push.approval).map(str::to_owned).or_else(|| s.push.error.clone());
    let word = |tone, words: &str, pending| status_word(t, "status", tone, words, pending);
    let end = match push {
        PushStatus::Off => small_button(t, "crew-alerts-push", "Allow notifications", phone, |s| s.push_toggle()),
        PushStatus::Subscribing => word(StatusTone::Muted, "Turning on…", true),
        PushStatus::On => word(StatusTone::Success, "On", false),
        PushStatus::Unsubscribing => word(StatusTone::Muted, "Turning off…", true),
        _ => word(StatusTone::Muted, "Off", false),
    };
    (Some(why.unwrap_or_else(|| ASKS_ONCE.to_owned())), end)
}
