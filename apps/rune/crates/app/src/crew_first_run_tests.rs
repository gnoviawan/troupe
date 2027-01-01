//! Crew's first run: the welcome choice, connecting an AI, meeting Master Crew, the hires going out one
//! at a time, and where it ends.

use client::http::HttpError;
use client::ws::{Command, Output};
use model::crew::{CrewPage, WorkspaceMode};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::crew::first_run::{CrewCard, Hire, Path, Step};
use crate::crew_groups_tests::as_read;
use crate::notify::Permission;
use crate::privacy::PrivacyFetch;
use crate::settings_troupe_connect::ConnectFetch;
use crate::tests::{connected, present, read_reply, runtime_with, tap};
use crate::{State, crew};

const ANSWER: &str = "Emails, customer chats, Instagram and matching payments";
const DESKTOP: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// A first run on its welcome screen: no settings record, no projects, no crew yet.
fn onboarding() -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": [], "defaultProjectId": null }),
    });
    s.first_run_tick(0.0);
    assert!(s.onboarding_shown());
    s
}

fn crew_sent(s: &mut State, ids: &[&str]) {
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: view_of(ids) });
}

fn view_of(ids: &[&str]) -> Value {
    let members: Vec<_> = ids.iter().map(|id| json!({ "id": id, "name": id, "title": "", "brain": { "agentId": "assistant" } })).collect();
    json!({ "members": members })
}

/// First run on Meet, with an agent and Master Crew's people for [`ANSWER`]: Master Crew, Leo, Mia, Raka, Bima.
fn suggested() -> State {
    let mut s = onboarding();
    crew_sent(&mut s, &[]);
    s.agents_loaded(Some(json!([{ "id": "assistant", "name": "Assistant", "command": "assistant" }])));
    s.crew_step(Step::Meet);
    s.first_run.crew.answer = TextEdit::new(ANSWER);
    s.suggest_crew();
    let names: Vec<_> = s.first_run.crew.people.iter().map(|p| p.name.text.as_str()).collect();
    assert_eq!(names, ["Master Crew", "Leo", "Mia", "Raka", "Bima"]);
    s
}

#[test]
fn suggested_and_added_people_wear_faces_nobody_has() {
    let mut s = suggested();
    s.add_candidate();
    let people = &s.first_run.crew.people;
    let (leo, by_hand) = (people[1].face, people[5].face);
    let sam = json!({
        "id": "sam", "name": "Sam", "title": "Inbox", "avatar": leo.encode(), "brain": { "agentId": "assistant" },
    });
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: json!({ "members": [sam] }) });
    s.suggest_crew();
    let mut faces: Vec<_> = s.first_run.crew.people.iter().map(|p| p.face).collect();
    assert!(faces.contains(&by_hand), "a person added by hand keeps theirs");
    faces.push(leo);
    let looks: std::collections::HashSet<_> = faces.iter().map(|f| (f.kind, f.tone)).collect();
    assert_eq!((faces.len(), looks.len()), (7, 7), "{faces:?}");
}

#[test]
fn people_on_their_way_keep_their_faces_from_others_and_from_the_crew() {
    let mut s = suggested();
    assert!(s.faces_in_use().is_empty(), "nobody is hired yet");
    let chief = s.first_run.crew.people[0].face;
    let sam = json!({
        "id": "sam", "name": "Sam", "title": "Inbox", "avatar": chief.encode(), "brain": { "agentId": "assistant" },
    });
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: json!({ "members": [sam] }) });
    s.hire_people();
    let sent = s.first_run.crew.people[0].face;
    assert_ne!((sent.kind, sent.tone), (chief.kind, chief.tone), "Sam joined with Master Crew's face meanwhile");
    assert_eq!(hires(&s)[0].1["member"]["avatar"], sent.encode());
    let taken = s.faces_in_use();
    assert_eq!(taken.len(), 6);
    assert!(s.first_run.crew.people.iter().all(|p| taken.contains(&p.face)));
}

/// The hires sent, as (call, payload).
fn hires(s: &State) -> Vec<(u64, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::CrewMemberUpsert, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn hired_ids(s: &State) -> Vec<String> {
    hires(s).iter().map(|(_, p)| p["member"]["id"].as_str().unwrap_or_default().to_owned()).collect()
}

fn answer_last(s: &mut State, result: Result<Value, (&str, &str)>) {
    let call = hires(s).last().expect("a hire is out").0;
    let result = result.map(Some).map_err(|(code, message)| WsError { code: code.into(), message: message.into(), details: None });
    s.apply(Output::Reply { call, result });
}

fn onboarded(s: &State) -> Option<&str> {
    s.settings.get("onboardingCompletedAt").as_str()
}

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    rt.frame(0.05);
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| as_read(text) == words))
}

#[test]
fn the_welcome_screen_waits_for_the_hosts_crew_and_then_opens_crews_steps() {
    let mut rt = runtime_with(onboarding(), DESKTOP);
    assert!(present(&rt, "onboarding-welcome"));
    assert!(shows(&rt, "Loading…"), "the Crew card says it is loading");
    assert!(shows(&rt, "Continue with Crew"));
    tap(&mut rt, "onboarding-start");
    assert_eq!(rt.state.first_run.crew.path, Path::Code, "nothing opens before the crew is here");
    assert!(present(&rt, "onboarding-welcome"));
    edit(&mut rt, |s| crew_sent(s, &[]));
    assert!(!shows(&rt, "Loading…"));
    tap(&mut rt, "onboarding-start");
    assert_eq!(rt.state.first_run.crew.path, Path::Crew(Step::Ai));
    assert!(shows(&rt, "Connect the AI your crew thinks with"));
    tap(&mut rt, "onboarding-back");
    assert!(present(&rt, "onboarding-welcome"));
}

