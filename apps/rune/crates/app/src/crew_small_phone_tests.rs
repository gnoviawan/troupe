//! Crew on the narrowest phone, 320 wide: nothing a person reads or presses lies outside the window,
//! and the words that had no room there are whole.

use rune::{ElementInfo, Runtime};
use serde_json::json;

use crate::crew_groups_tests::{live, update};
use crate::tests::{present, runtime_with};
use crate::{State, crew};

type Scene = fn(&mut State);

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const SMALL: (f32, f32) = (320.0, 640.0);
/// As narrow, and high enough that nothing is under the fold.
const TALL: (f32, f32) = (320.0, 2400.0);

const PAGES: [(Scene, &str); 44] = [
    (crew::today_hello_scene, "a new crew with Master Crew"),
    (crew::master_in_group_scene, "a group that Master Crew leads"),
    (crew::today_waiting_day_scene, "Today"),
    (crew::today_busy_scene, "a full Today"),
    (crew::approval_chat_scene, "an approval"),
    (crew::approval_marks_scenes::marks_scene, "an approval with new words"),
    (crew::approval_marks_scenes::long_scene, "an approval with new words further down"),
    (crew::hire_scene, "a hire"),
    (crew::hire_jobs_scene, "the jobs"),
    (crew::hire_form_scene, "an empty hire"),
    (crew::hire_apps_scene, "the apps of a hire"),
    (crew::hire_signed_out_scene, "a hire without a sign-in"),
    (crew::ai_ready_scene, "the first AI"),
    (crew::ai_failed_scene, "a first AI that failed"),
    (crew::ai_installing_scene, "a first AI on its way"),
    (crew::ai_sign_in_scene, "a first sign-in"),
    (crew::meet_scene, "the first question"),
    (crew::suggested_scene, "the first crew"),
    (crew::refused_scene, "a first hire refused"),
    (crew::apps_step_scene, "the first apps"),
    (crew::apps_waiting_scene, "a first app on its way"),
    (crew::about_job_full_scene, "a full job"),
    (crew::about_job_saved_scene, "the job"),
    (crew::about_job_shared_scene, "a shared folder"),
    (crew::where_scenes::folders_scene, "folders"),
    (crew::where_scenes::folders_refused_scene, "a refused folder"),
    (crew::where_scenes::folders_gone_scene, "a folder that is gone"),
    (crew::where_scenes::folders_pick_scene, "the picker of a folder"),
    (crew::about_brain_scene, "the brain"),
    (crew::about_brain_account_scene, "the account"),
    (crew::about_brain_account_used_scene, "a used account"),
    (crew::about_brain_other_ai_scene, "another AI"),
    (crew::about_brain_go_on_scene, "going on with another AI"),
    (crew::about_brain_signed_out_scene, "a brain without a sign-in"),
    (crew::projects::scenes::scene, "the projects"),
    (crew::projects::scenes::full_scene, "twelve projects"),
    (crew::projects::scenes::older_scene, "the projects on an older computer"),
    (crew::projects::scenes::add_scene, "the sheet that adds projects"),
    (crew::projects::scenes::about_scene, "the projects on About"),
    (crew::projects::scenes::today_scene, "the projects on Today"),
    (crew::projects::scenes::today_offer_scene, "the offer on Today"),
    (crew::projects::scenes::first_run_scene, "the projects of a first run"),
    (crew::activity_scene, "Activity"),
    (crew::activity_told_scene, "Activity with notes"),
];

/// What a person reads or presses. What only decorates may stand over an edge.
fn matters(e: &ElementInfo) -> bool {
    let pressed = ["button", "switch", "combobox", "textbox", "radio", "tab"].contains(&e.role);
    !e.exiting && e.opacity > 0.0 && (e.text.is_some() || pressed)
}

