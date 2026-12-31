//! `PlanPanel`'s timed motion, measured through the toolkit's runtime: the body's open and close
//! move the card's height on `CHAT_COLLAPSE` (250 ms, `cubic-bezier(0.22, 1, 0.36, 1)`), and a
//! status change pops the new mark in with `iconPop` (opacity and scale together, 250 ms
//! `easeInOut`).

use model::acp;
use model::acp::types::PlanEntry;
use rune::{Cx, El, Easing, Env, Runtime};
use serde_json::json;

use super::plan::panel;
use super::{Lenses, Reader};
use crate::base::shimmer_text::sync_reduced_motion;

struct NoIds;

impl model::Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::new()
    }
}

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    entries: Vec<PlanEntry>,
    still: bool,
}

fn lenses() -> Lenses<S> {
    Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            acp::step(&mut s.acp, e, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, _, _, _, size| crate::agent_icon::bot(t, size),
        session_glyph: |_, t, _, size| crate::agent_icon::bot(t, size),
        edit_message: |_: &mut S, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_: &mut S, _| {},
        worktree_card: |_, _, _| None,
        select: |_: &mut S, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_: &mut S, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_: &mut S, _| false,
        chat_scope: |_, _| None,
        exit_select: |_: &mut S| {},
    }
}

fn plan(items: &[(&str, &str)]) -> Vec<PlanEntry> {
    items.iter().map(|(content, status)| serde_json::from_value(json!({ "content": content, "status": status })).expect("an entry")).collect()
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    // The app syncs the window's setting at the top of each build.
    sync_reduced_motion(s.still);
    let t = theme::tokens("termul", true);
    let collapsed = s.reader.plan_collapsed("c1", false, false);
    let opened = |id: &str| s.reader.is_plan_entry_open("c1", id);
    rune::col().w_full().h_full().child(panel(t, "c1", &s.entries, collapsed, &opened, false, lenses()))
}

