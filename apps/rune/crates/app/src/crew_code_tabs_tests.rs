//! Crew's pages in Code: every press stays in Code, or says that it leaves and leads back.

use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::CrewTab;
use rune::{Runtime, TextEdit};

use crate::crew::code_hire::Start;
use crate::crew::code_tabs::Shown;
use crate::crew::routines::RunsOf;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn scene(draw: fn(&mut State)) -> State {
    let mut s = State::default();
    draw(&mut s);
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn about(s: &State) -> Option<String> {
    match s.code_crew_in_front()? {
        Shown::Page(CrewTab::About { member }) => Some(member.clone()),
        _ => None,
    }
}

#[test]
fn about_a_teammate_opens_beside_their_chat_and_back_shows_the_chat() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::code_working_scene), size);
        // A phone has it in the menu of its header.
        let (about_mia, chat) = if size == PHONE {
            tap_settled(&mut rt, "phone-more-button");
            ("more-about-member", "phone-member-face")
        } else {
            ("code-crew-card-about-button", "code-crew-card-mia")
        };
        assert!(says(&rt, "About Mia"));
        tap_settled(&mut rt, about_mia);
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code, "{size:?}");
        assert_eq!(about(&rt.state).as_deref(), Some("mia"), "{size:?}");
        if size == PHONE {
            tap(&mut rt, "crew-about-back");
        } else {
            assert_eq!(
                info(&rt, "tab-crew-about").label.as_deref(),
                Some("About Mia")
            );
            tap(&mut rt, "tab-close-crew-about");
        }
        assert_eq!(about(&rt.state), None);
        assert!(present(&rt, chat), "{size:?}");
    }
}

#[test]
fn a_teammate_who_left_takes_their_about_tab_along() {
    let mut s = scene(crew::code_about_scene);
    assert_eq!(about(&s).as_deref(), Some("mia"));
    s.crew_watched(serde_json::json!({"members": []}));
    assert_eq!(about(&s), None);
    assert_eq!(s.crew.mode, WorkspaceMode::Code);
}

#[test]
fn a_teammates_chat_in_code_is_named_after_them_and_says_what_they_do() {
    let rt = runtime_with(scene(crew::code_working_scene), DESKTOP);
    let tab = info(&rt, "tab-chat-crew-mia").label.unwrap_or_default();
    assert!(tab.starts_with("Mia"), "{tab}");
    assert!(says(&rt, "Mia is working") && !says(&rt, "Working…"));

    let rt = runtime_with(scene(crew::code_working_scene), PHONE);
    let job = info(&rt, "phone-member-job").text;
    assert_eq!(
        job.as_deref(),
        rt.state
            .crew
            .members
            .iter()
            .find(|m| m.id == "mia")
            .map(|m| m.job.as_str())
    );
    assert!(present(&rt, "phone-member-face") && !present(&rt, "phone-project-line"));
}

/// A new teammate asks something in the first chat, and the person answers.
#[test]
fn a_teammate_who_waits_for_an_answer_is_not_said_to_work() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::code_first_chat_scene), size);
        let line = |rt: &Runtime<State>| (says(rt, "Sari needs you"), says(rt, "Sari is working"));
        assert_eq!(line(&rt), (true, false), "{size:?}");
        let mut then = |change: fn(&mut State)| {
            rt.update_if(|s, _| {
                change(s);
                true
            });
            rt.settle_all();
            rt.frame(0.1);
            line(&rt)
        };
        // The answer is on its way: the host still says that she waits.
        assert_eq!(then(|s| s.session.chat.acp.pending_questions.clear()), (true, false), "{size:?}");
        let works = then(|s| drop(s.rail.live.activity.replace(serde_json::json!({"sessions": {"crew-sari": {"busy": true}}}))));
        assert_eq!(works, (false, true), "{size:?}");
    }
}

