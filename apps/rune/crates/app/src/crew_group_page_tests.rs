//! What a group's page keeps while the user reads: the panel, the strip of a paused crew, a
//! phone's menu, and the list the new group form picks from.

use model::crew::CrewPage;
use rune::{ElementInfo, Runtime, TextEdit};
use serde_json::json;

use crate::crew_rooms_tests::{room_delta, turn};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn live(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    s
}

fn shown(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);
}

#[test]
fn reading_more_or_less_keeps_the_panel_and_the_room() {
    let mut rt = runtime_with(live(crew::group_chat_scene), DESKTOP);
    let room = shown(&rt, "crew-group-composer").rect;
    tap(&mut rt, "crew-mode/1");
    assert!(rt.state.crew.detailed && present(&rt, "crew-group-side"));
    assert_eq!(shown(&rt, "crew-group-composer").rect, room);
}

#[test]
fn only_its_own_button_closes_the_panel_and_the_device_remembers() {
    let mut rt = runtime_with(live(crew::group_chat_scene), DESKTOP);
    let button = shown(&rt, "crew-group-panel").rect;
    tap(&mut rt, "crew-group-panel");
    assert!(!present(&rt, "crew-group-side"));
    assert!(rt.state.crew.record().group_panel_closed);
    assert_eq!(
        shown(&rt, "crew-group-panel").rect,
        button,
        "the button stays under the pointer"
    );
    update(&mut rt, |s| {
        s.open_crew_page(CrewPage::Today);
        s.open_group_here("month-end");
    });
    assert!(!present(&rt, "crew-group-side"), "for every group");
    tap(&mut rt, "crew-group-panel");
    assert!(present(&rt, "crew-group-side") && !rt.state.crew.record().group_panel_closed);
}

#[test]
fn the_panel_has_the_way_to_the_rest() {
    let mut rt = runtime_with(live(crew::group_chat_scene), DESKTOP);
    tap(&mut rt, "crew-group-about");
    assert!(present(&rt, "crew-group-about-page"));
    let rt = runtime_with(live(crew::group_panel_closed_scene), (1000.0, 800.0));
    assert!(
        !present(&rt, "crew-group-panel"),
        "no button for a panel that has no room"
    );
    assert!(present(&rt, "crew-group-about"));
}

#[test]
fn the_panel_and_the_plan_card_say_the_same_of_who_works() {
    // Mia works on her part, and Raka's request waits for the person.
    let mut rt = runtime_with(live(crew::group_approval_scene), DESKTOP);
    assert!(says(&rt, "Working") && says(&rt, "Needs you"));
    assert!(present(&rt, "crew-group-side-member-mia-busy"));
    assert!(present(&rt, "crew-group-side-member-raka-count"));
    assert!(!present(&rt, "crew-group-side-member-raka-busy"));
    assert!(!present(&rt, "crew-group-side-member-bima-busy"), "his part is done");
    // Here Mia works in a chat of the group's own, and asks something in it.
    let asks = json!({
        "memberId": "mia", "memberName": "Mia", "cause": "handoff", "fromTurnId": "t-nina", "chatId": "shop-mia",
        "question": {"questionId": "q9", "agentId": "assistant", "text": "All 46?", "options": []},
    });
    update(&mut rt, |s| s.apply(room_delta(&json!([turn("t-mia", 20, &asks)]))));
    assert!(present(&rt, "crew-group-side-member-mia-count"));
    assert!(!present(&rt, "crew-group-side-member-mia-busy"));
    let done = json!({"memberId": "mia", "memberName": "Mia", "cause": "handoff", "fromTurnId": "t-nina", "chatId": "shop-mia", "state": "done"});
    update(&mut rt, |s| s.apply(room_delta(&json!([turn("t-mia", 21, &done)]))));
    assert!(!says(&rt, "Working"));
    assert!(!present(&rt, "crew-group-side-member-mia-busy"));
    assert!(!present(&rt, "crew-group-side-member-mia-count"));
}

#[test]
fn someone_is_added_from_the_panel_without_leaving_the_conversation() {
    let mut rt = runtime_with(live(crew::group_chat_scene), DESKTOP);
    tap_settled(&mut rt, "crew-group-side-add");
    tap_settled(&mut rt, "crew-group-add-item0");
    let group = rt.state.open_group().expect("the group");
    let whole = rt.state.crew.members.len();
    assert_eq!(group.members.len(), whole);
    assert!(present(&rt, "crew-group-composer"));
    assert!(
        !present(&rt, "crew-group-side-add"),
        "nobody is left to add"
    );
    tap(&mut rt, "crew-group-about");
    assert!(!present(&rt, "crew-group-add-someone"));
}

