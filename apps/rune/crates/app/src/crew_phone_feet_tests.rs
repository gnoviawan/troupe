//! The sheets, notices and pages of a phone that had kept the form of a desktop: how one ends a
//! question, writes in a sheet, reads a page and presses what stands at its edge.

use model::settings::mcp_install::Flow;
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
            assert!(rt.core().app_handles_keyboard(), "{size:?}: a browser that moves the page too moves it twice");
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

/// An app nobody on the shelf has, with as many words as the registry lets it bring.
fn a_wordy_app(s: &mut State) {
    const NAME: &str = "example.com/books";
    crew::apps_who_scene(s);
    let Flow::Done { target, .. } = &mut s.mcp_ui.install.flow else { panic!("the last step") };
    (target.name, target.title) = (NAME.into(), "Accurate Online Bookkeeping for Shops".into());
    let mut row = s.mcp_ui.catalog.listed.values().next().expect("a listed app").clone();
    row.name = NAME.into();
    row.description = "Reads and writes invoices, bills, stock, customers and taxes of the shop, and closes the books monthly".into();
    s.mcp_ui.catalog.listed.insert(NAME.into(), row);
}

/// Cancel stood under the edge of a small screen. The room for the middle was a sum of the parts
/// around it, which went wrong with a longer title.
#[test]
fn a_question_higher_than_a_small_phone_scrolls_between_its_title_and_its_buttons() {
    let (_, high) = PHONES[1];
    for (open, dialog, main, quiet) in [
        (crew::pause_scene as Scene, "crew-pause-all-dialog", "crew-pause-save", "crew-pause-cancel"),
        (crew::apps_connect_scene, "mcp-install-dialog-dialog", "approve", "cancel"),
        (a_wordy_app, "mcp-install-dialog-dialog", "done", "later"),
    ] {
        let rt = settled(open, PHONES[1]);
        let whole = rect(&rt, dialog);
        let bottom = |at: [f32; 4]| at[1] + at[3];
        assert!(whole[1] >= 15.5 && bottom(whole) <= high - 15.5, "{main}: {whole:?} is on the screen");
        let part = |key: &str| inside(&rt, dialog).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
        let (header, middle, main_at, quiet_at) = (part("header"), part("content"), rect(&rt, main), rect(&rt, quiet));
        assert!((header[1] - whole[1] - 25.0).abs() < 0.5, "{main}: {header:?} in {whole:?}");
        assert!(bottom(header) <= middle[1] && bottom(middle) <= main_at[1], "{main}: {header:?}, {middle:?}, {main_at:?}");
        assert!(bottom(main_at) <= quiet_at[1] && bottom(quiet_at) <= bottom(whole) - 24.5, "{main}: {main_at:?}, {quiet_at:?} in {whole:?}");
        assert!(middle[3] >= 120.0, "{main}: there is something to read, {middle:?}");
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

/// The same routine was read in 15 px on Today and in 13 on Schedule.
#[test]
fn a_routine_on_schedule_is_as_large_as_on_today() {
    let clock = |words: &str| words.chars().all(|c| c.is_ascii_digit() || c == ':');
    for size in PHONES {
        for (open, page) in [(crew::schedule_scene as Scene, "crew-schedule-week"), (crew::schedule_failed_scene, "crew-schedule-week"), (crew::today_columns_scene, "crew-today-coming-up")] {
            let rt = settled(open, size);
            let words = sizes(&rt, page);
            assert!(words.len() > 5, "{size:?}: {page} has {words:?}");
            let small: Vec<_> = words.iter().filter(|(words, size)| *size < 15.0 && !clock(words)).collect();
            assert!(small.is_empty(), "{size:?}: {page} has {small:?}");
        }
    }
}

/// Beside "Stopped by you" the smallest phone had 114 px for "Stock update to regulars".
#[test]
fn how_a_run_went_goes_under_the_words_where_a_phone_has_no_room_beside_them() {
    let places = |size: (f32, f32), row: &str, name: &str, state: &str| {
        let rt = settled(crew::schedule_failed_scene, size);
        let drawn = inside(&rt, row);
        let of = |words: &str| drawn.iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("{size:?}: no {words} in {row}")).rect;
        let (name, state) = (of(name), of(state));
        assert!(state[0] + state[2] <= size.0 - 15.0, "{size:?}: {state:?}");
        state[1] >= name[1] + name[3] + 16.0
    };
    let stock = ("crew-schedule-daily-stock", "Stock update to regulars", "Stopped by you");
    let prices = ("crew-schedule-daily-prices", "Check the supplier's price list for changes", "4 times today, 1 failed");
    assert!(!places(PHONES[0], stock.0, stock.1, stock.2), "390 has room for it");
    assert!(places(PHONES[0], prices.0, prices.1, prices.2));
    for (row, name, state) in [stock, prices] {
        assert!(places(PHONES[1], row, name, state));
    }
}

/// The arrow of "The job" keeps room for a "⋯" that only a file has.
#[test]
fn the_arrow_of_the_job_stands_over_those_of_the_files_or_at_the_edge() {
    let arrow = |rt: &Runtime<State>, row: &str| {
        let found = inside(rt, row).into_iter().find(|e| e.text.is_none() && (e.rect[2] - 14.0).abs() < 0.1 && (e.rect[3] - 14.0).abs() < 0.1);
        found.unwrap_or_else(|| panic!("no arrow in {row}")).rect[0]
    };
    for size in PHONES.into_iter().chain([DESKTOP]) {
        let rt = settled(crew::about_memory_scene, size);
        assert!((arrow(&rt, "crew-memory-file-role") - arrow(&rt, "crew-memory-made-0")).abs() < 0.5, "{size:?}: one under the other");
        let rt = settled(crew::about_memory_empty_scene, size);
        let row = rect(&rt, "crew-memory-file-role");
        let after = row[0] + row[2] - arrow(&rt, "crew-memory-file-role") - 14.0;
        assert!((0.0..20.0).contains(&after), "{size:?}: {after} px after it");
    }
}

/// A name that is too long lost its end, and with it what kind of file it is.
#[test]
fn a_long_name_of_a_file_leaves_room_for_the_arrow_and_is_all_there_to_read() {
    for size in PHONES {
        let rt = settled(crew::about_memory_scene, size);
        let row = inside(&rt, "crew-memory-made-0");
        let name = row.iter().find(|e| e.text.as_deref().is_some_and(|name| name.ends_with(".csv"))).expect("its name");
        assert!(name.text_cut, "{size:?}: it is longer than its room");
        let more = rect(&rt, "crew-memory-made-more-0");
        assert!(name.rect[0] + name.rect[2] <= more[0] - 14.0, "{size:?}: {:?} before {more:?}", name.rect);
    }
}

/// Beside the second face was a hole of 62 px, and Send was a tall oval.
#[test]
fn the_jobs_of_an_empty_crew_fill_the_line_two_by_two() {
    for size in PHONES {
        let rt = settled(crew::zero_scene, size);
        let ask = rect(&rt, "crew-zero-ask");
        let tiles: Vec<[f32; 4]> = ["Writer", "Scheduler", "Orders"].map(|job| rect(&rt, &format!("crew-zero-job-{job}"))).into();
        assert_eq!(tiles[0][0] + 8.0, ask[0], "{size:?}: the faces start where the box does");
        assert!((tiles[1][0] + tiles[1][2] - 8.0 - ask[0] - ask[2]).abs() < 0.5, "{size:?}: {tiles:?} end where {ask:?} does");
        assert!((tiles[0][2] - tiles[1][2]).abs() < 0.5 && tiles[0][1] == tiles[1][1], "{size:?}: {tiles:?}");
        assert!(tiles[2][0] == tiles[0][0] && tiles[2][1] > tiles[0][1], "{size:?}: {tiles:?}");
        let send = rect(&rt, "crew-zero-send");
        assert!((send[2] - 44.0).abs() < 0.5 && (send[3] - 44.0).abs() < 0.5, "{size:?}: a finger reaches {send:?}");
    }
}

/// After short words it stood in the middle of the line, after long ones at its end.
#[test]
fn try_again_stands_at_the_edge_after_short_words_too() {
    for (open, key) in [(crew::activity_unread_scene as Scene, "crew-activity-"), (crew::activity_requests_refused_scene, "crew-activity-requests-failed")] {
        for size in PHONES {
            let rt = settled(open, size);
            let retries: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(key) && k.ends_with("-retry"))).collect();
            assert!(!retries.is_empty(), "{key} at {size:?}");
            for retry in retries {
                let [x, _, w, h] = retry.rect;
                assert!((x + w - (size.0 - 16.0)).abs() < 0.5 && h >= 44.0, "{size:?}: {:?} at {:?}", retry.key, retry.rect);
            }
        }
    }
}

/// While "Stop and edit" stood in the box, the box was 8 px higher.
#[test]
fn the_box_of_a_group_is_as_high_with_take_it_back_as_with_send() {
    for size in PHONES {
        for (open, words) in [(crew::group_draft_scene as Scene, None), (crew::group_waiting_scene, Some("crew-group-stop-all")), (crew::group_take_back_scene, Some("crew-group-stop-all")), (crew::group_read_already_scene, Some("crew-group-stop-all"))] {
            let rt = settled(open, size);
            let row = rect(&rt, "crew-group-buttons");
            assert!((row[3] - 36.0).abs() < 0.5, "{size:?}: {row:?} with {words:?}");
            if let Some(words) = words {
                assert!(rect(&rt, words)[3] >= 44.0, "{size:?}: and a finger has its 44");
            }
        }
    }
}