/// What an answer left behind belongs to that answer, not to the message after it.
#[test]
fn what_an_answer_left_behind_stands_close_under_it() {
    for (size, near) in [((1440.0, 1800.0), 16.0), ((390.0, 1800.0), 24.0)] {
        let rt = runtime_with(scene(crew::code_chat_remembered_scene), size);
        let part = |rt: &Runtime<State>, words: &str| {
            let drawn = rt.elements();
            let found = drawn.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)));
            found.unwrap_or_else(|| panic!("{words} at {size:?}")).rect
        };
        let (answer, note) = (part(&rt, "I wrote the promo post"), part(&rt, "Remembered: “Invoices"));
        let over = note[1] - (answer[1] + answer[3]);
        assert!((7.5..=near).contains(&over), "{over} over the line at {size:?}");
        let under = part(&rt, "Nice. Which photo")[1] - (note[1] + note[3]);
        assert!(under >= 24.0, "{under} under the line at {size:?}");
        // An answer that left nothing stands where it did.
        let plain = runtime_with(scene(crew::code_chat_knows_scene), size);
        assert!((part(&plain, "I wrote the promo post")[1] - answer[1]).abs() < 0.5);
    }
}

#[test]
fn an_answer_stays_at_its_edge_when_the_teammate_is_done() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::code_working_scene), size);
        let across = |rt: &Runtime<State>, words: &str| {
            let drawn = rt.elements();
            let found = drawn.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)));
            found.unwrap_or_else(|| panic!("{words} at {size:?}")).rect[0]
        };
        let written = across(&rt, "Here is a draft");
        assert_eq!(written, across(&rt, "I checked the order"), "{size:?}");
        assert!(across(&rt, "Used 1 tool") > written, "what Mia did stands in from her words");
        rt.update_if(|s, _| {
            let chat = s.session.chat.acp.sessions.get_mut("crew-mia").expect("her chat");
            chat.active_turn = false;
            chat.open_turn_id = None;
            true
        });
        rt.settle_all();
        rt.frame(0.1);
        assert!(!says(&rt, "Mia is working"));
        assert_eq!(across(&rt, "Here is a draft"), written, "{size:?}");
    }
}

#[test]
fn the_folded_section_still_says_how_many_things_need_you() {
    let mut rt = runtime_with(scene(crew::code_folded_scene), DESKTOP);
    assert!(!present(&rt, "crew-member-leo"), "the rows are folded away");
    assert_eq!(
        info(&rt, "code-crew-count").label.as_deref(),
        Some("3 things need you")
    );
    rt.update_if(|s, _| {
        s.crew.code_rail_collapsed = false;
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    assert!(present(&rt, "crew-member-leo") && !present(&rt, "code-crew-count"));
}

#[test]
fn the_plus_of_crew_stands_over_the_one_of_quick_chats() {
    let rt = runtime_with(scene(crew::code_groups_scene), DESKTOP);
    let middle = |key: &str| {
        let [x, _, w, _] = info(&rt, key).rect;
        x + w / 2.0
    };
    let (crew, chats) = (middle("code-crew-add"), middle("rail-new-quick-chat"));
    assert!((crew - chats).abs() <= 1.0, "{crew} and {chats}");
}

#[test]
fn crews_settings_opened_from_code_lead_back_to_it() {
    let mut rt = runtime_with(scene(crew::code_home_scene), (1440.0, 1800.0));
    tap_settled(&mut rt, "code-crew-settings");
    assert_eq!(
        (rt.state.crew.mode, &rt.state.crew.crew_page),
        (WorkspaceMode::Crew, &CrewPage::Settings)
    );
    assert_eq!(
        info(&rt, "crew-settings-back").label.as_deref(),
        Some("Back to Code")
    );
    tap_settled(&mut rt, "crew-settings-back");
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert_eq!(
        rt.state.code_crew_in_front(),
        Some(Shown::Page(&CrewTab::Home)),
        "where Settings was pressed"
    );

    // Opened inside Crew, it leads back there.
    let mut s = rt.state;
    s.switch_workspace(WorkspaceMode::Crew);
    s.open_crew_page(CrewPage::Today);
    s.open_crew_page(CrewPage::Settings);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(
        info(&rt, "crew-settings-back").label.as_deref(),
        Some("Back to Crew")
    );
}

#[test]
fn a_hire_in_code_and_one_in_crew_keep_their_own_words() {
    let name = |s: &State| {
        s.crew_ui
            .editor
            .as_ref()
            .map(|e| (e.name.text.clone(), e.in_code))
    };
    let typed = |s: &mut State, words: &str| {
        s.crew_ui.editor.as_mut().expect("the form").name = TextEdit::new(words)
    };
    let mut s = scene(crew::code_home_scene);
    s.open_code_hire(Start::Job);
    typed(&mut s, "Sari");
    s.switch_workspace(WorkspaceMode::Crew);
    assert_eq!(name(&s), None, "Crew asks nothing about a hire of Code");
    s.edit_crew_member(None);
    typed(&mut s, "Tono");
    s.switch_workspace(WorkspaceMode::Code);
    s.crew_code_tick();
    assert_eq!(name(&s), Some(("Sari".to_owned(), true)));
    // A teammate is edited over Code's while Crew's waits: three forms, and none is lost.
    s.edit_crew_member(Some("leo"));
    assert!(s.close_crew_sheet());
    assert_eq!(name(&s), Some(("Sari".to_owned(), true)));
    s.switch_workspace(WorkspaceMode::Crew);
    assert_eq!(name(&s), Some(("Tono".to_owned(), false)));
}

#[test]
fn the_scenes_of_the_tabs_draw_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 7] = [
        (crew::code_approval_scene, "crew-approval-perm-mia"),
        (crew::code_palette_scene, "cmd-crew-teammate:leo"),
        (crew::code_about_scene, "crew-about-tab-job"),
        (crew::code_activity_scene, "crew-activity"),
        (crew::code_working_scene, "chat-transcript-crew-mia"),
        (crew::code_home_scene, "code-crew-table"),
        (crew::code_hire_profile_scene, "crew-hire-dialog"),
    ];
    for size in [DESKTOP, PHONE] {
        for (draw, key) in scenes {
            let rt = runtime_with(scene(draw), size);
            assert!(!rt.state.in_crew());
            assert!(present(&rt, key), "{key} at {size:?}");
        }
    }
}

