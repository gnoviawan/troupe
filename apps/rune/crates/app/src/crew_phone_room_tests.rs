//! What a phone's screen has room for, at the usual width and at the narrowest: nothing is cut,
//! covered or pushed over the edge.

use rune::Runtime;
use serde_json::json;

use crate::crew_rooms_tests::{rect, room_delta, scene, turn, update};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];
/// What every page of a phone keeps free on both sides.
const MARGIN: f32 = 16.0;

/// Where the text stands that begins with `words`.
fn words(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)));
    found.unwrap_or_else(|| panic!("nobody says {words}")).rect
}

fn keeps_the_margin(rect: [f32; 4], width: f32) -> bool {
    rect[0] >= MARGIN - 0.5 && rect[0] + rect[2] <= width - MARGIN + 0.5
}

/// "Change" stood left of the answer, where the narrowest phone showed only its end.
#[test]
fn the_way_back_to_ones_own_answer_stands_whole_under_it() {
    for size in PHONES {
        let mut rt = runtime_with(scene(crew::suggested_scene), size);
        let (said, change, next) = (rect(&rt, "crew-meet-said"), rect(&rt, "crew-meet-change"), words(&rt, "Then I'd start with these."));
        assert!(keeps_the_margin(said, size.0) && keeps_the_margin(change, size.0), "{size:?}: {said:?} {change:?}");
        assert!(change[1] >= said[1] + said[3] - 0.5 && change[1] + change[3] <= next[1], "{size:?}: {said:?} {change:?} {next:?}");
        assert!((change[0] + change[2] - said[0] - said[2]).abs() < 1.0, "{size:?}: both end at the right");

        // It goes when the hiring begins, and what is under it stays where it is.
        update(&mut rt, |s| s.first_run.crew.running = true);
        assert!(!present(&rt, "crew-meet-change"), "{size:?}");
        assert_eq!(words(&rt, "Then I'd start with these.")[1], next[1], "{size:?}");
    }
}

/// A long message, a quote, a file or a picture of the person's began 4 px from the edge at 320.
#[test]
fn what_a_person_sent_keeps_the_margin_of_the_page() {
    let talks: [fn(&mut State); 8] = [
        crew::simple_scene,
        crew::check_asked_scene,
        crew::chat_via_scene,
        crew::chat_pictures_scene,
        crew::group_via_scene,
        crew::group_files_scene,
        crew::group_pictures_scene,
        crew::group_pictures_mixed_scene,
    ];
    for size in PHONES {
        for (n, talk) in talks.into_iter().enumerate() {
            let rt = runtime_with(scene(talk), size);
            // Not what is inside: the words of an opened file scroll sideways in their frame, a
            // picture is cut by its own, and the box of a quiet button goes out by its padding.
            let is_inside = |key: &str| key.contains("-text") || key.ends_with("-picture") || key.ends_with("-save");
            let sent = |key: &str| key == "bubble" || ((key.starts_with("media-") || key.starts_with("crew-file")) && !is_inside(key));
            let shown: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(sent)).collect();
            assert!(!shown.is_empty(), "scene {n} has something from the person");
            for one in shown {
                assert!(keeps_the_margin(one.rect, size.0), "scene {n} at {size:?}: {:?} at {:?}", one.key, one.rect);
            }
        }
    }
}

/// Half of "Bima" was cut so that the name of his AI had room.
#[test]
fn a_name_over_an_answer_is_cut_last() {
    let over = |rt: &Runtime<State>, words: &str| -> Vec<[f32; 4]> {
        let named = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("header") && e.text.as_deref() == Some(words));
        named.map(|e| e.rect).collect()
    };
    for size in PHONES {
        let mut rt = runtime_with(scene(crew::group_detailed_scene), size);
        let tight = ["Nina", "Bima", "Raka"].map(|name| over(&rt, name));
        assert!(tight.iter().all(|found| !found.is_empty()), "{size:?}: {tight:?}");
        assert!(crate::crew_rooms_tests::says(&rt, "· Second assistant · Swift · for"));
        // Simple says none of it, so there each name has all the room it wants.
        update(&mut rt, |s| s.crew.detailed = false);
        for (name, tight) in ["Nina", "Bima", "Raka"].into_iter().zip(tight) {
            let free = over(&rt, name)[0][2];
            assert!(tight.iter().all(|rect| (rect[2] - free).abs() < 0.5), "{size:?}: {name} is {free} wide and got {tight:?}");
        }

        // A name that is longer than the line gives way itself, and the time stays.
        let long = json!({
            "memberId": "gone", "memberName": "Somebody with a name as long as two of the others", "state": "done",
            "text": "Done.", "finishedAt": 2, "ranOn": {"agentId": "assistant", "model": "large"},
        });
        update(&mut rt, |s| {
            s.crew.detailed = true;
            s.apply(room_delta(&json!([turn("t-gone", 90, &long)])));
        });
        let name = words(&rt, "Somebody with a name");
        let time = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("t-gone") && e.path.contains("header"));
        let time = time.filter(|e| e.text.as_deref().is_some_and(|text| text.len() == 5 && text.contains(':'))).map(|e| e.rect).next().expect("the time");
        assert!(keeps_the_margin(name, size.0) && keeps_the_margin(time, size.0), "{size:?}: {name:?} {time:?}");
        assert!(time[2] > 25.0 && time[0] >= name[0] + name[2], "{size:?}: {name:?} {time:?}");
    }
}

