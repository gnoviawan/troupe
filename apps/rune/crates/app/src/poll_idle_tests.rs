use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;

use client::ws::Output;
use rune::{App, AppSpec, Env, Runtime, Tx};
use serde_json::json;

use crate::poll_probe::{self, Probe};
use crate::{State, view};

#[derive(Default)]
struct Polls {
    changed: Vec<Option<&'static str>>,
    allocations: Vec<u64>,
    ticks: BTreeMap<&'static str, u64>,
    waits: Vec<(usize, f64)>,
}

thread_local! {
    static POLLS: RefCell<Polls> = RefCell::new(Polls::default());
}

fn counted_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    poll_probe::take();
    let before = poll_probe::allocations();
    let changed = crate::poll(s, now, tx);
    let allocations = poll_probe::allocations() - before;
    let probe: Probe = poll_probe::take();
    POLLS.with(|polls| {
        let mut polls = polls.borrow_mut();
        polls.changed.push(changed.then_some(probe.first_changed.unwrap_or("?")));
        polls.allocations.push(allocations);
        for (name, n) in probe.ticks {
            *polls.ticks.entry(name).or_default() += n;
        }
        polls.waits = probe.waits;
    });
    changed
}

/// Alpha shown with one settled chat open in its tab, driven by the app's own poll.
fn idle_chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    crate::tests::with_history(&mut s, "chat-1");
    s.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(counted_poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn an_idle_frame_changes_nothing_and_allocates_little() {
    let mut rt = idle_chat();
    for _ in 0..120 {
        rt.frame(0.016);
    }
    POLLS.with(|polls| *polls.borrow_mut() = Polls::default());
    for _ in 0..30 {
        rt.frame(0.016);
    }
    let polls = POLLS.with(|polls| std::mem::take(&mut *polls.borrow_mut()));
    let mut ranked: Vec<_> = polls.ticks.iter().filter(|(_, n)| **n > 0).collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1));
    let mut report = format!(
        "poll-idle: {} polls, changed by {:?}, allocations per poll {:?}, waits {:?}, next wake {:?}\n",
        polls.changed.len(),
        polls.changed,
        polls.allocations,
        polls.waits,
        rt.next_wake()
    );
    for (name, n) in ranked {
        report.push_str(&format!("poll-idle tick {name}: {n}\n"));
    }
    let _ = std::io::stderr().write_all(report.as_bytes());
}
