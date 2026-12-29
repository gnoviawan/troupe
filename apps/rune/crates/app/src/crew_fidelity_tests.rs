//! Second Crew design pass: the review's bugs and the frames' visible states.
use client::ws::{Command, Output};
use model::acp::types::SessionStatus;
use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::tests::{present, runtime_with, showing_alpha, tap, tap_settled};
use crate::{State, crew};

fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text.clone())
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label.clone())
}

fn shows_text(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn last_upsert(s: &State) -> Value {
    s.session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                kind: WsRequestType::CrewMemberUpsert,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .expect("an upsert was sent")
}

fn refuse_last_call(s: &mut State) {
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: "CONFLICT".into(),
            message: "The crew record changed".into(),
            details: None,
        }),
    });
}

#[test]
fn clicking_a_rail_row_leaves_the_hire_page() {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-hire-dialog"));
    tap(&mut rt, "crew-member-leo");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(!present(&rt, "crew-hire-dialog"));
    assert!(present(&rt, "crew-member-chat"));
}

#[test]
fn the_hire_page_marks_no_place_in_the_rail() {
    let fill = |rt: &Runtime<State>, key: &str| {
        rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key}")).fill.a
    };
    let today = || {
        let mut s = State::default();
        crew::members_scene(&mut s);
        s.open_crew_page(CrewPage::Today);
        s
    };
    let rt = runtime_with(today(), (1440.0, 900.0));
    assert!(fill(&rt, "crew-nav-Today") > 0.0);
    assert_eq!(fill(&rt, "crew-hire-add"), 0.0);
    // Opened before the first frame: the marks fade out when it opens on screen.
    let mut s = today();
    s.edit_crew_member(None);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-hire-dialog"));
    for key in ["crew-nav-Today", "crew-nav-Schedule", "crew-nav-Activity", "crew-member-mia", "crew-settings"] {
        assert_eq!(fill(&rt, key), 0.0, "{key}");
    }
    assert!(fill(&rt, "crew-hire-add") > 0.0, "the way in stays lit");
}

#[test]
fn settings_waits_under_a_hire_that_is_saving() {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    let typed = "Write our captions. Ask me before you post.";
    s.crew_ui.editor.as_mut().expect("the form").role = rune::TextEdit::new(typed);
    s.save_crew_member(false);
    assert!(s.crew_ui.editor.as_ref().is_some_and(|e| e.saving));
    assert_eq!(last_upsert(&s)["role"], typed);
    let call = s.session.sync.last_call();
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, "crew-settings");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Settings);
    let hire_page = |rt: &Runtime<State>| {
        assert!(present(rt, "crew-hire-dialog") && present(rt, "crew-hire-add"), "the form keeps Crew's rail");
        assert!(!present(rt, "crew-settings-back"), "no Settings rail beside the form");
    };
    hire_page(&rt);

    let refusal = WsError { code: "CONFLICT".into(), message: "The crew record changed".into(), details: None };
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Err(refusal) });
        true
    });
    rt.frame(0.05);
    hire_page(&rt);
    let editor = rt.state.crew_ui.editor.as_ref().expect("the form stays");
    assert!(!editor.saving && editor.error.is_some(), "it can be sent again");
    assert_eq!((editor.name.text.as_str(), editor.title.text.as_str()), ("Sari", "Writer"));
    assert_eq!(editor.role.text, typed);

    tap_settled(&mut rt, "crew-hire-cancel");
    tap_settled(&mut rt, "confirm");
    assert!(present(&rt, "crew-settings-back"), "Settings was opened under it");
}

#[test]
fn each_what_i_did_group_opens_on_its_own() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-steps-crew-mia-search"));
    assert!(present(&rt, "crew-steps-crew-mia-draft"));
    assert!(!present(&rt, "crew-step-crew-mia-search"));
    tap(&mut rt, "crew-steps-crew-mia-search");
    assert!(present(&rt, "crew-step-crew-mia-search"));
    assert!(present(&rt, "crew-step-crew-mia-label"), "the same group");
    assert!(
        !present(&rt, "crew-step-crew-mia-draft"),
        "the other group stays folded"
    );
}

