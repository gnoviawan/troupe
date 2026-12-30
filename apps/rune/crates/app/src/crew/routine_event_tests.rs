//! A routine an app starts, from the dialog to the host's `when` and back.

use client::machine::{Config, Effect, Event as Wire, Machine, SocketEvent};
use client::ws::{Command, Output, WsClient};
use model::crew_routines::{Missed, Whose};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use super::*;
use crate::crew::app_source::{Checks, Issue, Look, Part};
use crate::crew::routine_draft::{Draft, Field, Start};
use crate::crew::routine_event_scenes::{apps, sample};
use crate::crew::routines::Then;
use crate::crew_routines_tests::{answer, calls, dialog, frame, proposal, routine, set_message, with};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const NARROW: (f32, f32) = (320.0, 640.0);

/// More than this client knows, and a cadence it does not offer.
fn when() -> Value {
    json!({
        "kind": "app_items", "server_id": "gmail", "tool": "search_mail",
        "arguments": [{"name": "folder", "value": "INBOX"}, {"name": "limit", "value": "20"}],
        "items": "{{result.messages}}", "key": "{{item.id}}", "time": "{{item.received_at}}",
        "every_ms": 420_000, "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jayapura"},
        "later": {"kept": [1, 2.5]},
    })
}

fn event(mut stored: Value) -> Value {
    stored["when"] = when();
    stored["whenLabel"] =
        json!("When Gmail has something new (search_mail), checked every 7m, 08:00 to 20:00 (Asia/Jayapura)");
    stored
}

fn draft(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the dialog")
}

/// A stored event routine, open with its When unfolded and the host's list of apps in.
fn editing() -> State {
    let mut s = with(&[event(routine("a"))]);
    s.edit_routine("a");
    draft(&mut s).toggle_when();
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Ok(apps()));
    s
}

/// The label of a control that is on screen and can't be used now, for a reader too: Rune leaves an
/// inert one out of the page's accessibility tree.
fn locked(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    let elements = rt.elements();
    let e = elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?;
    e.label.clone().filter(|_| e.disabled && !e.inert)
}

/// Draw again after the state changed under it, with nothing still moving.
fn draw(rt: &mut rune::Runtime<State>) {
    rt.settle_all();
    rt.frame(0.016);
    rt.frame(0.016);
}

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

fn asked(s: &State) -> usize {
    calls(s, "crew_app_checks").len() + calls(s, "crew_app_sample").len()
}

fn saved(s: &State) -> Value {
    calls(s, "crew_routine_save").last().expect("a save").1.clone()
}

#[test]
fn an_edit_of_the_name_sends_the_trigger_back_whole_and_asks_the_app_nothing() {
    let mut s = with(&[event(routine("a"))]);
    s.edit_routine("a");
    s.crew_source_tick();
    assert!(draft(&mut s).untouched());
    draft(&mut s).name = TextEdit::new("Sweep");
    draft(&mut s).missed = Missed::Skip;
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"], when());
    assert_eq!(saved(&s)["name"], "Sweep");
    assert_eq!(asked(&s), 0);
}

#[test]
fn an_untouched_proposal_is_approved_as_it_stands() {
    let mut s = with(&[event(proposal("p"))]);
    s.open_routine("p");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_approve").len(), 1);
    assert!(calls(&s, "crew_routine_save").is_empty());
}

#[test]
fn a_trigger_this_client_cannot_read_stays_until_an_app_is_picked() {
    let mut odd = routine("a");
    odd["when"] = json!({"kind": "app_items", "server_id": "mail", "check": {"new": "shape"}});
    let mut s = with(&[odd.clone()]);
    s.edit_routine("a");
    assert!(draft(&mut s).untouched());
    set_message(&mut s, "Other words.");
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"], odd["when"]);
}

