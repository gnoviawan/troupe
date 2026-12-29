//! A filled hire form is not lost by leaving it: another page leaves it waiting for "Hire someone",
//! and what closes it asks first. In Crew, and in Code over the panes.

use client::link::Status;
use client::ws::Output;
use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::CrewTab;
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::json;
use troupe_protocol::ws::WsWatchName;

use crate::crew::apps::Tab;
use crate::crew::code_hire::Start;
use crate::new_chat::QuickView;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const QUESTION: &str = "crew-hire-throw-away-dialog";
const LOST: &str = "Sari isn't hired yet, and what you filled in is lost.";
const KEPT: &str = "Your changes are kept";
const ROLE: &str = "Pack before noon.";

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(0.016);
}

/// Escape as the app's own key handler gets it, with nothing else to take it.
fn escape(rt: &mut Runtime<State>) {
    let key = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.update_if(|s, tx| crate::keys::on_key(s, &key, tx));
    settle(rt);
}

fn cancel(rt: &mut Runtime<State>) {
    tap_settled(rt, "crew-hire-cancel");
}

/// A phone goes from the form to the jobs first.
fn arrow(rt: &mut Runtime<State>) {
    if present(rt, "crew-phone-hire-back") {
        tap_settled(rt, "crew-phone-hire-back");
    }
    tap_settled(rt, "crew-phone-hire-close");
}

fn back(rt: &mut Runtime<State>) {
    if present(rt, "crew-phone-hire-back") {
        rt.update_if(|s, _| s.close_crew_sheet());
        settle(rt);
        assert!(!present(rt, QUESTION), "the jobs come first");
    }
    rt.update_if(|s, _| s.close_crew_sheet());
    settle(rt);
}

/// The ✕ beside the page's name, over Code's panes.
fn chip(rt: &mut Runtime<State>) {
    tap_settled(rt, "code-crew-close");
}