#[test]
fn detailed_shows_how_long_a_call_took_once_it_settles() {
    let mut s = State::default();
    crew::detailed_scene(&mut s);
    let started = ui::chat::subagents::now_ms() - 2_000.0;
    s.session.chat.acp.tool_calls.insert(
        "crew-mia".into(),
        vec![
            serde_json::from_value(json!({"toolCallId":"send","title":"Send the reply","status":"in_progress","timestamp":started}))
                .unwrap(),
        ],
    );
    let mut rt = runtime_with(s, (1440.0, 900.0));
    let key = "crew-step-crew-mia-send-time";
    assert_eq!(text_of(&rt, key).as_deref(), Some("Working"));
    rt.update(|s, _| {
        s.session.chat.acp.tool_calls.get_mut("crew-mia").unwrap()[0]
            .insert("status".into(), json!("completed"));
    });
    rt.frame(0.05);
    let time = text_of(&rt, key).expect("a duration");
    let seconds: f64 = time.trim_end_matches(" s").parse().unwrap();
    assert!((2.0..10.0).contains(&seconds), "{time}");
}

#[test]
fn badges_count_what_needs_you() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"crew-mia":{"needsYou":true},"code-chat":{"needsYou":true}}}))
        .unwrap();
    let rt = runtime_with(s, (1440.0, 900.0));
    assert_eq!(
        label_of(&rt, "crew-nav-Today-count").as_deref(),
        Some("1 thing needs you"),
        "the project's chat is not the crew's"
    );
    assert_eq!(
        label_of(&rt, "crew-member-mia-count").as_deref(),
        Some("1 thing needs you")
    );
    assert!(present(&rt, "crew-member-leo-paused"));
    assert!(!shows_text(&rt, "● 1"));
}

#[test]
fn a_busy_member_shows_a_spinner_and_a_quiet_one_shows_nothing() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"crew-mia":{"busy":true}}}))
        .unwrap();
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-member-mia-busy"));
    assert!(!present(&rt, "crew-nav-Today-count"));
    rt.update(|s, _| {
        s.rail.live.activity.sessions.clear();
    });
    rt.frame(0.05);
    assert!(!present(&rt, "crew-member-mia-busy"));
}

#[test]
fn a_refused_pause_toasts_its_own_words_and_leaves_the_hire_form_alone() {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    s.set_crew_paused(true);
    refuse_last_call(&mut s);
    let editor = s.crew_ui.editor.as_ref().expect("the hire form stays");
    assert_eq!(editor.error, None);
    let titles: Vec<_> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(titles, ["Could not pause the crew"]);
    s.set_crew_paused(false);
    refuse_last_call(&mut s);
    assert!(
        s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not resume the crew")
    );
}

#[test]
fn a_replying_member_shows_the_working_row() {
    let mut s = State::default();
    crew::working_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-working-crew-mia"));
    assert!(shows_text(&rt, "Mia is thinking…"));
    let mut s = State::default();
    crew::simple_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(!present(&rt, "crew-working-crew-mia"));
}

#[test]
fn the_desktop_chat_header_has_modes_and_about_but_no_back() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(!present(&rt, "crew-member-back"));
    assert!(present(&rt, "crew-mode/0") && present(&rt, "crew-mode/1"));
    assert!(present(&rt, "crew-copy-a2") && !shows_text(&rt, "Copy"), "Copy is an icon");
    tap(&mut rt, "crew-mode/1");
    assert!(rt.state.crew.detailed);
    assert!(present(&rt, "crew-copy-a2") && !shows_text(&rt, "Copy"), "in Detailed too");
    tap(&mut rt, "crew-member-about");
    assert!(present(&rt, "crew-about-page"));
}