#[test]
fn a_page_in_a_narrow_pane_has_the_margins_of_a_phone() {
    // Half of this window is a pane of some 360 px.
    const SPLIT: (f32, f32) = (1024.0, 768.0);
    let activity = |s: &mut State| crew::code_activity_narrow_scene(s);
    let beside = |s: &mut State, open: fn(&mut State)| {
        crew::code_approval_scene(s);
        open(s);
        crew::activity_beside(s);
    };
    let home = |s: &mut State| beside(s, |s| s.open_crew_home());
    let about = |s: &mut State| beside(s, |s| s.open_about_here("mia"));
    let hire = |s: &mut State| beside(s, |s| s.open_code_hire(Start::Job));
    let group = |s: &mut State| {
        beside(s, |s| {
            crew::group_about_scene(s);
            s.crew.mode = WorkspaceMode::Code;
            s.open_group_here("shop-team");
            s.open_group_about("shop-team");
        });
    };
    let pages: [(&str, &dyn Fn(&mut State), &str, &str); 5] = [
        ("Activity", &activity, "crew-activity-body", "crew-activity-filters"),
        ("home", &home, "crew-home-body", "code-crew-home-about"),
        ("a teammate", &about, "crew-about-body", "crew-about-top"),
        ("a group's settings", &group, "crew-group-tab-shop-team", "crew-group-members"),
        ("the hire form", &hire, "crew-hire-body", "crew-start"),
    ];
    for (name, open, pane, first) in pages {
        let mut s = State::default();
        open(&mut s);
        let mut rt = runtime_with(s, SPLIT);
        rt.settle_all();
        let (pane, first) = (info(&rt, pane).rect, info(&rt, first).rect);
        assert!(pane[2] < 560.0, "{name} has a narrow pane: {pane:?}");
        assert!((first[0] - pane[0] - 16.0).abs() < 1.0, "{name}: {first:?} in {pane:?}");
    }
    // The filters scroll in the page and are not cut by its edge.
    let mut rt = runtime_with(scene(crew::code_activity_narrow_scene), SPLIT);
    rt.settle_all();
    let (pane, show) = (info(&rt, "crew-activity-body").rect, info(&rt, "crew-activity-filters-scroll").rect);
    assert!(show[0] + show[2] <= pane[0] + pane[2] - 15.0, "{show:?} in {pane:?}");
    // What waits has the whole line, and its button stands under that.
    let drawn: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.rect[0] >= pane[0]).collect();
    let asks = |e: &&rune::ElementInfo| e.label.as_deref().is_some_and(|label| label.starts_with("Look: "));
    let look = drawn.iter().find(asks).expect("something waits");
    let title = look.label.as_deref().and_then(|label| label.strip_prefix("Look: "));
    let title = drawn.iter().find(|e| e.text.as_deref() == title).expect("what waits").rect;
    assert!(title[1] + title[3] <= look.rect[1], "{title:?} over {:?}", look.rect);
}