#[test]
fn a_host_without_crew_turns_its_card_off_and_picks_code() {
    let mut s = onboarding();
    let error = WsError { code: "unsupported".into(), message: "unknown watch `crew`".into(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: String::new(), error });
    let mut rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "Your computer has an older Troupe. Update it to use Crew.") && present(&rt, "crew-how-to-update"));
    assert!(shows(&rt, "Continue with Code"));
    tap(&mut rt, "onboarding-choose-crew");
    assert_eq!(rt.state.first_run_choice(), WorkspaceMode::Code);
    tap(&mut rt, "onboarding-start");
    assert_eq!((rt.state.first_run.crew.path, rt.state.first_run.step), (Path::Code, 1));
}

#[test]
fn a_read_only_crew_turns_its_card_off_too() {
    let mut s = onboarding();
    s.apply(Output::WatchState {
        watch: WsWatchName::Crew,
        scope: String::new(),
        state: json!({ "members": [], "readOnly": true, "readOnlyReason": "The crew file is from a newer Troupe." }),
    });
    assert_eq!(s.crew_card(), CrewCard::Off("Your computer has an older Troupe. Update it to use Crew.".into()));
    assert_eq!(s.first_run_choice(), WorkspaceMode::Code);
}

#[test]
fn code_still_runs_todays_steps() {
    let mut s = onboarding();
    crew_sent(&mut s, &[]);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "onboarding-choose-code");
    tap(&mut rt, "onboarding-start");
    assert!(shows(&rt, "Check your agents"));
    tap(&mut rt, "onboarding-later");
    assert!(present(&rt, "onboarding-privacy"));
    edit(&mut rt, |s| s.privacy_fetched(PrivacyFetch::Consent(1), Err(HttpError::Network("down".into()))));
    tap(&mut rt, "onboarding-privacy-continue");
    assert!(present(&rt, "onboarding-project"));
    tap(&mut rt, "onboarding-skip");
    assert!(!rt.state.onboarding_shown());
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
}

#[test]
fn the_welcome_screen_asks_the_host_for_nothing() {
    let mut s = onboarding();
    let sent = s.session.sync.sent.len();
    s.first_run_tick(1.0);
    crew_sent(&mut s, &[]);
    s.first_run_tick(2.0);
    assert_eq!(s.session.sync.sent.len(), sent);
}

#[test]
fn master_crew_opens_only_once_the_picked_agent_is_saved() {
    for saved in [true, false] {
        let mut s = onboarding();
        crew_sent(&mut s, &[]);
        // The host's empty list is read, so a save may go out.
        s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
        let read = s.session.sync.last_call();
        s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 1, "value": { "_version": 1, "data": [] } }))) });
        s.start_first_run();
        s.acp_catalog_fetched(Ok(json!({
            "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
            "agents": [{ "id": "codex-acp", "name": "Codex", "status": "ready",
                         "distribution": { "npx": { "package": "@zed-industries/codex-acp" } } }],
        })));
        let codex = s.account_group_mut(model::settings::accounts::Provider::Codex);
        codex.loading = false;
        codex.snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": true }] }));
        s.onboarding_crew_agent("codex-acp");
        assert_eq!(s.first_run.crew.path, Path::Crew(Step::Ai), "the save is out");
        let call = s
            .session
            .sync
            .sent
            .iter()
            .rev()
            .find_map(|c| match c {
                Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(*call),
                _ => None,
            })
            .expect("an acp/agents write");
        let result = if saved {
            Ok(Some(json!({ "revision": 2 })))
        } else {
            Err(WsError { code: "IO".into(), message: "disk full".into(), details: None })
        };
        s.apply(Output::Reply { call, result });
        if saved {
            assert_eq!(s.first_run.crew.path, Path::Crew(Step::Meet));
            assert_eq!(s.new_hire_agent().map(|a| a.id.as_str()), Some("acp-registry:codex-acp"));
        } else {
            assert_eq!(s.first_run.crew.path, Path::Crew(Step::Ai), "a hire would name an agent the host does not have");
            assert!(s.toasts.visible().iter().any(|t| t.title == "Could not save your AI"));
        }
    }
}

#[test]
fn set_up_later_lands_in_crew_with_nobody_hired() {
    let mut s = onboarding();
    crew_sent(&mut s, &[]);
    s.start_first_run();
    s.finish_crew_first_run();
    assert!(!s.onboarding_shown());
    assert!(onboarded(&s).is_some());
    assert!(hires(&s).is_empty());
    let rt = runtime_with(s, DESKTOP);
    assert!(rt.state.in_crew());
    assert!(present(&rt, "crew-zero-send"));
    assert!(present(&rt, "crew-zero-job-Writer"), "or a job to pick");
}

#[test]
fn hires_go_out_one_at_a_time_and_a_refusal_does_not_stop_the_rest() {
    let mut s = suggested();
    s.toggle_candidate(3);
    s.toggle_candidate(4);
    s.hire_people();
    assert_eq!(hired_ids(&s), ["master-crew"], "one write at a time");
    let first = hires(&s)[0].1.clone();
    assert_eq!(first["member"]["title"], "Chief of staff");
    assert_eq!(first["member"]["brain"]["agentId"], "assistant");
    let role = first["role"].as_str().unwrap();
    assert!(role.contains(ANSWER) && role.ends_with("Reply in the user's language."));
    assert_eq!(onboarded(&s), None, "nobody is hired yet");

    answer_last(&mut s, Ok(view_of(&["master-crew"])));
    assert!(onboarded(&s).is_some(), "the first hire ends onboarding for good");
    assert!(s.onboarding_shown(), "but its screen stays for the last step");
    s.set_setting("onboardingCompletedAt", json!("the first time"));
    assert_eq!(hired_ids(&s), ["master-crew", "leo"]);

    answer_last(&mut s, Err(("CONFLICT", "The crew record changed")));
    assert_eq!(s.first_run.crew.people[1].hire, Hire::Failed("Someone else changed your crew. Look again.".into()));
    assert_eq!(hired_ids(&s), ["master-crew", "leo", "mia"]);

    answer_last(&mut s, Ok(view_of(&["master-crew", "mia"])));
    assert!(!s.first_run.crew.running);
    assert_eq!(s.first_run.crew.path, Path::Crew(Step::Meet), "the refusal stays on screen");
    assert_eq!(s.crew.mode, WorkspaceMode::Code, "no member opened");

    s.hire_again(1);
    answer_last(&mut s, Ok(view_of(&["master-crew", "mia", "leo"])));
    assert_eq!(s.first_run.crew.path, Path::Crew(Step::Apps));
    assert_eq!(onboarded(&s), Some("the first time"), "written once");
}