#[test]
fn a_new_routine_is_made_from_what_the_app_has_now() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me what needs an answer.");
    s.crew_source_tick();
    assert_eq!(asked(&s), 0, "a routine at a time needs no app");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-routine-start/1");
    rt.state.crew_source_tick();
    rt.state.crew_source_tick();
    assert_eq!(calls(&rt.state, "crew_app_checks").len(), 1);
    assert_eq!(calls(&rt.state, "crew_app_checks")[0].1, json!({"memberId": "mia"}));
    // A press before the list is in must not open the menu once it is.
    draw(&mut rt);
    let label = "App: Pick an app";
    assert_eq!(locked(&rt, "crew-source-app-pick").as_deref(), Some(label), "a reader still hears it");
    tap(&mut rt, "crew-source-app-pick");
    assert!(!rt.state.overlays.is_open("crew-source-app"));
    answer(&mut rt.state, "crew_app_checks", Ok(apps()));
    draw(&mut rt);
    assert!(!present(&rt, "crew-source-app-menu"));
    tap(&mut rt, "crew-source-app-pick");
    assert!(present(&rt, "crew-source-app-menu"));
    rt.state.close("crew-source-app");
    let picker = &mut draft(&mut rt.state).event.picker;
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    draw(&mut rt);
    tap(&mut rt, "crew-source-look");
    let look = calls(&rt.state, "crew_app_sample")[0].1.clone();
    assert_eq!(
        look,
        json!({"memberId": "mia", "serverId": "gmail", "tool": "search_mail",
            "arguments": [{"name": "folder", "value": "INBOX"}]})
    );
    answer(&mut rt.state, "crew_app_sample", Ok(sample()));
    rt.state.submit_routine(Then::Close);
    assert_eq!(
        saved(&rt.state)["when"],
        json!({"kind": "app_items", "server_id": "gmail", "tool": "search_mail",
            "arguments": [{"name": "folder", "value": "INBOX"}], "items": "{{result.messages}}",
            "key": "{{item.id}}", "time": "{{item.received_at}}", "every_ms": 600_000})
    );
    // A second press while the host asks the app sends nothing more.
    rt.state.submit_routine(Then::Close);
    assert_eq!(calls(&rt.state, "crew_routine_save").len(), 1);
    draw(&mut rt);
    assert!(present(&rt, "crew-routine-saving"));
}

#[test]
fn turning_on_without_an_app_says_what_to_do_and_sends_nothing() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me.");
    draft(&mut s).set_start(Start::App);
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Ok(apps()));
    s.submit_routine(Then::Close);
    assert!(draft(&mut s).when_open);
    assert_eq!(draft(&mut s).event.picker.error, Some((Part::App, "Pick an app.".to_owned())));
    assert!(matches!(dialog(&s).error, Some((Field::Form, _))));
    assert!(calls(&s, "crew_routine_save").is_empty());
}

/// A new routine with everything a person has to say in it, and "Turn it on" pressed.
fn waiting() -> State {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me what needs an answer.");
    draft(&mut s).set_start(Start::App);
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Ok(apps()));
    let picker = &mut draft(&mut s).event.picker;
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    s.submit_routine(Then::Close);
    s
}

#[test]
fn a_save_looks_into_the_app_itself_and_goes_on_when_it_answers() {
    let mut s = waiting();
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_app_sample").len(), 1, "one look for one save");
    assert!(calls(&s, "crew_routine_save").is_empty());
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(present(&rt, "crew-routine-saving"), "it says what it waits for");
    answer(&mut rt.state, "crew_app_sample", Ok(sample()));
    let sent = saved(&rt.state);
    assert_eq!((&sent["when"]["key"], &sent["enabled"]), (&json!("{{item.id}}"), &json!(true)));
    assert_eq!(asked(&rt.state), 2, "the apps, and one look");
}