type Way = (&'static str, fn(&mut Runtime<State>), (f32, f32));

const IN_CREW: [Way; 7] = [
    ("Escape", escape, DESKTOP),
    ("Escape on a phone", escape, PHONE),
    ("Cancel", cancel, DESKTOP),
    ("Cancel on a phone", cancel, PHONE),
    ("the arrow", arrow, PHONE),
    ("Back", back, DESKTOP),
    ("Back on a phone", back, PHONE),
];

const IN_CODE: [Way; 6] = [
    ("Cancel", cancel, DESKTOP),
    ("Cancel on a phone", cancel, PHONE),
    ("the arrow", arrow, PHONE),
    ("the ✕ of its page", chip, DESKTOP),
    ("Back", back, DESKTOP),
    ("Back on a phone", back, PHONE),
];

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn told(s: &State, title: &str) -> bool {
    s.toasts.visible().iter().any(|t| t.title == title)
}

/// The name, the role and the apps of the open form.
fn written(s: &State) -> Option<(&str, &str, usize)> {
    s.crew_ui.editor.as_ref().map(|e| (e.name.text.as_str(), e.role.text.as_str(), e.apps.len()))
}

fn fill(s: &mut State) {
    s.crew_job("Writer");
    let e = s.crew_ui.editor.as_mut().expect("the form");
    e.name = TextEdit::new("Sari");
    e.role = TextEdit::new(ROLE);
    e.apps = vec!["mail".into()];
}

/// Crew's hire page over Today, with nothing in it.
fn empty() -> State {
    let mut s = State::default();
    crew::hire_jobs_scene(&mut s);
    s
}

fn filled() -> State {
    let mut s = empty();
    fill(&mut s);
    s
}

/// Code with no project, so the hire is a page over the panes.
fn in_code() -> State {
    let mut s = empty();
    s.crew_ui.editor = None;
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.open_code_hire(Start::Job);
    assert_eq!(s.new_chat.quick, Some(QuickView::Crew(CrewTab::Hire)));
    s
}

fn asks(open: fn() -> State, ways: &[Way]) {
    for (way, leave, size) in ways {
        let mut s = open();
        fill(&mut s);
        let mut rt = runtime_with(s, *size);
        settle(&mut rt);
        leave(&mut rt);
        assert!(present(&rt, QUESTION) && says(&rt, "Throw this away?") && says(&rt, LOST), "{way}");
        tap_settled(&mut rt, "cancel");
        assert!(!present(&rt, QUESTION), "{way}: they keep writing");
        assert_eq!(written(&rt.state), Some(("Sari", ROLE, 1)), "{way}");

        leave(&mut rt);
        tap_settled(&mut rt, "confirm");
        assert!(rt.state.crew_ui.editor.is_none() && rt.state.crew_ui.throw_away.is_none(), "{way}");
        assert!(!present(&rt, "crew-hire-dialog") && !present(&rt, QUESTION), "{way}");
    }
}

#[test]
fn a_filled_hire_asks_before_it_closes() {
    asks(empty, &IN_CREW);
}

#[test]
fn a_filled_hire_over_codes_panes_asks_too() {
    asks(in_code, &IN_CODE);
}

#[test]
fn a_hire_with_nothing_typed_closes_at_once() {
    let ways: [(&str, fn(&mut Runtime<State>), (f32, f32)); 4] = [
        ("Escape", escape, DESKTOP),
        ("Escape on a phone", escape, PHONE),
        ("Cancel", cancel, DESKTOP),
        ("the arrow", arrow, PHONE),
    ];
    for (way, leave, size) in ways {
        // A picked job is one press, and not something typed.
        for job in [None, Some("Writer")] {
            let mut s = empty();
            if let Some(job) = job {
                s.crew_job(job);
            }
            let mut rt = runtime_with(s, size);
            settle(&mut rt);
            leave(&mut rt);
            assert!(rt.state.crew_ui.editor.is_none() && !present(&rt, QUESTION), "{way}, {job:?}");
        }
    }
    let mut rt = runtime_with(in_code(), DESKTOP);
    settle(&mut rt);
    cancel(&mut rt);
    assert!(rt.state.crew_ui.editor.is_none() && rt.state.new_chat.quick.is_none());
}

#[test]
fn back_over_the_question_keeps_the_form() {
    let mut rt = runtime_with(filled(), DESKTOP);
    settle(&mut rt);
    back(&mut rt);
    assert!(present(&rt, QUESTION));
    back(&mut rt);
    assert!(!present(&rt, QUESTION) && present(&rt, "crew-hire-dialog"));
    assert_eq!(written(&rt.state), Some(("Sari", ROLE, 1)));
}

#[test]
fn another_page_of_crew_leaves_a_filled_hire_waiting() {
    let pages: [(&str, fn(&mut State)); 4] = [
        ("Today", |s| s.open_crew_page(CrewPage::Today)),
        ("Schedule", |s| s.open_crew_page(CrewPage::Schedule)),
        ("Settings", |s| s.open_crew_page(CrewPage::Settings)),
        ("Leo", |s| s.open_crew_member("leo")),
    ];
    for (page, open) in pages {
        let mut s = filled();
        open(&mut s);
        assert!(s.crew_ui.editor.is_none(), "{page} is on screen");
        assert!(told(&s, KEPT), "{page}");
        s.edit_crew_member(None);
        assert!(!told(&s, KEPT), "{page}: it is back, so nothing says that it waits");
        assert_eq!(written(&s), Some(("Sari", ROLE, 1)), "{page}");
        assert_eq!(s.crew_ui.editor.as_ref().and_then(|e| e.job), Some("Writer"), "{page}");
        // It is the form again, and no second copy waits.
        s.crew_ui.editor = None;
        s.edit_crew_member(None);
        assert_eq!(written(&s), Some(("", "", 0)), "{page}");
    }

    let mut s = empty();
    s.open_crew_page(CrewPage::Today);
    assert!(s.crew_ui.editor.is_none() && !told(&s, KEPT), "nothing was in it");
}

/// Nobody who hires is sent to the technical settings, and the form waits while they look around.
#[test]
fn browse_apps_shows_crews_own_and_the_hire_waits() {
    // Tall enough for the whole form.
    for size in [(1440.0, 2400.0), (390.0, 2600.0)] {
        let mut s = State::default();
        crew::hire_no_apps_scene(&mut s);
        let e = s.crew_ui.editor.as_mut().expect("the form");
        (e.name, e.role) = (TextEdit::new("Sari"), TextEdit::new(ROLE));
        let mut rt = runtime_with(s, size);
        settle(&mut rt);
        tap_settled(&mut rt, "crew-hire-browse-apps");
        assert!(rt.state.crew_apps_open() && rt.state.crew_apps.tab == Tab::All, "{size:?}");
        assert!(!rt.state.overlays.is_open(crate::settings_view::APP) && told(&rt.state, KEPT), "{size:?}");
        rt.state.edit_crew_member(None);
        assert_eq!(written(&rt.state), Some(("Sari", ROLE, 0)), "{size:?}");
    }
}

#[test]
fn hire_someone_pressed_on_the_page_wipes_nothing() {
    let mut rt = runtime_with(filled(), DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-hire-add");
    assert_eq!(written(&rt.state), Some(("Sari", ROLE, 1)));
    tap_settled(&mut rt, "crew-member-leo");
    assert!(present(&rt, "crew-member-chat"));
    tap_settled(&mut rt, "crew-hire-add");
    assert!(present(&rt, "crew-hire-dialog"));
    assert_eq!(written(&rt.state), Some(("Sari", ROLE, 1)));
}

#[test]
fn a_job_on_the_empty_today_opens_a_kept_hire_as_it_was() {
    let job = |s: &State| s.crew_ui.editor.as_ref().and_then(|e| e.job);
    let mut s = filled();
    s.crew.members.clear();
    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-zero-job-Orders");
    assert_eq!((written(&rt.state), job(&rt.state)), (Some(("Sari", ROLE, 1)), Some("Writer")));

    let mut s = empty();
    s.crew.members.clear();
    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-zero-job-Orders");
    assert_eq!(job(&rt.state), Some("Orders"), "nothing was kept, so the press picks it");
}

/// The form that opens is not the one that was asked for, so it says why, with the way to the other.
#[test]
fn a_kept_hire_says_why_it_opened_and_can_be_thrown_away_for_the_job_that_was_pressed() {
    let job = |s: &State| s.crew_ui.editor.as_ref().and_then(|e| e.job);
    for size in [DESKTOP, PHONE] {
        let mut s = filled();
        s.crew.members.clear();
        s.open_crew_page(CrewPage::Today);
        let mut rt = runtime_with(s, size);
        settle(&mut rt);
        tap_settled(&mut rt, "crew-zero-job-Orders");
        assert!(present(&rt, "crew-hire-name"), "a phone is on the form at once: {size:?}");
        assert!(says(&rt, "You were hiring Sari. Finish or throw this away first."));
        tap_settled(&mut rt, "crew-hire-instead-throw");
        assert_eq!(job(&rt.state), Some("Orders"));
        assert!(present(&rt, "crew-hire-name") && !present(&rt, "crew-hire-instead") && !present(&rt, QUESTION));
        assert_eq!(written(&rt.state).map(|(name, _, apps)| (name, apps)), Some(("", 0)), "nothing of Sari is left");
    }

    // Without a name, and gone once "Hire someone" was pressed for it.
    let mut s = filled();
    s.crew_ui.editor.as_mut().expect("the hire").name = TextEdit::new("");
    s.crew.members.clear();
    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-zero-job-Orders");
    assert!(says(&rt, "You were hiring somebody. Finish or throw this away first."));
    rt.update_if(|s, _| {
        s.open_crew_page(CrewPage::Today);
        s.edit_crew_member(None);
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "crew-hire-dialog") && !present(&rt, "crew-hire-instead"));
}

/// What is typed in the form now is no news to who left it.
#[test]
fn the_note_about_a_kept_hire_names_them_as_they_were_and_says_what_is_known() {
    let kept = |sent: Option<&str>| {
        let mut s = filled();
        s.crew_ui.editor.as_mut().expect("the hire").sent = sent.map(str::to_owned);
        s.crew.members.clear();
        s.open_crew_page(CrewPage::Today);
        let mut rt = runtime_with(s, PHONE);
        settle(&mut rt);
        settle(&mut rt);
        tap_settled(&mut rt, "crew-zero-job-Orders");
        rt.update_if(|s, _| {
            s.crew_ui.editor.as_mut().expect("the hire").name = TextEdit::new("Sa");
            true
        });
        settle(&mut rt);
        rt
    };
    assert!(says(&kept(None), "You were hiring Sari. Finish or throw this away first."));
    // The link closed on it.
    let rt = kept(Some("sari"));
    assert!(says(&rt, "Sari may be hired already. Finish or throw this away first."));
    assert!(!says(&rt, "You were hiring Sari. Finish or throw this away first."));
}

#[test]
fn a_look_at_code_and_back_leaves_the_hire_over_a_teammates_page() {
    let mut s = filled();
    s.crew.crew_page = CrewPage::Member { id: "leo".into() };
    s.switch_workspace(WorkspaceMode::Code);
    assert_eq!(written(&s), None);
    s.switch_workspace(WorkspaceMode::Crew);
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)));
    assert!(!told(&s, KEPT), "nothing was put away");
}

