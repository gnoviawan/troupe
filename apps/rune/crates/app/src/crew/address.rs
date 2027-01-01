//! Where the user is in Crew: the address of the page on screen (`#/crew/…`), the page an address
//! opens, and where a back arrow goes. The browser's Back takes the same way as the arrow, because
//! both read the entries this app wrote. Native builds have no browser, and the arrow reads the
//! same list there.

use model::chat_route::{self, Write};
use model::crew::{CrewPage, WorkspaceMode};
use model::code_route::CrewAt;
use model::crew_route::{self, Place};
use model::workspace::CrewTab;

use super::about_state::AboutTab;
use super::apps::SettingsPage;
use super::code_tabs::Shown;
use super::hire_form::Editor;
use super::skill_form::Over;
use crate::new_chat::QuickView;
use crate::{Route, State};

/// A page only a phone has, because on a computer it is the rail. In memory only: `CrewPage` is
/// saved per device, and an older build could not read a new variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneList {
    People,
    Settings,
}

/// As many entries as the arrow can go back over.
const ENTRIES: usize = 50;
/// The browser answers a Back within this many seconds, or it is given up.
const LEAVING: f64 = 1.0;

/// This window's way through the browser's history.
#[derive(Default)]
pub(crate) struct Address {
    /// The addresses of the entries before the current one, newest last.
    behind: Vec<String>,
    /// The page the app was opened on, until this device's place and the crew are read.
    pub launch: Option<Place>,
    /// The next address takes the current entry's place: the app opened a page by itself.
    pub settle: bool,
    /// The page on screen was left by its way back.
    pub up: bool,
    /// The browser is on its way back, for this long at most.
    leaving: Option<f64>,
    /// Another computer was opened from this workspace. Its own place for this device waits for that.
    pub arrive: Option<WorkspaceMode>,
    /// The app was opened on an address of Code, so this device's place in Crew waits.
    code: bool,
    /// The page was read again, and the browser did not keep what was behind it.
    lost: bool,
}

/// What a history entry of this app keeps about the ones before it. The overlays' own entries
/// start with other words (`ui::overlay::history`).
const KEPT: &str = "troupe-behind:";

impl Address {
    /// What the browser keeps with the current entry, for a reload.
    pub fn kept(&self) -> String {
        format!("{KEPT}{}", serde_json::json!(self.behind))
    }

    /// The page was opened as `load` says (`PerformanceNavigationTiming.type`), on an entry with
    /// this state. After a reload Back would else look like a step to a new page.
    pub fn reopened(&mut self, load: &str, state: Option<&str>) {
        let behind: Option<Vec<String>> = state.and_then(|state| serde_json::from_str(state.strip_prefix(KEPT)?).ok());
        self.lost = behind.is_none() && load != "navigate";
        self.behind = behind.unwrap_or_default();
    }

    /// The app was opened on `hash`.
    pub fn launched(&mut self, hash: &str) {
        self.launch = Place::of(hash);
        self.code = chat_route::session_of(hash).is_some() || CrewAt::of(hash).is_some();
    }

    /// Whether the address the app was opened on keeps it in Code. True once.
    pub fn opened_in_code(&mut self) -> bool {
        std::mem::take(&mut self.code)
    }

    /// The address of the entry before the current one.
    pub fn last(&self) -> Option<&str> {
        self.behind.last().map(String::as_str)
    }

    pub fn leaving(&self, now: f64) -> bool {
        self.leaving.is_some_and(|until| now < until)
    }

    /// The browser moved.
    pub fn landed(&mut self) {
        self.leaving = None;
    }

    /// This app changed the URL, which was at `left`. How many entries a Back goes over.
    pub fn wrote(&mut self, write: &Write, left: String, now: f64) -> usize {
        match write {
            Write::Push(_) => self.add(left),
            Write::Replace(_) => {}
            Write::Back(to) => {
                let entries = self.behind.len();
                let at = self.behind.iter().rposition(|entry| crew_route::same(entry, to));
                self.behind.truncate(at.unwrap_or(entries.saturating_sub(1)));
                self.leaving = cfg!(target_arch = "wasm32").then_some(now + LEAVING);
                return (entries - self.behind.len()).max(1);
            }
        }
        0
    }