/// Crew's page on a window tall enough to show all of it.
fn home() -> Runtime<State> {
    let mut rt = runtime_with(scene(crew::code_home_scene), (1440.0, 1800.0));
    rt.settle_all();
    rt
}

#[test]
fn what_stands_over_and_beside_a_card_has_its_edges() {
    let rt = home();
    let (go, cards) = (info(&rt, "code-crew-open-workspace").rect, info(&rt, "code-crew-coming-up").rect);
    assert!((go[0] - cards[0]).abs() < 0.5, "{go:?} over {cards:?}");
    let ends = |words: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words));
        let [x, _, w, _] = found.unwrap_or_else(|| panic!("no {words}")).rect;
        x + w
    };
    assert!((ends("Show all") - ends("Settings in Crew")).abs() < 0.5);
}

#[test]
fn the_table_says_what_a_free_teammate_did_and_which_ai_they_use() {
    let rt = home();
    assert!(says(&rt, "Finished “Answer the inbox”, 5 h ago"));
    assert!(says(&rt, "Needs you"));
    assert!(!says(&rt, "Idle") && says(&rt, "Teammates"));
    let ai = |id: &str| info(&rt, &format!("code-crew-ai-{id}")).text;
    assert_eq!(ai("mia").as_deref(), Some("Claude"));
    assert_ne!(
        ai("leo").as_deref(),
        Some("assistant"),
        "an id is no name of an AI"
    );

    let mut s = scene(crew::code_home_scene);
    s.crew_ui
        .routines
        .fill(RunsOf::Week, &serde_json::json!({"runs": []}));
    let rt = runtime_with(s, PHONE);
    assert!(says(&rt, "Free"), "with nothing to tell, on a phone too");
}

#[test]
fn crews_page_pauses_the_crew_starts_a_group_and_lists_the_archived_ones() {
    let mut rt = home();
    tap_settled(&mut rt, "code-crew-home-more");
    tap_settled(&mut rt, "code-crew-home-menu-item1");
    assert!(present(&rt, "crew-pause-for/0"), "it asks until when");
    tap_settled(&mut rt, "crew-pause-cancel");

    tap_settled(&mut rt, "code-crew-groups-archived");
    assert!(present(&rt, "crew-group-archived-old-shop"));
    rt.state.crew_ui.groups.archived_open = false;
    let mut rt = runtime_with(rt.state, (1440.0, 1800.0));
    tap_settled(&mut rt, "code-crew-groups-add");
    assert!(rt.state.crew_ui.groups.draft.is_some());
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
}

#[test]
fn the_latest_on_crews_page_leads_to_all_of_it_in_code() {
    let mut rt = home();
    assert!(present(&rt, "crew-activity-w1"));
    tap_settled(&mut rt, "code-crew-latest-all");
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert_eq!(
        rt.state.code_crew_in_front(),
        Some(Shown::Page(&CrewTab::Activity))
    );
    // A search typed there stays while the page is on screen.
    rt.state.crew_ui.feeds.activity.search = TextEdit::new("newsletter");
    let rt = runtime_with(rt.state, DESKTOP);
    assert_eq!(rt.state.crew_ui.feeds.activity.search.text, "newsletter");
    assert!(!says(&rt, "Mia finished \u{201c}Answer the inbox\u{201d}"));
}