#[test]
fn a_hire_waits_for_another_crew_write() {
    let mut s = suggested();
    s.crew_ui.mutation_pending = true;
    s.hire_people();
    assert!(hires(&s).is_empty());
    assert_eq!(s.first_run.crew.people[0].hire, Hire::Waiting);
    s.crew_ui.mutation_pending = false;
    let (changed, _) = s.first_run_tick(1.0);
    assert!(changed, "the poll that sends the next hire draws the page again");
    assert_eq!(hired_ids(&s), ["master-crew"]);
}

#[test]
fn an_id_the_host_suggests_is_tried_once() {
    let mut s = suggested();
    s.hire_people();
    answer_last(&mut s, Err(("VALIDATION_ERROR", "master-crew was let go; hire as master-crew-2")));
    assert_eq!(hired_ids(&s), ["master-crew", "master-crew-2"]);
    answer_last(&mut s, Err(("VALIDATION_ERROR", "master-crew-2 was let go; hire as master-crew-3")));
    assert_eq!(s.first_run.crew.people[0].hire, Hire::Failed("Master Crew could not join. Try again.".into()));
    assert_eq!(hired_ids(&s), ["master-crew", "master-crew-2", "leo"]);
}

fn relink(s: &mut State, members: &[&str]) {
    s.begin();
    s.first_run_tick(1.0);
    let before = hires(s).len();
    s.apply(Output::Status(client::link::Status::Live));
    s.first_run_tick(2.0);
    assert_eq!(hires(s).len(), before, "nothing is sent before the fresh crew says who is there");
    crew_sent(s, members);
    s.first_run_tick(3.0);
}

#[test]
fn a_dropped_link_never_hires_the_same_person_twice() {
    // The hire landed before the link closed: it is skipped.
    let mut s = suggested();
    s.hire_people();
    answer_last(&mut s, Err((crate::sync::CLOSED, "socket closed")));
    assert_eq!(hired_ids(&s), ["master-crew"]);
    relink(&mut s, &["master-crew"]);
    assert_eq!(s.first_run.crew.people[0].hire, Hire::Hired);
    assert!(onboarded(&s).is_some());
    assert_eq!(hired_ids(&s), ["master-crew", "leo"]);

    // It did not land: it goes out again under the same id.
    let mut s = suggested();
    s.hire_people();
    answer_last(&mut s, Err((crate::sync::CLOSED, "socket closed")));
    relink(&mut s, &[]);
    assert_eq!(hired_ids(&s), ["master-crew", "master-crew"]);
}

#[test]
fn a_replaced_link_does_not_leave_a_hire_waiting_for_its_answer() {
    for landed in [true, false] {
        let mut s = suggested();
        s.hire_people();
        // The old link takes the answer with it: no reply comes, not even `closed`.
        relink(&mut s, if landed { &["master-crew"] } else { &[] });
        assert_eq!(hired_ids(&s), ["master-crew", if landed { "leo" } else { "master-crew" }]);
        answer_last(&mut s, Ok(view_of(&["master-crew"])));
        assert_eq!(s.first_run.crew.people[0].hire, Hire::Hired);
    }
}

#[test]
fn a_link_that_comes_back_by_itself_reads_the_crew_before_the_line_goes_on() {
    let mut s = suggested();
    s.hire_people();
    answer_last(&mut s, Err((crate::sync::CLOSED, "socket closed")));
    s.first_run_tick(1.0);
    assert_eq!(hired_ids(&s), ["master-crew"], "the crew here is older than the lost answer");
    let mut rt = runtime_with(s, DESKTOP);
    let waiting = "Waiting for the connection. Hiring goes on by itself once it is back.";
    assert!(shows(&rt, waiting));
    edit(&mut rt, |s| {
        crew_sent(s, &["master-crew"]);
        s.first_run_tick(2.0);
    });
    assert_eq!(hired_ids(&rt.state), ["master-crew", "leo"]);
    assert!(!shows(&rt, waiting));
}

#[test]
fn a_reconnect_on_meet_keeps_the_answer_and_the_switches() {
    let mut s = suggested();
    s.toggle_candidate(2);
    s.add_candidate();
    s.first_run.crew.people[5].name = TextEdit::new("Sinta");
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    crew_sent(&mut s, &[]);
    s.first_run_tick(1.0);
    let run = &s.first_run.crew;
    assert_eq!(run.path, Path::Crew(Step::Meet));
    assert_eq!(run.answer.text, ANSWER);
    assert_eq!(run.asked.as_ref().map(|a| a.answer.as_str()), Some(ANSWER));
    let on: Vec<_> = run.people.iter().map(|p| p.on).collect();
    assert_eq!(on, [true, true, false, true, true, true]);
    assert_eq!(run.people[5].name.text, "Sinta");
}

#[test]
fn another_computer_gets_none_of_the_hires() {
    let mut s = suggested();
    s.hire_people();
    let sent = hires(&s).len();
    s.host_switcher.active_host_id = "another".into();
    s.crew_ui.mutation_pending = false;
    s.first_run_tick(1.0);
    assert_eq!(hires(&s).len(), sent);
    assert!(s.first_run.crew.people.is_empty());
}

#[test]
fn leaving_with_people_in_line_says_so_and_keeps_the_answer() {
    let mut s = suggested();
    let answer = s.first_run.crew.answer.text.clone();
    assert!(!answer.is_empty());
    s.leave_crew();
    assert!(s.first_run.crew.people.is_empty());
    assert_eq!(s.first_run.crew.answer.text, answer, "the same words can ask for people there");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Some crew changes may not be saved"));
}

