//! The Abilities tab: the apps (the host's MCP registry) and teammates the member may use,
//! then Skills and Web-and-computer as disabled coming-later sections: no fake toggles.

use model::crew::{self, CrewMemberView};
use model::settings::mcp::{self as rules, Tone};
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::settings::{StatusTone, card, letter_tile, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch};

use crate::State;

use super::section;

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, _phone: bool) -> Vec<El> {
    vec![
        apps_section(s, t, m),
        coming_later(
            t,
            "crew-about-skills",
            "Skills",
            &format!("Step-by-step know-how {} follows when a job matches.", m.name),
        ),
        coming_later(
            t,
            "crew-about-web-computer",
            "Web and computer",
            "Off unless you turn them on.",
        ),
        teammates_section(s, t, m),
    ]
}

fn tone_of(tone: Tone) -> StatusTone {
    match tone {
        Tone::Success => StatusTone::Success,
        Tone::Warning => StatusTone::Warning,
        Tone::Danger => StatusTone::Danger,
        Tone::Muted => StatusTone::Muted,
    }
}

fn apps_section(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let member_apps = crew::member_string_list(m, "mcpServers");
    let on_count = s
        .session
        .chat
        .acp
        .mcp_servers
        .iter()
        .filter(|server| member_apps.iter().any(|id| id == crate::settings_mcp::id_of(server)))
        .count();
    let meta = if on_count == 0 { String::new() } else { on_count.to_string() };
    super::section_meta(
        t,
        "crew-about-apps",
        "Apps",
        &meta,
        &format!("From the Troupe app catalog. {} can only use the apps here.", m.name),
        vec![apps_card(s, t, m, &member_apps)],
    )
}

fn apps_card(s: &State, t: &'static Tokens, m: &CrewMemberView, member_apps: &[String]) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let mut rows: Vec<El> = Vec::new();
    if !s.session.chat.acp.mcp_servers_loaded {
        let failed = s.crew_ui.abilities_requested && !s.session.chat.acp.mcp_read_pending;
        if failed {
            rows.push(
                row()
                    .key("crew-about-apps-error")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .items_center()
                    .child(
                        col()
                            .key("words")
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Could not load the apps")
                                    .font(sans(12.0, 500.0, 16.0))
                                    .color(t.colors.foreground),
                            )
                            .child(
                                text("The app catalog did not answer. Try again.")
                                    .font(sans(12.0, 400.0, 16.0))
                                    .color(t.colors.muted_foreground)
                                    .wrap(),
                            ),
                    )
                    .child(
                        Button::new("Try again")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Xs)
                            .build(t)
                            .key("crew-about-apps-retry")
                            .min_h(28.0)
                            .on_press(|s: &mut State| s.retry_about_abilities()),
                    ),
            );
        } else {
            rows.push(
                row()
                    .key("crew-about-apps-loading")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .child(
                        text("Loading the apps…")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(t.colors.muted_foreground),
                    ),
            );
        }
    } else if s.session.chat.acp.mcp_servers.is_empty() {
        rows.push(
            row()
                .key("crew-about-apps-empty")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(
                    text("No apps added yet.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                ),
        );
    }
    for server in &s.session.chat.acp.mcp_servers {
        rows.push(app_row(s, t, m, server, member_apps, locked));
    }
    rows.push(add_app_row(t, locked));
    card(t, "crew-about-apps-card", rows)
}

/// One registry server: its name and target, the live sign-in state, and the per-member
/// toggle editing `mcpServers` (registry ids only).
fn app_row(s: &State, t: &'static Tokens, m: &CrewMemberView, server: &rules::Object, member_apps: &[String], locked: bool) -> El {
    let server_id = crate::settings_mcp::id_of(server).to_owned();
    let on = member_apps.iter().any(|id| id == &server_id);
    let registry_on = crate::settings_mcp::enabled(server);
    let probing = s.mcp_flag(&s.session.chat.acp.mcp_probing, &server_id);
    let probe = s.session.chat.acp.mcp_probe_status.get(&server_id).and_then(Value::as_str);
    let status = rules::status(registry_on, probing, probe);
    let name = crate::settings_mcp::name_of(server).to_owned();
    let detail = server
        .get("description")
        .and_then(Value::as_str)
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| rules::target(server).to_owned());
    let member = m.id.clone();
    let toggle_id = server_id.clone();
    let toggle = Switch::new(on)
        .label(format!("{} {}", if on { "Disable" } else { "Enable" }, name))
        .disabled(locked)
        .build(t)
        .key(format!("crew-about-app-{server_id}-switch"))
        .on_press(move |s: &mut State| s.toggle_member_list(&member, "mcpServers", &toggle_id, !on));
    let mut right = row()
        .key("right")
        .gap(10.0)
        .items_center()
        .child(status_word(t, "status", tone_of(status.tone), status.label, status.pending));
    if registry_on && probe == Some("authRequired") {
        let connecting = s.mcp_flag(&s.session.chat.acp.mcp_oauth_connecting, &server_id);
        let target = server_id.clone();
        right = right.child(
            Button::new(if connecting { "Connecting…" } else { "Sign in again" })
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(connecting)
                .build(t)
                .key("sign-in")
                .min_h(28.0)
                .on_press(move |s: &mut State| s.connect_mcp(&target)),
        );
    }
    right = right.child(toggle);
    row()
        .key(format!("crew-about-app-{server_id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(letter_tile(t, &name, 32.0))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(name)
                        .font(sans(12.0, 500.0, 16.0))
                        .color(if registry_on { t.colors.foreground } else { t.colors.muted_foreground })
                        .single_line()
                        .truncate(),
                )
                .child(
                    text(detail)
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(right)
}

/// "+ Add an app": the registry and its catalog live on the MCP settings page.
fn add_app_row(t: &'static Tokens, locked: bool) -> El {
    row()
        .key("crew-about-add-app")
        .role("button")
        .label("Add an app")
        .focusable(!locked)
        .disabled(locked)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .hover(t.colors.row_hover)
        .child(rune::icon(&i::PLUS, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(
            text("Add an app")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.foreground)
                .grow(1.0),
        )
        .child(
            Button::new("Browse apps")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(locked)
                .build(t)
                .key("crew-about-browse-apps")
                .min_h(28.0)
                .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE))),
        )
        .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE)))
}