#[test]
fn a_save_stops_where_the_look_finds_nothing_to_use() {
    let nothing = json!({"lists": [{"items": "{{result.rows}}", "count": 0, "keys": [], "times": [], "preview": []}]});
    for answered in [Ok(nothing), Err(("mcp_server_unavailable", "Gmail did not answer"))] {
        let mut s = waiting();
        answer(&mut s, "crew_app_sample", answered);
        assert!(calls(&s, "crew_routine_save").is_empty());
        assert!(draft(&mut s).event.picker.error.is_some(), "the reason is on screen");
        assert!(!draft(&mut s).looking(), "and the buttons are back");
        // The next press is a new one.
        draft(&mut s).event.picker.fill("folder", "Orders");
        s.submit_routine(Then::Close);
        assert_eq!(calls(&s, "crew_app_sample").len(), 2);
        answer(&mut s, "crew_app_sample", Ok(sample()));
        assert_eq!(calls(&s, "crew_routine_save").len(), 1);
    }
}

#[test]
fn a_save_that_was_given_up_sends_nothing_when_the_app_answers() {
    type Leave = fn(&mut State);
    let ways: [Leave; 3] = [
        routine_dialog::close,
        |s| draft(s).set_start(Start::Clock),
        |s| {
            s.crew_ui.routines.relink();
        },
    ];
    for leave in ways {
        let mut s = waiting();
        leave(&mut s);
        answer(&mut s, "crew_app_sample", Ok(sample()));
        assert!(calls(&s, "crew_routine_save").is_empty());
    }
    // Offline there is nobody to ask.
    let mut s = waiting();
    s.crew_ui.routines.relink();
    s.session.status = client::link::Status::Connecting;
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_app_sample").len(), 1);
    let (part, why) = draft(&mut s).event.picker.error.clone().expect("a reason");
    assert!(part == Part::Look && why.starts_with("Not connected."), "{why}");
}

#[test]
fn each_side_keeps_what_was_typed() {
    let mut s = editing();
    draft(&mut s).set_start(Start::Clock);
    draft(&mut s).time = TextEdit::new("09:30");
    draft(&mut s).set_start(Start::App);
    assert!(draft(&mut s).untouched());
    draft(&mut s).set_start(Start::Clock);
    s.submit_routine(Then::Close);
    assert_eq!((&saved(&s)["when"]["kind"], &saved(&s)["when"]["expr"]), (&json!("cron"), &json!("30 9 * * *")));
}

#[test]
fn another_detail_is_saved_with_the_rest_of_the_trigger() {
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-source-differs"));
    let mut s = rt.state;
    s.submit_routine(Then::Close);
    let mut expected = when();
    expected["arguments"][0]["value"] = json!("Orders");
    assert_eq!(saved(&s)["when"], expected);
}

#[test]
fn hours_and_cadence_are_read_back_and_checked() {
    let mut s = editing();
    let event = &mut draft(&mut s).event;
    assert_eq!((event.rhythm.every_ms, event.rhythm.between), (420_000, true));
    event.rhythm.to = TextEdit::new("8:00");
    s.submit_routine(Then::Close);
    assert_eq!(dialog(&s).error, Some((Field::When, "Pick two different times.".to_owned())));
    let event = &mut draft(&mut s).event;
    event.rhythm.to = TextEdit::new("21:30");
    event.rhythm.every_ms = 3_600_000;
    s.submit_routine(Then::Close);
    let when = &saved(&s)["when"];
    assert_eq!(when["active_hours"], json!({"from": "08:00", "to": "21:30", "timezone": "Asia/Jayapura"}));
    assert_eq!(when["every_ms"], 3_600_000);

    let mut s = editing();
    draft(&mut s).event.rhythm.between = false;
    s.submit_routine(Then::Close);
    assert!(saved(&s)["when"].get("active_hours").is_none());
}

#[test]
fn new_hours_are_in_this_devices_zone() {
    let mut event = Event::new("mia");
    event.rhythm.between = true;
    let hours = event.rhythm.hours("Asia/Jakarta").expect("times").expect("hours");
    assert_eq!((hours.from.as_str(), hours.to.as_str(), hours.timezone.as_str()), ("08:00", "20:00", "Asia/Jakarta"));
}