#[test]
fn a_teammate_opened_from_code_stands_over_a_hire_that_was_left_in_crew() {
    let from_code = |mut s: State| {
        s.switch_workspace(WorkspaceMode::Code);
        s.open_in_crew("leo");
        assert!(s.crew_ui.editor.is_none(), "the press named Leo");
        assert_eq!(s.crew.crew_page, CrewPage::Member { id: "leo".into() });
        s
    };
    let mut s = from_code(filled());
    assert!(told(&s, KEPT));
    s.edit_crew_member(None);
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)), "Hire someone goes on with it");

    let mut s = from_code(empty());
    assert!(!told(&s, KEPT), "nothing was in it");
    s.edit_crew_member(None);
    assert_eq!(written(&s), Some(("", "", 0)));
}

#[test]
fn another_page_over_codes_hire_leaves_it_under_it() {
    let mut s = in_code();
    fill(&mut s);
    s.open_code_page(CrewTab::Activity);
    s.crew_code_tick();
    assert_eq!(s.new_chat.quick, Some(QuickView::Crew(CrewTab::Activity)));
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)), "it waits");

    // The browser goes back past both of them.
    s.code_root_arrived();
    assert_eq!(s.new_chat.quick, Some(QuickView::Crew(CrewTab::Hire)));
    assert!(s.crew_ui.throw_away.is_some() && written(&s).is_some(), "Back asks here too");
    s.crew_ui.throw_away = None;

    s.open_code_page(CrewTab::Activity);
    s.open_code_hire(Start::Job);
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)), "Hire someone goes on with it");
    s.leave_code_tab(CrewTab::Hire.tab_id());
    assert!(s.crew_ui.editor.is_none(), "and a closed one is gone, whatever it was opened from");
}