#[test]
fn a_paused_crew_is_one_line_over_a_conversation() {
    for (size, height) in [(DESKTOP, 36.0), (PHONE, 44.0)] {
        let mut rt = runtime_with(live(crew::group_paused_scene), size);
        let strip = shown(&rt, "crew-record-banner").rect;
        let head = shown(&rt, "crew-group-head").rect;
        assert_eq!(
            (strip[1], strip[3]),
            (head[1] + head[3], height),
            "{size:?}"
        );
        tap(&mut rt, "crew-resume-now");
        assert!(rt.state.crew_ui.mutation_pending);
    }
}

/// The way back and the menu stay where they are from a teammate's chat to a group and to a page.
#[test]
fn a_phones_arrow_and_menu_stand_in_one_place() {
    let group = runtime_with(live(crew::group_chat_scene), PHONE);
    let mia = runtime_with(live(crew::simple_scene), PHONE);
    let mut s = live(crew::simple_scene);
    s.open_crew_page(CrewPage::Activity);
    let page = runtime_with(s, PHONE);
    let across = |rt: &Runtime<State>, key: &str| {
        let [x, _, w, _] = shown(rt, key).rect;
        (x, w)
    };
    let back = across(&group, "crew-group-back");
    assert_eq!(back, across(&mia, "crew-member-back"));
    assert_eq!(back, across(&page, "crew-phone-back"));
    let about = runtime_with(live(crew::group_about_scene), PHONE);
    assert_eq!(back, across(&about, "crew-group-about-back"));
    let work = runtime_with(live(crew::work_scene), PHONE);
    assert_eq!(back, across(&work, "crew-work-back"));
    let title = |rt: &Runtime<State>, words: &str| {
        let bar = |e: &ElementInfo| !e.exiting && e.text.as_deref() == Some(words) && e.rect[1] < 52.0;
        rt.elements().into_iter().find(bar).unwrap_or_else(|| panic!("no {words} in the bar")).rect[0]
    };
    assert_eq!(title(&about, "About Shop team"), title(&page, "Activity"), "a page's title stands after its arrow");
    assert_eq!(across(&group, "crew-group-more"), across(&mia, "crew-member-more"));
}

#[test]
fn a_phone_reads_every_step_from_the_menu() {
    let mut rt = runtime_with(live(crew::group_chat_scene), PHONE);
    assert!(!present(&rt, "crew-mode/0"));
    tap_settled(&mut rt, "crew-group-more");
    tap_settled(&mut rt, "crew-group-menu-item1");
    assert!(rt.state.crew.detailed && !present(&rt, "crew-group-menu-menu"));
    tap_settled(&mut rt, "crew-group-more");
    tap_settled(&mut rt, "crew-group-menu-item0");
    assert!(present(&rt, "crew-group-about-page"));
}

#[test]
fn an_older_computer_is_named_and_asked_again() {
    let mut s = live(crew::group_unsupported_scene);
    let mut host = crate::push_tests::saved_host("studio", "https://studio.example");
    host.display_name = "Studio PC".into();
    s.session.remote_host = Some(host);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(
        &rt,
        "Studio PC has an older Troupe. Update it to use groups."
    ));
    tap(&mut rt, "crew-group-check-again");
    assert!(!rt.state.crew_ui.rooms.unsupported);
}

/// Each page said it in other words, and only one of them how to get a newer one.
#[test]
fn every_page_that_an_older_computer_lacks_names_it_and_says_how_to_update() {
    fn no_schedule(s: &mut State) {
        crew::routines_unsupported_scene(s);
        s.open_crew_page(CrewPage::Schedule);
    }
    let pages: [(fn(&mut State), &str, &str, Option<&str>); 6] = [
        (crew::unavailable_scene, "Studio PC has an older Troupe. Update it to use Crew.", "", None),
        (crew::group_unsupported_scene, "Studio PC has an older Troupe. Update it to use groups.", "", Some("crew-group-check-again")),
        (crew::about_older_scene, "Studio PC has an older Troupe", "Update it to see what Mia remembers.", Some("crew-memory-retry")),
        (crew::routines_unsupported_scene, "Studio PC has an older Troupe", "Update it to give Mia routines.", Some("crew-routines-retry")),
        (crew::about_skills_older_scene, "Studio PC has an older Troupe", "", Some("crew-about-skills-retry")),
        (no_schedule, "Studio PC has an older Troupe", "Update it to give your crew work on a clock.", Some("crew-routines-retry")),
    ];
    for (page, title, more, again) in pages {
        for size in [DESKTOP, PHONE, (320.0, 640.0)] {
            let mut s = live(page);
            let mut host = crate::push_tests::saved_host("studio", "https://studio.example");
            host.display_name = "Studio PC".into();
            s.session.remote_host = Some(host);
            let rt = runtime_with(s, size);
            assert!(says(&rt, title) && (more.is_empty() || says(&rt, more)), "{title} {more} {size:?}");
            for key in ["crew-how-to-update"].into_iter().chain(again) {
                let at = shown(&rt, key).rect;
                assert!(at[0] >= 0.0 && at[0] + at[2] <= size.0, "{key} is whole at {size:?}: {at:?}");
            }
        }
    }
}