#[test]
fn a_computer_that_tells_its_id_keeps_its_people() {
    let mut s = suggested();
    let was = s.host_switcher.active_host_id.clone();
    s.host_switcher.active_host_id = "host-1".into();
    s.crew_host_named(&was, "host-1");
    s.first_run_tick(1.0);
    assert_eq!(s.first_run.crew.people.len(), 5);
}

#[test]
fn the_apps_step_reads_the_policy_the_phone_row_needs() {
    let mut s = suggested();
    s.first_run.remote_policy = None;
    s.crew_step(Step::Apps);
    let (tag, request) = s.troupe_connect.sent.last().expect("a policy read").clone();
    assert_eq!((&tag, request.path.as_str()), (&ConnectFetch::NoticePolicy, "/health"));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-alerts-phone"));
    // The reply as the host sends it: bare JSON, with no `{success, data}` around it.
    assert!(crate::host::bare_health(&request), "read as a bare body");
    let reply = crate::host::decode_bare_health(br#"{"status":"ok","remotePolicy":"unrestricted"}"#);
    edit(&mut rt, |s| s.troupe_connect_fetched(tag, reply));
    assert!(present(&rt, "crew-alerts-phone"));
}

#[test]
fn someone_added_by_hand_needs_a_name() {
    let mut s = suggested();
    s.add_candidate();
    assert!(!s.can_hire_people());
    s.hire_people();
    assert!(hires(&s).is_empty());
    let last = s.first_run.crew.people.last_mut().unwrap();
    last.name = TextEdit::new("Leo");
    last.job = TextEdit::new("Packing");
    for at in 0..5 {
        s.toggle_candidate(at);
    }
    s.hire_people();
    let sent = hires(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["member"]["title"], "Packing");
    assert!(sent[0].1["role"].as_str().unwrap().starts_with("Your job is Packing."));
}

#[test]
fn an_answer_that_names_no_job_says_it_is_a_common_start() {
    let mut s = suggested();
    s.change_crew_answer();
    s.first_run.crew.answer = TextEdit::new("We are a family business.");
    s.suggest_crew();
    let rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "Here's a common start. Turn off anyone you don't need."));
    assert!(shows(&rt, "Hire 4"));
}

#[test]
fn open_crew_ends_first_run_on_crews_today() {
    let mut s = suggested();
    s.crew_step(Step::Apps);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "Give your crew their apps"));
    tap(&mut rt, "crew-apps-open");
    assert!(!rt.state.onboarding_shown());
    assert!(rt.state.in_crew());
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    assert!(onboarded(&rt.state).is_some());
}

#[test]
fn the_empty_today_suggests_people_and_comes_back_once_they_are_hired() {
    let mut s = State::default();
    crew::zero_scene(&mut s);
    s.session.composer.agents.push(crate::composer::AgentConfig {
        id: "assistant".into(),
        name: "Assistant".into(),
        raw: json!({ "id": "assistant", "name": "Assistant" }),
    });
    s.first_run.crew.answer = TextEdit::new("Emails");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-zero-send");
    assert!(present(&rt, "crew-meet"));
    assert!(!present(&rt, "crew-today-zero"));
    assert!(hires(&rt.state).is_empty(), "nothing is hired until the user says so");
    tap(&mut rt, "onboarding-back");
    assert!(present(&rt, "crew-today-zero"));
    assert_eq!(rt.state.first_run.crew.answer.text, "Emails", "the words are still in the field");
    tap(&mut rt, "crew-zero-send");
    tap(&mut rt, "crew-meet-hire");
    edit(&mut rt, |s| answer_last(s, Ok(view_of(&["master-crew"]))));
    edit(&mut rt, |s| answer_last(s, Ok(view_of(&["master-crew", "leo"]))));
    assert!(!rt.state.first_run.crew.in_crew);
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    assert!(!present(&rt, "crew-meet"));
    assert_eq!(onboarded(&rt.state), None, "onboarding was not open, so it records nothing");
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 15] = [
        (crew::welcome_scene, "onboarding-choose-crew"),
        (crew::welcome_code_scene, "onboarding-choose-code"),
        (crew::welcome_off_scene, "onboarding-start"),
        (crew::ai_ready_scene, "onboarding-continue"),
        (crew::ai_failed_scene, "onboarding-agent-action-codex-acp"),
        (crew::ai_installing_scene, "agent-codex-acp"),
        (crew::ai_other_scene, "agent-cursor"),
        (crew::unavailable_scene, "crew-how-to-update"),
        (crew::refused_scene, "crew-meet-retry-1"),
        (crew::meet_scene, "crew-meet-suggest"),
        (crew::suggested_scene, "crew-meet-hire"),
        (crew::hiring_scene, "crew-meet-retry-2"),
        (crew::apps_step_scene, "crew-apps-who-mail"),
        (crew::first_apps_empty_scene, "crew-apps-add"),
        (crew::zero_scene, "crew-zero-send"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}

#[test]
fn a_failed_install_stays_on_its_row_with_a_way_to_try_again() {
    let mut s = State::default();
    crew::ai_failed_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    for words in ["ChatGPT couldn't be set up. Try again.", "Try again", "Connect one to continue"] {
        assert!(shows(&rt, words), "missing {words:?}");
    }
    let why = "The download stopped before it finished";
    assert!(!shows(&rt, why), "the computer's own words wait behind Details");
    tap(&mut rt, "onboarding-agent-why-codex-acp");
    assert!(shows(&rt, why));
}

#[test]
fn the_apps_step_names_who_uses_each_app_and_what_this_device_can_do() {
    let mut s = State::default();
    crew::apps_step_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    for words in ["For Leo, Mia", "For Mia", "No one yet", "Allow notifications", "Approve from my phone"] {
        assert!(shows(&rt, words), "missing {words:?}");
    }
    let mut s = State::default();
    crew::apps_step_scene(&mut s);
    s.push.env.is_web = false;
    s.first_run.remote_policy = None;
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-alerts-notify"), "nothing to allow before the system answers");
    assert!(!present(&rt, "crew-alerts-phone"));
    assert!(present(&rt, "crew-alerts-awake"));
}

/// Whether each permission read the shell was sent asks the user.
fn asks(s: &State) -> Vec<bool> {
    s.notify.permission_reads.iter().map(|read| read.ask).collect()
}

#[test]
fn the_desktop_app_asks_the_system_for_notifications_and_shows_its_answer() {
    let native = |permission| {
        let mut s = State::default();
        crew::apps_step_scene(&mut s);
        s.push.env.is_web = false;
        s.notify.permission = Some(permission);
        s
    };
    let mut rt = runtime_with(native(Permission::NotAsked), DESKTOP);
    assert!(shows(&rt, "Tell me when someone needs me") && shows(&rt, "Your computer asks once for permission"));
    tap(&mut rt, "crew-alerts-allow");
    assert_eq!(asks(&rt.state), [true], "the system asks");
    edit(&mut rt, |s| s.notification_permission(s.notify.permission_reads[0], Permission::Allowed));
    assert!(present(&rt, "crew-alerts-notify") && !present(&rt, "crew-alerts-allow"));

    let rt = runtime_with(native(Permission::Denied), DESKTOP);
    assert!(shows(&rt, "Allow Troupe in your computer's notification settings"));
    assert!(!present(&rt, "crew-alerts-allow"), "the system does not ask twice");
    let rt = runtime_with(native(Permission::Unavailable), DESKTOP);
    assert!(!present(&rt, "crew-alerts-notify"));

    let mut s = native(Permission::Allowed);
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(false));
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-alerts-allow");
    assert_eq!(rt.state.settings.get("notifyOnAgentChatNeedsYou"), &Value::Bool(true));
    assert!(rt.state.notify.permission_reads.is_empty(), "already allowed: nothing to ask");
}

