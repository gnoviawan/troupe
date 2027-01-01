//! The addresses of Crew's pages, the browser's Back and Forward over them, and a page's arrow.

use model::chat_route::Write;
use model::crew::{CrewPage, WorkspaceMode};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::PhoneList;
use crate::crew::about_state::AboutTab;
use crate::chat_route::Arrival;
use crate::tests::{present, runtime_with, showing_alpha, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// One handler, then the app's real poll, as a frame runs them.
fn set(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    let now = rt.state.now + 0.1;
    let mut f = Some(f);
    rt.update_if(|s, tx| {
        if let Some(f) = f.take() {
            f(s);
        }
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

/// Mia, Leo and nobody's page open yet, with the address of Today written.
fn on_today(size: (f32, f32)) -> Runtime<State> {
    let mut s = showing_alpha();
    crew::simple_scene(&mut s);
    s.crew_ui.place_loaded = true;
    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, size);
    set(&mut rt, |_| {});
    assert_eq!(hash(&rt), "#/crew");
    rt
}

fn hash(rt: &Runtime<State>) -> &str {
    &rt.state.session.chat_route.hash
}

fn last(rt: &Runtime<State>) -> Option<&Write> {
    rt.state.session.chat_route.writes.last()
}

fn moved(s: &mut State, hash: &str) {
    s.session.chat_route.incoming.borrow_mut().push_back(Arrival::user(hash));
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no {key}")).label.unwrap_or_default()
}

#[test]
fn a_phones_arrows_go_back_the_way_the_user_came() {
    let mut rt = on_today(PHONE);
    set(&mut rt, State::open_phone_people);
    assert_eq!(last(&rt), Some(&Write::Push("#/crew/people".into())));
    set(&mut rt, |s| s.open_crew_member("mia"));
    set(&mut rt, |s| s.open_crew_about("mia"));
    assert_eq!(hash(&rt), "#/crew/m/mia/about");

    tap(&mut rt, "crew-about-back");
    set(&mut rt, |_| {});
    assert_eq!(last(&rt), Some(&Write::Back("#/crew/m/mia".into())), "no new entry for the way back");
    assert_eq!(label(&rt, "crew-member-back"), "Back to Crew");
    tap(&mut rt, "crew-member-back");
    set(&mut rt, |_| {});
    assert_eq!(last(&rt), Some(&Write::Back("#/crew/people".into())));
    assert!(present(&rt, "crew-people") && present(&rt, "crew-phone-tabs"));
}

#[test]
fn the_browsers_back_and_forward_open_the_pages_they_name() {
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
    set(&mut rt, |s| s.open_crew_member("mia"));
    let written = rt.state.session.chat_route.writes.len();
    set(&mut rt, |s| moved(s, "#/crew/schedule"));
    assert_eq!(rt.state.crew.crew_page, CrewPage::Schedule);
    set(&mut rt, |s| moved(s, "#/crew/m/mia"));
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "mia".into() });
    set(&mut rt, |s| moved(s, "#/crew/settings/apps"));
    assert!(present(&rt, "crew-apps-page"));
    assert_eq!(rt.state.session.chat_route.writes.len(), written, "the browser has these entries already");
}

#[test]
fn back_closes_what_is_open_over_the_page_first() {
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| s.open_crew_member("mia"));
    set(&mut rt, |s| s.open_crew_about("mia"));
    set(&mut rt, |s| s.edit_crew_member(Some("mia")));
    assert!(rt.state.crew_ui.editor.is_some());
    set(&mut rt, |s| moved(s, "#/crew/m/mia"));
    assert!(rt.state.crew_ui.editor.is_none(), "the form closed");
    assert!(present(&rt, "crew-about-page"), "and the page under it stays");
    assert_eq!(hash(&rt), "#/crew/m/mia/about");
    set(&mut rt, |s| moved(s, "#/crew/m/mia"));
    assert!(!present(&rt, "crew-about-page") && present(&rt, "crew-member-head"));
}