#[test]
fn about_is_a_page_with_every_tab_live() {
    let mut s = State::default();
    crew::about_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    let tab = |rt: &Runtime<State>, name: &str| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(format!("crew-about-tab-{name}").as_str()))
            .map(|e| e.disabled)
    };
    for live in ["job", "brain", "abilities", "routines", "initiative", "memory-and-files"] {
        assert_eq!(tab(&rt, live), Some(false), "{live} is live");
    }
    assert_eq!(
        text_of(&rt, "crew-about-role").as_deref(),
        Some("Help customers. Ask before sending replies.")
    );
    tap(&mut rt, "crew-about-back");
    assert!(!present(&rt, "crew-about-page"));
    assert!(present(&rt, "crew-member-head"));
}

#[test]
fn notifications_disable_read_only_and_while_a_save_is_in_flight() {
    let mut s = State::default();
    crew::about_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    let option = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .find(|e| e.role == "radio" && e.label.as_deref() == Some("Everything") && !e.exiting)
            .map(|e| (e.disabled, e.focusable))
    };
    assert_eq!(option(&rt), Some((false, true)));

    rt.update(|s, _| s.crew.read_only = true);
    rt.frame(0.05);
    assert_eq!(option(&rt), Some((true, false)), "read-only disables Notifications");

    rt.update(|s, _| {
        s.crew.read_only = false;
        s.crew_ui.mutation_pending = true;
    });
    rt.frame(0.05);
    assert_eq!(option(&rt), Some((true, false)), "a save in flight disables Notifications");
}

#[test]
fn truncated_memory_says_the_newest_end_is_shown_and_disables_writes() {
    let mut s = State::default();
    crew::about_scene(&mut s);
    s.crew_ui.about_tab = crew::about_state::AboutTab::Memory;
    s.crew_ui.memory.member = Some("mia".into());
    s.crew_ui.memory.status = crew::about_state::MemoryStatus::Ready(model::crew::MemoryView {
        notes: vec![model::crew::MemoryNote {
            id: "note-1".into(),
            text: "The newest note".into(),
            ..Default::default()
        }],
        file: "MEMORY.md".into(),
        truncated: true,
        ..Default::default()
    });
    s.crew_ui.memory.stale = false;
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(shows_text(&rt, "The list is too long, so only the newest notes are here. Make it shorter to add or remove any."));
    let elements = rt.elements();
    for key in ["crew-memory-add", "crew-memory-remove-note-1"] {
        let element = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} is on screen"));
        assert!(element.disabled, "{key} is disabled while MEMORY.md is truncated");
    }
}

#[test]
fn a_failed_apps_read_shows_an_error_and_retry_reads_again() {
    let mut s = State::default();
    crew::about_scene(&mut s);
    s.crew_ui.about_tab = crew::about_state::AboutTab::Abilities;
    s.crew_ui.abilities_requested = true;
    s.session.chat.acp.mcp_servers_loaded = false;
    s.session.chat.acp.mcp_read_pending = false;
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-about-apps-error"));
    assert!(shows_text(&rt, "Could not load the apps"));

    tap(&mut rt, "crew-about-apps-retry");
    assert!(rt.state.session.chat.acp.mcp_read_pending, "Retry reads the registry again");
}

#[test]
fn let_go_offers_a_pause_instead() {
    let mut s = State::default();
    crew::let_go_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-let-go-list"));
    for told in [
        "Mia leaves your crew. Tasks from groups and teammates stop, also what is under way.",
        "What Mia may do without asking is forgotten.",
        "Your chat with Mia is kept.",
        "Mia's folder is archived, not deleted.",
    ] {
        assert!(shows_text(&rt, told), "{told}");
    }
    tap(&mut rt, "crew-let-go-pause");
    assert_eq!(rt.state.crew_ui.let_go, None);
    let sent = last_upsert(&rt.state);
    assert_eq!(sent["member"]["id"], json!("mia"));
    assert_eq!(sent["member"]["paused"], json!(true));
}

#[test]
fn the_pause_switch_says_that_your_own_messages_are_answered() {
    let mut s = State::default();
    crew::about_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    let said = "Turn off to pause Mia's routines and tasks from others. Mia still answers what you write.";
    assert!(shows_text(&rt, said));
}

