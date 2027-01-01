//! "Where Mia works" as a person meets it, for a pointer and for a finger.

use rune::Runtime;
use serde_json::json;

use super::*;
use crate::crew::where_scenes as scenes;
use crate::crew_groups_tests::update;
use crate::crew_initiative_tests::{rect, text_of};
use crate::crew_routines_tests::{answer, calls};
use crate::new_project::PICKER;
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 1600.0);
const PHONE: (f32, f32) = (390.0, 1800.0);
const SMALL: (f32, f32) = (320.0, 2400.0);
const MEANS: &str = "crew-about-where-means";
const LOCK: &str = "This is no lock: for a job, Mia can read other files on your computer too.";

fn show(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    s.session.status = client::link::Status::Live;
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(words))
}

fn change_mia(rt: &mut Runtime<State>, key: &str, value: serde_json::Value) {
    update(rt, |s| {
        for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
            mia.rest.insert(key.to_owned(), value.clone());
        }
    });
}

#[test]
fn every_folder_has_its_name_in_full_and_the_page_says_it_is_no_lock() {
    for size in [DESKTOP, PHONE, SMALL] {
        let rt = show(scenes::folders_scene, size);
        assert!(present(&rt, "crew-about-open-home") && present(&rt, ADD_FOLDER), "{size:?}");
        for name in ["Invoices 2026", "Supplier contracts and price agreements"] {
            let all = rt.elements();
            let shown = all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(name)).expect(name);
            assert!(!shown.text_cut, "{name} at {size:?}");
        }
        assert!(says(&rt, "Documents/Invoices 2026"), "{size:?}");
        let means = text_of(&rt, MEANS).expect("the sentences");
        assert_eq!(means, format!("Mia knows these folders and looks there first. Mia still asks you before changing a file there. {LOCK}"));
    }
}

#[test]
fn the_sentence_follows_how_mia_asks_and_what_there_is() {
    let rt = show(scenes::folders_none_scene, DESKTOP);
    assert_eq!(text_of(&rt, MEANS), Some(format!("Mia looks in this folder first. {LOCK}")));

    let mut rt = show(scenes::folders_scene, DESKTOP);
    let chosen = format!("Mia knows these folders and looks there first. Mia changes files there without asking, as you chose. {LOCK}");
    change_mia(&mut rt, "approvals", json!("allowAll"));
    assert_eq!(text_of(&rt, MEANS), Some(chosen.clone()));
    change_mia(&mut rt, "approvals", json!("ask"));
    assert_ne!(text_of(&rt, MEANS), Some(chosen.clone()));
    let rule = json!({"rules": [{"id": "r", "memberId": "mia", "label": "Edit", "enabled": true, "match": {"toolName": "Edit"}}]});
    update(&mut rt, |s| s.crew_ui.approval_settings.rules = model::crew_rules::rules(&rule).expect("rules"));
    assert_eq!(text_of(&rt, MEANS), Some(chosen));
}

#[test]
fn an_older_computer_has_todays_part() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(scenes::folders_scene, size);
        update(&mut rt, |s| s.crew.takes.folders = false);
        assert!(says(&rt, "Mia's own folder.") && present(&rt, "crew-about-work-home"), "{size:?}");
        assert!(!present(&rt, ADD_FOLDER) && !present(&rt, MEANS) && !present(&rt, "crew-about-folder-invoices"));
    }
}

#[test]
fn a_refusal_and_a_folder_that_is_gone_move_nothing() {
    for (size, narrow) in [(DESKTOP, false), (PHONE, true), (SMALL, true)] {
        let mut rt = show(scenes::folders_adding_scene, size);
        let before = (rect(&rt, ADD_FOLDER), rect(&rt, MEANS));
        let words = "This folder belongs to Troupe or holds passwords. Pick another one.";
        update(&mut rt, |s| {
            s.crew_ui.folders = Default::default();
            s.show_picked_folder("mia", "/Users/dina/Documents/Photos of the shop", Some(words));
        });
        rt.settle_all();
        rt.frame(0.1);
        assert!(says(&rt, words), "{size:?}");
        assert_eq!((rect(&rt, ADD_FOLDER), rect(&rt, MEANS)), before, "a refusal at {size:?}");
        let away = rect(&rt, "crew-about-folder-put-away");
        assert!(!narrow || away[2].min(away[3]) >= 43.5, "{away:?}");
        tap(&mut rt, "crew-about-folder-put-away");
        assert!(!says(&rt, words));

        let mut rt = show(scenes::folders_scene, size);
        let before = rect(&rt, MEANS);
        let mut list = rt.state.crew.members.iter().find(|m| m.id == "mia").expect("Mia").rest["folders"].clone();
        list[0]["missing"] = json!(true);
        change_mia(&mut rt, "folders", list);
        assert!(says(&rt, NOT_THERE) && !says(&rt, "Documents/Invoices 2026"), "{size:?}");
        assert_eq!(rect(&rt, MEANS), before, "gone at {size:?}");
    }
}

