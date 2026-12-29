//! About a teammate as a person meets it: what each tab says, where its controls are, and that a
//! finger reaches them.

use rune::{ElementInfo, Runtime};
use serde_json::json;

use crate::crew::about_state::AboutTab;
use crate::crew_about_tests::{about, upserts};
use crate::crew_initiative_tests::{rect, text_of};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

type Scene = fn(&mut State);

const DESKTOP: (f32, f32) = (1440.0, 1600.0);
const PHONE: (f32, f32) = (390.0, 1600.0);

const PAGES: [(Scene, &str); 22] = [
    (crew::about_scene, "job"),
    (crew::about_job_full_scene, "a full job"),
    (crew::about_job_shared_scene, "a shared folder"),
    (crew::where_scenes::folders_scene, "folders"),
    (crew::where_scenes::folders_adding_scene, "a folder on its way"),
    (crew::where_scenes::folders_refused_scene, "a refused folder"),
    (crew::where_scenes::folders_full_scene, "five folders"),
    (crew::where_scenes::folders_cannot_scene, "folders from another device"),
    (crew::about_brain_scene, "brain"),
    (crew::about_brain_none_scene, "no AI"),
    (crew::about_brain_other_ai_scene, "another AI"),
    (crew::about_abilities_scene, "abilities"),
    (crew::about_abilities_empty_scene, "no apps"),
    (crew::about_memory_scene, "memory"),
    (crew::about_memory_empty_scene, "no memory"),
    (crew::about_older_scene, "an older computer"),
    (crew::routines_runs_scene, "routines"),
    (crew::routines_failing_scene, "failing routines"),
    (crew::routines_unsupported_scene, "no routines"),
    (crew::initiative_quiet_scene, "quiet"),
    (crew::initiative_scene, "suggest"),
    (crew::initiative_limits_scene, "limits"),
];

fn show(scene: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

/// What is on the page itself, without the rail beside it.
fn on_page(rt: &Runtime<State>) -> Vec<ElementInfo> {
    let page = rect(rt, "crew-about-page");
    let inside = |e: &ElementInfo| e.rect[0] >= page[0] - 0.5 && e.rect[1] >= page[1] - 0.5 && !e.exiting;
    rt.elements().into_iter().filter(inside).collect()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    on_page(rt).iter().any(|e| e.text.as_deref() == Some(words))
}

#[test]
fn no_page_guesses_a_pronoun_or_speaks_of_the_machine() {
    let never = [
        "they", "them", "their", "theirs", "agent", "server", "host", "bytes", "provider", "runtime", "registry",
        "mcp", "coming later", "just do it", "its own", "role.md", "memory.md",
    ];
    for (scene, name) in PAGES {
        for size in [DESKTOP, PHONE] {
            let rt = show(scene, size);
            for e in on_page(&rt) {
                for said in [&e.text, &e.label].into_iter().flatten() {
                    let plain: String = said.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '.' { c } else { ' ' }).collect();
                    let plain = format!(" {} ", plain.split_whitespace().collect::<Vec<_>>().join(" "));
                    for word in never {
                        assert!(!plain.contains(&format!(" {word} ")), "{name} at {size:?} says \"{word}\": {said}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_finger_reaches_every_control() {
    for (scene, name) in PAGES {
        let rt = show(scene, PHONE);
        let foot = rect(&rt, "crew-about")[1] + rect(&rt, "crew-about")[3];
        for e in on_page(&rt).iter().filter(|e| ["button", "tab", "combobox"].contains(&e.role) && e.rect[1] < foot) {
            // The stepper and the arrow of the sentence box are not this page's own.
            let key = e.key.as_deref().unwrap_or_default();
            if key.starts_with("crew-initiative-per-day") || key == "crew-routine-ask-send" {
                continue;
            }
            assert!(e.rect[3] >= 43.5, "{name}: {key} \"{:?}\" is {} tall", e.label, e.rect[3]);
        }
    }
}

#[test]
fn a_switch_is_small_for_a_pointer_and_a_fingers_on_a_phone() {
    for (size, track) in [(DESKTOP, (28.0, 16.0)), (PHONE, (36.0, 20.0))] {
        for (scene, name) in [(crew::about_scene as Scene, "job"), (crew::about_abilities_scene, "abilities"), (crew::about_skills_scene, "skills")] {
            let rt = show(scene, size);
            let switches: Vec<_> = on_page(&rt).into_iter().filter(|e| e.role == "switch").collect();
            assert!(!switches.is_empty(), "{name} has switches");
            for e in switches {
                assert_eq!((e.rect[2], e.rect[3]), track, "{name} at {size:?}: {:?}", e.label);
            }
        }
    }
}

#[test]
fn the_job_speaks_of_shared_folders_only_when_there_is_one() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::about_job_saved_scene, size);
        assert!(says(&rt, "Mia's own folder.") && !present(&rt, "crew-about-work-shop"), "{size:?}");
        let rt = show(crew::about_job_shared_scene, size);
        assert!(says(&rt, "Mia's own folder, plus folders you share.") && present(&rt, "crew-about-work-shop"), "{size:?}");
    }
}

#[test]
fn the_brain_names_the_ai_its_model_and_the_sign_in() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::about_brain_scene, size);
        assert!(says(&rt, "Thinks with"));
        if size == PHONE {
            assert!(says(&rt, "Assistant") && says(&rt, "Its usual model (Large)"), "a line each");
        } else {
            assert!(says(&rt, "Assistant · its usual model (Large)"));
        }
        assert!(!present(&rt, "crew-brain-signed-out"), "nothing is known about the sign-in of this one");
    }
}