#[test]
fn the_paused_banner_names_the_deadline_and_resumes() {
    let mut s = State::default();
    crew::paused_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-resume-now"));
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("Your crew is paused until "))),
        "the deadline is named"
    );
}

#[test]
fn the_hire_form_shows_the_job_and_no_model_without_a_choice() {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-hire-bar"));
    assert!(present(&rt, "crew-hire-job-bar"));
    assert!(present(&rt, "crew-hire-title"));
    assert!(!present(&rt, "crew-hire-model"));
    assert!(!present(&rt, "crew-hire-role-view"), "Crew has no Preview or Markdown");
    assert_eq!(label_of(&rt, "crew-runs-on").as_deref(), Some("Thinks with Assistant"));
}

/// The field that opens a menu looks as ready as the ones to type in.
#[test]
fn every_field_of_the_hire_form_has_one_edge() {
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        let mut s = State::default();
        crew::hire_scene(&mut s);
        let rt = runtime_with(s, size);
        let edge = |key: &str| {
            let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
            field.unwrap_or_else(|| panic!("no {key} at {size:?}")).border_color
        };
        assert!(edge("crew-hire-name").is_some());
        assert_eq!(edge("crew-runs-on"), edge("crew-hire-name"), "{size:?}");
    }
}

#[test]
fn a_pause_lasts_as_long_as_was_picked() {
    let mut s = State::default();
    crew::pause_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    rt.settle_all();
    rt.frame(0.016);
    let last = |rt: &Runtime<State>| {
        let times = rt.elements().into_iter().filter_map(|e| e.key.filter(|key| key.starts_with("crew-pause-for/")));
        times.max().expect("the times")
    };
    let open_end = last(&rt);
    tap(&mut rt, &open_end);
    rt.frame(0.1);
    assert!(shows_text(&rt, "Pause crew"), "the button says what it does");
    tap(&mut rt, "crew-pause-save");
    assert!(!rt.state.crew_ui.pause_all);
    let sent = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { kind: WsRequestType::CrewSetPaused, payload, .. } => Some(payload.clone()),
        _ => None,
    });
    let until = sent.expect("a pause")["pausedUntil"].as_u64().expect("a deadline");
    assert!(until > crate::ids::now_ms() as u64 + 365 * 86_400_000);
    // Nobody is told of the year 9999.
    rt.update(|s, _| s.crew.paused_until = Some(until));
    rt.frame(0.1);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Your crew is paused")));
}

#[test]
fn a_long_crew_scrolls_inside_the_code_rail_band() {
    let mut s = showing_alpha();
    crew::code_expanded_scene(&mut s);
    let members: Vec<_> = (0..12)
        .map(|n| json!({"id":format!("m{n}"),"name":format!("Member {n}"),"title":"Helper","brain":{"agentId":"assistant"}}))
        .collect();
    s.crew.apply_watch(json!({ "members": members })).unwrap();
    let rt = runtime_with(s, (1280.0, 800.0));
    let band = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("code-crew-rows"))
        .map(|e| e.rect[3])
        .expect("the member band");
    assert!(band <= 5.0 * 44.0 + 0.5, "band is {band} tall");
    assert!(present(&rt, "project-item-p-a"), "Projects keeps its rows");
}