#[test]
fn the_apps_step_reads_the_permission_without_asking() {
    let mut s = suggested();
    s.crew_step(Step::Apps);
    assert_eq!(asks(&s), [false]);
    s.window_focused(false);
    s.window_focused(true);
    assert_eq!(asks(&s), [false, false], "back from the system's settings");
    s.crew_step(Step::Meet);
    s.window_focused(true);
    assert_eq!(s.notify.permission_reads.len(), 2, "no other step shows it");
}

#[test]
fn a_slow_permission_read_does_not_replace_a_newer_answer() {
    let mut s = suggested();
    s.crew_step(Step::Apps);
    s.window_focused(true);
    // The window comes back while the prompt is open.
    s.read_notification_permission(true);
    s.window_focused(true);
    s.window_focused(true);
    let reads = s.notify.permission_reads.clone();
    let [first, second, prompt, during, later] = reads[..] else { panic!("five reads: {reads:?}") };
    s.notification_permission(second, Permission::NotAsked);
    s.notification_permission(first, Permission::Allowed);
    assert_eq!(s.notify.permission, Some(Permission::NotAsked));

    s.notification_permission(during, Permission::Unavailable);
    s.notification_permission(prompt, Permission::Allowed);
    s.notification_permission(later, Permission::NotAsked);
    assert_eq!(s.notify.permission, Some(Permission::Allowed), "the user's answer outdates every read before it");
    s.window_focused(true);
    let after = *s.notify.permission_reads.last().expect("a read");
    s.notification_permission(after, Permission::Denied);
    assert_eq!(s.notify.permission, Some(Permission::Denied), "a later read is news");
}

/// Reload and a host switch put another state on screen, and answers go to the one that shows.
#[test]
fn a_permission_read_from_the_state_before_does_not_win() {
    let mut before = suggested();
    before.crew_step(Step::Apps);
    before.window_focused(true);
    let old = *before.notify.permission_reads.last().expect("a read");

    let mut s = suggested();
    s.crew_step(Step::Apps);
    s.notification_permission(s.notify.permission_reads[0], Permission::Allowed);
    s.notification_permission(old, Permission::Denied);
    assert_eq!(s.notify.permission, Some(Permission::Allowed));
    s.window_focused(true);
    s.notification_permission(s.notify.permission_reads[1], Permission::Denied);
    assert_eq!(s.notify.permission, Some(Permission::Denied), "its own next read counts");
}

/// Crew's steps leave out onboarding's privacy step, so the one-time notice tells these people.
/// The host holds usage stats until that notice is recorded (`telemetry::policy::allowed`).
#[test]
fn crew_people_get_the_privacy_notice_once_first_run_ends() {
    let ends: [fn(&mut State); 3] = [State::finish_crew_first_run, State::finish_crew_for_apps, State::finish_crew_for_phone];
    for end in ends {
        let mut s = suggested();
        assert!(!s.privacy_notice_due(), "not over the first run");
        end(&mut s);
        assert!(s.privacy_notice_due(), "every way out of Crew's steps leads to it");
    }

    let mut s = suggested();
    s.session.host = Some(crate::host::Host::quiet());
    s.crew_step(Step::Apps);
    s.privacy_tick(1.0);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-apps-open");
    let consent = |s: &State| -> Vec<Value> {
        s.session.privacy.sent.iter().filter_map(|r| r.body.clone()).filter(|body| *body != json!({})).collect()
    };
    let untold = json!({
        "install_id": "11111111-2222-4333-8444-555555555555", "anonymous": true, "usage": "undecided", "errors": "undecided",
        "noticed_at_ms": null, "disabled_by": null, "disabled_by_var": null
    });
    edit(&mut rt, |s| {
        s.privacy_tick(2.0);
        // The read, then the empty save that asks whether this device may record it.
        for call in 1..=2 {
            s.privacy_fetched(PrivacyFetch::Consent(call), Ok(untold.clone()));
        }
    });
    rt.settle_all();
    assert!(rt.state.in_crew() && present(&rt, "privacy-notice"), "it shows over Crew");
    assert!(consent(&rt.state).is_empty(), "nothing is recorded before they see it");
    tap(&mut rt, "privacy-notice-got-it");
    assert_eq!(consent(&rt.state), [json!({ "noticed": true })]);
}

