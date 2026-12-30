//! Project prefs against a host whose store fails: what is saved there is never written over
//! unread, and what the user changed arrives.

use client::link::Status;
use client::ws::{Command, Output};
use model::projects::Event as ProjectEvent;
use proptest::prelude::*;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;

fn failed(call: u64) -> Output {
    Output::Reply { call, result: Err(WsError { code: "closed".into(), message: "socket closed".into(), details: None }) }
}

/// The calls for the prefs, each with its id and what it writes.
fn prefs_calls(s: &State, wanted: WsRequestType) -> Vec<(u64, Value)> {
    let ours = |payload: &Value| payload["key"].as_str().is_some_and(|key| key.ends_with(crate::sync::PREFS_KEY));
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|command| match command {
        Command::Call { call, kind, payload, .. } if *kind == wanted && ours(payload) => Some((*call, payload["value"]["data"].clone())),
        _ => None,
    })
    .collect()
}

const SECRET: &str = model::prefs::REDACTED;

fn saved() -> Value {
    json!({ "projects": {
        "p-a": { "defaultShell": "zsh", "envVars": [{ "key": "TOKEN", "value": SECRET, "isSecret": true }] },
        "p-b": { "defaultShell": "fish" }
    }, "groups": [], "order": [] })
}

fn read(call: u64, record: &Value) -> Output {
    Output::Reply { call, result: Ok(Some(json!({ "value": { "_version": 1, "data": record }, "revision": 2 }))) }
}

/// The projects are listed; the read of the prefs answered `prefs`.
fn state(prefs: Result<Value, ()>) -> State {
    let mut s = crate::tests::connected();
    let reads = prefs_calls(&s, WsRequestType::StoreRead);
    let (prefs_call, _) = reads[0];
    for call in 1..=5 {
        s.apply(match &prefs {
            Ok(record) if call == prefs_call => read(call, record),
            Err(()) if call == prefs_call => failed(call),
            _ => crate::tests::read_reply(call, Value::Null),
        });
    }
    s.apply(crate::tests::projects_frame());
    s
}

fn set_shell(s: &mut State, id: &str, shell: &str) {
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == id).expect("a project");
    project.client.default_shell = Some(shell.into());
    s.projects_step(ProjectEvent::PersistProjectPrefs);
}

fn shell(record: &Value, id: &str) -> Value {
    record["projects"][id]["defaultShell"].clone()
}

#[test]
fn unread_prefs_are_not_written_over_and_the_change_goes_once_they_are_read() {
    let mut s = state(Err(()));
    set_shell(&mut s, "p-b", "bash");
    assert!(prefs_calls(&s, WsRequestType::StoreWrite).is_empty(), "what the host holds is unknown");

    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Status::Live));
    let (again, _) = prefs_calls(&s, WsRequestType::StoreRead).last().cloned().expect("read again");
    s.apply(read(again, &saved()));

    let client = |id: &str| s.session.projects.store.projects.iter().find(|p| p.id == id).expect("a project").client.clone();
    assert_eq!(client("p-a").default_shell.as_deref(), Some("zsh"), "the saved fields are back");
    assert_eq!(client("p-a").env_vars.map(|vars| vars.len()), Some(1));
    let (_, record) = prefs_calls(&s, WsRequestType::StoreWrite).pop().expect("the change is saved");
    assert_eq!((shell(&record, "p-a"), shell(&record, "p-b")), (json!("zsh"), json!("bash")));
    assert_eq!(record["projects"]["p-a"]["envVars"][0]["key"], "TOKEN");
    assert!(s.session.secrets.pending_drops.is_empty(), "no secret is deleted");
}

#[test]
fn a_change_after_the_prefs_were_read_again_keeps_the_other_fields() {
    let mut s = state(Err(()));
    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Status::Live));
    let (again, _) = prefs_calls(&s, WsRequestType::StoreRead).last().cloned().expect("read again");
    s.apply(read(again, &saved()));
    assert!(prefs_calls(&s, WsRequestType::StoreWrite).is_empty(), "nothing changed here");
    set_shell(&mut s, "p-b", "bash");
    let (_, record) = prefs_calls(&s, WsRequestType::StoreWrite).pop().expect("saved");
    assert_eq!(shell(&record, "p-a"), json!("zsh"));
    assert!(s.session.secrets.pending_drops.is_empty());
}

