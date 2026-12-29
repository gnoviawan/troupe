//! The sheets, notices and pages of a phone that had kept the form of a desktop: how one ends a
//! question, writes in a sheet, reads a page and presses what stands at its edge.

use rune::{ElementInfo, Runtime};

use crate::crew_rooms_tests::{rect, says, scene, update};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

type Scene = fn(&mut State);

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];

fn settled(open: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(open), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// What is shown whose place in the page has `part`.
fn inside(rt: &Runtime<State>, part: &str) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(part)).collect()
}

/// The words in `part`, each with the size they are set in.
fn sizes(rt: &Runtime<State>, part: &str) -> Vec<(String, f32)> {
    inside(rt, part).into_iter().filter_map(|e| Some((e.text?, e.text_style?.size))).collect()
}

/// The box asked what to change, and what was written there only waited behind the request.
#[test]
fn while_a_request_waits_the_box_promises_nothing_else() {
    let rt = settled(crew::approval_chat_scene, PHONES[0]);
    assert!(says(&rt, "Message Mia") && says(&rt, "Mia needs you first. What you send waits."));
}

#[test]
fn about_a_group_is_as_large_as_about_a_teammate() {
    for size in PHONES {
        let rt = settled(crew::group_about_scene, size);
        for part in ["crew-group-members", "crew-group-rules", "crew-group-brief-section"] {
            let words = sizes(&rt, part);
            assert!(!words.is_empty(), "{size:?}: {part}");
            // The number after a title is a count.
            let small: Vec<_> = words.iter().filter(|(words, size)| *size < 15.0 && words.parse::<u32>().is_err()).collect();
            assert!(small.is_empty(), "{size:?}: {part} has {small:?}");
        }
    }
}

/// "Create group" lay 310 px under the edge of the sheet, and there was no cross.
#[test]
fn a_form_on_a_phone_keeps_its_button_in_sight() {
    let forms: [(Scene, &str, &str); 5] = [
        (crew::group_new_scene, "crew-group-form", "crew-group-create"),
        (crew::group_new_early_scene, "crew-group-form", "crew-group-create"),
        (crew::group_new_many_scene, "crew-group-form", "crew-group-create"),
        (crew::group_new_at_once_scene, "crew-group-form", "crew-group-create"),
        (crew::ideas_edit_scene, "crew-idea-edit", "crew-idea-edit-start"),
    ];
    for size in PHONES {
        for (open, form, main) in forms {
            let mut rt = settled(open, size);
            let (body, main_at) = (rect(&rt, &format!("{form}-body")), rect(&rt, main));
            assert!((main_at[2] - (size.0 - 56.0)).abs() < 1.0 && main_at[3] >= 44.0, "{size:?}: {main} fills the foot: {main_at:?}");
            assert!(body[1] + body[3] <= main_at[1] && main_at[1] + main_at[3] <= size.1, "{size:?}: {body:?} over {main_at:?}");
            // Nothing typed yet, or typed and then thrown away: the cross is the way out.
            tap_settled(&mut rt, "header/close");
            if present(&rt, "crew-group-throw-away-dialog") {
                update(&mut rt, State::close_new_group);
            }
            assert!(!present(&rt, &format!("{form}-sheet")), "{size:?}: {form}");
        }
        let rt = settled(crew::group_new_early_scene, size);
        let (why, create) = (rect(&rt, "crew-group-error"), rect(&rt, "crew-group-create"));
        assert!(why[1] + why[3] <= create[1] && why[1] >= rect(&rt, "crew-group-form-foot")[1], "{size:?}: {why:?} over {create:?}");
    }
    let rt = settled(crew::group_new_scene, DESKTOP);
    assert!(present(&rt, "crew-group-cancel") && !present(&rt, "crew-group-form-foot"), "a desktop keeps its dialog");
}

/// The keyboard covers the lower part of the window, and nothing in the sheet may stay under it.
#[test]
fn over_a_keyboard_the_button_and_the_field_in_use_are_seen() {
    let fields: [(Scene, &str, &str); 3] = [
        (crew::group_new_scene, "crew-group-name", "crew-group-create"),
        (crew::group_new_many_scene, "crew-group-find", "crew-group-create"),
        (crew::ideas_edit_scene, "crew-idea-edit-field", "crew-idea-edit-start"),
    ];
    for (size, keyboard) in [(PHONES[0], 336.0), (PHONES[1], 253.0)] {
        for (open, field, main) in fields {
            let mut rt = settled(open, size);
            let before = rect(&rt, main);
            tap_settled(&mut rt, field);
            rt.set_keyboard_inset(keyboard);
            update(&mut rt, |_| {});
            let free = size.1 - keyboard;
            let (at, main_at) = (rect(&rt, field), rect(&rt, main));
            assert!(main_at[1] + main_at[3] <= free && main_at[1] >= free - 80.0, "{size:?}: {main} at {main_at:?}, {free} are free");
            assert!(at[1] >= 0.0 && at[1] + at[3].min(44.0) <= main_at[1], "{size:?}: {field} at {at:?} over {main_at:?}");
            rt.set_keyboard_inset(0.0);
            update(&mut rt, |_| {});
            assert_eq!(rect(&rt, main), before, "{size:?}: and back down");
        }
    }
}

/// "Connect" and "Cancel" stood small at the right, and other questions had them in other forms.
#[test]
fn a_question_on_a_phone_has_its_button_over_cancel_each_as_wide_as_the_other() {
    let questions: [(Scene, &str, &str); 5] = [
        (crew::pause_scene, "crew-pause-save", "crew-pause-cancel"),
        (crew::apps_connect_scene, "approve", "cancel"),
        (crew::apps_who_scene, "done", "later"),
        (crew::where_scenes::folders_pick_scene, "picker-select", "picker-cancel"),
        (crew::computer_off_scene, "crew-computer-open", "crew-computer-try"),
    ];
    for (open, main, quiet) in questions {
        for size in PHONES {
            let rt = settled(open, size);
            let (main_at, quiet_at) = (rect(&rt, main), rect(&rt, quiet));
            assert!(main_at[1] + main_at[3] <= quiet_at[1], "{size:?}: {main} {main_at:?} over {quiet_at:?}");
            assert!((main_at[0] - quiet_at[0]).abs() < 0.5 && (main_at[2] - quiet_at[2]).abs() < 0.5, "{size:?}: {main} {main_at:?} as {quiet_at:?}");
            assert!(main_at[2] >= size.0 * 0.7 && main_at[3] >= 44.0 && quiet_at[3] >= 44.0, "{size:?}: {main} {main_at:?}, {quiet_at:?}");
            assert!(quiet_at[1] + quiet_at[3] <= size.1, "{size:?}: {quiet} {quiet_at:?} is in the window");
        }
        let rt = settled(open, DESKTOP);
        let (main_at, quiet_at) = (rect(&rt, main), rect(&rt, quiet));
        assert!(quiet_at[0] + quiet_at[2] <= main_at[0] && (main_at[1] - quiet_at[1]).abs() < 2.0, "{main} stays beside {quiet} on a desktop");
    }
}

#[test]
fn the_folder_one_is_in_is_as_high_as_up() {
    for size in PHONES {
        let rt = settled(crew::where_scenes::folders_pick_scene, size);
        let (up, path) = (rect(&rt, "picker-up"), rect(&rt, "picker-path"));
        assert!((up[3] - 44.0).abs() < 0.5 && (path[3] - 44.0).abs() < 0.5 && (up[1] - path[1]).abs() < 0.5, "{size:?}: {up:?} beside {path:?}");
    }
}