#[test]
fn an_agent_nobody_could_check_is_not_ready_and_not_the_crews_default() {
    let mut s = State::default();
    crew::ai_ready_scene(&mut s);
    s.acp_catalog_fetched(Ok(json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "codex-acp", "name": "Codex", "status": "ready",
              "installed": { "command": "/bin/codex", "args": [], "version": "1.0.0" },
              "distribution": { "npx": { "package": "codex" } } },
            { "id": "claude-acp", "name": "Claude Agent", "status": "ready",
              "installed": { "command": "/bin/claude", "args": [], "version": "0.9.0" },
              "distribution": { "npx": { "package": "@anthropic/claude-agent" } } },
        ],
    })));
    let mut rt = runtime_with(s, DESKTOP);
    for words in ["Troupe can't see if you're signed in", "Ready", "Continue with Claude"] {
        assert!(shows(&rt, words), "missing {words:?}");
    }
    tap(&mut rt, "agent-codex-acp");
    assert!(shows(&rt, "Continue with ChatGPT"), "it can still be picked");

    edit(&mut rt, |s| {
        s.first_run.agent = None;
        let claude = s.account_group_mut(model::settings::accounts::Provider::Claude);
        claude.snapshot = None;
        claude.loading = true;
    });
    assert!(!shows(&rt, "Continue with ChatGPT"), "Claude may still turn out to be the one signed in");
    assert!(shows(&rt, "Continue"));
    edit(&mut rt, |s| s.account_group_mut(model::settings::accounts::Provider::Claude).loading = false);
    assert!(shows(&rt, "Continue with Claude"), "no answer: the first of their own is offered");
}

#[test]
fn a_sign_in_check_of_an_agent_that_is_not_installed_holds_nothing() {
    let mut s = State::default();
    crew::ai_ready_scene(&mut s);
    s.acp_catalog_fetched(Ok(json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "codex-acp", "name": "Codex", "status": "ready",
              "installed": { "command": "/bin/codex", "args": [], "version": "1.0.0" },
              "distribution": { "npx": { "package": "codex" } } },
            { "id": "claude-acp", "name": "Claude Agent", "status": "install-required",
              "distribution": { "npx": { "package": "@anthropic/claude-agent" } } },
        ],
    })));
    let claude = s.account_group_mut(model::settings::accounts::Provider::Claude);
    claude.snapshot = None;
    claude.loading = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "Continue with ChatGPT"));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
    found.unwrap_or_else(|| panic!("{key} is on the page"))
}

#[test]
fn the_ai_step_shows_three_names_and_keeps_the_rest_folded() {
    let mut s = State::default();
    crew::ai_ready_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    for words in ["Claude", "dina@kopiarunika.id", "Ready", "ChatGPT", "Uses your ChatGPT plan", "Not set up", "Set up", "Gemini", "Why?", "Continue with Claude"] {
        assert!(shows(&rt, words), "missing {words:?}");
    }
    let tops = ["agent-claude-acp", "agent-codex-acp", "agent-gemini"].map(|key| rect(&rt, key)[1]);
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(!present(&rt, "agent-opencode"));
    tap(&mut rt, "onboarding-show-all");
    assert!(present(&rt, "agent-opencode"));
    assert!(!shows(&rt, "Get Node.js"));
    tap(&mut rt, "onboarding-agent-why-gemini");
    assert!(shows(&rt, "Get Node.js"));
}

/// On each step of a phone the blue button is as wide as the window lets it be, at the bottom,
/// with the others under it. A computer has them under the words.
#[test]
fn every_step_has_its_way_on_at_the_foot_of_a_phone() {
    let steps: [(fn(&mut State), &str, Option<&str>); 6] = [
        (crew::welcome_scene, "onboarding-start", None),
        (crew::ai_ready_scene, "onboarding-continue", Some("onboarding-later")),
        (crew::ai_failed_scene, "onboarding-continue", Some("onboarding-later")),
        (crew::suggested_scene, "crew-meet-hire", None),
        (crew::refused_scene, "crew-meet-hire", Some("crew-meet-continue")),
        (crew::apps_step_scene, "crew-apps-open", None),
    ];
    for (scene, go, other) in steps {
        let mut s = State::default();
        scene(&mut s);
        let rt = runtime_with(s, PHONE);
        let (foot, button) = (rect(&rt, "onboarding-foot"), rect(&rt, go));
        assert_eq!(foot[1] + foot[3], PHONE.1, "{go}: the foot stays at the bottom");
        assert_eq!((button[0], button[2], button[3]), (16.0, PHONE.0 - 32.0, 44.0), "{go}");
        assert!(button[1] >= foot[1], "{go} is in the foot");
        if let Some(other) = other {
            let other = rect(&rt, other);
            assert_eq!((other[0], other[2]), (button[0], button[2]), "under {go}");
            assert!(other[1] >= button[1] + button[3], "under {go}: {other:?}");
        }
        let mut s = State::default();
        scene(&mut s);
        let rt = runtime_with(s, DESKTOP);
        assert!(present(&rt, go) && !present(&rt, "onboarding-foot"));
    }
    // What the button does is said over it.
    let mut s = State::default();
    crew::ai_failed_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let line = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Connect one to continue")).expect("the line").rect;
    assert!(line[1] >= rect(&rt, "onboarding-foot")[1] && line[1] + line[3] <= rect(&rt, "onboarding-continue")[1]);
}

#[test]
fn a_failed_install_has_a_phones_width_under_its_row() {
    let mut s = State::default();
    crew::ai_failed_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let line = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("ChatGPT couldn't be set up.")).expect("the line").rect;
    let (again, why) = (rect(&rt, "onboarding-agent-action-codex-acp"), rect(&rt, "onboarding-agent-why-codex-acp"));
    assert!(line[2] >= 280.0 && line[3] <= 20.5, "one line: {line:?}");
    let name = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("ChatGPT")).expect("the name").rect;
    assert!((line[0] - name[0]).abs() < 0.5 && (again[0] - name[0]).abs() < 0.5, "under the name: {name:?}");
    assert!(again[1] >= line[1] + line[3] && why[1] >= again[1] + again[3], "{line:?}, then {again:?}, then {why:?}");
}

