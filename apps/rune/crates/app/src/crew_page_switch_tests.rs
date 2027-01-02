//! Every switch of a page in Crew, and between Crew and Code, shows the new page whole in the
//! first frame: nothing fades, slides or lingers. The same rule the workspace tabs keep
//! (`ui/src/workspace/tab_switch_tests.rs`).

use client::ws::Output;
use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use model::crew_activity::Filter;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsWatchName;

use crate::crew::about_state::AboutTab;
use crate::crew::apps::Tab;
use crate::crew::code_hire::Start;
use crate::crew::first_run::Step;
use crate::tests::{connected, present, runtime_with, showing_alpha};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// Today with five members and a group. Mia's home chat was read here before.
fn on_today(s: &mut State) {
    crew::simple_scene(s);
    crew::group_chat_scene(s);
    s.crew.member_chat = MemberChat::Idle;
    s.open_crew_page(CrewPage::Today);
}

/// Every element keyed `key`, exiting ones included.
fn all(rt: &Runtime<State>, key: &str) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).collect()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Two sums for one place can differ in their last bits.
fn is_same(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05)
}

/// Where it will stay.
fn at_rest(e: &rune::ElementInfo) -> bool {
    is_same(e.rect, e.target)
}

/// `act` swaps the page holding `gone` for the one holding `shown`, in one frame.
fn lands(rt: &mut Runtime<State>, act: impl FnOnce(&mut State), shown: &str, gone: &str) {
    // Whatever the page before still animates is not this switch.
    rt.settle_all();
    rt.frame(0.016);
    assert!(present(rt, gone), "{gone} shows before the switch");
    assert!(!present(rt, shown), "{shown} is the new page");
    rt.update(|s, _| act(s));
    // The frames a 0.3 s fade would span. A talk that is higher than its place stands at its end from
    // the first of them.
    let mut first = None;
    for frame in 0..20 {
        rt.frame(0.016);
        let page = all(rt, shown);
        assert_eq!(page.len(), 1, "frame {frame}: {shown} is mounted once");
        assert_eq!(page[0].opacity, 1.0, "frame {frame}: {shown} shows whole, no fade in");
        let stands = *first.get_or_insert(page[0].rect);
        assert!(is_same(page[0].rect, stands), "frame {frame}: {shown} does not slide in, {stands:?} to {:?}", page[0].rect);
        assert!(all(rt, gone).is_empty(), "frame {frame}: {gone} left at once, no fade out");
        let leaving: Vec<_> = rt.elements().into_iter().filter(|e| e.exiting).map(|e| e.path).collect();
        assert!(leaving.is_empty(), "frame {frame}: after {gone}, on {shown}, still leaving: {leaving:?}");
    }
}

/// `check` on both sizes, with and without Reduce Motion.
fn everywhere(start: fn(&mut State), check: impl Fn(&mut Runtime<State>)) {
    for size in [DESKTOP, PHONE] {
        for still in [false, true] {
            let mut s = State::default();
            start(&mut s);
            let mut rt = runtime_with(s, size);
            rt.set_system_reduced_motion(still);
            check(&mut rt);
        }
    }
}

/// From Today to a page and back.
fn there_and_back(open: fn(&mut State), page: &str) {
    everywhere(on_today, |rt| {
        lands(rt, open, page, "crew-today");
        lands(rt, |s| s.open_crew_page(CrewPage::Today), "crew-today", page);
    });
}

#[test]
fn a_member_opens_in_one_frame() {
    there_and_back(|s| s.open_crew_member("mia"), "crew-member-chat");
}

#[test]
fn a_phones_page_of_what_was_done_alone_opens_in_one_frame() {
    for still in [false, true] {
        let mut s = State::default();
        crew::done_alone_scene(&mut s);
        let mut rt = runtime_with(s, PHONE);
        rt.set_system_reduced_motion(still);
        lands(&mut rt, |s| s.show_done_page(true), "crew-done-page", "crew-today");
        lands(&mut rt, |s| s.show_done_page(false), "crew-today", "crew-done-page");
    }
}

