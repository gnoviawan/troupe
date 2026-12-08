//! `PlanPanel`'s motion and reopen rule in the app: a plan the host sends slides 4 px down into
//! place, its entries rise in on an 80 ms stagger, reduced motion lands both at once, and a new
//! plan opens a plan the reader folded. Each plan comes in as the host's `/ws` event.

use client::ws::Output;
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType};

use crate::State;
use crate::tests::{present, tap};

/// The app as a window runs it (`App::headless_runtime` with the real `poll`): a commit no
/// input caused animates only because the host's update asked for it (`host_motion`).
fn chat(reduced: bool) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(Output::Reply {
        call: 8,
        result: Ok(None),
    });
    s.install_new_chat("chat-1", "agent-1");
    s.workspace.step(model::workspace::Event::AddAgentChatTab(
        "chat-1".into(),
        None,
    ));
    let mut slot = Some(s);
    let spec = AppSpec {
        poll: Some(crate::poll),
        ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, crate::view)
    };
    let mut rt = App::new(spec)
        .init(move || slot.take().expect("one state"))
        .headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(reduced);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// The host sends `entries` as the session's plan; the first frame of the commit runs.
fn send_plan(rt: &mut Runtime<State>, entries: Value) {
    let payload = json!({ "sessionId": "chat-1", "plan": { "entries": entries } });
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent {
            sid: Some("chat-1".into()),
            seq: 0,
            kind: WsEventType::PlanUpdate,
            payload: payload.clone(),
        }));
        true
    });
    rt.frame(0.0);
}

fn first_plan() -> Value {
    json!([
        { "content": "Read the router", "status": "completed" },
        { "content": "Write the tests", "status": "in_progress" },
        { "content": "Fix the bug", "status": "pending" },
        { "content": "Ship it", "status": "pending" },
    ])
}

const DOCK: &str = "plan-dock-chat-1";

fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .0[1]
}

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .1
}

#[test]
fn a_plan_from_the_host_slides_down_into_place() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    rt.frame(0.03);
    let (early, faded) = (top(&rt, DOCK), opacity(&rt, DOCK));
    settle(&mut rt);
    let rest = top(&rt, DOCK);
    assert!(
        early < rest - 0.5,
        "the card starts above its place: {early} vs {rest}"
    );
    assert!(faded < 1.0, "and fades in: {faded}");
    assert_eq!(opacity(&rt, DOCK), 1.0);
}

#[test]
fn the_entries_rise_in_on_a_stagger() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    rt.frame(0.1);
    let first = opacity(&rt, "plan-item-chat-1-content:Read the router");
    let fourth = opacity(&rt, "plan-item-chat-1-content:Ship it");
    assert!(first > 0.0, "the first entry is on its way: {first}");
    assert_eq!(fourth, 0.0, "the fourth waits its 240 ms");
    settle(&mut rt);
    assert_eq!(opacity(&rt, "plan-item-chat-1-content:Ship it"), 1.0);
}

#[test]
fn reduced_motion_lands_the_plan_at_once() {
    let mut rt = chat(true);
    send_plan(&mut rt, first_plan());
    rt.frame(0.03);
    let (early, shown) = (top(&rt, DOCK), opacity(&rt, DOCK));
    let entry = opacity(&rt, "plan-item-chat-1-content:Ship it");
    settle(&mut rt);
    assert_eq!(early, top(&rt, DOCK), "no slide");
    assert_eq!(shown, 1.0, "no fade");
    assert_eq!(entry, 1.0, "no stagger");
}

#[test]
fn a_new_plan_opens_a_plan_the_reader_folded() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    settle(&mut rt);
    assert!(present(&rt, "plan-body-chat-1"), "a new plan starts open");
    tap(&mut rt, "plan-toggle-chat-1");
    settle(&mut rt);
    assert!(!present(&rt, "plan-body-chat-1"), "the reader folded it");

    send_plan(
        &mut rt,
        json!([
            { "content": "Read the router", "status": "completed" },
            { "content": "Write the tests", "status": "completed" },
            { "content": "Fix the bug", "status": "in_progress" },
        ]),
    );
    settle(&mut rt);
    assert!(
        !present(&rt, "plan-body-chat-1"),
        "an in-place update keeps the fold"
    );

    send_plan(
        &mut rt,
        json!([{ "content": "Profile the build", "status": "pending" }]),
    );
    settle(&mut rt);
    assert!(present(&rt, "plan-body-chat-1"), "a new plan opens again");
}