#[test]
fn an_edit_of_a_teammate_over_codes_hire_gives_it_back() {
    let mut s = in_code();
    fill(&mut s);
    s.edit_crew_member(Some("leo"));
    s.crew_code_tick();
    assert_eq!(s.crew_ui.editor.as_ref().and_then(|e| e.id.as_deref()), Some("leo"));
    assert!(s.close_crew_sheet());
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)));
}

#[test]
fn a_left_hire_that_landed_after_all_is_not_offered_again() {
    let crew = |s: &mut State, ids: &[&str]| {
        let members: Vec<_> =
            ids.iter().map(|id| json!({"id": id, "name": id, "brain": {"agentId": "assistant"}})).collect();
        s.apply(Output::WatchState {
            watch: WsWatchName::Crew,
            scope: String::new(),
            state: json!({ "members": members }),
        });
    };
    let left = |ids: &[&str]| {
        let mut s = filled();
        s.crew.host = Some(s.host_switcher.active_host_id.clone());
        s.crew_ui.editor.as_mut().expect("the form").agent = "assistant".into();
        s.save_crew_member(false);
        s.begin();
        s.apply(Output::Status(Status::Live));
        crew(&mut s, &["mia"]);
        let mut rt = runtime_with(s, DESKTOP);
        settle(&mut rt);
        back(&mut rt);
        assert!(says(&rt, "Sari isn't hired yet, and what you filled in is lost."), "the crew was read since");
        tap_settled(&mut rt, "cancel");
        let mut s = rt.state;
        s.open_crew_page(CrewPage::Today);
        crew(&mut s, ids);
        s
    };
    let mut s = left(&["mia", "sari"]);
    assert!(told(&s, "Sari joined your crew"));
    s.edit_crew_member(None);
    assert_eq!(written(&s), Some(("", "", 0)));

    let mut s = left(&["mia"]);
    s.edit_crew_member(None);
    assert_eq!(written(&s), Some(("Sari", ROLE, 1)), "it did not land, so it can be sent again");
}
