//! Crew Settings → Apps, state and moves: which Settings page is open, whom an app is being added
//! for, and switching a new app on for that member. The apps are the host's MCP registry
//! (`settings_mcp`), the catalog is `mcp_catalog`, and a member's apps are their `mcpServers`.
//!
//! This lives beside `crew_ui`, which a new link rebuilds: an install can outlast a link.

use model::crew::{self, CrewMemberView, CrewPage};
use model::settings::mcp::Object;
use model::settings::mcp_install::Flow;
use rune::TextEdit;
use serde_json::Value;
use troupe_protocol::ws::DeviceAccess;

use super::about_state::AboutTab;
use crate::State;
use crate::settings_mcp::{enabled, id_of};

/// The page of Crew Settings on screen. Kept in memory only: `CrewPage` is saved per device, and
/// an older build could not read a new variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    Approvals,
    Apps,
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
    pub grant: Option<Grant>,
}

fn uses(member: &CrewMemberView, app: &str) -> bool {
    crew::member_string_list(member, "mcpServers").iter().any(|id| id == app)
}

impl State {
    /// Crew Settings → Apps is on screen.
    pub(crate) fn crew_apps_open(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Apps
    }

    /// Opens the page, from the Settings rail or for the `member` whose Abilities asked for it.
    pub(crate) fn open_crew_apps(&mut self, member: Option<&str>) {
        self.crew_apps.page = SettingsPage::Apps;
        self.crew_apps.tab = if member.is_some() { Tab::All } else { Tab::Installed };
        self.crew_apps.member = member.map(str::to_owned);
        self.crew_apps.sheet = None;
        self.open_crew_page(CrewPage::Settings);
        self.mcp_ui.catalog.query = TextEdit::new("");
        self.mcp_page_opened();
    }

    pub(crate) fn open_crew_approvals(&mut self) {
        self.crew_apps_left();
        self.open_crew_page(CrewPage::Settings);
    }

    /// The page is no longer the one Settings shows. A grant on its way still finishes.
    pub(crate) fn crew_apps_left(&mut self) {
        if self.crew_apps.page == SettingsPage::Apps {
            self.mcp_ui.catalog.query = TextEdit::new("");
        }
        let grant = self.crew_apps.grant.take();
        self.crew_apps = Ui { grant, ..Ui::default() };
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
            Some("authRequired") => AppState::SignIn,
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
        self.crew_apps.grant = Some(Grant { member: member.to_owned(), app: app.to_owned(), step: Step::Waiting });
        self.crew_apps_tick();
    }

    /// Moves the grant along. The host's member list decides when it is done, so a reply lost
    /// with the link settles the same way.
    pub(crate) fn crew_apps_tick(&mut self) -> bool {
        let Some(Grant { member, app, step }) = self.crew_apps.grant.clone() else { return false };
        let done = match self.crew.members.iter().find(|m| m.id == member) {
            Some(m) => uses(m, &app),
            None => self.crew.loaded,
        };
        // Nobody reads a refusal once the dialog that shows it is closed.
        if done || (step == Step::Refused && self.mcp_ui.install.flow == Flow::Idle) {
            self.crew_apps.grant = None;
            return true;
        }
        let busy = self.crew_ui.mutation_pending;
        let next = match step {
            Step::Waiting if !self.crew.loaded || busy => return false,
            Step::Waiting if self.crew.read_only => Step::Refused,
            Step::Waiting => {
                log::info!("[crew.apps] switching a new app on for the member it was added for");
                self.toggle_member_list(&member, "mcpServers", &app, true);
                Step::Sent
            }
            Step::Sent if !busy => Step::Refused,
            Step::Sent | Step::Refused => return false,
        };
        self.crew_apps.grant = Some(Grant { member, app, step: next });
        true
    }
}
