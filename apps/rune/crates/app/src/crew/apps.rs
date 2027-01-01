//! Crew Settings → Apps, state and moves: which Settings page is open, whom an app is being added
//! for, and switching a new app on for that member. The apps are the host's MCP registry
//! (`settings_mcp`), the catalog is `mcp_catalog`, and a member's apps are their `mcpServers`.
//!
//! This lives beside `crew_ui`, which a new link rebuilds: an install can outlast a link.

use std::collections::BTreeSet;

use model::crew::{self, CrewMemberView, CrewPage, WorkspaceMode};
use model::crew_apps::{fits, plain_name};
use model::settings::mcp::Object;
use model::settings::mcp_catalog::{Row, saved_name};
use model::settings::mcp_install::Flow;
use rune::TextEdit;
use serde_json::Value;
use troupe_protocol::ws::DeviceAccess;

use super::about_state::AboutTab;
use super::app_shelf::{Shelf, listing_of};
use super::first_run_offers::Room;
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
    /// What the whole crew knows of Code.
    Projects,
    /// Writing with the crew from a messenger.
    Phone,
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

/// What an app's sheet asks before it does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asking {
    Remove,
    SignOut,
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
    /// The question over that sheet.
    pub asking: Option<Asking>,
    /// Oldest first; one member change is on the wire at a time.
    pub grants: Vec<Grant>,
    pub shelf: Shelf,
    /// Whether first run's last step has a place for the shelf.
    pub(super) room: Room,
    /// Who is switched on in the last step of an install. None until someone is touched: then
    /// the teammates whose job the app fits are.
    pub picks: Option<BTreeSet<String>>,
    /// The "Details" last pressed, and whether it is open.
    details: Option<(String, bool)>,
}

fn uses(member: &CrewMemberView, app: &str) -> bool {
    crew::member_string_list(member, "mcpServers").iter().any(|id| id == app)
}

impl State {
    /// Apps are on screen to add and to sign in to: Crew Settings → Apps, or first run's last step.
    pub(crate) fn crew_apps_open(&self) -> bool {
        self.first_run_apps_open() || self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Apps
    }

    /// The words of a control that opens a page of Crew Settings, as the ones that set up an app do.
    /// Those pages are in the Crew workspace, so over Code they say that the control goes there.
    pub(super) fn app_words(&self, words: &str) -> String {
        if self.crew.mode == WorkspaceMode::Code { format!("{words} in Crew") } else { words.to_owned() }
    }

    /// The pages of Settings are in the Crew workspace, and a control over Code can open one.
    fn leave_code_for_settings(&mut self) {
        if self.crew.mode == WorkspaceMode::Code {
            self.leave_code_for(CrewPage::Settings);
        }
    }

    /// Opens the page, from the Settings rail or for the `member` whose Abilities asked for it.
    pub(crate) fn open_crew_apps(&mut self, member: Option<&str>) {
        self.leave_code_for_settings();
        self.crew_apps.page = SettingsPage::Apps;
        self.crew_apps.tab = if member.is_some() { Tab::All } else { Tab::Installed };
        self.crew_apps.member = member.map(str::to_owned);
        self.close_app_sheet();
        self.crew_apps.shelf.opened();
        self.open_crew_page(CrewPage::Settings);
        self.mcp_ui.catalog.query = TextEdit::new("");
        self.mcp_page_opened();
    }

