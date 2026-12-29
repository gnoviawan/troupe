//! The Abilities tab: the apps of this computer a member may use, what they know how to do
//! (`about_skills`), and the teammates they may ask.

use model::crew::{self, CrewMemberView};
use model::settings::mcp as rules;
use rune::{El, col, icon, row};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::Switch;
use ui::settings::{card, status_word};

use crate::State;
use crate::crew::apps_view::{cancel_sign_in, sign_in, sign_in_error, tile, tone_of, waiting};
use crate::crew::form_rows::pressed;

use super::rows::{button, detail, leads, part, says, shell, switch_size, title, words};

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Vec<El> {
    let mut sections = vec![apps_section(s, t, m, phone), super::skills::section(s, t, m, phone), teammates_section(s, t, m, phone)];
    // A host that does not have the setting could not keep it.
    sections.extend(m.one_at_a_time().map(|on| one_thing_section(s, t, m, on, phone)));
    sections
}

fn locked(s: &State) -> bool {
    s.crew.read_only || s.crew_ui.mutation_pending
}

fn apps_section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let member_apps = crew::member_string_list(m, "mcpServers");
    let servers = &s.session.chat.acp.mcp_servers;
    let counts = super::brain::counts_everywhere(m).unwrap_or_else(|| format!("{} can only use the apps switched on here.", m.name));
    let on = servers.iter().filter(|server| member_apps.iter().any(|id| id == crate::settings_mcp::id_of(server))).count();
    let meta = if on == 0 { String::new() } else { on.to_string() };
    part(
        t,
        phone,
        "crew-about-apps",
        "Apps",
        &meta,
        &counts,
        vec![apps_card(s, t, m, &member_apps, phone)],
    )
}

fn apps_card(s: &State, t: &'static Tokens, m: &CrewMemberView, member_apps: &[String], phone: bool) -> El {
    let acp = &s.session.chat.acp;
    let mut rows: Vec<El> = Vec::new();
    if !acp.mcp_servers_loaded {
        rows.push(if s.crew_ui.abilities_requested && !acp.mcp_read_pending {
            shell("crew-about-apps-error", phone)
                .child(words(t, "Could not load the apps", "Your computer did not answer.", phone))
                .child(button(t, "crew-about-apps-retry", "Try again", phone, false, State::retry_about_abilities))
        } else {
            says(t, "crew-about-apps-loading", "Loading the apps…", phone)
        });
    } else if acp.mcp_servers.is_empty() {
        rows.push(says(t, "crew-about-apps-empty", "No apps on your computer yet.", phone));
    }
    rows.extend(acp.mcp_servers.iter().map(|server| app_row(s, t, m, server, member_apps, phone)));
    let member = m.id.clone();
    let label = s.app_words("Add an app");
    let add = shell("crew-about-add-app", phone)
        .child(icon(&i::PLUS, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(title(t, &label, phone).grow(1.0).min_w(0.0));
    rows.push(leads(t, add, &label, locked(s), move |s| s.open_crew_apps(Some(&member))));
    card(t, "crew-about-apps-card", rows)
}

/// One app: what it is, whether it can be reached, and whether the member may use it.
fn app_row(s: &State, t: &'static Tokens, m: &CrewMemberView, server: &rules::Object, member_apps: &[String], phone: bool) -> El {
    let server_id = crate::settings_mcp::id_of(server).to_owned();
    let on = member_apps.iter().any(|id| id == &server_id);
    let registry_on = crate::settings_mcp::enabled(server);
    let probing = s.mcp_flag(&s.session.chat.acp.mcp_probing, &server_id);
    let probe = s.session.chat.acp.mcp_probe_status.get(&server_id).and_then(Value::as_str);
    let status = rules::status(registry_on, probing, probe);
    let name = s.app_title(server);
    // What an app does is worth reading; the address or command behind it is for Detailed.
    let about = server.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).map(str::to_owned);
    let about = about.or_else(|| s.crew.detailed.then(|| rules::target(server).to_owned())).unwrap_or_default();
    let needs_sign_in = registry_on && probe == Some("authRequired");
    let mut right = row().key("right").gap(10.0).items_center().shrink_by(0.0);
    // What the sign-in says goes under the name, so a phone keeps room for the name.
    let mut under = None;
    if registry_on && s.mcp_flag(&s.session.chat.acp.mcp_oauth_connecting, &server_id) {
        under = Some(waiting(t, phone));
        right = right.child(cancel_sign_in(t, &server_id, phone));
    } else {
        if !(needs_sign_in && phone) {
            right = right.child(status_word(t, "status", tone_of(status.tone), status.label, status.pending));
        }
        if needs_sign_in {
            under = sign_in_error(s, t, &server_id, phone);
            right = right.child(sign_in(s, t, &server_id, phone));
        }
    }
    let key = format!("crew-about-app-{server_id}");
    let said = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title(t, &name, phone).color(if registry_on { t.colors.foreground } else { t.colors.muted_foreground }))
        .children((!about.is_empty()).then(|| detail(t, &about, phone).max_lines(1)))
        .children(under);
    let toggle = may(s, t, &key, format!("{} can use {name}", m.name), on, &m.id, "mcpServers", server_id.clone(), phone);
    shell(key, phone).child(tile(s, t, &name, Some(&server_id), 32.0)).child(said).child(right.child(toggle))
}