/// When this device may not hire, that is said once, and the first run can still go on.
#[test]
fn a_reason_that_keeps_everybody_out_is_said_once() {
    let why = "This device can't approve, so hire from one that can.";
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::refused_all_scene(&mut s);
        let mut rt = runtime_with(s, size);
        let count = |rt: &Runtime<State>, part: &str| rt.elements().iter().filter(|e| e.text.as_deref().is_some_and(|text| text.contains(part))).count();
        assert_eq!((count(&rt, "can't approve"), count(&rt, why), count(&rt, "Not hired")), (1, 1, 5), "{size:?}");
        assert!(rect(&rt, "crew-meet-refused")[1] < rect(&rt, "crew-meet-people")[1], "over the list");
        assert_eq!(count(&rt, "Everyone thinks with"), 0, "nobody was hired");
        tap(&mut rt, "onboarding-later");
        assert!(rt.state.in_crew() && !rt.state.onboarding_shown());
    }

    // Inside Crew the way out is Back.
    let mut s = State::default();
    crew::refused_all_scene(&mut s);
    s.first_run.crew.in_crew = true;
    s.first_run.latched = Some(model::setup::Decision::Skip);
    s.crew.mode = WorkspaceMode::Crew;
    s.crew.enter(CrewPage::Today);
    let rt = runtime_with(s, PHONE);
    assert!(present(&rt, "crew-meet-refused") && present(&rt, "onboarding-back") && !present(&rt, "onboarding-later"));

    // One of them for another reason: each says their own.
    let mut s = State::default();
    crew::refused_all_scene(&mut s);
    s.first_run.crew.people[0].hire = Hire::Refused("Your crew is full, so let someone go before you hire Master Crew.".into());
    assert_eq!(s.first_run.crew.shared_refusal(), None);
    let rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "This device can't approve, so hire Mia from one that can.") && !present(&rt, "crew-meet-refused"));
}

/// The same app looks and reads the same here, in the hire and in Settings.
#[test]
fn an_app_has_its_logo_and_says_on() {
    let mut s = State::default();
    crew::apps_step_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "On") && !shows(&rt, "Connected"));
    assert!(shows(&rt, "S") && !shows(&rt, "G"), "Google Sheets has a letter, and Gmail its own picture");
}

fn claude_only(status: &str) -> Value {
    json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [{ "id": "claude-acp", "name": "Claude Agent", "status": status,
                     "distribution": { "npx": { "package": "@anthropic/claude-agent" } } }],
    })
}

/// The AI step after a press on Claude's "Set up".
fn setting_up_claude() -> Runtime<State> {
    let mut s = onboarding();
    crew_sent(&mut s, &[]);
    s.start_first_run();
    s.acp_catalog_fetched(Ok(claude_only("install-required")));
    let claude = s.account_group_mut(model::settings::accounts::Provider::Claude);
    claude.loading = false;
    claude.snapshot = Some(json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Default", "signedIn": false }] }));
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "onboarding-agent-action-claude-acp");
    assert!(shows(&rt, "Setting up…") && !present(&rt, "onboarding-agent-action-claude-acp"));
    rt
}

#[test]
fn one_press_on_set_up_installs_an_ai_and_opens_its_sign_in() {
    let mut rt = setting_up_claude();
    edit(&mut rt, |s| {
        s.first_run_tick(1.0);
        assert!(s.accounts_ui.add.is_none(), "not before it is installed");
        s.onboarding_installed("claude-acp", Ok(None));
        s.acp_catalog_fetched(Ok(claude_only("ready")));
        s.first_run_tick(2.0);
    });
    let add = rt.state.accounts_ui.add.as_ref().expect("the sign-in opens by itself");
    assert_eq!(add.account.as_ref().map(|a| a.id.as_str()), Some("a1"));
    edit(&mut rt, |s| {
        s.accounts_ui.add = None;
        s.first_run_tick(3.0);
    });
    assert!(rt.state.accounts_ui.add.is_none(), "closed is closed: it does not come back");
    assert!(shows(&rt, "Sign in"));
}

/// Claude, ready, beside ChatGPT in this status.
fn claude_and(codex: &str) -> Value {
    json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "claude-acp", "name": "Claude Agent", "status": "ready",
              "distribution": { "npx": { "package": "@anthropic/claude-agent" } } },
            { "id": "codex-acp", "name": "Codex", "status": codex,
              "distribution": { "npx": { "package": "@zed-industries/codex-acp" } } },
        ],
    })
}

/// The AI step with Claude signed in and saved, and ChatGPT signed out and in this status.
fn claude_ready_and(codex: &str) -> State {
    use model::settings::accounts::Provider;
    let mut s = onboarding();
    crew_sent(&mut s, &[]);
    s.agents_loaded(Some(json!([{ "id": "acp-registry:claude-acp", "name": "Claude Agent", "command": "claude" }])));
    s.start_first_run();
    s.acp_catalog_fetched(Ok(claude_and(codex)));
    for (provider, signed_in) in [(Provider::Claude, true), (Provider::Codex, false)] {
        let group = s.account_group_mut(provider);
        group.loading = false;
        group.snapshot = Some(json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Home", "signedIn": signed_in }] }));
    }
    s
}

#[test]
fn a_sign_in_that_waits_for_its_save_does_not_open_after_continue() {
    let mut s = claude_ready_and("ready");
    // ChatGPT was just installed: its settings are on their way to the computer, and its sign-in
    // opens when they are saved.
    let codex = s.onboarding_account("codex-acp").expect("its account");
    s.first_run.agents_step.sign_in_after_save = Some(codex);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "onboarding-continue");
    assert_eq!(rt.state.first_run.crew.path, Path::Crew(Step::Meet));
    edit(&mut rt, |s| s.onboarding_saved(&Ok(())));
    assert!(rt.state.accounts_ui.sign_in.is_none() && rt.state.accounts_ui.add.is_none(), "they went on with Claude");
    assert!(rt.state.first_run.agents_step.sign_in_after_save.is_none());
    assert_eq!(rt.state.first_run.agent.as_deref(), Some("acp-registry:claude-acp"));
}