#[test]
fn the_form_says_what_it_looks_for_and_how_often() {
    let rt = runtime_with(editing(), DESKTOP);
    assert!(says(&rt, "Looks for new mail in INBOX."));
    assert!(says(&rt, "Every 7 minutes"));
    // An hour and a day have words of their own.
    for (ms, words) in [(3_600_000, "Every hour"), (86_400_000, "Once a day")] {
        let mut s = editing();
        draft(&mut s).event.rhythm.every_ms = ms;
        assert!(says(&runtime_with(s, DESKTOP), words), "{words}");
    }
}

#[test]
fn a_late_answer_for_another_choice_is_dropped() {
    let mut s = editing();
    s.look_into_app(HOST);
    let late = calls(&s, "crew_app_sample")[0].0;
    draft(&mut s).event.picker.pick_tool("list_labels");
    let reply = |s: &mut State, call| s.apply(Output::Reply { call, result: Ok(Some(sample())) });
    reply(&mut s, late);
    assert_eq!(draft(&mut s).event.picker.look, Look::Not);
    s.look_into_app(HOST);
    reply(&mut s, late);
    assert!(matches!(draft(&mut s).event.picker.look, Look::Asking(_)));
}

#[test]
fn closing_the_dialog_ends_its_reads() {
    let mut s = with(&[]);
    s.new_routine("mia");
    draft(&mut s).set_start(Start::App);
    s.crew_source_tick();
    let call = calls(&s, "crew_app_checks")[0].0;
    routine_dialog::close(&mut s);
    s.apply(Output::Reply { call, result: Ok(Some(apps())) });
    s.new_routine("mia");
    s.crew_source_tick();
    assert_eq!(asked(&s), 1);
    assert_eq!(draft(&mut s).event.picker.checks, Checks::Unread);
}

#[test]
fn another_member_has_other_apps() {
    let mut s = editing();
    draft(&mut s).set_whose(Whose::Member("leo".into()));
    s.crew_source_tick();
    assert_eq!(calls(&s, "crew_app_checks")[1].1, json!({"memberId": "leo"}));
}

#[test]
fn a_new_link_asks_again() {
    let mut s = editing();
    s.look_into_app(HOST);
    draft(&mut s).event.picker.ask_again();
    s.crew_source_tick();
    s.crew_ui.routines.relink();
    let picker = &draft(&mut s).event.picker;
    assert_eq!((&picker.checks, &picker.look), (&Checks::Wanted, &Look::Not));
}

#[test]
fn an_older_host_keeps_routines_at_a_time() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me.");
    draft(&mut s).set_start(Start::App);
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Err(("not_implemented", "`crew_app_checks` is not implemented by this server")));
    draft(&mut s).when_open = true;
    let mut host = crate::push_tests::saved_host("studio", "https://studio.example");
    host.display_name = "Studio PC".into();
    s.session.remote_host = Some(host);
    let rt = runtime_with(s, DESKTOP);
    let said = "Studio PC has an older Troupe. Update it to use apps here.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
    assert!(present(&rt, "crew-how-to-update") && present(&rt, "crew-source-again"));
    let mut s = rt.state;
    draft(&mut s).set_start(Start::Clock);
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"]["kind"], "cron");
}

#[test]
fn a_device_that_may_only_look_sees_the_check_and_asks_nothing() {
    let mut s = with(&[event(routine("a"))]);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    s.edit_routine("a");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-routine-when");
    draw(&mut rt);
    rt.state.crew_source_tick();
    rt.state.look_into_app(HOST);
    assert!(present(&rt, "crew-source-app-pick") && present(&rt, "crew-source-tool-pick"));
    for half in ["crew-routine-start/0", "crew-routine-start/1"] {
        assert!(!present(&rt, half), "it can't change what starts it");
    }
    assert!(draft(&mut rt.state).event.rhythm.between);
    tap(&mut rt, "crew-routine-between");
    assert!(draft(&mut rt.state).event.rhythm.between, "nor its hours");
    for key in ["crew-source-app-pick", "crew-source-tool-pick", "crew-routine-every-pick", "crew-routine-between"] {
        assert!(locked(&rt, key).is_some_and(|label| !label.is_empty()), "{key} is still read out");
    }
    assert!(says(&rt, "This device can only watch, so it can't look into apps."));
    assert_eq!(asked(&rt.state), 0);
}

