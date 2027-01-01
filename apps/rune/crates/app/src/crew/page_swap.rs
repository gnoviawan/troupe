//! What is on screen of Crew, as one string: when it changes, the page changed. The app's root
//! lands that commit whole (`ui::workspace::swapped`), so a page never fades or slides in.

use model::crew::{CrewPage, MemberChat};
use model::workspace::CrewTab;

use super::about_state::AboutTab;
use super::apps::SettingsPage;
use super::code_tabs::Shown;
use crate::State;

/// Every switch of a page: Crew's pages and their tabs, Crew and Code, what Code shows of Crew,
/// and the steps of first run. A page's own list or conversation arriving counts too: the
/// words that hold its place leave with no fade.
pub(crate) fn place(s: &State) -> String {
    let ui = &s.crew_ui;
    let run = &s.first_run;
    if s.onboarding_shown() {
        return format!("first run {} {:?}", run.step, run.crew.path);
    }
    // A phone shows a hire in two steps.
    let form = ui.editor.as_ref().is_some_and(|e| e.on_form);
    if !s.in_crew() {
        let pages = s.code_crew_on_screen().into_iter().map(|shown| match shown {
            Shown::Group(id) => group(s, id),
            Shown::Page(CrewTab::About { member }) => about(s, member),
            Shown::Page(page) => page.tab_id().to_owned(),
        });
        return format!("code {form} {:?}", pages.collect::<Vec<_>>());
    }
    if super::shell::hiring(s) {
        return format!("hire {form}");
    }
    let loaded = s.crew.loaded;
    let read = |chat: &str| s.session.chat.loaded.contains(chat);
    if let Some(list) = ui.phone_list {
        return format!("list {list:?} {loaded}");
    }
    match &s.crew.crew_page {
        CrewPage::Today => format!("today {loaded} {} {}", run.crew.in_crew, ui.done.page),
        CrewPage::Schedule => format!("routines {}", ui.feeds.all_routines),
        CrewPage::Activity => "activity".to_owned(),
        CrewPage::Chat { session_id } => format!("chat {session_id} {}", read(session_id)),
        CrewPage::Settings if s.crew_apps.page == SettingsPage::Initiative => {
            format!("settings initiative {loaded} {:?}", ui.initiative.list.status)
        }
        CrewPage::Settings if s.crew_apps.page == SettingsPage::Projects => format!("settings projects {loaded}"),
        CrewPage::Settings if s.crew_apps.page == SettingsPage::Phone => format!("settings phone {}", ui.phone.place()),
        CrewPage::Settings => format!("settings {:?} {:?}", s.crew_apps.page, s.crew_apps.tab),
        CrewPage::Member { id } if ui.about => about(s, id),
        CrewPage::Member { id } => {
            let chat = super::member_view::shown_chat(s, id);
            let failed = matches!(&s.crew.member_chat, MemberChat::Error { member_id, .. } if member_id == id);
            format!("member {id} {loaded} {} {chat:?} {} {failed}", s.crew.detailed, chat.is_some_and(read))
        }
        CrewPage::Group { id } => group(s, id),
    }
}

/// What a member's About page shows, in either workspace.
fn about(s: &State, id: &str) -> String {
    let (ui, loaded) = (&s.crew_ui, s.crew.loaded);
    if ui.about_tab == AboutTab::Initiative {
        let read = ui.initiative.list.member(id).is_some();
        return format!("about {id} {loaded} initiative {read} {:?}", ui.initiative.list.status);
    }
    format!("about {id} {loaded} {:?}", ui.about_tab)
}

/// What a group's page shows, in either workspace.
fn group(s: &State, id: &str) -> String {
    let (ui, loaded) = (&s.crew_ui, s.crew.loaded);
    if ui.groups.about.as_deref() == Some(id) {
        return format!("about group {id} {loaded}");
    }
    if let Some(work) = s.work_in(id) {
        let read = s.session.chat.loaded.contains(work.chat());
        return format!("work {} {read}", work.chat());
    }
    let read = ui.rooms.group(id).is_some_and(|room| room.room.loaded);
    format!("group {id} {loaded} {} {read} {}", s.crew.detailed, s.crew.group_panel_closed)
}