#[test]
fn a_sign_in_that_waits_for_its_save_does_not_open_after_set_up_later() {
    let mut s = claude_ready_and("ready");
    let codex = s.onboarding_account("codex-acp").expect("its account");
    s.first_run.agents_step.sign_in_after_save = Some(codex);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "onboarding-later");
    assert!(rt.state.in_crew() && !rt.state.onboarding_shown());
    edit(&mut rt, |s| s.onboarding_saved(&Ok(())));
    assert!(rt.state.accounts_ui.sign_in.is_none() && rt.state.accounts_ui.add.is_none(), "Today stays as it is");
}

#[test]
fn an_install_that_ends_after_the_step_changes_no_pick_and_opens_no_sign_in() {
    let mut rt = runtime_with(claude_ready_and("install-required"), DESKTOP);
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    assert!(shows(&rt, "Setting up…"));
    tap(&mut rt, "onboarding-continue");
    assert_eq!(rt.state.first_run.crew.path, Path::Crew(Step::Meet));
    let calm = |s: &State| {
        assert_eq!(s.new_hire_agent().map(|a| a.id.as_str()), Some("acp-registry:claude-acp"));
        assert_eq!(s.first_run.agent.as_deref(), Some("acp-registry:claude-acp"));
        assert!(s.accounts_ui.sign_in.is_none() && s.accounts_ui.add.is_none());
        assert!(s.first_run.agents_step.sign_in_after_save.is_none());
    };
    edit(&mut rt, |s| {
        s.first_run_tick(1.0);
        s.onboarding_installed("codex-acp", Ok(None));
        s.acp_catalog_fetched(Ok(claude_and("ready")));
        s.first_run_tick(2.0);
        calm(s);
        // Back on the step it waits with its button, and still nothing opens by itself.
        s.crew_step_back();
        s.acp_catalog_fetched(Ok(claude_and("ready")));
        s.first_run_tick(3.0);
        calm(s);
    });
    assert!(present(&rt, "onboarding-agent-action-codex-acp"));
}

#[test]
fn a_link_lost_during_set_up_gives_the_button_back() {
    let mut rt = setting_up_claude();
    edit(&mut rt, State::crew_hires_relinked);
    assert!(!shows(&rt, "Setting up…") && present(&rt, "onboarding-agent-action-claude-acp"));
}

#[test]
fn every_step_starts_at_the_same_height_with_back_at_the_left() {
    let steps: [(fn(&mut State), &str); 4] = [
        (crew::welcome_scene, "onboarding-welcome"),
        (crew::ai_ready_scene, "onboarding-ai"),
        (crew::suggested_scene, "onboarding-meet"),
        (crew::apps_step_scene, "onboarding-apps"),
    ];
    for (scene, key) in steps {
        let mut s = State::default();
        scene(&mut s);
        let rt = runtime_with(s, DESKTOP);
        assert_eq!(rect(&rt, key)[1], 112.0, "{key}");
        if key != "onboarding-welcome" {
            assert!(rect(&rt, "onboarding-back")[0] < 60.0, "{key}");
        }
    }
}

#[test]
fn a_phone_has_the_welcome_button_under_the_thumb() {
    for scene in [crew::welcome_scene as fn(&mut State), crew::welcome_off_scene] {
        let mut s = State::default();
        scene(&mut s);
        let [x, y, w, h] = rect(&runtime_with(s, PHONE), "onboarding-start");
        assert_eq!((x, w, h, y + h), (16.0, 358.0, 44.0, 828.0));
    }
}

#[test]
fn on_a_phone_no_button_of_the_apps_step_lies_on_its_words() {
    let mut s = State::default();
    crew::apps_step_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Tell me when someone needs me")).expect("the row").rect;
    let button = rect(&rt, "crew-alerts-push");
    assert!(button[1] >= title[1] + title[3], "{button:?} is under {title:?}");
    assert!(button[2] > 300.0 && button[3] >= 44.0, "it has the line to itself: {button:?}");
    assert!(shows(&rt, "Your phone asks once."));
}

#[test]
fn a_refused_hire_says_so_over_the_whole_row_on_a_phone() {
    let mut s = State::default();
    crew::hiring_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let why = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Mia could not join.")).expect("the reason").rect;
    assert!(why[2] > 200.0 && why[3] < 30.0, "one line: {why:?}");
    assert_eq!(why[0], rect(&rt, "crew-meet-retry-2")[0], "over the button that says the rest");
}

#[test]
fn two_refused_people_can_be_tried_again_at_once_and_one_has_one_button() {
    let mut s = State::default();
    crew::refused_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(shows(&rt, "Try again for all"));
    edit(&mut rt, |s| s.first_run.crew.people[1].hire = Hire::Hired);
    assert!(!present(&rt, "crew-meet-hire") && present(&rt, "crew-meet-retry-2"));
}

#[test]
fn a_sign_in_check_cut_off_with_its_link_is_asked_again() {
    use model::settings::accounts::Provider;
    let lists = |s: &State| {
        let asked = s.session.sync.sent.iter().filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::ListClaudeAccounts, .. } => Some(*call),
            _ => None,
        });
        asked.collect::<Vec<_>>()
    };
    let mut s = onboarding();
    s.session.host.get_or_insert_with(crate::host::Host::quiet);
    s.onboarding_check_agents();
    let first = *lists(&s).last().expect("the first check");

    s.connect(crate::host::Host::quiet());
    let again = *lists(&s).last().expect("the check on the new link");
    assert_ne!(first, again);
    assert!(s.account_group(Provider::Claude).loading, "it still runs");
    s.apply(Output::Reply {
        call: again,
        result: Ok(Some(json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Work", "signedIn": true }] }))),
    });
    let claude = s.account_group(Provider::Claude);
    assert!(!claude.loading && claude.snapshot.is_some());

    let asked = lists(&s).len();
    s.connect(crate::host::Host::quiet());
    assert_eq!(lists(&s).len(), asked, "a list that is here is not read again for the link");
}
