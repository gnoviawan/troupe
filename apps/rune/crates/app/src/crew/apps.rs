//! Crew Settings → Apps, state and moves: which Settings page is open, whom an app is being added
//! for, and switching a new app on for that member. The apps are the host's MCP registry
//! (`settings_mcp`), the catalog is `mcp_catalog`, and a member's apps are their `mcpServers`.
//!
//! This lives beside `crew_ui`, which a new link rebuilds: an install can outlast a link.

use model::crew::{self, CrewMemberView, CrewPage, WorkspaceMode};
use model::settings::mcp::Object;
use model::settings::mcp_catalog::{Row, saved_name};
use model::settings::mcp_install::Flow;
use rune::TextEdit;
use serde_json::Value;
use troupe_protocol::ws::DeviceAccess;

use super::about_state::AboutTab;
use crate::State;
use crate::mcp_install::For;
use crate::settings_mcp::{enabled, id_of, name_of};

/// The page of Crew Settings on screen. Kept in memory only: `CrewPage` is saved per device, and
/// an older build could not read a new variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    Approvals,
    Apps,
    Initiative,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Installed,
    All,
}

/// What a card says of an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppState {
    On,
    Off,
    Checking,
    Unreachable,
    SignIn,
    /// The sign-in page is open in the browser.
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Another member change is on the wire, or the crew is still loading.
    Waiting,
    Sent,
    Refused,
}

/// A new app to switch on for the member it was added for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Grant {
    pub member: String,
    pub app: String,
    pub step: Step,
}

#[derive(Default)]
pub(crate) struct Ui {
    pub page: SettingsPage,
    pub tab: Tab,
    /// The member whose Abilities opened the page. What is added here is theirs.
    pub member: Option<String>,
    /// The server id whose side sheet is open.
    pub sheet: Option<String>,
    /// Oldest first; one member change is on the wire at a time.
    pub grants: Vec<Grant>,
}

fn uses(member: &CrewMemberView, app: &str) -> bool {
    crew::member_string_list(member, "mcpServers").iter().any(|id| id == app)
}

impl State {
    /// Crew Settings → Apps is on screen.
    pub(crate) fn crew_apps_open(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Apps
    }

    /// The words of a control that sets up an app. Apps are set up in the Crew workspace, so over
    /// Code they say that the control goes there.
    pub(super) fn app_words(&self, words: &str) -> String {
        if self.crew.mode == WorkspaceMode::Code { format!("{words} in Crew") } else { words.to_owned() }
    }

    /// Opens the page, from the Settings rail or for the `member` whose Abilities asked for it.
    /// "Add an app" can be pressed over Code, and the page is in the Crew workspace.
    pub(crate) fn open_crew_apps(&mut self, member: Option<&str>) {
        if self.crew.mode == WorkspaceMode::Code {
            self.leave_code_for(CrewPage::Settings);
        }
        self.crew_apps.page = SettingsPage::Apps;
        self.crew_apps.tab = if member.is_some() { Tab::All } else { Tab::Installed };
        self.crew_apps.member = member.map(str::to_owned);
        self.crew_apps.sheet = None;
        self.open_crew_page(CrewPage::Settings);
        self.mcp_ui.catalog.query = TextEdit::new("");
        self.mcp_page_opened();
    }

    /// Opens an app one of the members has: its own sheet, or the member's Abilities when the
    /// registry here has no such app. `server` is its id, and `app` its name, which goes first.
    pub(crate) fn open_member_app(&mut self, member: &str, app: Option<&str>, server: Option<&str>) {
        let fits = |o: &Object| (app == Some(name_of(o)), server == Some(id_of(o)));
        let found = self
            .mcp_servers()
            .iter()
            .filter(|o| fits(o) != (false, false))
            .max_by_key(|o| fits(o))
            .map(|o| id_of(o).to_owned());
        log::info!("[crew.apps] opening a member's app, known here: {}", found.is_some());
        // The caller may be over Code's Crew page, and apps are set up in the Crew workspace.
        if self.crew.mode == WorkspaceMode::Code {
            self.leave_code_for(if found.is_some() { CrewPage::Settings } else { CrewPage::Member { id: member.to_owned() } });
        }
        if let Some(id) = found {
            self.open_crew_apps(None);
            self.crew_apps.sheet = Some(id);
            return;
        }
        if self.about_member_id().as_deref() != Some(member) {
            self.open_crew_member(member);
            self.open_crew_about(member);
        }
        self.select_about_tab(AboutTab::Abilities);
    }

    pub(crate) fn open_crew_approvals(&mut self) {
        self.crew_apps_left();
        self.open_crew_page(CrewPage::Settings);
    }

    /// Who on the crew looks around.
    pub(crate) fn open_crew_initiative(&mut self) {
        self.crew_apps_left();
        self.crew_apps.page = SettingsPage::Initiative;
        self.open_crew_page(CrewPage::Settings);
    }