#[test]
fn all_that_was_done_alone_opens_in_one_frame() {
    everywhere(crew::done_alone_scene, |rt| {
        lands(rt, State::open_done_in_activity, "crew-activity", "crew-today");
    });
}

/// A tap never lands on a row that is still on its way.
#[test]
fn another_filter_shows_its_rows_in_one_frame() {
    everywhere(crew::activity_hand_offs_scene, |rt| {
        for filter in [Filter::Failed, Filter::All, Filter::NeedsYou, Filter::All] {
            rt.settle_all();
            rt.frame(0.016);
            rt.update(|s, _| s.crew_ui.feeds.filter = filter);
            rt.frame(0.016);
            let listed = |key: &str| key.starts_with("crew-activity-") && !key.starts_with("crew-activity-filter");
            let rows: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(listed)).collect();
            assert!(rows.len() > 1, "{filter:?} lists something or says why not");
            for row in rows {
                let what = format!("{filter:?}: {}", row.path);
                assert!(!row.exiting && row.opacity == 1.0 && at_rest(&row), "{what}");
            }
        }
    });
}

#[test]
fn a_group_opens_in_one_frame() {
    there_and_back(|s| s.open_crew_page(CrewPage::Group { id: "shop-team".into() }), "crew-group-page");
}

#[test]
fn a_routines_chat_from_today_opens_in_one_frame() {
    there_and_back(|s| s.open_crew_chat("run-sweep"), "crew-chat");
}

#[test]
fn one_member_gives_way_to_another_in_one_frame() {
    everywhere(
        |s| {
            on_today(s);
            let hello = json!({"id": "leo-1", "role": "agent", "blocks": [{"type": "text", "text": "Your inbox is clear."}], "streaming": false, "timestamp": 1.0});
            let hello = serde_json::from_value(hello).expect("a message");
            s.session.chat.acp.messages.insert("crew-leo".into(), vec![hello]);
            s.session.chat.loaded.insert("crew-leo".into());
            s.open_crew_member("mia");
        },
        |rt| {
            lands(rt, |s| s.open_crew_member("leo"), "chat-transcript-crew-leo", "chat-transcript-crew-mia");
            lands(rt, |s| s.open_crew_member("mia"), "chat-transcript-crew-mia", "chat-transcript-crew-leo");
        },
    );
}

#[test]
fn one_group_gives_way_to_another_in_one_frame() {
    let open = |id: &'static str| move |s: &mut State| s.open_crew_page(CrewPage::Group { id: id.into() });
    everywhere(
        |s| {
            crew::group_chat_scene(s);
            let ask = json!({"kind": "message", "id": "close", "seq": 1, "rev": 1, "groupId": "month-end", "at": 1_797_674_520_000_i64, "text": "Close the books for November.", "mentions": []});
            s.crew_room_watched("group:month-end", &json!({"groupId": "month-end", "entries": [ask], "hasMore": false}), false);
        },
        |rt| {
            lands(rt, open("month-end"), "crew-group-message-close", "crew-group-message-m1");
            lands(rt, open("shop-team"), "crew-group-message-m1", "crew-group-message-close");
        },
    );
}

#[test]
fn the_routines_open_in_one_frame() {
    there_and_back(|s| s.open_crew_page(CrewPage::Schedule), "crew-schedule");
}

#[test]
fn the_activity_opens_in_one_frame() {
    there_and_back(|s| s.open_crew_page(CrewPage::Activity), "crew-activity");
}

#[test]
fn the_settings_open_in_one_frame() {
    there_and_back(|s| s.open_crew_approvals(), "crew-approvals-page");
}

#[test]
fn the_apps_open_in_one_frame() {
    there_and_back(|s| s.open_crew_apps(None), "crew-apps-page");
    there_and_back(State::open_crew_projects, "crew-projects-page");
    everywhere(on_today, |rt| {
        lands(rt, |s| s.open_crew_approvals(), "crew-approvals-page", "crew-today");
        lands(rt, |s| s.open_crew_apps(None), "crew-apps-page", "crew-approvals-page");
        lands(rt, |s| s.open_crew_approvals(), "crew-approvals-page", "crew-apps-page");
    });
}