#[test]
fn the_hosts_reasons_about_when_land_there() {
    let event = Event::new("mia");
    for code in ["event_cadence_out_of_range", "invalid_active_hours"] {
        let issue = Issue { code: code.into(), message: String::new() };
        assert_eq!(Field::of_reason(&issue, Some(&event)).map(|(field, _)| field), Some(Field::When), "{code}");
    }
    let issue = Issue { code: "unknown_mcp_tool".into(), message: String::new() };
    assert_eq!(Field::of_reason(&issue, Some(&event)).map(|(field, _)| field), Some(Field::Source(Part::Tool)));
    assert_eq!(Field::of_reason(&issue, None), None, "a routine at a time has no app");
}

#[test]
fn a_reason_about_the_message_lands_on_what_to_do() {
    let event = Event::new("mia");
    for event in [Some(&event), None] {
        for (code, message) in [
            ("invalid_template", "message: invalid reference nope"),
            ("unknown_node_reference", "message references unknown node nope"),
        ] {
            let issue = Issue { code: code.into(), message: message.into() };
            let (field, why) = Field::of_reason(&issue, event).expect("a field");
            assert_eq!(field, Field::What, "{code}");
            assert!(why.ends_with("nope"), "{why}");
        }
    }
}

/// A refusal of the last `kind`, as the host writes it, read by the client and given to the app.
fn refused_by_the_host(s: &mut State, kind: &str, code: &str, message: &str) {
    let asked = |c: &&Command| matches!(c, Command::RawCall { kind: sent, .. } if sent == kind);
    let command = s.session.sync.sent.iter().rev().find(asked).cloned().expect("a request");
    let mut client = WsClient::new(Config {
        base_url: "http://127.0.0.1:8190".into(),
        token: Some("t0ken".into()),
        device_id: "dev-1".into(),
        client_instance_id: "tab-1".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: None,
    });
    let mut step = |event| client.step(event, 0.0).into_iter().collect::<Vec<Effect<Output>>>();
    let request = |effects: &[Effect<Output>], kind: &str| -> Value {
        let texts = effects.iter().filter_map(|effect| match effect {
            Effect::Send { text, .. } => serde_json::from_str::<Value>(text).ok(),
            _ => None,
        });
        texts.into_iter().find(|sent| sent["type"] == kind).expect("it is sent")["id"].clone()
    };
    let opened = step(Wire::Start);
    let socket = opened.iter().find_map(|effect| match effect {
        Effect::Open { socket, .. } => Some(*socket),
        _ => None,
    });
    let socket = socket.expect("a socket");
    let hello = request(&step(Wire::Socket(SocketEvent::Opened(socket))), "authenticate");
    let ready = json!({"id": hello, "ok": true, "payload": {"historyMode": "server", "protocolVersion": 7}});
    step(Wire::Socket(SocketEvent::Text(socket, ready.to_string())));
    let id = request(&step(Wire::Command(command)), kind);
    let issue = json!({"node_id": null, "code": code, "message": message});
    let frame = json!({"id": id, "ok": false,
        "err": {"code": "VALIDATION_ERROR", "message": message, "details": {"issues": [issue]}}});
    for effect in step(Wire::Socket(SocketEvent::Text(socket, frame.to_string()))) {
        if let Effect::Output(output) = effect {
            s.apply(output);
        }
    }
}