#[test]
fn add_opens_the_picker_and_the_folder_goes_to_mia() {
    for size in [DESKTOP, (390.0, 844.0)] {
        let mut rt = show(scenes::folders_none_scene, size);
        rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "linux" } }));
        if size == DESKTOP {
            tap_settled(&mut rt, ADD_FOLDER);
        } else {
            // It is under the fold there.
            update(&mut rt, |s| s.open_picker(PickFor::TeammateFolder { member: "mia".into(), instead: None }));
            rt.settle_all();
        }
        assert!(rt.state.overlays.is_open(PICKER), "{size:?}");
        update(&mut rt, |s| {
            let session = s.new_project.picker.load("/srv/shop");
            s.folder_picker_listed(session, "/srv/shop", Ok(json!([])));
        });
        assert!(says(&rt, "A folder for Mia") && says(&rt, "Use this folder") && says(&rt, "No folders in here"), "{size:?}");
        assert!(!present(&rt, "picker-computer"), "there is only one computer");
        tap(&mut rt, "picker-select");
        let sent: Vec<_> = calls(&rt.state, "crew_folder_add").into_iter().map(|(_, payload, _)| payload).collect();
        assert_eq!(sent, [json!({"memberId": "mia", "path": "/srv/shop"})]);
        assert!(present(&rt, "crew-about-folder-new") && says(&rt, "Adding…"));
        let done = json!({"memberId": "mia", "folderId": "n", "folders": [{"id": "n", "path": "/srv/shop", "name": "shop", "addedAt": 1}]});
        update(&mut rt, |s| answer(s, "crew_folder_add", Ok(done)));
        assert!(present(&rt, "crew-about-folder-n") && !present(&rt, "crew-about-folder-new"));
    }
}

#[test]
fn the_picker_says_which_computer_it_is_when_there_are_several() {
    for size in [DESKTOP, (390.0, 844.0), (320.0, 640.0)] {
        let rt = show(scenes::folders_pick_scene, size);
        assert_eq!(text_of(&rt, "picker-computer").as_deref(), Some("Folders on Shop Mac mini"), "{size:?}");
        assert!(says(&rt, "Documents"), "{size:?}");
    }
}

#[test]
fn one_that_is_gone_can_be_chosen_again_or_taken_away() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(scenes::folders_gone_scene, size);
        assert!(says(&rt, "Choose again") && says(&rt, "Take away"), "{size:?}");
        assert!(!says(&rt, folder_label()));
        assert_eq!(says(&rt, "Copy path"), size == DESKTOP, "a phone has nowhere to paste it");
        update(&mut rt, |s| s.take_folder_away("mia", "invoices"));
        assert!(!present(&rt, "crew-about-folder-invoices") && present(&rt, "crew-about-folder-contracts"));
    }
}

#[test]
fn a_device_that_may_not_approve_can_only_take_away() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(scenes::folders_gone_scene, size);
        update(&mut rt, |s| s.crew_ui.approvals.view_only = true);
        assert!(says(&rt, "This device can't approve, so add folders from one that can."), "{size:?}");
        assert!(!present(&rt, ADD_FOLDER) && !says(&rt, "Choose again") && says(&rt, "Take away"), "{size:?}");

        let mut rt = show(scenes::folders_scene, size);
        update(&mut rt, |s| s.device_trust.list.current_device_access = Some(troupe_protocol::ws::DeviceAccess::ViewOnly));
        assert!(says(&rt, "This device can only watch. Add folders on your computer."), "{size:?}");
        assert_eq!(present(&rt, "crew-about-where-more-invoices"), size == DESKTOP, "only Copy path is left, which a phone has not");
    }
}

#[test]
fn five_folders_are_enough() {
    let rt = show(scenes::folders_full_scene, DESKTOP);
    assert!(says(&rt, FULL) && !present(&rt, ADD_FOLDER));
}

#[test]
fn code_gives_projects_too() {
    let small = show(scenes::code_folders_scene, SMALL);
    for key in [ADD_FOLDER, ADD_PROJECT, "crew-about-open-shop", "crew-about-where-more-shop", "crew-about-where-more-invoices"] {
        let at = rect(&small, key);
        assert!(at[0] >= 0.0 && at[0] + at[2] <= SMALL.0, "{key} at {at:?}");
    }
    for size in [DESKTOP, PHONE] {
        let mut rt = show(scenes::code_folders_scene, size);
        assert!(present(&rt, "crew-about-work-shop") && present(&rt, ADD_FOLDER), "{size:?}");
        if size == PHONE {
            assert!(rect(&rt, ADD_FOLDER)[3] >= 43.5 && rect(&rt, ADD_PROJECT)[3] >= 43.5);
        }
        update(&mut rt, |s| s.overlays.open(PROJECT_MENU));
        rt.settle_all();
        assert!(says(&rt, "label-printer"), "{size:?}");
        update(&mut rt, |s| s.toggle_member_list("mia", "worksIn", "labels", true));
        let last = crate::crew_about_tests::upserts(&rt.state).pop().expect("a change");
        assert_eq!(last["member"]["worksIn"], json!(["shop", "labels"]));
    }
}