    /// The page is no longer the one Settings shows. A grant on its way still finishes.
    pub(crate) fn crew_apps_left(&mut self) {
        if self.crew_apps.page == SettingsPage::Apps {
            self.mcp_ui.catalog.query = TextEdit::new("");
        }
        let grants = std::mem::take(&mut self.crew_apps.grants);
        self.crew_apps = Ui { grants, ..Ui::default() };
    }

    /// Back to the Abilities the page was opened from.
    pub(crate) fn crew_apps_back(&mut self) {
        let Some(member) = self.crew_apps.member.clone() else { return };
        self.open_crew_member(&member);
        self.open_crew_about(&member);
        self.select_about_tab(AboutTab::Abilities);
    }

    /// The members who use the server `app`.
    pub(crate) fn app_users(&self, app: &str) -> Vec<&CrewMemberView> {
        self.crew.members.iter().filter(|m| uses(m, app)).collect()
    }

    /// Whom an app added from the page is for.
    pub(crate) fn crew_apps_for(&self) -> For {
        self.crew_apps.member.clone().map_or(For::Crew, For::Member)
    }

    /// What Crew calls an app: its catalog title while the server has the name the install made of
    /// that title, else the server's own name (renamed, a second copy, or not from the catalog).
    pub(crate) fn app_name<'a>(&'a self, server: &'a Object) -> &'a str {
        let own = name_of(server);
        let Some(catalog) = server.get("catalog") else { return own };
        let listing = catalog.get("name").and_then(Value::as_str).unwrap_or_default();
        let kept = catalog.get("title").and_then(Value::as_str);
        let listed = self.mcp_ui.catalog.listed.get(listing).map(Row::display_name);
        kept.into_iter().chain(listed).find(|title| saved_name(title, listing) == own).unwrap_or(own)
    }

    pub(crate) fn app_state(&self, server: &Object) -> AppState {
        let id = id_of(server);
        let acp = &self.session.chat.acp;
        if !enabled(server) {
            return AppState::Off;
        }
        if self.mcp_flag(&acp.mcp_oauth_connecting, id) {
            return AppState::Waiting;
        }
        let probing = self.mcp_flag(&acp.mcp_probing, id);
        match acp.mcp_probe_status.get(id).and_then(Value::as_str) {
            // Right after a sign-in the old answer still stands while the new probe runs.
            Some("authRequired") if !probing => AppState::SignIn,
            Some("disconnected") if !probing => AppState::Unreachable,
            Some("connected") => AppState::On,
            _ if probing => AppState::Checking,
            _ => AppState::On,
        }
    }

    /// Why this device can't add an app or sign one in.
    pub(crate) fn crew_apps_view_only(&self) -> Option<&'static str> {
        if self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly) {
            return Some("This device can only watch, so it can't change apps.");
        }
        (!self.writes_admitted()).then_some(ui::base::READ_ONLY_SERVER_REASON)
    }

    /// Why this device can't change who uses an app.
    pub(crate) fn crew_apps_locked(&self) -> Option<String> {
        self.crew_apps_view_only().map(str::to_owned).or_else(|| self.crew.hire_blocked())
    }

    /// Switches `app` on for `member` as soon as another member change allows it.
    pub(crate) fn crew_apps_give(&mut self, member: &str, app: &str) {
        let grants = &mut self.crew_apps.grants;
        grants.retain(|g| g.member != member || g.app != app);
        grants.push(Grant { member: member.to_owned(), app: app.to_owned(), step: Step::Waiting });
        self.crew_apps_tick();
    }

    /// Moves the oldest unfinished grant along. The host's member list decides when it is done, so
    /// a reply lost with the link settles the same way.
    pub(crate) fn crew_apps_tick(&mut self) -> bool {
        // Only the install dialog shows a refusal and offers it again.
        let unread = self.mcp_ui.install.flow == Flow::Idle;
        let crew = &self.crew;
        let before = self.crew_apps.grants.len();
        self.crew_apps.grants.retain(|g| {
            let done = match crew.members.iter().find(|m| m.id == g.member) {
                Some(m) => uses(m, &g.app),
                None => crew.loaded,
            };
            !done && !(unread && g.step == Step::Refused)
        });
        let changed = self.crew_apps.grants.len() != before;
        let Some(at) = self.crew_apps.grants.iter().position(|g| g.step != Step::Refused) else { return changed };
        let Grant { member, app, step } = self.crew_apps.grants[at].clone();
        let busy = self.crew_ui.mutation_pending;
        let next = match step {
            Step::Waiting if !self.crew.loaded || busy => return changed,
            Step::Waiting if self.crew.read_only => {
                if unread {
                    let reason = self.crew.hire_blocked().unwrap_or_default();
                    self.toast_error("The app is in, but nobody can use it yet", &reason);
                }
                Step::Refused
            }
            Step::Waiting => {
                log::info!("[crew.apps] switching a new app on for the member it was added for");
                self.toggle_member_list(&member, "mcpServers", &app, true);
                Step::Sent
            }
            Step::Sent if !busy => Step::Refused,
            Step::Sent | Step::Refused => return changed,
        };
        self.crew_apps.grants[at].step = next;
        true
    }
}
