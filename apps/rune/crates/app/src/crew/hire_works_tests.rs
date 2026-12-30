use serde_json::json;

use super::*;
use crate::crew::where_scenes::code_hire_folders_scene;
use crate::crew_about_tests::{settle_last_upsert, upserts};
use crate::crew_groups_tests::update;
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with};

const SIZES: [(f32, f32); 2] = [(1440.0, 2000.0), (390.0, 2600.0)];

fn hiring() -> State {
    let mut s = State::default();
    code_hire_folders_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s
}

fn works(s: &State) -> (Vec<String>, Vec<String>) {
    let works = &s.crew_ui.editor.as_ref().expect("the form").works;
    (works.projects.clone(), works.folders.clone())
}

#[test]
fn a_hire_shows_where_they_will_work() {
    for size in SIZES {
        let mut rt = runtime_with(hiring(), size);
        let texts = |rt: &rune::Runtime<State>| rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect::<Vec<_>>();
        let shown = texts(&rt);
        for words in ["Works in", "kopi-arunika-web", "Invoices 2026", "Documents/Invoices 2026"] {
            assert!(shown.iter().any(|text| text == words), "{words} at {size:?}");
        }
        assert!(shown.iter().any(|text| text.starts_with("Rani knows these folders") && text.contains("This is no lock")), "{size:?}");
        update(&mut rt, |s| s.hire_project("shop", false));
        assert!(!present(&rt, "crew-hire-project-shop") && present(&rt, "crew-hire-folder-0"));

        update(&mut rt, |s| s.crew_ui.approvals.view_only = true);
        assert!(!present(&rt, "crew-hire-folder-add") && present(&rt, "crew-hire-folders-cannot"), "{size:?}");
        update(&mut rt, |s| s.crew.takes.folders = false);
        assert!(!texts(&rt).iter().any(|text| text == "Works in"), "an older computer at {size:?}");
    }
}

#[test]
fn a_folder_is_picked_once_and_five_times_at_the_most() {
    let mut s = hiring();
    s.hire_folder_picked("/Users/dina/Documents/Invoices 2026/");
    assert_eq!(works(&s).1.len(), 1);
    for n in 0..9 {
        s.hire_folder_picked(&format!("/srv/{n}"));
    }
    assert_eq!(works(&s).1.len(), MAX_FOLDERS);
}

#[test]
fn what_was_picked_counts_as_filled_in() {
    let mut s = hiring();
    let e = s.crew_ui.editor.as_mut().expect("the form");
    e.name = rune::TextEdit::new("");
    e.can_ask.clear();
    e.works = HireWorks::default();
    let without = e.filled();
    e.works.folders.push("/srv/shop".into());
    assert!(e.filled() && !without);
}

#[test]
fn the_projects_go_with_the_hire_and_the_folders_follow_it() {
    let mut s = hiring();
    s.save_crew_member(false);
    let sent = upserts(&s).pop().expect("a hire");
    assert_eq!(sent["member"]["worksIn"], json!(["shop"]));
    assert!(calls(&s, "crew_folder_add").is_empty(), "there is nobody yet to give it to");
    let id = sent["member"]["id"].clone();
    settle_last_upsert(&mut s);
    let given: Vec<_> = calls(&s, "crew_folder_add").into_iter().map(|(_, payload, _)| payload).collect();
    assert_eq!(given, [json!({"memberId": id, "path": "/Users/dina/Documents/Invoices 2026"})]);
}