#[test]
fn a_refusal_from_the_host_is_shown_where_it_belongs() {
    let mut s = editing();
    s.look_into_app(HOST);
    let words = r#"Gmail does not mark "search_mail" as read-only, so a routine cannot check with it"#;
    refused_by_the_host(&mut s, "crew_app_sample", "mcp_tool_not_read_only", words);
    let why = "Troupe can't check this in Gmail safely. Pick something else.".to_owned();
    assert_eq!(draft(&mut s).event.picker.error, Some((Part::Tool, why)));

    // Words that say "when" are not about When.
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    s.submit_routine(Then::Close);
    let words = "Gmail did not answer; try again when it works";
    refused_by_the_host(&mut s, "crew_routine_save", "mcp_server_unavailable", words);
    assert!(matches!(draft(&mut s).event.picker.error, Some((Part::App, _))));
    assert!(matches!(dialog(&s).error, Some((Field::Form, _))));
    s.crew_source_tick();
    assert_eq!(calls(&s, "crew_app_checks").len(), 2, "the app may want a sign-in");

    // The message is a template too, whatever starts the routine.
    for stored in [event(routine("a")), routine("a")] {
        let mut s = with(&[stored]);
        s.edit_routine("a");
        set_message(&mut s, "Say {{nope}}.");
        s.submit_routine(Then::Close);
        refused_by_the_host(&mut s, "crew_routine_save", "invalid_template", "message: invalid reference nope");
        assert!(matches!(dialog(&s).error, Some((Field::What, _))), "{:?}", dialog(&s).error);
        assert_eq!(draft(&mut s).event.picker.error, None);
        s.crew_source_tick();
        assert_eq!(asked(&s), 0);
    }
}

#[test]
fn a_change_on_another_device_keeps_a_check_changed_here() {
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    let mut newer = event(routine("a"));
    newer["revision"] = json!(5);
    newer["message"] = json!("Their words.");
    frame(&mut s, &[newer.clone()]);
    assert_eq!(dialog(&s).message.text, "Their words.");
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"]["arguments"][0]["value"], "Orders");

    let mut s = editing();
    newer["when"]["tool"] = json!("list_labels");
    frame(&mut s, &[newer]);
    assert_eq!(draft(&mut s).event.picker.tool.as_deref(), Some("list_labels"));
    assert!(draft(&mut s).untouched());
}

#[test]
fn what_another_device_changed_is_taken_or_named() {
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    let mut newer = event(routine("a"));
    newer["revision"] = json!(5);
    newer["when"]["every_ms"] = json!(900_000);
    newer["when"]["later"] = json!("theirs");
    frame(&mut s, &[newer.clone()]);
    assert!(!said(&s).contains("What you changed"), "{}", said(&s));
    newer["revision"] = json!(6);
    newer["when"]["arguments"] = json!([{"name": "folder", "value": "Theirs"}]);
    frame(&mut s, &[newer.clone()]);
    assert_eq!(said(&s), "Somebody changed this routine too. What you changed under “When” is still here. Check it, then save.");
    s.submit_routine(Then::Close);
    let mut expected = newer["when"].clone();
    expected["arguments"] = json!([{"name": "folder", "value": "Orders"}, {"name": "limit", "value": "20"}]);
    assert_eq!(saved(&s)["when"], expected);
}

/// A person looks for the words on the form, and finds no "message" or "interval" there.
#[test]
fn parts_changed_twice_are_named_as_the_form_names_them() {
    let mut s = editing();
    draft(&mut s).name = TextEdit::new("My mail");
    set_message(&mut s, "My words.");
    draft(&mut s).event.rhythm.every_ms = 1_800_000;
    draft(&mut s).event.rhythm.from = TextEdit::new("09:00");
    let mut newer = event(routine("a"));
    newer["revision"] = json!(5);
    newer["name"] = json!("Their mail");
    newer["message"] = json!("Their words.");
    newer["when"]["every_ms"] = json!(900_000);
    newer["when"]["active_hours"]["from"] = json!("07:00");
    frame(&mut s, &[newer]);
    let places = "in the name, under “How often to look” and under “What”";
    assert_eq!(said(&s), format!("Somebody changed this routine too. What you changed {places} is still here. Check it, then save."));
    let mut s = State::default();
    crew::dialog_changed_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Somebody changed this routine too. What you changed under “What” is still here. Check it, then save."));
}

fn said(s: &State) -> String {
    dialog(s).error.as_ref().map(|(_, why)| why.clone()).unwrap_or_default()
}

