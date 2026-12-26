//! The Abilities tab: the apps (the host's MCP registry) and teammates the member may use,
//! then Skills and Web-and-computer as disabled coming-later sections: no fake toggles.

use model::crew::{self, CrewMemberView};
use model::settings::mcp as rules;
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::settings::{card, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch};

use crate::State;
use crate::crew::apps_view::{cancel_sign_in, sign_in, sign_in_error, tile, tone_of, waiting};

use super::section;

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Vec<El> {
    vec![
        apps_section(s, t, m, phone),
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

fn apps_section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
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
        vec![apps_card(s, t, m, &member_apps, phone)],
    )
}

fn apps_card(s: &State, t: &'static Tokens, m: &CrewMemberView, member_apps: &[String], phone: bool) -> El {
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
        rows.push(app_row(s, t, m, server, member_apps, locked, phone));
    }
    rows.push(add_app_row(t, &m.id, locked));
    card(t, "crew-about-apps-card", rows)
}

/// One registry server: its name and target, the live sign-in state, and the per-member
/// toggle editing `mcpServers` (registry ids only).
fn app_row(s: &State, t: &'static Tokens, m: &CrewMemberView, server: &rules::Object, member_apps: &[String], locked: bool, phone: bool) -> El {
    let server_id = crate::settings_mcp::id_of(server).to_owned();
    let on = member_apps.iter().any(|id| id == &server_id);
    let registry_on = crate::settings_mcp::enabled(server);
    let probing = s.mcp_flag(&s.session.chat.acp.mcp_probing, &server_id);
    let probe = s.session.chat.acp.mcp_probe_status.get(&server_id).and_then(Value::as_str);
    let status = rules::status(registry_on, probing, probe);
    let name = s.app_name(server).to_owned();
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
    let needs_sign_in = registry_on && probe == Some("authRequired");
    let mut right = row().key("right").gap(10.0).items_center();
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
    right = right.child(toggle);
    row()
        .key(format!("crew-about-app-{server_id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(tile(s, t, &name, Some(&server_id), 32.0))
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
                )
                .children(under),
        )
        .child(right)
}

/// "+ Add an app": Crew's Apps page, for this member.
fn add_app_row(t: &'static Tokens, member: &str, locked: bool) -> El {
    let (add, browse) = (member.to_owned(), member.to_owned());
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
                .on_press(move |s: &mut State| s.open_crew_apps(Some(&browse))),
        )
        .on_press(move |s: &mut State| s.open_crew_apps(Some(&add)))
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
        &format!("{} can hand part of a job to these members and get the answer back.", m.name),
        vec![
            card(t, "crew-about-teammates-card", rows),
            // The switches do not hold in a group.
            text("In a group, anyone can ask anyone.")
                .key("crew-about-teammates-groups")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        ],
    )
}
