//! Where the user is in Crew: the address of the page on screen (`#/crew/…`), the page an address
//! opens, and where a back arrow goes. The browser's Back takes the same way as the arrow, because
//! both read the entries this app wrote. Native builds have no browser, and the arrow reads the
//! same list there.

use model::chat_route::{self, Write};
use model::crew::{CrewPage, WorkspaceMode};
use model::crew_route::{self, Place};

use super::apps::SettingsPage;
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
    /// The back arrow was pressed.
    up: bool,
    /// The browser is on its way back, for this long at most.
    leaving: Option<f64>,
}

impl Address {
    pub fn leaving(&self, now: f64) -> bool {
        self.leaving.is_some_and(|until| now < until)
    }

    /// The browser moved.
    pub fn landed(&mut self) {
        self.leaving = None;
    }

    /// This app changed the URL, which was at `left`.
    pub fn wrote(&mut self, write: &Write, left: String, now: f64) {
        match write {
            Write::Push(_) => self.add(left),
            Write::Replace(_) => {}
            Write::Back(_) => {
                self.behind.pop();
                self.leaving = cfg!(target_arch = "wasm32").then_some(now + LEAVING);
            }
        }
    }

    /// The user moved from `left` to `to`, back over these entries or forward to a later one.
    pub fn followed(&mut self, left: &str, to: &str) {
        match self.behind.iter().rposition(|entry| entry == to) {
            Some(at) => self.behind.truncate(at),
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
        let page = match &place {
            Place::Today | Place::People | Place::Done | Place::Hire => CrewPage::Today,
            Place::Schedule => CrewPage::Schedule,
            Place::Activity => CrewPage::Activity,
            Place::Chat(id) => CrewPage::Chat { session_id: id.clone() },
            Place::Member { id, .. } => CrewPage::Member { id: id.clone() },
            Place::Group { id, .. } => CrewPage::Group { id: id.clone() },
            Place::Settings | Place::Approvals | Place::Apps | Place::Initiative => CrewPage::Settings,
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
                self.open_crew_page(page);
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
    fn crew_back_place(&self) -> Place {
        let here = self.crew_place_under();
        let before = self.crew_address.behind.last().and_then(|hash| Place::of(hash));
        before
            .filter(|last| *last != here && *last != Place::Hire && last.parent().as_ref() != Some(&here) && self.crew_has(last))
            .or_else(|| here.parent())
            .unwrap_or(Place::Today)
    }

    /// Whether the page on screen was opened from Code, so that its way back leads there.
    pub(super) fn from_code(&self) -> bool {
        self.crew.mode == WorkspaceMode::Code || self.page_from_code().is_some()
    }

    /// What the back arrow says.
    pub(super) fn leave_crew_page_words(&self) -> String {
        if self.from_code() {
            return "Back to Code".to_owned();
        }
        self.words_back_to(&self.crew_back_place())
    }

    fn words_back_to(&self, place: &Place) -> String {
        let member = |id: &str| self.crew.members.iter().find(|m| m.id == id).map(|m| m.name.clone());
        let group = |id: &str| self.crew.groups.iter().find(|group| group.id == id).map(|group| group.name.clone());
        let name = match place {
            Place::Today | Place::Hire => "Today".to_owned(),
            Place::People => "Crew".to_owned(),
            Place::Schedule => "Schedule".to_owned(),
            Place::Activity => "Activity".to_owned(),
            Place::Done => super::done_alone_view::TITLE.to_owned(),
            Place::Chat(_) => "the chat".to_owned(),
            Place::Member { id, .. } => member(id).unwrap_or_else(|| "the chat".to_owned()),
            Place::Group { id, .. } => group(id).unwrap_or_else(|| "the group".to_owned()),
            Place::Settings => "Settings".to_owned(),
            Place::Approvals => "Approvals".to_owned(),
            Place::Apps => "Apps".to_owned(),
            Place::Initiative => "Initiative".to_owned(),
        };
        format!("Back to {name}")
    }

    /// The back arrow of a page of Crew: to Code when the page was opened there.
    pub(crate) fn leave_crew_page(&mut self) {
        self.crew_address.up = true;
        if self.page_from_code().is_some() {
            self.leave_crew_for_code();
            return;
        }
        let place = self.crew_back_place();
        self.open_crew_place(place);
    }

    /// What the hire page's back arrow says: it leads to the page the form covers.
    pub(super) fn leave_hire_words(&self) -> String {
        self.words_back_to(&self.crew_place_under())
    }

    /// The hire page's back arrow. A hire on its way to the computer stays on screen.
    pub(super) fn leave_hire(&mut self) {
        if self.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
            self.crew_address.up = true;
            super::editor::close_editor(self);
        }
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

    /// Brings the URL in line with the page of Crew on screen, or with the chat on screen after
    /// Crew was left for Code.
    pub(crate) fn crew_address_sync(&mut self) {
        if self.crew_address.launch.is_some() || self.address_held() {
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
            None => self.routed_chat().map_or_else(|| "#/".to_owned(), |id| chat_route::chat_hash(&id)),
        };
        let last = self.crew_address.behind.last().map(String::as_str);
        let write = if settle { Write::Replace(to) } else { crew_route::step(&here, &to, last, up) };
        self.url_write(write);
    }

    /// Closes the newest thing that is open over a page of Crew, and that is no overlay with a
    /// history entry of its own. Whether there was one.
    pub(crate) fn close_crew_sheet(&mut self) -> bool {
        let today = self.on_today();
        let ui = &mut self.crew_ui;
        let ideas = &mut ui.initiative;
        // The questions and the menus are over the sheets.
        if ui.groups.delete.take().is_some()
            || ui.groups.menu.take().is_some()
            || ui.routines.delete.take().is_some()
            || ui.let_go.take().is_some()
            || std::mem::take(&mut ui.pause_all)
            || today && ideas.menu.take().is_some()
            || today && ideas.edit.take().is_some()
            || today && ui.done.menu.take().is_some()
        {
            return true;
        }
        if ideas.settings.dialog.is_some() {
            super::look_dialog::close(self);
        } else if ui.routines.dialog.is_some() {
            super::routine_dialog::close(self);
        } else if ui.routines.panel.is_some() {
            super::routine_panel::close(self);
        } else if ui.groups.draft.is_some() {
            self.close_new_group();
        } else if ui.groups.archived_open {
            ui.groups.archived_open = false;
        } else if let Some(edit) = ui.editor.as_ref().filter(|e| e.id.is_some()) {
            // A save on its way keeps the form, which shows a refusal.
            if !edit.saving {
                super::editor::close_editor(self);
            }
        } else if self.crew_apps.sheet.is_some() {
            self.crew_apps.sheet = None;
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