#[test]
fn the_brain_says_which_sign_in_and_nothing_of_a_limit() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::about_brain_account_scene, size);
        assert!(present(&rt, "crew-brain-account-card") && says(&rt, "Kopi Arunika"), "{size:?}");
        assert!(says(&rt, "Which sign-in Mia uses."), "{size:?}");
        assert!(!on_page(&rt).iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("limit"))), "{size:?}");
    }
}

#[test]
fn the_brain_and_the_apps_say_from_when_a_change_counts() {
    let everywhere = "What you change here counts from Mia's next answer, in every chat.";
    for size in [DESKTOP, PHONE] {
        for scene in [crew::about_brain_scene as Scene, crew::about_abilities_scene] {
            assert!(says(&show(scene, size), everywhere), "at {size:?}");
        }
        let rt = show(crew::about_brain_other_ai_scene, size);
        assert!(!says(&rt, everywhere));
        assert!(says(&rt, "Groups use this one from Mia's next answer. Mia's own chat stays with Second assistant."), "at {size:?}");
    }
}

fn promises_every_chat(rt: &Runtime<State>) -> bool {
    on_page(rt).iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("every chat")))
}

#[test]
fn an_own_chat_on_an_ai_nobody_knows_promises_no_more_than_the_next_answer() {
    let mut s = State::default();
    crew::about_brain_scene(&mut s);
    s.session.composer.namespaces.remove("crew-mia");
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "What you change here counts from Mia's next answer."));
    assert!(!promises_every_chat(&rt));
}

/// Its Troupe gives what is picked only to the chats that start later.
#[test]
fn an_older_computer_is_not_said_to_change_every_chat() {
    for (draw, words) in [
        (crew::about_brain_scene as Scene, "The AI that does Mia's thinking. Switch any time: Mia keeps the job, apps and memory."),
        (crew::about_abilities_scene, "Mia can only use the apps switched on here."),
    ] {
        let mut s = State::default();
        draw(&mut s);
        for m in &mut s.crew.members {
            m.rest.remove(model::crew::ONE_AT_A_TIME);
        }
        let rt = runtime_with(s, DESKTOP);
        assert!(says(&rt, words), "{words}");
        assert!(!promises_every_chat(&rt), "{words}");
    }
}

#[test]
fn change_opens_the_sheet_that_picks_the_ai_and_its_model() {
    let mut rt = show(crew::about_brain_scene, DESKTOP);
    tap_settled(&mut rt, "crew-brain-change");
    let editor = rt.state.crew_ui.editor.as_ref().expect("the sheet");
    assert!(editor.brain && editor.agent == "assistant");
    assert!(present(&rt, "crew-runs-on") && present(&rt, "crew-hire-model"));
}

#[test]
fn a_computer_without_an_ai_says_what_to_do_first() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::about_brain_none_scene, size);
        assert!(says(&rt, "Connect an AI first"));
        assert!(present(&rt, "crew-brain-connect") && !present(&rt, "crew-brain-runs-card"));
    }
}