#[test]
fn a_routine_that_becomes_an_apps_under_an_open_when_reads_the_apps() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    draft(&mut s).toggle_when();
    let mut newer = event(routine("a"));
    newer["revision"] = json!(5);
    frame(&mut s, &[newer]);
    s.crew_source_tick();
    assert_eq!(calls(&s, "crew_app_checks").len(), 1);
}

#[test]
fn a_proposal_approved_elsewhere_goes_back_to_its_members_apps() {
    let mut s = with(&[event(proposal("p"))]);
    s.open_routine("p");
    draft(&mut s).toggle_when();
    draft(&mut s).set_whose(Whose::Member("leo".into()));
    frame(&mut s, &[event(routine("p"))]);
    assert_eq!(dialog(&s).whose.member(), Some("mia"));
    s.crew_source_tick();
    assert_eq!(calls(&s, "crew_app_checks").last().expect("a read").1, json!({"memberId": "mia"}));
}

#[test]
fn a_folded_when_says_what_the_app_is_asked_with() {
    let mut s = with(&[event(proposal("p"))]);
    s.open_routine("p");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Looks for new mail in INBOX.") && says(&rt, "Folder: INBOX, Limit: 20."));
    assert!(!present(&rt, "crew-routine-raw-name"));
    tap(&mut rt, "crew-routine-rest");
    draw(&mut rt);
    assert!(says(&rt, "The app calls this search_mail."), "two tools can read the same");
    let mut s = with(&[event(routine("a"))]);
    s.edit_routine("a");
    assert!(says(&runtime_with(s, DESKTOP), "Folder: INBOX, Limit: 20."));
}

#[test]
fn dialogs_left_for_an_app_wait_for_their_own_routine() {
    let mut s = with(&[event(routine("a")), event(routine("b"))]);
    for (id, words) in [("a", "Words for a."), ("b", "Words for b.")] {
        s.edit_routine(id);
        set_message(&mut s, words);
        (HOST.leave)(&mut s);
        assert!(s.crew_ui.routines.dialog.is_none());
    }
    s.edit_routine("a");
    assert_eq!(dialog(&s).message.text, "Words for a.");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-resumed"), "a save would send these along");
    let mut s = rt.state;
    routine_dialog::close(&mut s);
    s.edit_routine("a");
    assert!(draft(&mut s).untouched(), "Cancel let go of them");
    s.edit_routine("b");
    assert_eq!(dialog(&s).message.text, "Words for b.");
}

#[test]
fn a_dropped_link_says_why_nothing_can_be_looked_at() {
    let mut s = editing();
    s.session.status = client::link::Status::Connecting;
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(present(&rt, "crew-source-offline"));
    rt.state.look_into_app(HOST);
    assert!(calls(&rt.state, "crew_app_sample").is_empty());
}

#[test]
fn a_switch_nobody_has_to_set_can_stay_unset() {
    let mut s = State::default();
    crew::event_details_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 1600.0));
    draw(&mut rt);
    let unset = |e: &&rune::ElementInfo| e.key.as_deref() == Some("crew-source-detail-unread_only");
    let label = rt.elements().iter().find(unset).expect("the switch").label.clone();
    assert_eq!(label.as_deref(), Some("Unread only: Not set"));
}

#[test]
fn the_narrowest_phone_keeps_every_row_on_screen() {
    for scene in [crew::event_details_scene, crew::event_found_scene, crew::event_edit_scene] {
        let mut s = State::default();
        scene(&mut s);
        let mut rt = runtime_with(s, NARROW);
        draw(&mut rt);
        for e in rt.elements().iter().filter(|e| !e.exiting) {
            let Some(key) = e.key.as_deref().filter(|key| key.starts_with("crew-source-")) else { continue };
            let [x, _, w, _] = e.rect;
            assert!(x >= 0.0 && x + w <= NARROW.0 + 0.5, "{key} is at {x} and {w} wide");
        }
        for key in ["crew-routine-try", "crew-routine-save"] {
            let elements = rt.elements();
            let [x, _, w, _] = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key).rect;
            assert!(x >= 27.5 && x + w <= NARROW.0 - 27.5, "{key} keeps the sheet's margins: at {x} and {w} wide");
        }
    }
}