#[test]
fn leaving_a_hire_that_is_saving_keeps_the_form_for_the_reply() {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    s.save_crew_member(false);
    let save = s.session.sync.last_call();
    s.open_crew_page(model::crew::CrewPage::Today);
    assert!(s.crew_ui.editor.is_some(), "a saving form stays");
    s.apply(Output::Reply {
        call: save,
        result: Err(WsError {
            code: "CONFLICT".into(),
            message: "The crew record changed".into(),
            details: None,
        }),
    });
    assert_eq!(
        s.crew_ui.editor.as_ref().unwrap().error.as_deref(),
        Some("Sari couldn't be hired. Try again."),
        "the code goes to the log"
    );
    s.open_crew_page(model::crew::CrewPage::Today);
    assert!(s.crew_ui.editor.is_none(), "an idle form closes");
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// Mockups 26 and 29 at 1440 px: a column of 900 px, in the middle of a pane this wide.
#[test]
fn about_sits_in_the_middle_in_the_designs_column() {
    for tab in [
        crew::about_state::AboutTab::Job,
        crew::about_state::AboutTab::Brain,
        crew::about_state::AboutTab::Routines,
    ] {
        let mut s = State::default();
        crew::routines_scene(&mut s);
        s.select_about_tab(tab);
        let rt = runtime_with(s, (1440.0, 900.0));
        let rail = rect_of(&rt, "crew-rail");
        let [x, y, w, h] = rect_of(&rt, "crew-about-head");
        let pane = rail[0] + rail[2];
        assert!((x + w / 2.0 - (pane + 1440.0) / 2.0).abs() < 1.5, "{tab:?}: starts at {x}");
        assert!((w - 900.0).abs() < 1.0, "{tab:?}: {w} wide");
        assert!((h - 56.0).abs() < 1.0, "{tab:?}: the face is 56 px, the head is {h}");
        let strip = rect_of(&rt, "crew-about-tabs-line");
        assert!((strip[1] - y - h - 18.0).abs() < 1.0, "{tab:?}: the tabs start at {}", strip[1]);
        assert!((strip[2] - 900.0).abs() < 1.0, "{tab:?}: the tabs are {} wide", strip[2]);
    }
}

/// The heading column needs 832 px beside the design's margins, whatever the window is.
#[test]
fn about_splits_its_sections_only_where_both_columns_fit() {
    let card = |size: (f32, f32)| {
        let mut s = State::default();
        crew::routines_scene(&mut s);
        let rt = runtime_with(s, size);
        let [x, y, _, _] = rect_of(&rt, "crew-routines-card");
        let strip = rect_of(&rt, "crew-about-tabs-line");
        (x - strip[0], y - strip[1] - strip[3])
    };
    let (indent, below) = card((1440.0, 900.0));
    assert!((indent - 264.0).abs() < 1.0, "beside its heading, as in Crew Settings: {indent}");
    assert!((below - 24.0).abs() < 1.0, "24 px under the tabs: {below}");
    let (indent, below) = card((1024.0, 768.0));
    assert!(indent.abs() < 1.0, "under its heading: {indent}");
    assert!(below > 24.0, "the heading is above it: {below}");
}

#[test]
fn a_members_failed_turn_only_names_the_button_it_has() {
    let say = |last: &str, status: SessionStatus| {
        let mut s = State::default();
        crew::working_scene(&mut s);
        let session = s.session.chat.acp.sessions.get_mut("crew-mia").expect("the chat");
        session.status = status;
        session.active_turn = false;
        session.open_turn_id = None;
        session.last_error = Some(Some("Error: agent crashed".into()));
        let message = json!({"id": last, "role": "user", "blocks": [{"type": "text", "text": "Go on."}], "streaming": false, "timestamp": 9.0});
        s.session.chat.acp.messages.get_mut("crew-mia").expect("the transcript").push(serde_json::from_value(message).expect("a message"));
        runtime_with(s, (1280.0, 800.0))
    };
    let told = |rt: &Runtime<State>, next: &str| shows_text(rt, &format!("Something went wrong while Mia was working. {next}"));
    let retry = "chat-error-crew-mia-retry";
    // The host's notice after a limit is not the person's to send again, so there is no button.
    let rt = say("turn:claude-limit-1", SessionStatus::Active);
    assert!(present(&rt, "chat-error-crew-mia") && !present(&rt, retry));
    assert!(told(&rt, "Write to go on."));
    let rt = say("turn:1", SessionStatus::Active);
    assert!(present(&rt, retry) && told(&rt, "Try again."));
    let rt = say("turn:claude-limit-1", SessionStatus::Error);
    assert!(present(&rt, retry) && told(&rt, "Try again."));
}