    /// Opens the page on what there is to add, for somebody who has nothing there yet.
    pub(super) fn browse_crew_apps(&mut self) {
        self.open_crew_apps(None);
        self.crew_apps.tab = Tab::All;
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
            self.open_app_sheet(&id);
            return;
        }
        if self.about_member_id().as_deref() != Some(member) {
            self.open_crew_member(member);
            self.open_crew_about(member);
        }
        self.select_about_tab(AboutTab::Abilities);
    }

    /// What always asks, and everyone's rules.
    pub(crate) fn open_crew_approvals(&mut self) {
        self.leave_code_for_settings();
        self.crew_apps_left();
        self.open_crew_page(CrewPage::Settings);
    }

    /// Who on the crew looks around.
    pub(crate) fn open_crew_initiative(&mut self) {
        self.leave_code_for_settings();
        self.crew_apps_left();
        self.crew_apps.page = SettingsPage::Initiative;
        self.open_crew_page(CrewPage::Settings);
    }

    /// The projects the whole crew knows.
    pub(crate) fn open_crew_projects(&mut self) {
        self.leave_code_for_settings();
        self.crew_apps_left();
        self.crew_apps.page = SettingsPage::Projects;
        self.open_crew_page(CrewPage::Settings);
    }

    /// Writing with the crew from a phone.
    pub(crate) fn open_crew_phone(&mut self) {
        self.leave_code_for_settings();
        self.crew_apps_left();
        self.crew_apps.page = SettingsPage::Phone;
        self.open_crew_page(CrewPage::Settings);
        // The page has a QR code that opens Troupe on a phone, when this computer can be reached there.
        if self.troupe_connect.model.host_status.is_none() && self.troupe_connect.oauth_poll.is_none() {
            self.troupe_connect_refresh();
        }
    }

    /// The page is no longer the one Settings shows. A grant on its way still finishes, and an
    /// install left open keeps who was picked in it.
    pub(crate) fn crew_apps_left(&mut self) {
        if self.crew_apps.page == SettingsPage::Apps {
            self.mcp_ui.catalog.query = TextEdit::new("");
        }
        self.crew_apps.page = SettingsPage::default();
        self.crew_apps.tab = Tab::default();
        self.crew_apps.member = None;
        self.close_app_sheet();
        self.crew_ui.approval_settings.sheet = None;
        self.crew_ui.known.close();
    }

    /// Opens an app's sheet. A question about another app, whose sheet went when somebody removed
    /// it elsewhere, does not stand over this one.
    pub(super) fn open_app_sheet(&mut self, id: &str) {
        self.crew_apps.asking = None;
        self.crew_apps.sheet = Some(id.to_owned());
    }

    /// Closes an app's sheet, and a question over it.
    pub(super) fn close_app_sheet(&mut self) {
        self.crew_apps.sheet = None;
        self.crew_apps.asking = None;
    }

    /// The teammate for whom the page on screen adds apps. Without a page before it, its way back
    /// goes to their Abilities.
    pub(super) fn apps_opened_for(&self) -> Option<String> {
        let shown = self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Apps;
        let member = self.crew_apps.member.as_ref().filter(|_| shown)?;
        self.crew.members.iter().any(|m| m.id == *member).then(|| member.clone())
    }

    /// Escape on that page, with nothing open over it and nothing typed in its search.
    pub(crate) fn escape_member_apps(&mut self) -> bool {
        let busy = self.crew_apps.sheet.is_some() || self.crew_apps.asking.is_some() || !self.mcp_ui.catalog.query.text.is_empty();
        if busy || self.apps_opened_for().is_none() {
            return false;
        }
        self.leave_crew_page();
        true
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

    /// The same for Crew's own pages, without the words of our trade: "Canva", not "Canva MCP".
    /// A name someone typed stays as it is.
    pub(crate) fn app_title(&self, server: &Object) -> String {
        let (own, name, listing) = (name_of(server), self.app_name(server), listing_of(server));
        let given = listing.is_empty() || (name == own && saved_name("", listing) != own);
        if given { own.to_owned() } else { plain_name((name != own).then_some(name), listing) }
    }

    /// The name a new app is saved under: its plain title as a slug, with a number when another
    /// app has it. The host slugs the catalog's title, which can be only "mcp".
    pub(crate) fn crew_app_name(&self, title: &str, given: &str) -> String {
        let want = saved_name(title, "app");
        let numbered = given.strip_prefix(want.as_str()).and_then(|rest| rest.strip_prefix('-'));
        if given == want || numbered.is_some_and(|n| n.parse::<u32>().is_ok()) {
            return given.to_owned();
        }
        let taken = |name: &str| self.mcp_servers().iter().any(|server| name_of(server) == name);
        if !taken(&want) {
            return want;
        }
        (2_u32..).map(|n| format!("{want}-{n}")).find(|name| !taken(name)).unwrap_or(want)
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
            return Some("This device can only watch. Change apps on your computer.");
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

    /// Who the last step has switched on: whom the user picked, else the teammates whose job the
    /// app fits. Nobody gets the app before Done.
    pub(crate) fn crew_apps_picks(&self) -> Vec<String> {
        let target = self.mcp_ui.install.flow.target();
        let suits = |m: &CrewMemberView| match &self.crew_apps.picks {
            Some(picks) => picks.contains(&m.id),
            None => target.is_some_and(|target| fits(&target.name, &target.title, &m.job)),
        };
        self.crew.members.iter().filter(|m| suits(m)).map(|m| m.id.clone()).collect()
    }

    pub(super) fn crew_apps_pick(&mut self, member: &str) {
        let mut picks: BTreeSet<String> = self.crew_apps_picks().into_iter().collect();
        if !picks.remove(member) {
            picks.insert(member.to_owned());
        }
        self.crew_apps.picks = Some(picks);
    }

    /// Done on the last step: the app is switched on for everyone picked there.
    pub(crate) fn crew_apps_done(&mut self) {
        let (Flow::Done { server, .. } | Flow::Probing { server, .. }) = &self.mcp_ui.install.flow else { return };
        let app = server["id"].as_str().unwrap_or_default().to_owned();
        let picks = self.crew_apps_picks();
        self.install_dismiss();
        for member in picks {
            self.crew_apps_give(&member, &app);
        }
    }

    pub(super) fn details_open(&self, of: &str, at_first: bool) -> bool {
        self.crew_apps.details.as_ref().filter(|(key, _)| key == of).map_or(at_first, |(_, open)| *open)
    }

    pub(super) fn set_details(&mut self, of: &str, open: bool) {
        self.crew_apps.details = Some((of.to_owned(), open));
    }

    /// Moves the oldest unfinished grant along. The host's member list decides when it is done, so
    /// a reply lost with the link settles the same way.
    pub(crate) fn crew_apps_tick(&mut self) -> bool {
        self.crew_shelf_tick();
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