/// "Switch" beside a computer that is off read as switching it on.
#[test]
fn over_a_talk_the_way_to_another_computer_is_named_and_the_words_are_whole() {
    for size in PHONES {
        let rt = runtime_with(scene(crew::computer_off_other_scene), size);
        let (line, open) = (rect(&rt, "crew-computer-off"), rect(&rt, "crew-computer-open"));
        let (said, button) = (words(&rt, "Can't reach Shop Mac mini"), words(&rt, "Other computer"));
        assert!((line[3] - 44.0).abs() < 0.5, "{size:?}: as tall as every line in its place");
        assert!(said[3] <= 40.5 && (size.0 > 320.0 || said[3] > 30.0), "{size:?}: two lines where one is too short: {said:?}");
        assert!(said[1] >= line[1] && said[1] + said[3] <= line[1] + line[3], "{size:?}: {said:?} in {line:?}");
        assert!(said[0] + said[2] <= open[0] && open[0] + open[2] <= size.0, "{size:?}: {said:?} beside {open:?}");
        assert!(button[0] >= open[0] && button[0] + button[2] <= open[0] + open[2], "{size:?}: {button:?} in {open:?}");
    }
}

/// The sheets that change a teammate were the side sheet of the desktop, turned to the bottom.
#[test]
fn a_sheet_that_changes_a_teammate_looks_like_every_other_sheet() {
    for size in PHONES {
        for (open, title) in [(crew::edit_brain_scene as fn(&mut State), "What Mia thinks with"), (crew::edit_name_scene, "Edit name and face")] {
            let mut rt = runtime_with(scene(open), size);
            rt.settle_all();
            let said = rt.elements().into_iter().find(|e| e.path.contains("crew-hire-sheet") && e.text.as_deref() == Some(title)).expect(title).rect;
            let (sheet, form, save) = (rect(&rt, "crew-hire-sheet"), rect(&rt, "crew-edit-form"), rect(&rt, "crew-hire-save"));
            assert!((said[0] + said[2] / 2.0 - size.0 / 2.0).abs() < 1.0, "{size:?}: {title} is in the middle: {said:?}");
            assert!((save[2] - (size.0 - 56.0)).abs() < 1.0 && save[3] >= 44.0, "{size:?}: Save fills the foot: {save:?}");
            assert!(form[1] + form[3] <= save[1] && save[1] + save[3] <= size.1, "{size:?}: under the form: {form:?} {save:?}");
            assert!(sheet[1] > 0.0 && !present(&rt, "crew-hire-cancel"), "{size:?}: the cross is the way out");

            // While it saves there is no way out, and after it one press is enough, as before.
            update(&mut rt, |s| s.crew_ui.editor.as_mut().expect("the form").saving = true);
            tap_settled(&mut rt, "header/close");
            assert!(rt.state.crew_ui.editor.is_some(), "{size:?}");
            update(&mut rt, |s| s.crew_ui.editor.as_mut().expect("the form").saving = false);
            tap_settled(&mut rt, "header/close");
            assert!(rt.state.crew_ui.editor.is_none() && !present(&rt, "crew-hire-sheet"), "{size:?}");
        }
    }
}