#[test]
fn an_empty_crew_has_one_next_step_and_a_look_at_the_workspace() {
    let mut rt = runtime_with(scene(crew::code_home_empty_scene), DESKTOP);
    assert!(says(&rt, "Hire someone") && says(&rt, "Have a look at the Crew workspace"));
    assert!(!says(&rt, "ROLE.md") && !says(&rt, "Continue"));
    tap_settled(&mut rt, "code-crew-continue");
    assert!(present(&rt, "crew-hire-dialog"));
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
}

#[test]
fn the_palette_finds_the_crew_and_opens_it_in_the_workspace_on_screen() {
    let find = |s: State, query: &str| {
        let mut s = s;
        s.open_palette(false);
        s.palette.query = TextEdit::new(query);
        runtime_with(s, DESKTOP)
    };
    let mut rt = find(scene(crew::code_home_scene), "leo");
    rt.state.palette_key(None);
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert!(!rt.state.overlays.is_open(crate::palette::KEY));
    let coming = rt.state.crew_ui.code_open.as_ref();
    assert_eq!(coming.map(|(id, _)| id.as_str()), Some("leo"));

    let mut rt = find(scene(crew::code_home_scene), "shop");
    assert!(present(&rt, "cmd-crew-group:old-shop"), "archived ones too");
    tap(&mut rt, "cmd-crew-group:shop-team");
    assert_eq!(
        rt.state.code_crew_in_front(),
        Some(Shown::Group("shop-team"))
    );

    let mut s = scene(crew::code_home_scene);
    s.switch_workspace(WorkspaceMode::Crew);
    let mut rt = find(s, "shop team");
    rt.state.palette_key(None);
    assert_eq!(
        rt.state.crew.crew_page,
        CrewPage::Group {
            id: "shop-team".into()
        }
    );

    // A page Code does not have says where it is, and leads back.
    let mut rt = find(scene(crew::code_home_scene), "schedule");
    assert!(says(&rt, "Schedule in Crew"));
    tap(&mut rt, "cmd-crew-schedule");
    assert!(rt.state.in_crew() && rt.state.page_from_code().is_some());
}

/// Whether Crew's card and the chat's own prompt ask for Mia's request.
fn askers(rt: &Runtime<State>) -> (bool, bool) {
    (
        present(rt, "crew-approval-perm-mia"),
        present(rt, "permission-perm-mia"),
    )
}

#[test]
fn a_teammates_request_is_one_card_in_code_and_in_crew() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::code_approval_scene), size);
        assert_eq!(askers(&rt), (true, false), "in Code at {size:?}");
        assert!(present(&rt, "crew-approval-send-perm-mia"));
        let [_, _, _, tall] = info(&rt, "crew-approval-perm-mia").rect;
        assert!(tall > 0.0, "it has its room over the message box");
        assert!(!says(&rt, "Approval needed"));

        let mut s = rt.state;
        s.switch_workspace(WorkspaceMode::Crew);
        s.open_crew_page(CrewPage::Member { id: "mia".into() });
        let rt = runtime_with(s, size);
        assert_eq!(askers(&rt), (true, false), "in Crew at {size:?}");

        // By its own address too.
        let mut s = rt.state;
        s.open_crew_page(CrewPage::Chat {
            session_id: "crew-mia".into(),
        });
        let rt = runtime_with(s, size);
        assert_eq!(
            askers(&rt),
            (true, false),
            "in a chat of its own at {size:?}"
        );
    }
}

#[test]
fn a_request_crews_card_cannot_answer_keeps_the_chats_own_prompt() {
    // An older host has no ledger.
    let mut s = scene(crew::code_approval_scene);
    s.crew_ui.approvals.requests.clear();
    assert_eq!(askers(&runtime_with(s, DESKTOP)), (false, true));

    // None of its answers is a yes or a no that the card has a button for.
    let mut s = scene(crew::code_approval_scene);
    s.crew_ui.approvals.requests[0].options.clear();
    assert_eq!(askers(&runtime_with(s, DESKTOP)), (false, true));

    // The same request in a chat that is no teammate's.
    let mut s = scene(crew::code_approval_scene);
    s.crew.members.clear();
    s.crew.member_chat = model::crew::MemberChat::Idle;
    assert_eq!(askers(&runtime_with(s, DESKTOP)), (false, true));
}