#[test]
fn a_failed_save_is_tried_again_three_times_then_on_the_next_link() {
    let mut s = state(Ok(saved()));
    s.now = 100.0;
    set_shell(&mut s, "p-b", "bash");
    let writes = |s: &State| prefs_calls(s, WsRequestType::StoreWrite);
    let mut now = 100.0;
    for (tries, wait) in [(1, 1.0), (2, 5.0), (3, 30.0)] {
        assert_eq!(writes(&s).len(), tries);
        s.apply(failed(writes(&s)[tries - 1].0));
        assert_eq!(s.prefs_save_tick(now), Some(now + wait), "after try {tries}");
        assert_eq!(s.prefs_save_tick(now + wait - 0.1), Some(now + wait));
        now += wait;
        s.now = now;
        assert_eq!(s.prefs_save_tick(now), None);
    }
    s.apply(failed(writes(&s)[3].0));
    assert_eq!(s.prefs_save_tick(now + 100.0), None, "it gives up");
    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Status::Live));
    assert_eq!(writes(&s).len(), 5, "a new link tries again");
    assert_eq!(shell(&writes(&s)[4].1, "p-b"), json!("bash"));
}

#[test]
fn a_save_that_lands_leaves_the_retry_of_a_newer_one() {
    let mut s = state(Ok(saved()));
    s.now = 100.0;
    set_shell(&mut s, "p-a", "nu");
    set_shell(&mut s, "p-b", "bash");
    let writes = prefs_calls(&s, WsRequestType::StoreWrite);
    s.apply(failed(writes[1].0));
    s.apply(Output::Reply { call: writes[0].0, result: Ok(Some(json!({ "revision": 3 }))) });
    s.now = 101.0;
    s.prefs_save_tick(101.0);
    let writes = prefs_calls(&s, WsRequestType::StoreWrite);
    assert_eq!(writes.len(), 3);
    assert_eq!((shell(&writes[2].1, "p-a"), shell(&writes[2].1, "p-b")), (json!("nu"), json!("bash")));
    s.apply(failed(writes[2].0));
    assert_eq!(s.prefs_save_tick(101.0), Some(106.0), "its second try was not forgotten: the wait is the longer one");
}

#[test]
fn an_older_save_that_fails_does_not_repeat_a_refused_secrets_message() {
    let mut s = state(Ok(saved()));
    s.now = 100.0;
    set_shell(&mut s, "p-b", "bash");
    let (older, _) = prefs_calls(&s, WsRequestType::StoreWrite)[0];
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("a project");
    project.client.env_vars = serde_json::from_value(json!([{ "key": "KEY", "value": "hush", "isSecret": true }])).expect("a variable");
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let toasts = s.toasts.visible().len();
    s.apply(failed(older));
    assert_eq!(s.prefs_save_tick(200.0), None);
    assert_eq!(s.toasts.visible().len(), toasts);
}

#[test]
fn a_computer_in_the_background_saves_again_too() {
    let mut s = state(Ok(saved()));
    s.now = 100.0;
    set_shell(&mut s, "p-b", "bash");
    s.apply(failed(prefs_calls(&s, WsRequestType::StoreWrite)[0].0));
    let (_, wake) = s.background_tick(100.0);
    assert!(wake.is_some_and(|at| at <= 101.0), "{wake:?}");
    s.background_tick(101.0);
    assert_eq!(prefs_calls(&s, WsRequestType::StoreWrite).len(), 2);
}

#[test]
fn a_retry_waits_for_prefs_that_are_unread_without_asking_for_frames() {
    let mut s = state(Ok(saved()));
    s.now = 100.0;
    set_shell(&mut s, "p-b", "bash");
    s.apply(failed(prefs_calls(&s, WsRequestType::StoreWrite)[0].0));
    let reads = prefs_calls(&s, WsRequestType::StoreRead).len();
    s.begin();
    s.apply(failed(prefs_calls(&s, WsRequestType::StoreRead)[reads].0));
    s.session.status = Status::Live;
    assert!(s.session.sidebar.prefs_unread);
    assert_eq!(s.prefs_save_tick(200.0), None);
    assert_eq!(prefs_calls(&s, WsRequestType::StoreWrite).len(), 1);
}

#[test]
fn prefs_not_saved_for_a_refused_secret_go_with_the_next_link() {
    let mut s = state(Ok(saved()));
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("a project");
    let secret = json!([{ "key": "KEY", "value": "hush", "isSecret": true }]);
    project.client.env_vars = serde_json::from_value(secret).expect("a variable");
    // There is no host to store the secret on.
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert!(prefs_calls(&s, WsRequestType::StoreWrite).is_empty());
    assert_eq!(s.prefs_save_tick(1_000.0), None, "no timer repeats the toast");
    let toasts = s.toasts.visible().len();
    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Status::Live));
    assert!(s.toasts.visible().len() > toasts, "the new link tries it again");
}