#[test]
fn the_body_folds_on_the_accordion_glide() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    settle(&mut rt);
    let height = |rt: &Runtime<State>| rt.presented("plan-chat-1").expect("the card is drawn").0[3];
    let (open, bar) = (
        height(&rt),
        rt.presented("plan-toggle-chat-1").expect("the bar").0[3],
    );
    tap(&mut rt, "plan-toggle-chat-1");
    let shutting = height(&rt);
    assert!(
        shutting < open - 1.0 && shutting > bar + 1.0,
        "the card shuts over time: {bar} < {shutting} < {open}"
    );
    settle(&mut rt);
    assert!((height(&rt) - bar).abs() < 1.5, "then shows only the bar");
    tap(&mut rt, "plan-toggle-chat-1");
    let opening = height(&rt);
    assert!(
        opening > bar + 1.0 && opening < open - 1.0,
        "and opens over time: {bar} < {opening} < {open}"
    );
}

fn card_height(rt: &Runtime<State>) -> f32 {
    rt.presented("plan-chat-1").expect("the card is drawn").0[3]
}

/// Sends `entries` from the host, then samples the card's height every 1/120 s for 0.4 s.
/// `[i]` is at `(i + 1) / 120` s.
fn send_and_sample(rt: &mut Runtime<State>, entries: Value) -> Vec<f32> {
    send_plan(rt, entries);
    (0..48)
        .map(|_| {
            rt.frame(1.0 / 120.0);
            card_height(rt)
        })
        .collect()
}

/// How far the sampled heights stray from `CHAT_COLLAPSE` (250 ms, `cubic-bezier(0.22, 1, 0.36,
/// 1)`) between `from` and `to`, as a share of the travel.
fn off_tween(hs: &[f32], from: f32, to: f32) -> f32 {
    let ease = rune::Easing::cubic(0.22, 1.0, 0.36, 1.0);
    hs.iter()
        .enumerate()
        .map(|(i, h)| {
            let p = ((i + 1) as f32 / 120.0 / 0.25).min(1.0);
            ((h - from) / (to - from) - ease.eval(p)).abs()
        })
        .fold(0.0, f32::max)
}

fn finished_plan() -> Value {
    json!([
        { "content": "Read the router", "status": "completed" },
        { "content": "Write the tests", "status": "completed" },
        { "content": "Fix the bug", "status": "completed" },
        { "content": "Ship it", "status": "completed" },
    ])
}

#[test]
fn a_plan_the_host_finishes_folds_on_the_250ms_accordion_tween() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    settle(&mut rt);
    let (open, bar) = (
        card_height(&rt),
        rt.presented("plan-toggle-chat-1").expect("the bar").0[3],
    );
    let hs = send_and_sample(&mut rt, finished_plan());
    let shut = card_height(&rt);
    assert!(!present(&rt, "plan-body-chat-1"), "a finished plan folds");
    assert!(
        open - shut > 40.0 && (shut - bar).abs() < 1.5,
        "to its bar: {open} -> {shut}"
    );
    let off = off_tween(&hs, open, shut);
    assert!(
        off < 0.04,
        "the card folds on cubic-bezier(0.22, 1, 0.36, 1) over 250 ms (off by {off}): {hs:?}"
    );
    assert!((hs[29] - shut).abs() < 0.01, "and lands at 250 ms: {hs:?}");
}

#[test]
fn a_new_plan_from_the_host_opens_on_the_250ms_accordion_tween() {
    let mut rt = chat(false);
    send_plan(&mut rt, first_plan());
    settle(&mut rt);
    tap(&mut rt, "plan-toggle-chat-1");
    settle(&mut rt);
    let shut = card_height(&rt);
    let next = json!([
        { "content": "Profile the build", "status": "pending" },
        { "content": "Cache the deps", "status": "pending" },
        { "content": "Trim the binary", "status": "pending" },
    ]);
    let hs = send_and_sample(&mut rt, next);
    settle(&mut rt);
    let open = card_height(&rt);
    assert!(present(&rt, "plan-body-chat-1"), "a new plan opens");
    assert!(open - shut > 40.0, "the card grows: {shut} -> {open}");
    let off = off_tween(&hs, shut, open);
    assert!(
        off < 0.04,
        "the card opens on cubic-bezier(0.22, 1, 0.36, 1) over 250 ms (off by {off}): {hs:?}"
    );
    assert!((hs[29] - open).abs() < 0.01, "and lands at 250 ms: {hs:?}");
}

#[test]
fn reduced_motion_folds_a_finished_plan_at_once() {
    let mut rt = chat(true);
    send_plan(&mut rt, first_plan());
    settle(&mut rt);
    let open = card_height(&rt);
    let hs = send_and_sample(&mut rt, finished_plan());
    assert!(
        open - hs[0] > 40.0 && hs.iter().all(|h| *h == hs[0]),
        "the card lands folded at once: {open} -> {hs:?}"
    );
}