/// The switch that puts `id` on the member's `list`, or takes it off.
#[allow(clippy::too_many_arguments)]
fn may(s: &State, t: &'static Tokens, key: &str, label: String, on: bool, member: &str, list: &'static str, id: String, phone: bool) -> El {
    let locked = locked(s);
    let member = member.to_owned();
    let toggle = Switch::new(on).label(label).size(switch_size(phone)).disabled(locked).build(t).key(format!("{key}-switch"));
    pressed(toggle, locked, move |s| s.toggle_member_list(&member, list, &id, !on))
}

/// Every other member, with whether this one may ask them.
fn teammates_section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let asked = crew::member_string_list(m, "canAsk");
    let mut rows: Vec<El> = Vec::new();
    for other in s.crew.members.iter().filter(|other| other.id != m.id) {
        let on = asked.iter().any(|id| id == &other.id);
        let key = format!("crew-about-teammate-{}", other.id);
        let toggle = may(s, t, &key, format!("{} can ask {}", m.name, other.name), on, &m.id, "canAsk", other.id.clone(), phone);
        rows.push(
            shell(key, phone)
                .child(crate::crew::member_view::avatar(s, other, 24.0, ui::crew_face::Motion::Ambient))
                .child(words(t, &other.name, &other.job, phone))
                .child(toggle),
        );
    }
    if rows.is_empty() {
        let none = format!("No teammates yet. Hire someone for {} to work with.", m.name);
        rows.push(says(t, "crew-about-teammates-empty", &none, phone));
    }
    part(
        t,
        phone,
        "crew-about-teammates",
        "Teammates",
        "",
        &format!("{} can hand part of a job to these teammates and get the answer back.", m.name),
        vec![
            card(t, "crew-about-teammates-card", rows),
            // The switches do not hold in a group.
            detail(t, "In a group, anyone can ask anyone.", phone).key("crew-about-teammates-groups"),
        ],
    )
}

/// For an app that takes one login: work elsewhere waits until the member is done.
fn one_thing_section(s: &State, t: &'static Tokens, m: &CrewMemberView, on: bool, phone: bool) -> El {
    let (locked, name, member) = (locked(s), &m.name, m.id.clone());
    let label = "Finish one job before the next";
    let toggle = Switch::new(on).label(label).size(switch_size(phone)).disabled(locked).build(t).key("crew-about-one-thing-switch");
    let toggle = pressed(toggle, locked, move |s| s.set_member_field(&member, crew::ONE_AT_A_TIME, Value::from(!on)));
    let row = shell("crew-about-one-thing-row", phone).child(words(t, label, "", phone)).child(toggle);
    let writes = format!("What you write in {name}'s own chat doesn't wait for work elsewhere.");
    part(
        t,
        phone,
        "crew-about-one-thing",
        "One thing at a time",
        "",
        &format!("Switch this on when an app {name} uses allows only one login. Groups and teammates then wait until {name} is done elsewhere, also with you."),
        vec![
            card(t, "crew-about-one-thing-card", vec![row]),
            detail(t, &writes, phone).key("crew-about-one-thing-writes"),
        ],
    )
}