#[test]
fn back_out_of_crew_shows_code() {
    let mut rt = on_today(DESKTOP);
    set(&mut rt, |s| moved(s, "#/"));
    assert!(!rt.state.in_crew());
    assert_eq!(hash(&rt), "#/");
}

#[test]
fn a_link_opens_its_page_once_the_crew_is_read() {
    let mut s = showing_alpha();
    crew::simple_scene(&mut s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.loaded = false;
    s.crew_ui.place_loaded = true;
    s.chat_route_start("#/crew/m/leo/about");
    let mut rt = runtime_with(s, DESKTOP);
    set(&mut rt, |_| {});
    assert!(!rt.state.in_crew(), "nobody is known yet");
    set(&mut rt, |s| s.crew.loaded = true);
    assert!(rt.state.in_crew() && rt.state.crew_ui.about);
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "leo".into() });
}

#[test]
fn a_link_to_someone_who_is_gone_opens_today() {
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| moved(s, "#/crew/m/nobody"));
    assert_eq!((&rt.state.crew.crew_page, hash(&rt)), (&CrewPage::Today, "#/crew"));
}

#[test]
fn a_page_opened_from_the_crew_tabs_menu_leads_back_there() {
    let mut rt = on_today(PHONE);
    set(&mut rt, State::open_phone_people);
    set(&mut rt, |s| s.open_crew_page(CrewPage::Activity));
    assert_eq!(label(&rt, "crew-phone-back"), "Back to Crew");
    set(&mut rt, State::open_phone_settings);
    set(&mut rt, State::open_crew_initiative);
    assert_eq!(label(&rt, "crew-phone-back"), "Back to Settings");
    tap(&mut rt, "crew-phone-back");
    assert_eq!(rt.state.crew_ui.phone_list, Some(PhoneList::Settings));
}

#[test]
fn after_a_reload_back_is_no_step_forward() {
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| s.open_crew_page(CrewPage::Activity));
    set(&mut rt, |s| s.open_crew_member("mia"));
    let kept = rt.state.crew_address.kept();
    // The browser keeps what this app wrote with the entry, or it has nothing of it.
    for (state, goes) in [(Some(kept.as_str()), Write::Back("#/crew".into())), (None, Write::Replace("#/crew".into()))] {
        let mut rt = on_today(PHONE);
        set(&mut rt, |s| s.open_crew_member("mia"));
        set(&mut rt, |s| s.crew_address.reopened("reload", state));
        set(&mut rt, |s| moved(s, "#/crew/activity"));
        assert_eq!(label(&rt, "crew-phone-back"), "Back to Today", "not on to Mia's chat again, {state:?}");
        tap(&mut rt, "crew-phone-back");
        set(&mut rt, |_| {});
        assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
        assert_eq!(last(&rt), Some(&goes), "{state:?}");
    }
}