    /// The user moved from `left` to `to`, back over these entries or forward to a later one.
    pub fn followed(&mut self, left: &str, to: &str) {
        match self.behind.iter().rposition(|entry| entry == to) {
            Some(at) => self.behind.truncate(at),
            // Back or forward, nobody knows. The arrow goes to the page this one belongs to.
            None if self.lost => self.behind.clear(),
            None => self.add(left.to_owned()),
        }
    }

    fn add(&mut self, hash: String) {
        self.behind.push(hash);
        if self.behind.len() > ENTRIES {
            self.behind.remove(0);
        }
    }
}

impl State {
    /// The page of Crew on screen.
    pub(crate) fn crew_place(&self) -> Place {
        if super::shell::hiring(self) { Place::Hire } else { self.crew_place_under() }
    }

    /// The page on screen, or the one the hire form covers.
    fn crew_place_under(&self) -> Place {
        let ui = &self.crew_ui;
        match ui.phone_list {
            Some(PhoneList::People) => return Place::People,
            Some(PhoneList::Settings) => return Place::Settings,
            None => {}
        }
        match &self.crew.crew_page {
            CrewPage::Today if ui.done.page => Place::Done,
            CrewPage::Today => Place::Today,
            CrewPage::Schedule => Place::Schedule,
            CrewPage::Activity => Place::Activity,
            CrewPage::Chat { session_id } => Place::Chat(session_id.clone()),
            CrewPage::Member { id } => Place::Member { id: id.clone(), about: ui.about },
            CrewPage::Group { id } => Place::Group { id: id.clone(), about: ui.groups.about.as_ref() == Some(id) },
            CrewPage::Settings => match self.crew_apps.page {
                SettingsPage::Approvals => Place::Approvals,
                SettingsPage::Apps => Place::Apps,
                SettingsPage::Initiative => Place::Initiative,
                SettingsPage::Projects => Place::Projects,
                SettingsPage::Phone => Place::YourPhone,
            },
        }
    }

    /// Whether the page still exists. Before the crew is read, nobody is known to be gone.
    fn crew_has(&self, place: &Place) -> bool {
        match place {
            Place::Member { id, .. } => !self.crew.loaded || self.crew.members.iter().any(|m| m.id == *id),
            Place::Group { id, .. } => !self.crew.loaded || self.crew.groups.iter().any(|group| group.id == *id),
            _ => true,
        }
    }

    /// Puts the page at an address on screen, in the Crew workspace. A teammate or a group that is
    /// gone gives Today.
    pub(crate) fn open_crew_place(&mut self, place: Place) {
        let place = if self.crew_has(&place) { place } else { Place::Today };
        // Read before the page goes, which forgets it.
        let abilities_of = self.apps_opened_for();
        let page = match &place {
            Place::Today | Place::People | Place::Done | Place::Hire => CrewPage::Today,
            Place::Schedule => CrewPage::Schedule,
            Place::Activity => CrewPage::Activity,
            Place::Chat(id) => CrewPage::Chat { session_id: id.clone() },
            Place::Member { id, .. } => CrewPage::Member { id: id.clone() },
            Place::Group { id, .. } => CrewPage::Group { id: id.clone() },
            Place::Settings | Place::Approvals | Place::Apps | Place::Initiative | Place::Projects | Place::YourPhone => CrewPage::Settings,
        };
        self.route = Route::Workspace;
        if self.crew.mode != WorkspaceMode::Crew {
            // The switch opens the last page of Crew, which would start another teammate's chat.
            self.crew.last_crew_page = page.clone();
            self.switch_workspace(WorkspaceMode::Crew);
        }
        match place {
            Place::Today | Place::Schedule | Place::Activity => self.open_crew_page(page),
            Place::People => self.open_phone_people(),
            Place::Done => {
                self.open_crew_page(page);
                self.show_done_page(true);
            }
            Place::Hire => {
                // Not a page over the form, so a filled one is not put away first.
                self.show_crew_page(page);
                self.edit_crew_member(None);
            }
            Place::Chat(id) => {
                self.open_stopped_chat(&id);
                self.open_crew_page(page);
            }
            Place::Member { id, about } => {
                // The chat under an open About is there already.
                if self.crew.crew_page == page && self.crew_ui.about && !about {
                    self.close_crew_about();
                    return;
                }
                self.show_crew_member(&id);
                if about {
                    self.open_crew_about(&id);
                }
                // From the apps that were added for them.
                if about && abilities_of.as_ref() == Some(&id) {
                    self.select_about_tab(AboutTab::Abilities);
                }
            }
            Place::Group { id, about } => {
                self.open_crew_page(page);
                if about {
                    self.open_group_about(&id);
                }
            }
            Place::Settings => self.open_phone_settings(),
            Place::Approvals => self.open_crew_approvals(),
            Place::Apps => self.open_crew_apps(None),
            Place::Initiative => self.open_crew_initiative(),
            Place::Projects => self.open_crew_projects(),
            Place::YourPhone => self.open_crew_phone(),
        }
    }