fn runtime(entries: Vec<PlanEntry>, still: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { entries, still, ..S::default() }, view, (1000.0, 700.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(still);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn height(rt: &Runtime<S>) -> f32 {
    find(rt, "plan-c1").expect("the card").rect[3]
}

/// Presses `key`, then samples the card's height every 1/120 s for 0.4 s. `[i]` is at `(i + 1) / 120` s.
fn press_and_sample(rt: &mut Runtime<S>, key: &str) -> Vec<f32> {
    let e = find(rt, key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    (0..48).map(|_| {
        rt.frame(1.0 / 120.0);
        height(rt)
    })
    .collect()
}

/// How far the sampled heights stray from `CHAT_COLLAPSE` between `from` and `to`, as a share of the travel.
fn off_tween(hs: &[f32], from: f32, to: f32) -> f32 {
    let ease = Easing::cubic(0.22, 1.0, 0.36, 1.0);
    hs.iter()
        .enumerate()
        .map(|(i, h)| {
            let p = ((i + 1) as f32 / 120.0 / 0.25).min(1.0);
            ((h - from) / (to - from) - ease.eval(p)).abs()
        })
        .fold(0.0, f32::max)
}

#[test]
fn the_body_opens_and_shuts_on_the_250ms_accordion_tween() {
    let mut rt = runtime(plan(&[("A", "pending"), ("B", "pending"), ("C", "pending")]), false);
    let open = height(&rt);
    let hs = press_and_sample(&mut rt, "plan-toggle-c1");
    let shut = height(&rt);
    assert!(open - shut > 40.0, "the press shuts the body: {open} -> {shut}");
    let off = off_tween(&hs, open, shut);
    assert!(off < 0.04, "the card shuts on cubic-bezier(0.22, 1, 0.36, 1) over 250 ms (off by {off}): {hs:?}");
    assert!((hs[29] - shut).abs() < 0.01, "and lands at 250 ms: {hs:?}");

    let hs = press_and_sample(&mut rt, "plan-toggle-c1");
    let off = off_tween(&hs, shut, open);
    assert!(off < 0.04, "the card opens on the same tween (off by {off}): {hs:?}");
    assert!((hs[29] - open).abs() < 0.01, "and lands at 250 ms: {hs:?}");
}

#[test]
fn reduced_motion_opens_and_shuts_the_body_at_once() {
    let mut rt = runtime(plan(&[("A", "pending"), ("B", "pending")]), true);
    let open = height(&rt);
    let hs = press_and_sample(&mut rt, "plan-toggle-c1");
    assert!(open - hs[0] > 40.0 && hs.iter().all(|h| *h == hs[0]), "the card lands shut at once: {open} -> {hs:?}");
}

#[test]
fn a_status_change_pops_the_new_mark_in_with_opacity_and_scale_over_250ms() {
    let mut rt = runtime(plan(&[("A", "pending"), ("B", "pending")]), false);
    // Server data, not input.
    rt.update_if(|s, _| {
        s.entries = plan(&[("A", "completed"), ("B", "pending")]);
        true
    });
    let key = "plan-item-c1-content:A-status-completed";
    rt.frame(0.0);
    assert!(find(&rt, "plan-item-c1-content:A-status-pending").is_none(), "the old mark goes at once");
    rt.frame(1.0 / 120.0);
    let start = find(&rt, key).expect("the new mark");
    assert!(start.opacity < 0.2 && start.scale < 0.97, "it starts faded and small: opacity {} scale {}", start.opacity, start.scale);
    for _ in 0..14 {
        rt.frame(1.0 / 120.0);
    }
    let mid = find(&rt, key).expect("the new mark");
    assert!(mid.opacity > 0.3 && mid.opacity < 0.9, "half way the fade is half done: {}", mid.opacity);
    assert!(mid.scale > 0.96 && mid.scale < 1.0, "and so is the scale: {}", mid.scale);
    let rise = (mid.opacity - start.opacity) / (1.0 - start.opacity);
    let grow = (mid.scale - start.scale) / (1.0 - start.scale);
    assert!((rise - grow).abs() < 0.1, "opacity and scale move together: {rise} vs {grow}");
    for _ in 0..15 {
        rt.frame(1.0 / 120.0);
    }
    let at = find(&rt, key).expect("the new mark");
    assert!(at.loop_phase.is_some_and(|p| p > 0.999), "it lands at 250 ms: {:?}", at.loop_phase);
    assert!(at.opacity > 0.999 && at.scale > 0.999, "opacity and scale both land: {} {}", at.opacity, at.scale);
    rt.frame(1.0 / 120.0);
    let end = find(&rt, key).expect("the new mark");
    assert_eq!(end.loop_phase, Some(1.0), "and holds");
    assert_eq!((end.opacity, end.scale), (1.0, 1.0));
    let more: Vec<bool> = (0..4).map(|_| rt.frame(1.0 / 60.0)).collect();
    assert!(more.iter().skip(1).all(|m| !m), "no frames after it ends: {more:?}");
    assert_eq!(rt.wake_deadline(), None, "nothing asks to wake");
}

#[test]
fn reduced_motion_shows_a_new_status_mark_whole() {
    let mut rt = runtime(plan(&[("A", "pending")]), true);
    rt.update_if(|s, _| {
        s.entries = plan(&[("A", "completed")]);
        true
    });
    rt.frame(1.0 / 60.0);
    let mark = find(&rt, "plan-item-c1-content:A-status-completed").expect("the new mark");
    assert_eq!(mark.loop_phase, None, "no pop under reduced motion");
    assert_eq!((mark.opacity, mark.scale), (1.0, 1.0));
}

fn detailed(names: &[&str]) -> Vec<PlanEntry> {
    let entry = |name: &&str| serde_json::from_value(json!({ "content": name, "status": "pending", "detail": format!("about {name}") })).expect("an entry");
    names.iter().map(entry).collect()
}

/// The agent puts its steps in another order, or adds one.
#[test]
fn an_open_entry_stays_open_when_the_list_moves_around_it() {
    let mut rt = runtime(detailed(&["First", "Second"]), true);
    let shown = |rt: &Runtime<S>, name: &str| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(&format!("plan-item-c1-content:{name}-detail")));
    rt.click("plan-entry-0");
    settle(&mut rt);
    assert!(shown(&rt, "First") && !shown(&rt, "Second"));
    for list in [&["Second", "First"][..], &["New", "Second", "First"], &["First", "First"]] {
        rt.update(|s, _| s.entries = detailed(list));
        settle(&mut rt);
        assert!(shown(&rt, "First") && !shown(&rt, "Second"), "{list:?}");
        let open = rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("plan-item-c1-") && k.ends_with("-detail"))).count();
        assert_eq!(open, 1, "a twin is another entry: {list:?}");
    }
}