/// The panels of a desktop are of one kind: one width, a bar, and a foot whose main button is at the right.
#[test]
fn every_panel_of_a_desktop_has_its_main_button_at_the_right_of_one_foot() {
    let panels: [(fn(&mut State), &str, &str, Option<&str>); 6] = [
        (crew::edit_name_scene, "crew-hire-dialog", "crew-hire-save", Some("crew-hire-cancel")),
        (crew::edit_brain_scene, "crew-hire-dialog", "crew-hire-save", Some("crew-hire-cancel")),
        (crew::skill_sheet_new_scene, "crew-skill-sheet-dialog", "crew-skill-save", None),
        (crew::skill_sheet_scene, "crew-skill-sheet-dialog", "crew-skill-save", Some("crew-skill-more")),
        (crew::skill_sheet_offer_scene, "crew-skill-sheet-dialog", "crew-skill-keep", Some("crew-skill-refuse")),
        (crew::skill_give_scene, "crew-skill-sheet-dialog", "crew-skill-give-go", Some("crew-skill-give-back")),
    ];
    for (scene_of, panel, main, other) in panels {
        let mut rt = runtime_with(scene(scene_of), (1440.0, 900.0));
        rt.settle_all();
        let (side, main_at) = (rect(&rt, panel), rect(&rt, main));
        assert_eq!([side[0], side[1], side[2]], [1020.0, 0.0, 420.0], "{main}");
        assert!((main_at[0] + main_at[2] - 1420.0).abs() < 1.0 && main_at[1] > 840.0, "{main} is at the right of the foot: {main_at:?}");
        if let Some(other) = other {
            let other_at = rect(&rt, other);
            let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
            assert!(other_at[0] + other_at[2] <= main_at[0] - 7.5 && (middle(other_at) - middle(main_at)).abs() < 1.0, "{other} comes before it: {other_at:?}");
        }
    }
    let mut rt = runtime_with(scene(crew::panel_scene), (1440.0, 900.0));
    rt.settle_all();
    assert!(rect(&rt, "crew-routine-panel-delete")[0] < 1050.0, "a delete stays at the other end");
}

/// A line stood under the last part with nothing beneath it, and the bar had an edge of its own.
#[test]
fn a_panel_has_lines_only_between_its_parts_and_one_edge() {
    const DESKTOP: (f32, f32) = (1440.0, 900.0);
    let panels: [(fn(&mut State), (f32, f32), &[&str]); 8] = [
        (crew::edit_name_scene, DESKTOP, &["crew-edit-form"]),
        (crew::skill_sheet_scene, DESKTOP, &["crew-skill-fields", "crew-skill-about"]),
        (crew::approval_rule_scene, DESKTOP, &["crew-rule-sheet-about", "crew-rule-sheet-change"]),
        (crew::approval_rule_scene, PHONES[0], &["crew-rule-sheet-about", "crew-rule-sheet-change"]),
        (crew::apps_sheet_scene, DESKTOP, &["crew-app-sheet-about", "crew-app-sheet-who", "crew-app-sheet-remove"]),
        (crew::apps_sheet_scene, PHONES[0], &["crew-app-sheet-about", "crew-app-sheet-who", "crew-app-sheet-remove"]),
        (crew::panel_scene, DESKTOP, &["crew-routine-panel-about", "crew-routine-panel-asleep", "crew-routine-panel-runs"]),
        (crew::panel_scene, PHONES[0], &["crew-routine-panel-about", "crew-routine-panel-asleep", "crew-routine-panel-runs"]),
    ];
    for (scene_of, size, parts) in panels {
        let mut rt = runtime_with(scene(scene_of), size);
        rt.settle_all();
        let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("-dialog")).collect();
        let lines: Vec<f32> = all.iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("rule-"))).map(|e| e.rect[1]).collect();
        let tops: Vec<f32> = parts.iter().map(|part| rect(&rt, part)[1]).collect();
        assert_eq!(lines.len(), parts.len() - 1, "{parts:?} at {size:?}");
        for (line, top) in lines.iter().zip(&tops[1..]) {
            assert!((top - line - 0.5).abs() < 0.6, "the line at {line} is over the part at {top}: {parts:?} at {size:?}");
        }
        let title = all.iter().find(|e| e.key.as_deref() == Some("title")).expect("the title").rect;
        assert!((title[0] - rect(&rt, parts[0])[0] - 20.0).abs() < 0.5, "{title:?}: {parts:?} at {size:?}");
    }
}

/// What takes something away for good is red in the panel of an app, of a rule and of a routine.
#[test]
fn what_a_panel_takes_away_has_one_look() {
    let ways = [
        (crew::panel_scene as fn(&mut State), "Delete routine…"),
        (crew::apps_sheet_scene, "Remove app…"),
        (crew::approval_rule_scene, "Delete this rule"),
    ];
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        for (panel, words) in ways {
            let rt = runtime_with(scene(panel), size);
            let drawn = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words));
            let drawn = drawn.unwrap_or_else(|| panic!("nothing says {words} at {size:?}"));
            assert_eq!(drawn.text_color, Some(rt.state.tokens().colors.destructive), "{words} at {size:?}");
        }
    }
}

/// "On  For Leo, Mia" read as one sentence.
#[test]
fn the_state_of_an_app_and_who_has_it_are_two_things() {
    for size in PHONES {
        let rt = runtime_with(scene(crew::apps_waiting_scene), size);
        let (state, who) = (words(&rt, "On"), words(&rt, "· For Leo, Mia"));
        assert!((who[0] - state[0] - state[2] - 4.0).abs() < 0.5 && (who[1] - state[1]).abs() < 1.0, "{size:?}: {state:?} {who:?}");
        assert!(keeps_the_margin(who, size.0), "{size:?}: {who:?}");
    }
}