    /// Everybody on the crew and the groups: the Crew tab of a phone.
    pub(crate) fn open_phone_people(&mut self) {
        self.open_crew_page(CrewPage::Today);
        self.crew_ui.phone_list = Some(PhoneList::People);
    }

    /// The list of the Settings pages, on a phone.
    pub(crate) fn open_phone_settings(&mut self) {
        self.open_crew_approvals();
        self.crew_ui.phone_list = Some(PhoneList::Settings);
    }

    /// Where the back arrow of the page goes: to the page the user came from, else to the one this
    /// page belongs to.
    pub(super) fn crew_back_place(&self) -> Place {
        let here = self.crew_place_under();
        let before = self.crew_address.behind.last().and_then(|hash| Place::of(hash));
        before
            .filter(|last| *last != here && *last != Place::Hire && last.parent().as_ref() != Some(&here) && self.crew_has(last))
            // The apps for a teammate belong to their Abilities.
            .or_else(|| self.apps_opened_for().map(|id| Place::Member { id, about: true }))
            .or_else(|| here.parent())
            .unwrap_or(Place::Today)
    }

    /// What the back arrow says.
    pub(super) fn leave_crew_page_words(&self) -> &'static str {
        if self.crew.mode == WorkspaceMode::Code {
            return self.leave_code_words();
        }
        if self.page_from_code().is_some() {
            return "Back to Code";
        }
        match self.crew_back_place() {
            Place::Today | Place::Hire => "Back to Today",
            Place::People => "Back to Crew",
            Place::Schedule => "Back to Schedule",
            Place::Activity => "Back to Activity",
            Place::Done => "Back to Done without asking",
            Place::Member { about: false, .. } | Place::Chat(_) => "Back to the chat",
            Place::Group { about: false, .. } => "Back to the group",
            Place::Member { .. } => "Back to About",
            Place::Group { .. } => "Back to the group's settings",
            Place::Settings => "Back to Settings",
            Place::Approvals => "Back to Approvals",
            Place::Apps => "Back to Apps",
            Place::Initiative => "Back to Initiative",
            Place::Projects => "Back to Projects",
            Place::YourPhone => "Back to Your phone",
        }
    }

    /// The back arrow of a page of Crew: to Code when the page was opened there.
    pub(crate) fn leave_crew_page(&mut self) {
        self.crew_address.up = true;
        if self.page_from_code().is_some() {
            let abilities_of = self.apps_opened_for();
            self.leave_crew_for_code();
            if let Some(member) = abilities_of {
                self.open_about_here(&member);
                self.select_about_tab(AboutTab::Abilities);
            }
            return;
        }
        let place = self.crew_back_place();
        self.open_crew_place(place);
    }

    /// The page the app was opened on, once this device's place and the crew are read. Whether it
    /// opened now.
    pub(crate) fn crew_address_launch(&mut self) -> bool {
        let read = self.crew_ui.place_loaded && (self.crew.loaded || self.crew.unavailable.is_some());
        let Some(place) = read.then(|| self.crew_address.launch.take()).flatten() else { return false };
        log::info!("[route] opening the Crew page of the URL");
        self.crew_address.settle = true;
        self.open_crew_place(place);
        true
    }

    /// Brings the URL in line with the page of Crew on screen, or with what Code has in front
    /// after Crew was left for it.
    pub(crate) fn crew_address_sync(&mut self) {
        if self.crew_address.launch.is_some() || self.address_held() {
            return;
        }
        let waits = if self.in_crew() {
            // The address of a link to Code stays until it opens.
            self.code_link_waits() && Place::of(&self.session.chat_route.hash).is_none()
        } else {
            // What Code will show is on its way.
            self.session.chat.open_when_shown.is_some() || !self.workspace_settled()
        };
        if waits {
            return;
        }
        let up = std::mem::take(&mut self.crew_address.up);
        let settle = std::mem::take(&mut self.crew_address.settle);
        let here = self.session.chat_route.hash.clone();
        let place = self.in_crew().then(|| self.crew_place());
        if place == Place::of(&here) {
            return;
        }
        let to = match place {
            Some(place) => place.hash(),
            None => self.code_address(),
        };
        let write = if settle { Write::Replace(to) } else { crew_route::step(&here, &to, &self.crew_address.behind, up) };
        self.url_write(write);
    }

    /// Closes the newest thing that is open over a page of Crew, in either workspace, and that is
    /// no overlay with a history entry of its own. Whether there was one. What the other workspace
    /// still has open stays as it is.
    pub(crate) fn close_crew_sheet(&mut self) -> bool {
        if self.route != Route::Workspace {
            return false;
        }
        let crew = self.in_crew();
        let page = crew || self.code_crew_on_screen().iter().any(|shown| matches!(shown, Shown::Page(_)));
        let hiring = crew || self.code_hire_on();
        // Among the panes the hire is a tab, which Back leaves open with what is in it.
        let over = crew || self.new_chat.quick == Some(QuickView::Crew(CrewTab::Hire));
        let today = self.on_today();
        let skill = self.shown_skill_sheet().is_some_and(|sheet| page || sheet.over != Over::Abilities);
        // One that was suggested in a chat is over that chat too, and one of the Automations tab over that.
        let routine = page || self.routine_over_its_answer() || self.code_automations_on();
        let ui = &mut self.crew_ui;
        let ideas = &mut ui.initiative;
        // The questions and the menus are over the sheets.
        if ui.throw_away.take().is_some()
            || ui.groups.delete.take().is_some()
            || ui.groups.menu.take().is_some()
            || routine && ui.routines.delete.take().is_some()
            || page && ui.let_go.take().is_some()
            || page && std::mem::take(&mut ui.pause_all)
            || crew && self.crew_apps.asking.take().is_some()
            || crew && std::mem::take(&mut ui.phone.asking)
            || page && ui.routines.menu.take().is_some()
            || page && ideas.settings.menu.take().is_some()
            || !crew && ui.code_tabs.card_menu.take().is_some()
            || today && ideas.menu.take().is_some()
            || today && ideas.edit.take().is_some()
            || today && ui.done.menu.take().is_some()
        {
            return true;
        }
        // On a phone a hire is two steps, and Back goes from the form to the jobs.
        if let Some(hire) = ui.editor.as_mut().filter(|e| hiring && e.id.is_none() && e.on_form && !e.saving)
            && !self.rail.drag.desktop.get()
        {
            hire.on_form = false;
        } else if skill {
            super::skill_calls::leave(self);
        } else if page && ideas.settings.dialog.is_some() {
            super::look_dialog::close(self);
        } else if routine && ui.routines.dialog.is_some() {
            super::routine_dialog::leave(self);
        } else if routine && ui.routines.panel.is_some() {
            super::routine_panel::close(self);
        } else if ui.groups.draft.is_some() {
            super::keep_draft::leave(self, &super::group_new::FORM);
        } else if ui.groups.archived_open {
            ui.groups.archived_open = false;
        } else if over && ui.editor.as_ref().is_some_and(Editor::filled) {
            self.leave_hire();
        } else if let Some(edit) = ui.editor.as_ref().filter(|e| page && e.id.is_some()) {
            // A save on its way keeps the form, which shows a refusal.
            if !edit.saving {
                super::editor::close_editor(self);
            }
        } else if crew && self.crew_apps.sheet.is_some() {
            self.close_app_sheet();
        } else if crew && self.crew_ui.approval_settings.sheet.is_some() {
            self.crew_ui.approval_settings.sheet = None;
        } else if crew && self.crew_ui.known.open {
            self.crew_ui.known.close();
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