/// What the host sends of Mia's settings.
fn mia_looks(s: &mut State) {
    let mia = json!({"memberId": "mia", "revision": 1, "level": "quiet", "everyMs": 1_800_000, "maxLooksPerDay": 12});
    let view = json!({"members": [mia], "ideas": []});
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "initiative".into(), delta: view });
}

#[test]
fn who_looks_around_opens_in_one_frame_and_so_does_the_hosts_answer() {
    there_and_back(State::open_crew_initiative, "crew-initiative-page");
    everywhere(on_today, |rt| {
        lands(rt, |s| s.open_crew_approvals(), "crew-approvals-page", "crew-today");
        lands(rt, State::open_crew_initiative, "crew-initiative-loading", "crew-approvals-page");
        lands(rt, mia_looks, "crew-initiative-members", "crew-initiative-loading");
        lands(rt, |s| s.open_crew_approvals(), "crew-approvals-page", "crew-initiative-page");
        lands(rt, State::open_crew_initiative, "crew-initiative-members", "crew-approvals-page");
    });
    everywhere(on_today, |rt| {
        lands(rt, |s| s.open_member_initiative("mia"), "crew-initiative-loading", "crew-today");
        lands(rt, mia_looks, "crew-initiative-levels", "crew-initiative-loading");
    });
}

#[test]
fn the_hire_page_opens_in_one_frame() {
    everywhere(on_today, |rt| {
        lands(rt, |s| s.edit_crew_member(None), "crew-hire-dialog", "crew-today");
        lands(rt, |s| s.crew_ui.editor = None, "crew-today", "crew-hire-dialog");
    });
    // A phone's hire is two steps.
    let mut s = showing_alpha();
    on_today(&mut s);
    let mut rt = runtime_with(s, PHONE);
    rt.update(|s, _| s.edit_crew_member(None));
    rt.settle_all();
    rt.frame(0.016);
    lands(&mut rt, |s| s.crew_job("Writer"), "crew-hire-name", "crew-job-Writer");
}

#[test]
fn about_and_its_tabs_open_in_one_frame() {
    everywhere(on_today, |rt| {
        lands(rt, |s| s.open_crew_member("mia"), "crew-member-chat", "crew-today");
        lands(rt, |s| s.open_crew_about("mia"), "crew-about-page", "crew-member-head");
        lands(rt, |s| s.select_about_tab(AboutTab::Brain), "crew-brain-agent", "crew-about-let-go");
        lands(rt, |s| s.select_about_tab(AboutTab::Initiative), "crew-initiative", "crew-brain-agent");
        lands(rt, |s| s.select_about_tab(AboutTab::Job), "crew-about-let-go", "crew-initiative");
        lands(rt, State::close_crew_about, "crew-member-head", "crew-about-page");
    });
}

#[test]
fn a_member_read_before_shows_the_conversation_while_the_host_opens_it() {
    let words = "it shipped yesterday";
    for size in [DESKTOP, PHONE] {
        let mut s = connected();
        on_today(&mut s);
        let mut rt = runtime_with(s, size);
        lands(&mut rt, |s| s.open_crew_member("mia"), "crew-member-chat", "crew-today");
        assert!(matches!(rt.state.crew.member_chat, MemberChat::Opening { .. }));
        assert!(!present(&rt, "crew-member-opening"));
        assert!(says(&rt, words), "the conversation is there before the host answers");
        let call = rt.state.session.sync.last_call();
        let opened = Output::Reply { call, result: Ok(Some(json!({"memberId": "mia", "chatId": "crew-mia"}))) };
        rt.update(|s, _| s.apply(opened));
        rt.frame(0.016);
        assert!(matches!(rt.state.crew.member_chat, MemberChat::Open { .. }));
        assert!(says(&rt, words) && rt.elements().iter().all(|e| !e.exiting), "the answer changes nothing on screen");
    }
}