#[test]
fn a_page_that_was_closed_is_not_the_one_back_leads_to() {
    // About, opened from a link.
    let mut rt = on_today(DESKTOP);
    set(&mut rt, |s| moved(s, "#/crew/m/mia/about"));
    tap(&mut rt, "crew-about-back");
    set(&mut rt, |_| {});
    assert_eq!(last(&rt), Some(&Write::Replace("#/crew/m/mia".into())));

    // Two pages of Settings.
    let mut rt = on_today(DESKTOP);
    set(&mut rt, State::open_crew_approvals);
    set(&mut rt, State::open_crew_initiative);
    tap(&mut rt, "crew-settings-back");
    set(&mut rt, |_| {});
    assert_eq!(last(&rt), Some(&Write::Back("#/crew".into())));

    // Another page of the rail is no way back.
    set(&mut rt, |s| s.open_crew_member("mia"));
    set(&mut rt, |s| s.open_crew_about("mia"));
    set(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
    assert_eq!(last(&rt), Some(&Write::Push("#/crew/schedule".into())));
}

/// The arrow of About leads to where it was opened, so a phone has "Open chat" beside the name
/// unless that is a chat already.
#[test]
fn about_that_was_opened_from_another_page_has_a_way_to_the_chat_on_a_phone() {
    const OPEN: &str = "crew-about-open-chat";
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| s.open_crew_approvals());
    set(&mut rt, |s| s.open_member_brain("mia"));
    assert!(present(&rt, "crew-about-page"));
    assert_eq!(rt.state.leave_crew_page_words(), "Back to Approvals");
    tap(&mut rt, OPEN);
    set(&mut rt, |_| {});
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "mia".into() });
    assert!(!rt.state.crew_ui.about && rt.state.in_crew(), "her chat");

    set(&mut rt, |s| s.open_crew_about("mia"));
    assert_eq!(rt.state.leave_crew_page_words(), "Back to the chat");
    assert!(present(&rt, "crew-about-page") && !present(&rt, OPEN), "the arrow goes there");
}

/// There were two ways back over the apps for one teammate, and the arrow went to Settings.
/// "Add an app" of a new routine opens them from Schedule, where the filled form waits.
#[test]
fn the_apps_for_a_teammate_lead_back_to_the_page_that_opened_them() {
    type Way = fn(&mut Runtime<State>, &'static str);
    let ways: [(&str, Way); 3] = [
        ("the arrow", |rt, _| tap(rt, "crew-phone-back")),
        ("Escape", |rt, _| {
            let escape = KeyEvent { key: Key::Escape, mods: Mods::default() };
            rt.update_if(|s, tx| crate::keys::on_key(s, &escape, tx));
        }),
        ("the phone's own", |rt, from| set(rt, |s| moved(s, from))),
    ];
    let mia = CrewPage::Member { id: "mia".into() };
    for (from, words, page) in [("#/crew/m/mia/about", "Back to About", mia.clone()), ("#/crew/schedule", "Back to Schedule", CrewPage::Schedule)] {
        for (name, way) in ways {
            let mut rt = on_today(PHONE);
            set(&mut rt, |s| match &page {
                CrewPage::Schedule => s.open_crew_page(CrewPage::Schedule),
                _ => {
                    s.open_about_here("mia");
                    s.select_about_tab(AboutTab::Abilities);
                }
            });
            assert_eq!(hash(&rt), from);
            set(&mut rt, |s| s.open_crew_apps(Some("mia")));
            assert_eq!(label(&rt, "crew-phone-back"), words);
            assert!(!present(&rt, "crew-apps-back"), "one way back on a phone");
            way(&mut rt, from);
            set(&mut rt, |_| {});
            assert_eq!(rt.state.crew.crew_page, page, "{name} to {from}");
            assert_eq!(hash(&rt), from, "{name}");
            if page == mia {
                assert!(rt.state.crew_ui.about && rt.state.crew_ui.about_tab == AboutTab::Abilities, "{name}");
            }
        }
    }

    let mut rt = on_today(DESKTOP);
    set(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
    set(&mut rt, |s| s.open_crew_apps(Some("mia")));
    assert_eq!(label(&rt, "crew-apps-back"), "Back to Schedule", "a computer says the same");
    tap(&mut rt, "crew-apps-back");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Schedule);

    // Opened on this page, there is none before it.
    let mut rt = on_today(PHONE);
    set(&mut rt, |s| s.open_crew_apps(Some("mia")));
    rt.state.crew_address.behind.clear();
    set(&mut rt, |_| {});
    assert_eq!(label(&rt, "crew-phone-back"), "Back to About");
    tap(&mut rt, "crew-phone-back");
    assert_eq!(rt.state.crew.crew_page, mia);
    assert!(rt.state.crew_ui.about && rt.state.crew_ui.about_tab == AboutTab::Abilities);
}