#[test]
fn the_words_of_when_wrap_inside_the_card() {
    for size in [NARROW, PHONE, DESKTOP] {
        let mut s = State::default();
        crew::event_edit_scene(&mut s);
        let mut rt = runtime_with(s, size);
        draw(&mut rt);
        let rect = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
        let card = rect("crew-routine-card").expect("the form");
        let [x, _, w, _] = rect("crew-source-looks-for").expect("what it looks for");
        assert!(x >= card[0] && x + w <= card[0] + card[2], "at {size:?} it is at {x} and {w} wide, in {card:?}");
        let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("When")).expect("the row's title").rect;
        let value = rect("crew-routine-when").expect("the row's value");
        assert!(title[2] >= 30.0, "the title keeps room for its word at {size:?}: {title:?}");
        assert!(title[0] + title[2] <= value[0], "the value is beside it at {size:?}: {title:?}, {value:?}");
        assert!(value[0] + value[2] <= card[0] + card[2], "and in the card at {size:?}: {value:?}");
        // The rows under it say which app, so unfolded it is only the way to fold them.
        let side = if size == DESKTOP { 28.0 } else { 44.0 };
        assert!(!says(&rt, "Something new in Gmail") && [value[2], value[3]] == [side, side], "at {size:?}: {value:?}");
        let name = rt.elements().iter().find(|e| e.key.as_deref() == Some("crew-routine-when")).and_then(|e| e.label.clone());
        assert_eq!(name.as_deref(), Some("When: Something new in Gmail"));
        tap(&mut rt, "crew-routine-when");
        assert!(says(&rt, "Something new in Gmail"), "folded it says when at {size:?}");
    }
}

#[test]
fn every_scene_draws_and_its_buttons_stay_on_a_phones_screen() {
    let scenes: [(fn(&mut State), &str); 6] = [
        (crew::event_pick_scene, "crew-source-app-menu"),
        (crew::event_none_scene, "crew-source-add"),
        (crew::event_sign_in_scene, "crew-source-sign-in"),
        (crew::event_details_scene, "crew-source-error"),
        (crew::event_found_scene, "crew-source-item-4"),
        (crew::event_edit_scene, "crew-source-key-pick"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            assert!(present(&rt, key), "{key} at {size:?}");
            if size == PHONE {
                let (_, y) = rt.find("crew-routine-save").expect("the button");
                assert!(y < PHONE.1, "{key}: the button is at {y}");
            }
        }
    }
}

#[test]
fn signing_in_leaves_the_dialog_for_the_app() {
    let mut s = State::default();
    crew::event_sign_in_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    let written = dialog(&rt.state).message.text.clone();
    tap_settled(&mut rt, "crew-source-sign-in");
    assert!(rt.state.crew_ui.routines.dialog.is_none());
    assert!(!present(&rt, "crew-routine-dialog"));
    // What was written waits for this member's next new routine, and only for that.
    let s = &mut rt.state;
    s.new_routine("leo");
    assert!(dialog(s).message.text.is_empty());
    routine_dialog::close(s);
    s.new_routine("mia");
    assert_eq!(dialog(s).message.text, written);
    assert!(dialog(s).is_app() && dialog(s).when_open);
    assert_eq!((dialog(s).event.picker.app_name(), &dialog(s).event.picker.checks), (Some("Shopee Seller"), &Checks::Wanted));
    routine_dialog::close(s);
    s.new_routine("mia");
    assert!(dialog(s).message.text.is_empty(), "Cancel lets go of it");
}

#[test]
fn a_new_routine_left_empty_brings_nothing_back() {
    for typed in [false, true] {
        let mut s = with(&[]);
        s.new_routine("mia");
        draft(&mut s).set_start(Start::App);
        if typed {
            set_message(&mut s, "Tell me.");
        }
        (HOST.leave)(&mut s);
        s.new_routine("mia");
        let rt = runtime_with(s, DESKTOP);
        assert_eq!(present(&rt, "crew-routine-resumed"), typed, "typed: {typed}");
    }
}