#[test]
fn prefs_that_a_replaced_link_reads_come_back_too() {
    let mut s = state(Err(()));
    let before = prefs_calls(&s, WsRequestType::StoreRead).len();
    s.begin();
    let reads = prefs_calls(&s, WsRequestType::StoreRead);
    assert!(reads.len() > before, "a new link reads them");
    s.apply(read(reads[before].0, &saved()));
    set_shell(&mut s, "p-b", "bash");
    let (_, record) = prefs_calls(&s, WsRequestType::StoreWrite).pop().expect("saved");
    assert_eq!((shell(&record, "p-a"), shell(&record, "p-b")), (json!("zsh"), json!("bash")));
}

#[test]
fn a_move_into_a_group_is_no_reorder() {
    let moved = |event: ProjectEvent| {
        let mut s = state(Err(()));
        s.projects_step(event);
        s.session.sidebar.reordered_unread
    };
    let ids = |ids: [&str; 3]| ids.map(str::to_owned).to_vec();
    assert!(moved(ProjectEvent::ReorderProjects(ids(["p-c", "p-a", "p-b"]))));
    assert!(!moved(ProjectEvent::ReorderProjects(ids(["p-a", "p-b", "p-c"]))), "the same order");
    assert!(!moved(ProjectEvent::MoveProjectToGroup("p-b".into(), None, None)));
    assert!(!moved(ProjectEvent::SelectProject("p-b".into())));
}

#[derive(Clone, Debug)]
enum Step {
    Change(usize, usize),
    /// The host answers the oldest call for the prefs.
    Answer(bool),
    Relink,
    Wait(f64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..3usize, 0..4usize).prop_map(|(project, shell)| Step::Change(project, shell)),
        5 => prop::bool::weighted(0.5).prop_map(Step::Answer),
        1 => Just(Step::Relink),
        3 => (0.1..40.0f64).prop_map(Step::Wait),
    ]
}

/// A host with a store, and what it has answered.
struct World {
    s: State,
    store: Value,
    answered: usize,
}

impl World {
    /// Answers the oldest call for the prefs that is still out.
    fn answer(&mut self, ok: bool) -> bool {
        let ours = |c: &Command| match c {
            Command::Call { call, kind, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with(crate::sync::PREFS_KEY)) => {
                Some((*call, *kind, payload["value"]["data"].clone()))
            }
            _ => None,
        };
        let calls: Vec<_> = self.s.session.sync.sent.iter().filter_map(ours).collect();
        let Some((call, kind, data)) = calls.get(self.answered).cloned() else { return false };
        self.answered += 1;
        let reply = match kind {
            _ if !ok => failed(call),
            WsRequestType::StoreRead => read(call, &self.store),
            _ => {
                self.store = data;
                Output::Reply { call, result: Ok(Some(json!({ "revision": 3 }))) }
            }
        };
        self.s.apply(reply);
        true
    }

    fn wait(&mut self, seconds: f64) {
        self.s.now += seconds;
        let now = self.s.now;
        self.s.prefs_save_tick(now);
        self.s.sidebar_prefs_tick(now);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Whatever fails and whenever the link drops: the store never loses a field that nobody
    /// changed, and in the end holds the last change of each project.
    #[test]
    fn the_store_ends_with_the_last_changes_and_loses_nothing(read_at_boot in any::<bool>(), steps in prop::collection::vec(step(), 0..25)) {
        let s = state(if read_at_boot { Ok(saved()) } else { Err(()) });
        let answered = prefs_calls(&s, WsRequestType::StoreRead).len();
        let mut world = World { s, store: saved(), answered };
        let ids = ["p-a", "p-b", "p-c"];
        let mut last = [json!("zsh"), json!("fish"), Value::Null];
        for step in steps {
            match step {
                Step::Change(project, name) => {
                    let name = ["bash", "nu", "elvish", "pwsh"][name];
                    set_shell(&mut world.s, ids[project], name);
                    last[project] = json!(name);
                }
                Step::Answer(ok) => _ = world.answer(ok),
                Step::Relink => {
                    world.s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
                    world.s.apply(Output::Status(Status::Live));
                }
                Step::Wait(seconds) => world.wait(seconds),
            }
            for (id, old) in [("p-a", "zsh"), ("p-b", "fish")] {
                prop_assert!(!shell(&world.store, id).is_null(), "{} lost its shell {}", id, old);
            }
            prop_assert_eq!(&world.store["projects"]["p-a"]["envVars"][0]["key"], "TOKEN");
            prop_assert!(world.s.session.secrets.pending_drops.is_empty(), "no secret is deleted");
        }
        // The host is well again: one new link, and time for the retries.
        while world.answer(true) {}
        world.s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
        world.s.apply(Output::Status(Status::Live));
        for _ in 0..6 {
            while world.answer(true) {}
            world.wait(31.0);
        }
        for (id, want) in ids.iter().zip(&last) {
            prop_assert_eq!(&shell(&world.store, id), want, "{}", id);
        }
    }
}