#[test]
fn a_member_never_read_swaps_the_waiting_line_for_the_conversation_in_one_frame() {
    everywhere(
        |s| {
            on_today(s);
            s.session.chat.loaded.clear();
        },
        |rt| {
            lands(rt, |s| s.open_crew_member("mia"), "crew-member-opening", "crew-today");
            let opened = |s: &mut State| {
                s.crew.member_chat = MemberChat::Open { member_id: "mia".into(), chat_id: "crew-mia".into() };
            };
            rt.update(|s, _| opened(s));
            rt.frame(0.016);
            let line = all(rt, "crew-member-opening");
            assert!(line.len() == 1 && line[0].opacity == 1.0, "it stays until the words are here");
            let read = |s: &mut State| {
                s.session.chat.loaded.insert("crew-mia".into());
            };
            lands(rt, read, "chat-transcript-crew-mia", "crew-member-opening");
        },
    );
}

#[test]
fn a_chat_nobody_wrote_in_waits_for_the_host_which_can_replace_it() {
    let mut s = State::default();
    on_today(&mut s);
    s.session.chat.acp.messages.remove("crew-mia");
    s.session.chat.acp.tool_calls.remove("crew-mia");
    let mut rt = runtime_with(s, DESKTOP);
    lands(&mut rt, |s| s.open_crew_member("mia"), "crew-member-opening", "crew-today");
    rt.update(|s, _| s.crew.member_chat = MemberChat::Open { member_id: "mia".into(), chat_id: "crew-mia".into() });
    rt.frame(0.016);
    assert!(!present(&rt, "crew-member-opening"), "the host kept it");
    assert!(rt.state.crew_member_for_chat("crew-mia").is_some());
}

#[test]
fn a_chat_that_does_not_open_says_so_in_one_frame() {
    everywhere(
        |s| {
            on_today(s);
            s.session.chat.loaded.clear();
        },
        |rt| {
            lands(rt, |s| s.open_crew_member("mia"), "crew-member-opening", "crew-today");
            let failed = |s: &mut State| {
                s.crew.member_chat = MemberChat::Error { member_id: "mia".into(), message: "the agent did not start".into() };
            };
            lands(rt, failed, "crew-member-retry", "crew-member-opening");
            lands(rt, |s| s.open_crew_member("mia"), "crew-member-opening", "crew-member-retry");
        },
    );
}

#[test]
fn simple_and_detailed_swap_in_one_frame() {
    everywhere(crew::simple_scene, |rt| {
        lands(rt, |s| s.crew.detailed = true, "crew-step-crew-mia-search", "crew-steps-crew-mia-search");
        lands(rt, |s| s.crew.detailed = false, "crew-steps-crew-mia-search", "crew-step-crew-mia-search");
    });
}

#[test]
fn about_a_group_opens_in_one_frame() {
    everywhere(crew::group_chat_scene, |rt| {
        lands(rt, |s| s.open_group_about("shop-team"), "crew-group-about-page", "crew-group-head");
        lands(rt, State::close_group_about, "crew-group-head", "crew-group-about-page");
    });
}

#[test]
fn the_installed_and_all_apps_swap_in_one_frame() {
    everywhere(crew::apps_scene, |rt| {
        lands(rt, |s| s.crew_apps.tab = Tab::All, "crew-apps-results-", "crew-apps-grid");
        lands(rt, |s| s.crew_apps.tab = Tab::Installed, "crew-apps-grid", "crew-apps-results-");
    });
}

#[test]
fn crew_and_code_swap_in_one_frame() {
    for size in [DESKTOP, PHONE] {
        for still in [false, true] {
            let mut s = showing_alpha();
            on_today(&mut s);
            let mut rt = runtime_with(s, size);
            rt.set_system_reduced_motion(still);
            let code = if size == PHONE { "phone-header" } else { "shell-main" };
            lands(&mut rt, |s| s.switch_workspace(WorkspaceMode::Code), code, "crew-today");
            lands(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew), "crew-today", code);
        }
    }
}