#[test]
fn the_folder_speaks_of_the_job_and_names_files_only_in_detailed() {
    let mut rt = show(crew::about_memory_scene, DESKTOP);
    assert!(says(&rt, "The job"));
    assert!(!present(&rt, "crew-memory-file-memory"), "the notes are the list above");
    assert!(says(&rt, "Reply templates.md"), "a file Mia made has its own name");
    assert!(!present(&rt, "crew-memory-open-in-code"));
    tap(&mut rt, "crew-memory-file-role");
    assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Job);

    let rt = show(crew::about_memory_detailed_scene, DESKTOP);
    assert!(says(&rt, "ROLE.md") && says(&rt, "MEMORY.md") && present(&rt, "crew-memory-open-in-code"));
    assert!(says(&rt, "What Mia remembers: 3 notes"));

    let rt = show(crew::about_memory_empty_scene, DESKTOP);
    assert!(says(&rt, "Files Mia made: none yet") && !present(&rt, "crew-memory-file-memory"));
}

#[test]
fn an_older_computer_is_told_from_one_that_does_not_answer() {
    for (scene, again) in [
        (crew::about_older_scene as Scene, "crew-memory-retry"),
        (crew::routines_unsupported_scene, "crew-routines-retry"),
    ] {
        let rt = show(scene, PHONE);
        assert!(says(&rt, "Your computer has an older Troupe") && present(&rt, again));
    }
    let rt = show(crew::about_older_scene, PHONE);
    assert!(says(&rt, "Update it to see what Mia remembers."));
}

#[test]
fn fix_stands_at_the_rows_end_before_its_switch() {
    let rt = show(crew::routines_failing_scene, DESKTOP);
    let (why, fix) = (rect(&rt, "crew-routine-failing-emails-why"), rect(&rt, "crew-routine-failing-emails-fix"));
    let (switch, row) = (rect(&rt, "crew-routine-switch-emails"), rect(&rt, "crew-routine-emails"));
    assert!(why[0] + why[2] <= fix[0], "after the words");
    assert!(fix[0] + fix[2] <= switch[0], "before the switch");
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.0;
    assert!((middle(fix) - middle(row)).abs() < 1.0, "in the middle of the row");
}

#[test]
fn a_phone_has_the_reason_and_its_button_under_the_whole_row() {
    let mut rt = show(crew::routines_failing_scene, PHONE);
    let (line, failing) = (rect(&rt, "crew-routine-line-emails"), rect(&rt, "crew-routine-failing-emails"));
    let (why, fix) = (rect(&rt, "crew-routine-failing-emails-why"), rect(&rt, "crew-routine-failing-emails-fix"));
    let switch = rect(&rt, "crew-routine-switch-emails");
    assert!((failing[0] - line[0]).abs() < 0.5 && (fix[0] - line[0]).abs() < 0.5, "from where the words start: {failing:?}, {fix:?}, {line:?}");
    assert!(failing[1] >= line[1] + line[3] && fix[1] >= why[1] + why[3], "under each other");
    assert!(failing[0] + failing[2] >= switch[0] + switch[2] - 0.5, "as far as the switch: {failing:?}");
    tap(&mut rt, "crew-routine-failing-emails-fix");
    assert!(rt.state.crew_ui.routines.panel.is_none(), "the button is not the row");
}

#[test]
fn a_phone_shows_how_a_run_went_on_a_line_of_its_own() {
    let rt = show(crew::routines_runs_scene, PHONE);
    let (row, line) = (rect(&rt, "crew-routine-run-stopped"), rect(&rt, "crew-routine-run-line-stopped"));
    assert!(line[1] >= row[1] + 20.0 && line[1] + line[3] <= row[1] + row[3], "under the name: {line:?} in {row:?}");
    assert!(line[3] < 30.0, "one line: {line:?}");
}

#[test]
fn the_words_of_the_limits_start_where_the_rows_under_them_do() {
    let mut rt = show(crew::initiative_scene, DESKTOP);
    rt.update(|s, _| s.crew_ui.initiative.settings.limits = true);
    rt.frame(0.016);
    let all = rt.elements();
    let left = |begins: &str| {
        let words = |e: &&ElementInfo| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(begins));
        all.iter().find(words).unwrap_or_else(|| panic!("no {begins}")).rect[0]
    };
    let (fold, row) = (left("At most 12 looks a day, and none"), left("Stop looking around when"));
    assert!((fold - row).abs() < 0.5, "{fold} over {row}");
}