/// Inside something that scrolls sideways, where one finds the rest with a finger.
fn scrolls_sideways(all: &[ElementInfo], e: &ElementInfo) -> bool {
    let mut up = e.parent;
    while let Some(parent) = up.and_then(|at| all.get(at)) {
        if parent.scroll_axes[0] {
            return true;
        }
        up = parent.parent;
    }
    false
}

#[test]
fn nothing_lies_outside_the_narrowest_phone() {
    for (scene, name) in PAGES {
        for size in [SMALL, TALL] {
            let rt = runtime_with(live(scene), size);
            let all = rt.elements();
            for e in all.iter().filter(|e| matters(e) && !scrolls_sideways(&all, e)) {
                let (left, right) = (e.rect[0], e.rect[0] + e.rect[2]);
                assert!(left >= -0.5 && right <= size.0 + 0.5, "{name} at {size:?}: {:?} {:?} spans {left} to {right}", e.role, e.key);
            }
        }
    }
}

/// `words` stand on the page with nothing cut off.
fn is_whole(rt: &Runtime<State>, words: &str) {
    let all = rt.elements();
    let found: Vec<&ElementInfo> = all.iter().filter(|e| !e.exiting && e.text.as_deref() == Some(words)).collect();
    assert!(!found.is_empty(), "nothing says {words}");
    let cut: Vec<_> = found.iter().filter(|e| e.text_cut).map(|e| (e.path.as_str(), e.rect, e.text_size)).collect();
    assert!(cut.is_empty(), "{words} is cut: {cut:?}");
}

#[test]
fn what_had_no_room_there_is_whole() {
    let pages: [(Scene, &[&str]); 5] = [
        (crew::ai_ready_scene, &["Uses your ChatGPT plan", "Uses your Google account"]),
        (crew::suggested_scene, &["Master Crew · Chief of staff", "Mia · Customer chat"]),
        (crew::hire_apps_scene, &["Instagram", "Google Drive"]),
        (crew::about_brain_account_used_scene, &["Sign-in", "Kopi Arunika", "84% of 5 hours, 91% of the week"]),
        (crew::about_brain_scene, &["Before acting", "Without asking"]),
    ];
    for (scene, words) in pages {
        let rt = runtime_with(live(scene), TALL);
        for words in words {
            is_whole(&rt, words);
        }
    }
}

/// The longest of the three has no room beside the word, so it stands under it.
#[test]
fn a_long_choice_goes_under_its_name() {
    let mut rt = runtime_with(live(crew::about_job_saved_scene), TALL);
    let at = |rt: &Runtime<State>, key: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
        found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
    };
    let short = at(&rt, "crew-about-notify");
    update(&mut rt, |s| {
        for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
            mia.rest.insert("notify".into(), json!("needsMe"));
        }
    });
    rt.frame(1.0);
    is_whole(&rt, "Notifications");
    is_whole(&rt, "Only when Mia needs me");
    let (row, pick) = (at(&rt, "crew-about-notify"), at(&rt, "crew-about-notify-pick"));
    assert!(row[3] > short[3] && pick[3] >= 43.5, "{pick:?} in {row:?}, which was {short:?}");
    assert!(pick[1] >= row[1] && pick[1] + pick[3] <= row[1] + row[3] + 0.5, "{pick:?} in {row:?}");
}

/// Over a chat in Code the card counts the apps. A phone has no card there.
#[test]
fn the_card_over_codes_chat_counts_the_apps() {
    let tag = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words));
    let mut rt = runtime_with(live(crew::code_chat_apps_scene), DESKTOP);
    assert!(present(&rt, "code-crew-card-mia") && tag(&rt, "2 apps"));
    for (apps, words) in [(json!(["gmail"]), Some("1 app")), (json!([]), None)] {
        update(&mut rt, |s| {
            for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
                mia.rest.insert("mcpServers".into(), apps.clone());
            }
        });
        assert!(!tag(&rt, "2 apps") && words.is_none_or(|words| tag(&rt, words)));
    }
}