#[test]
fn a_long_crew_is_picked_from_one_list_with_a_search() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::group_new_many_scene), size);
        let row = shown(&rt, "crew-group-pick-nina");
        assert!(row.rect[3] >= 44.0, "{:?}", row.rect);
        assert!(says(&rt, "3 picked"));
        let below = shown(&rt, "crew-group-pick-raka").rect;
        assert_eq!(
            (below[0], below[1]),
            (row.rect[0], row.rect[1] + row.rect[3]),
            "rows, not tiles"
        );
        let find = |s: &mut State, words: &str| {
            s.crew_ui.groups.draft.as_mut().expect("the form").find = TextEdit::new(words);
        };
        update(&mut rt, |s| find(s, " raka 3 "));
        assert!(present(&rt, "crew-group-pick-raka-11") && !present(&rt, "crew-group-pick-nina"));
        tap(&mut rt, "crew-group-pick-raka-11");
        assert!(says(&rt, "4 picked"), "who was picked before still is");
        update(&mut rt, |s| find(s, "BOOKKEEPING"));
        assert!(present(&rt, "crew-group-pick-bima"), "a job is found too");
        update(&mut rt, |s| find(s, "zzz"));
        assert!(says(&rt, "No teammate matches \"zzz\"."));
    }
    let rt = runtime_with(live(crew::group_new_scene), DESKTOP);
    assert!(
        !present(&rt, "crew-group-find"),
        "a short crew is seen whole"
    );
}

#[test]
fn create_says_what_the_group_still_needs() {
    let mut rt = runtime_with(live(crew::group_new_early_scene), DESKTOP);
    assert!(says(
        &rt,
        "Give the group a name and pick 2 teammates or more."
    ));
    tap(&mut rt, "crew-group-pick-nina");
    assert!(
        !present(&rt, "crew-group-error"),
        "picking goes on without the red line"
    );
    update(&mut rt, |s| {
        s.crew_ui.groups.draft.as_mut().expect("the form").name = TextEdit::new("Shop team");
    });
    tap(&mut rt, "crew-group-create");
    assert!(says(&rt, "Pick 2 teammates or more."));
}

#[test]
fn on_a_phone_the_rules_of_a_group_leave_their_words_the_whole_line() {
    // Under the first stands what the choice does too: five lines at the most.
    const NOTES: [(&str, f32); 2] = [("When you don't @mention anyone.", 5.0), ("Then it waits until you say go on.", 1.0)];
    for (scene, picks) in [
        (crew::group_new_early_scene as fn(&mut State), ["crew-group-new-answers-pick", "crew-group-new-hops-pick"]),
        (crew::group_about_scene, ["crew-group-answers-pick", "crew-group-hops-pick"]),
    ] {
        let rt = runtime_with(live(scene), PHONE);
        let all = rt.elements();
        for ((words, lines), pick) in NOTES.into_iter().zip(picks) {
            let note = all.iter().find(|e| e.text.as_deref().is_some_and(|text| text.starts_with(words)) && !e.exiting).expect(words).rect;
            let picker = shown(&rt, pick).rect;
            assert!(note[3] <= 20.5 * lines && note[1] + note[3] <= picker[1], "{note:?} over {picker:?}");
            assert!((note[0] - picker[0]).abs() < 0.5, "{pick} starts where its words do");
        }
    }
}

#[test]
fn the_brief_counts_only_when_it_is_nearly_full() {
    let brief = |bytes: usize| {
        let mut s = live(crew::group_about_scene);
        *s.group_brief_edit("shop-team") = TextEdit::new("a".repeat(bytes).as_str());
        runtime_with(s, DESKTOP)
    };
    assert!(!present(&brief(7_000), "crew-group-brief-count"));
    assert!(says(&brief(8_092), "About 100 characters left"));
    assert!(says(&brief(8_192), "That's all that fits here."));
}

#[test]
fn a_group_takes_no_more_than_32() {
    let mut s = live(crew::group_new_many_scene);
    let draft = s.crew_ui.groups.draft.as_mut().expect("the form");
    draft.picked = (0..32).map(|n| format!("m{n}")).collect();
    draft.toggle("nina");
    assert_eq!(draft.picked.len(), 32);
    assert_eq!(
        draft.error.as_deref(),
        Some("A group can have 32 teammates.")
    );
}