#[test]
fn recent_runs_leave_out_what_the_row_says_and_call_a_stop_a_stop() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::routines_runs_scene, size);
        assert!(!present(&rt, "crew-routine-run-failed"), "the routine's row says it");
        let stopped = text_of(&rt, "crew-routine-run-line-stopped").expect("the stopped run");
        if size == DESKTOP {
            assert_eq!(stopped, "Check the shop inbox for wholesale orders · Stopped by you");
        } else {
            assert!(stopped.starts_with("Stopped by you · ") && stopped.len() > 20, "and when: {stopped}");
        }
        let (first, runs) = (rect(&rt, "crew-routines-card"), rect(&rt, "crew-routine-runs-list"));
        assert_eq!((first[0], first[2]), (runs[0], runs[2]), "both lists have the same edges");
    }
}

#[test]
fn a_quiet_teammate_has_two_cards_and_one_sentence() {
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::initiative_quiet_scene, size);
        assert_eq!(text_of(&rt, "crew-initiative-sentence").as_deref(), Some("Leo does only what you ask and Leo's routines."));
        for part in ["crew-initiative-looks", "crew-initiative-when", "crew-initiative-limits", "crew-own"] {
            assert!(!present(&rt, part), "{part} at {size:?}");
        }
        for level in ["quiet", "suggest"] {
            let card = rect(&rt, &format!("crew-initiative-level-{level}"));
            assert!((card[3] - 64.0).abs() < 1.0, "{level} is {} tall at {size:?}", card[3]);
        }
    }
}

#[test]
fn one_who_looks_around_says_when_and_folds_the_limits() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(crew::initiative_scene, size);
        assert!(!present(&rt, "crew-initiative-sentence"), "the part below says when");
        assert!(says(&rt, "Mon to Sat, 08:00 to 20:00"));
        assert!(!present(&rt, "crew-initiative-stop-pick"));
        rt.update(|s, _| s.crew_ui.initiative.settings.limits = true);
        rt.frame(0.016);
        assert!(present(&rt, "crew-initiative-stop-pick") && present(&rt, "crew-initiative-per-day-inc"));
        rt.update(|s, _| s.select_about_tab(AboutTab::Job));
        assert!(!rt.state.crew_ui.initiative.settings.limits, "folded again for the next time");
    }
}

#[test]
fn initiative_promises_no_question_that_a_teammates_ai_may_skip() {
    let short = "Paying, deleting and writing to many people always asks you first.";
    let honest = crew::approval_settings::always_asks_words(&State::default());
    for size in [DESKTOP, PHONE] {
        let rt = show(crew::initiative_scene, size);
        assert!(says(&rt, short) && !says(&rt, honest), "nothing is known of the AI, at {size:?}");
        let rt = show(crew::initiative_unasked_scene, size);
        assert!(says(&rt, honest) && !says(&rt, short), "this AI does some things unasked, at {size:?}");
    }
}

/// "8 Dec", as everywhere else in Crew, and not "Dec 8".
#[test]
fn a_note_and_a_file_have_the_day_before_the_month() {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let rt = show(crew::about_memory_scene, DESKTOP);
    let words: Vec<String> = on_page(&rt).into_iter().filter_map(|e| e.text).collect();
    let dated = |w: &&String| w.split(' ').any(|part| MONTHS.contains(&part));
    let dates: Vec<&String> = words.iter().filter(dated).filter(|w| w.chars().any(|c| c.is_ascii_digit())).collect();
    assert_eq!(dates.len(), 2, "a note and a folder: {dates:?}");
    for date in dates {
        let parts: Vec<&str> = date.split(' ').collect();
        let month = parts.iter().position(|part| MONTHS.contains(part)).expect("a month");
        assert!(month > 0 && parts[month - 1].parse::<u8>().is_ok(), "{date}");
    }
}

#[test]
fn a_phone_shows_that_there_is_a_sixth_tab() {
    for width in [360.0, 390.0, 412.0] {
        let rt = show(crew::about_scene, (width, 844.0));
        let (strip, last) = (rect(&rt, "crew-about-tabs"), rect(&rt, "crew-about-tab-memory-and-files"));
        let in_view = strip[0] + strip[2] - (last[0] + 8.0);
        assert!(in_view >= 10.0, "{in_view} of its words at {width}");
        assert!(last[0] + last[2] > strip[0] + strip[2], "and not all of it, so it looks cut at {width}");
    }
}