/// A section whose controls do not exist yet: the note says so, and there is nothing to press.
fn coming_later(t: &'static Tokens, key: &str, title: &str, note: &str) -> El {
    section(
        t,
        key,
        title,
        note,
        vec![card(
            t,
            &format!("{key}-card"),
            vec![row()
                .key(format!("{key}-later"))
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(
                    text("Coming later")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                )],
        )],
    )
}

/// Every other member with a switch editing `canAsk`.
fn teammates_section(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let asked = crew::member_string_list(m, "canAsk");
    let mut rows: Vec<El> = Vec::new();
    let others: Vec<&CrewMemberView> = s.crew.members.iter().filter(|o| o.id != m.id).collect();
    if others.is_empty() {
        rows.push(
            row()
                .key("crew-about-teammates-empty")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(
                    text("No teammates yet. Hire someone and they can work together.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        );
    }
    for other in others {
        let on = asked.iter().any(|id| id == &other.id);
        let member = m.id.clone();
        let other_id = other.id.clone();
        let toggle = Switch::new(on)
            .label(format!("{} can ask {}", m.name, other.name))
            .disabled(locked)
            .build(t)
            .key(format!("crew-about-teammate-{}-switch", other.id))
            .on_press(move |s: &mut State| s.toggle_member_list(&member, "canAsk", &other_id, !on));
        rows.push(
            row()
                .key(format!("crew-about-teammate-{}", other.id))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .items_center()
                .child(crate::crew::member_view::avatar(s, other, 24.0, ui::crew_face::Motion::Ambient))
                .child(
                    col()
                        .key("words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(other.name.clone())
                                .font(sans(12.0, 500.0, 16.0))
                                .color(t.colors.foreground)
                                .single_line()
                                .truncate(),
                        )
                        .child(
                            text(other.job.clone())
                                .font(sans(12.0, 400.0, 16.0))
                                .color(t.colors.muted_foreground)
                                .single_line()
                                .truncate(),
                        ),
                )
                .child(toggle),
        );
    }
    section(
        t,
        "crew-about-teammates",
        "Teammates",
        &format!("{} can hand part of a job to these members and wait for the answer.", m.name),
        vec![card(t, "crew-about-teammates-card", rows)],
    )
}
