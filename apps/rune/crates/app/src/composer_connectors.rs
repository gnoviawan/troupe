//! The composer's connectors (`useChatConnectors`, `connectorsMenuModel`): the MCP registry as
//! the desktop foot row's menu and the phone Add sheet's Connectors view show it. A switch edits
//! the registry the way Settings → MCP servers does; a running chat keeps the servers it started
//! with until it reloads.

use model::acp::Event;
use rune::{El, col, text};
use serde_json::Value;
use theme::Tokens;
use ui::composer::connectors::{ConnectorRow, Connectors, ConnectorsAct, Footnote, server_mark};
use ui::type_::TEXT_TOUCH;

use crate::State;
use crate::composer::Host;
use crate::composer_sheet::{ADD_CONNECTORS, ADD_SHEET, group, sheet_row, well};
use crate::settings_mcp::{enabled, id_of, name_of};

impl State {
    /// Whether `host`'s agent can use MCP servers. The launcher reads the agent it warmed, else
    /// another process of the same agent.
    fn takes_connectors(&self, host: &Host) -> bool {
        let acp = &self.session.chat.acp;
        let caps = |agent: &str| acp.agents.get(agent)?.get("capabilities").filter(|c| c.is_object());
        let known = match host {
            Host::Chat(id) => acp.sessions.get(id).and_then(|s| caps(&s.agent_id)),
            Host::Launcher(_) => self.shown_agent_id(host).and_then(|config| {
                let project = self.project_of(host);
                let own = acp.live_agent_for(&config, &self.selector_cwd(host), project.as_deref());
                own.as_deref().and_then(caps).or_else(|| {
                    acp.config_to_live_agent
                        .iter()
                        .filter(|(key, _)| model::acp::queries::config_id_from_reuse_key(key) == config)
                        .find_map(|(_, agent)| caps(agent.as_str()?))
                })
            }),
            Host::Group(_) | Host::Today => None,
        };
        !known.is_some_and(model::selector::no_mcp)
    }

    /// The menu `host`'s composer shows (`connectorsMenuModel`).
    pub(crate) fn connectors(&self, host: &Host) -> Connectors {
        if !self.takes_connectors(host) {
            return Connectors { footnote: Footnote::Unavailable, ..Connectors::default() };
        }
        let acp = &self.session.chat.acp;
        let rows: Vec<ConnectorRow> = acp
            .mcp_servers
            .iter()
            .map(|server| ConnectorRow {
                id: id_of(server).to_owned(),
                name: name_of(server).to_owned(),
                on: enabled(server),
                needs_sign_in: acp.mcp_probe_status.get(id_of(server)).and_then(Value::as_str) == Some("authRequired"),
                icon: self.mcp_icon_image(id_of(server)),
            })
            .collect();
        let footnote = match host {
            Host::Group(_) | Host::Today => Footnote::None,
            Host::Launcher(_) if rows.is_empty() => Footnote::None,
            Host::Launcher(_) => Footnote::NextChat,
            // A chat with no recorded list (reopened from history) may be stale: it offers Reload.
            Host::Chat(id) if acp.registry_mcp_current(id) == Some(true) => Footnote::None,
            Host::Chat(id) => Footnote::ReloadChat { blocked: acp.reload_blocked_reason(id).map(str::to_owned) },
        };
        let open = self.draft(host).is_some_and(|d| d.connectors_open);
        Connectors { rows, footnote, open, disabled: false }
    }

    /// Read the registry once, for a composer about to show it.
    pub(crate) fn read_connectors(&mut self) {
        if !self.session.chat.acp.mcp_servers_loaded && !self.session.chat.acp.mcp_read_pending {
            log::info!("[composer.connectors] reading the MCP registry");
            self.acp_step(Event::LoadMcpServers(Vec::new()));
        }
    }

    pub(crate) fn composer_connectors_act(&mut self, host: &Host, act: ConnectorsAct) {
        match act {
            ConnectorsAct::Open(open) => {
                if open {
                    self.read_connectors();
                }
                self.draft_mut(host).connectors_open = open;
            }
            ConnectorsAct::Toggle(id, next) => self.toggle_mcp_server(&id, next),
            ConnectorsAct::Manage => {
                self.draft_mut(host).connectors_open = false;
                self.close(ADD_SHEET);
                self.open_settings(Some(crate::settings_mcp::PAGE));
            }
            ConnectorsAct::Reload => {
                self.draft_mut(host).connectors_open = false;
                self.close(ADD_SHEET);
                if let Host::Chat(id) = host {
                    self.reload_chat(id);
                }
            }
        }
    }

    /// The phone sheet's Connectors row: open its view.
    pub(crate) fn open_sheet_connectors(&mut self) {
        self.read_connectors();
        self.overlays.open(ADD_CONNECTORS);
    }
}

/// The sheet row's subtitle: how many servers are on.
pub(crate) fn summary(c: &Connectors) -> String {
    match c.rows.len() {
        0 => "None added".to_owned(),
        n => format!("{} of {n} on", c.on_count()),
    }
}

/// The phone Add sheet's Connectors view (`ConnectorsSheetView`, Paper "2.6n"): what a change
/// does, a switch per server, then Manage and, for a stale chat, Reload.
pub(crate) fn sheet_view(s: &State, t: &Tokens) -> Vec<El> {
    let Some(host) = s.session.composer.sheet_host.clone() else { return Vec::new() };
    let c = s.connectors(&host);
    let note = match (&c.footnote, c.rows.is_empty()) {
        (_, true) => "No connectors yet. Add one in the MCP settings.".to_owned(),
        (Footnote::NextChat, _) => format!("{}. Changes apply to the next chat.", summary(&c)),
        _ => format!("{}.", summary(&c)),
    };
    let act = |a: ConnectorsAct| {
        let host = host.clone();
        move |s: &mut State| s.composer_connectors_act(&host, a.clone())
    };
    let mut out = vec![text(note).key("connectors-note").font(TEXT_TOUCH).color(t.colors.muted_foreground).px(4.0).wrap()];
    if !c.rows.is_empty() {
        let rows = c
            .rows
            .iter()
            .map(|r| {
                let subtitle = if r.needs_sign_in { "Needs sign-in" } else { "" };
                // `SheetSwitchRow`: the whole row is the switch; the mark only draws it.
                let mark = ui::Switch::new(r.on).size(ui::SwitchSize::Ios).decorative().build(t);
                sheet_row(t, &format!("connector-{}", r.id), server_mark(t, &r.name, r.icon.as_ref(), 18.0), &r.name, subtitle, false)
                    .role("switch")
                    .checked(r.on)
                    .focusable(true)
                    .child(mark)
                    .on_press(act(ConnectorsAct::Toggle(r.id.clone(), !r.on)))
            })
            .collect();
        out.push(group(t, rows));
    }
    let mut rows = vec![sheet_row(t, "connectors-manage", well(t, theme::icons::named("Settings2").expect("bundled icon")), "Manage MCP servers", "", false).on_press(act(ConnectorsAct::Manage))];
    if let Footnote::ReloadChat { blocked } = &c.footnote {
        let subtitle = blocked.as_deref().unwrap_or("This chat still uses the previous servers.");
        let reload = sheet_row(t, "connectors-reload", well(t, theme::icons::named("RefreshCw").expect("bundled icon")), "Reload this chat", subtitle, false);
        rows.push(if blocked.is_some() { reload.disabled(true).opacity(0.5) } else { reload.on_press(act(ConnectorsAct::Reload)) });
    }
    out.push(group(t, rows));
    vec![col().w_full().gap(16.0).children(out)]
}