#[test]
fn a_phones_picked_tab_stands_in_the_middle() {
    let mut rt = show(crew::routines_scene, (390.0, 844.0));
    rt.update_if(|s, tx| {
        s.about_tab_poll(tx);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    let tab = rect(&rt, "crew-about-tab-routines");
    let middle = tab[0] + tab[2] / 2.0;
    assert!((middle - 195.0).abs() < 4.0, "its middle is at {middle}");
}

#[test]
fn a_phone_stacks_the_ways_out_of_letting_go() {
    let rt = show(crew::let_go_scene, (390.0, 844.0));
    let (card, pause) = (rect(&rt, "crew-let-go-pause-card"), rect(&rt, "crew-let-go-pause"));
    assert!(pause[2] >= card[2] - 30.0, "the pause is as wide as its card: {} of {}", pause[2], card[2]);
    assert!(pause[3] >= 43.5 && rect(&rt, "crew-let-go-confirm")[3] >= 43.5);
}

/// As the shared question of a phone.
#[test]
fn letting_go_on_a_phone_has_two_buttons_of_one_width() {
    let rt = show(crew::let_go_scene, (390.0, 844.0));
    let (cancel, confirm) = (rect(&rt, "crew-let-go-cancel"), rect(&rt, "crew-let-go-confirm"));
    assert!((cancel[2] - confirm[2]).abs() < 1.0 && cancel[1] == confirm[1], "{cancel:?}, {confirm:?}");
    assert!(cancel[0] + cancel[2] <= confirm[0]);
}

#[test]
fn letting_go_stands_on_the_ground_of_crews_other_dialogs_with_their_red() {
    for (size, high) in [((1440.0, 900.0), 36.0), ((390.0, 844.0), 44.0)] {
        for scene in [crew::let_go_scene as Scene, crew::let_go_since_scene] {
            let rt = show(scene, size);
            let fill = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("it is drawn").fill;
            let c = &rt.state.tokens().colors;
            let red = if high == 44.0 { c.destructive } else { c.destructive_fill };
            assert_eq!((fill("crew-let-go-confirm"), fill("crew-let-go-dialog")), (red, c.popover), "{size:?}");
            assert_eq!(rect(&rt, "crew-let-go-confirm")[3], high, "{size:?}");
        }
    }
}

#[test]
fn letting_go_has_the_job_under_the_question_and_no_day_that_nobody_knows() {
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        let rt = show(crew::let_go_scene, size);
        assert_eq!(text_of(&rt, "crew-let-go-since").as_deref(), Some("Customer chat"), "{size:?}");
        let rt = show(crew::let_go_since_scene, size);
        let since = text_of(&rt, "crew-let-go-since").expect("the line under the question");
        assert!(since.starts_with("Customer chat · on your crew since "), "{since}");
        assert!(!present(&rt, "crew-let-go-pause"), "one who is paused needs no other pause");
    }
}

/// Mia's Abilities on a host that says this about one thing at a time.
fn abilities(one_at_a_time: &serde_json::Value) -> State {
    let mut mia = json!({"id": "mia", "name": "Mia", "title": "Care", "brain": {"agentId": "assistant"}, "mcpServers": ["email"]});
    if !one_at_a_time.is_null() {
        mia["oneAtATime"] = one_at_a_time.clone();
    }
    let mut s = about();
    s.crew.apply_watch(json!({ "members": [mia] })).expect("a crew view");
    s.select_about_tab(AboutTab::Abilities);
    s
}

#[test]
fn one_thing_at_a_time_is_switched_with_all_else_kept() {
    for size in [DESKTOP, PHONE] {
        for on in [false, true] {
            let mut rt = runtime_with(abilities(&json!(on)), size);
            assert!(says(&rt, "Finish one job before the next"));
            assert!(says(&rt, "What you write in Mia's own chat doesn't wait for work elsewhere."));
            tap(&mut rt, "crew-about-one-thing-switch");
            let sent = upserts(&rt.state);
            assert_eq!(sent.len(), 1, "{size:?}");
            assert_eq!(sent[0]["member"]["oneAtATime"], json!(!on));
            assert_eq!(sent[0]["member"]["mcpServers"], json!(["email"]));
        }
    }
}

#[test]
fn a_computer_that_cannot_keep_one_thing_at_a_time_has_no_switch_for_it() {
    let rt = runtime_with(abilities(&json!(null)), DESKTOP);
    assert!(present(&rt, "crew-about-page") && !present(&rt, "crew-about-one-thing"));
}