#[test]
fn codes_crew_page_and_its_hire_form_open_in_one_frame() {
    for size in [DESKTOP, PHONE] {
        let mut s = showing_alpha();
        // The project's panes are read, so the pages have tabs to open in.
        for call in [8, 9] {
            s.apply(crate::tests::read_reply(call, serde_json::Value::Null));
        }
        on_today(&mut s);
        let mut rt = runtime_with(s, size);
        // Straight from Crew: the page is laid out for the room it has, not for a guess.
        let open = |s: &mut State| {
            s.switch_workspace(WorkspaceMode::Code);
            s.open_crew_home();
        };
        rt.settle_all();
        rt.frame(0.016);
        rt.update(|s, _| open(s));
        rt.frame(0.016);
        let first = rt.state.crew_ui.pane_width.get();
        assert!(present(&rt, "code-crew-home-page"), "Code's Crew page is there");
        assert!(all(&rt, "crew-today").is_empty(), "Today left at once");
        rt.settle_all();
        rt.update(|_, _| {});
        rt.frame(0.016);
        assert_eq!(first, rt.state.crew_ui.pane_width.get(), "the first frame already has the page's width");
        lands(&mut rt, |s| s.open_code_hire(Start::Job), "crew-hire-dialog", "code-crew-home-page");
        lands(&mut rt, State::open_crew_home, "code-crew-home-page", "crew-hire-dialog");
    }
}

#[test]
fn the_schedules_and_the_apps_views_swap_in_one_frame() {
    everywhere(crew::schedule_scene, |rt| {
        lands(rt, |s| s.crew_ui.feeds.all_routines = true, "crew-schedule-all", "crew-schedule-week");
        lands(rt, |s| s.crew_ui.feeds.all_routines = false, "crew-schedule-week", "crew-schedule-all");
    });
}

#[test]
fn each_step_of_first_run_shows_in_one_frame() {
    everywhere(crew::welcome_scene, |rt| {
        lands(rt, |s| s.crew_step(Step::Ai), "onboarding-ai", "onboarding-start");
        lands(rt, |s| s.crew_step(Step::Meet), "onboarding-meet", "onboarding-ai");
        lands(rt, |s| s.crew_step(Step::Apps), "onboarding-apps", "onboarding-meet");
        lands(rt, State::crew_step_back, "onboarding-meet", "onboarding-apps");
        lands(rt, State::finish_crew_first_run, "crew-today", "onboarding");
    });
    // Code's way through is the steps it had before Crew.
    everywhere(crew::welcome_code_scene, |rt| {
        rt.settle_all();
        rt.frame(0.016);
        rt.update(|s, _| s.start_first_run());
        rt.frame(0.016);
        assert_eq!(rt.state.first_run.step, 1);
        assert!(all(rt, "onboarding-start").is_empty(), "the welcome screen left at once");
        assert!(rt.elements().iter().all(|e| !e.exiting));
    });
}

#[test]
fn a_phones_crew_tab_opens_in_one_frame_and_a_member_opens_from_it() {
    for still in [false, true] {
        let mut s = State::default();
        on_today(&mut s);
        let mut rt = runtime_with(s, PHONE);
        rt.set_system_reduced_motion(still);
        lands(&mut rt, State::open_phone_people, "crew-people", "crew-today");
        lands(&mut rt, |s| s.open_crew_member("mia"), "crew-member-chat", "crew-people");
    }
}

#[test]
fn a_chat_in_its_own_window_is_no_page_of_the_main_one() {
    let mut main = State::default();
    on_today(&mut main);
    let mut main = runtime_with(main, DESKTOP);
    let mut popped = State::default();
    popped.route = crate::Route::ThreadWindow("s1".into());
    let mut popped = runtime_with(popped, DESKTOP);
    main.frame(0.016);
    popped.update(|_, _| {});
    popped.frame(0.016);
    let place = || crate::crew::page_swap::place(&main.state);
    assert!(!ui::workspace::swapped("crew-place", place()), "both windows draw on one thread");
}
