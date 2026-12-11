//! The agent overlay comes on while the agent works in the browser and
//! goes off when it lets go: turn end, Stop, idle, or the user's setting.

use std::sync::Arc;

use serde_json::json;

use super::super::ports::PolicyStore;
use super::super::test_support::InMemoryPolicyStore;
use super::super::tests::{harness_parts, tab_of, webview2_like, FakeEngine, Harness};
use super::super::HostServices;
use crate::acp::browser_policy::AppPolicyOp;
use crate::browser_automation::core::ports::{
    ConsentOption, PermissionRequest, PortFuture, TicketOutcome, TicketRequest,
};
use crate::browser_automation::engine::Support;
use crate::browser_automation::BrowserHost;

struct AllowAll;

impl PermissionRequest for AllowAll {
    fn request(
        &self,
        _ticket: TicketRequest,
        _wait: std::time::Duration,
    ) -> PortFuture<'_, TicketOutcome> {
        Box::pin(async { TicketOutcome::Answered(ConsentOption::AllowSession) })
    }

    fn cancel_session(&self, _session_id: &str) {}
}

fn harness() -> (Harness, Arc<InMemoryPolicyStore>) {
    let policy = Arc::new(InMemoryPolicyStore::opening_sites_unasked());
    let services = HostServices {
        permissions: Arc::new(AllowAll),
        policy: policy.clone(),
        project_of: Arc::new(|_| "p1".to_string()),
        root_of: Arc::new(|_| None),
    };
    (
        harness_parts(
            FakeEngine::new(webview2_like()),
            false,
            services,
            Support::Trusted,
        ),
        policy,
    )
}

fn switches(h: &Harness) -> Vec<(String, bool)> {
    h.engine.overlay_switches.lock().clone()
}

async fn open_tab(h: &Harness) -> String {
    let reply = h
        .call_as("s1", "new_tab", json!({ "url": "https://example.com/" }))
        .await;
    assert_eq!(reply["ok"], true, "{reply}");
    tab_of(&reply)
}

#[tokio::test]
async fn a_browser_call_shows_the_overlay_and_the_turn_ending_hides_it() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), true)),
        "the agent's call shows it"
    );

    let before = switches(&h).len();
    let again = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(again["ok"], true, "{again}");
    assert_eq!(
        switches(&h).len(),
        before,
        "the same document is not switched on twice"
    );

    h.host.turn_ended("s1");
    h.settle_events().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab, false)),
        "the turn ended: off"
    );
}

#[tokio::test]
async fn stop_hides_the_overlay_and_a_refused_call_does_not_bring_it_back() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.host.stop("s1");
    h.settle_events().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), false)),
        "Stop: off"
    );

    let before = switches(&h).len();
    let refused = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(refused["ok"], false, "{refused}");
    h.settle_events().await;
    assert!(
        switches(&h)[before..].iter().all(|(_, on)| !on),
        "a stopped session never switches on: {:?}",
        switches(&h)
    );
}

#[tokio::test]
async fn the_setting_keeps_the_overlay_off_and_turning_it_off_hides_a_live_one() {
    let (h, policy) = harness();
    let tab = open_tab(&h).await;
    assert_eq!(switches(&h).last(), Some(&(tab.clone(), true)));

    policy
        .apply_app(0, AppPolicyOp::SetShowAgentOverlay(false))
        .await
        .expect("the switch saves");
    h.host.overlay_policy_changed().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), false)),
        "turned off: hidden at once"
    );

    let next = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(next["ok"], true, "{next}");
    assert!(
        !switches(&h).iter().skip(1).any(|(_, on)| *on),
        "with the setting off no call switches it on: {:?}",
        switches(&h)
    );

    policy
        .apply_app(1, AppPolicyOp::SetShowAgentOverlay(true))
        .await
        .expect("the switch saves");
    h.host.overlay_policy_changed().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab, true)),
        "back on while the agent still works"
    );
}

#[tokio::test]
async fn a_loaded_page_shows_the_overlay_only_while_the_agent_works() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.host.turn_ended("s1");
    h.settle_events().await;

    let before = switches(&h).len();
    h.host.overlay_tab_loaded(&tab);
    h.settle_events().await;
    assert_eq!(
        switches(&h).len(),
        before,
        "a reload after the turn stays dark"
    );

    let call = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(call["ok"], true, "{call}");
    let before = switches(&h).len();
    h.host.overlay_tab_loaded(&tab);
    h.settle_events().await;
    assert_eq!(
        switches(&h)[before..],
        [(tab, true)],
        "a page loaded mid-work gets it"
    );
}

#[tokio::test(start_paused = true)]
async fn the_overlay_goes_off_once_the_agent_stops_using_the_browser() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    tokio::time::sleep(crate::browser_automation::budgets::OVERLAY_IDLE / 2).await;
    let call = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(call["ok"], true, "{call}");
    tokio::time::sleep(crate::browser_automation::budgets::OVERLAY_IDLE / 2).await;
    h.settle_events().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), true)),
        "a later call keeps it on"
    );

    tokio::time::sleep(crate::browser_automation::budgets::OVERLAY_IDLE).await;
    h.settle_events().await;
    assert_eq!(switches(&h).last(), Some(&(tab, false)), "idle: off");
}

#[tokio::test]
async fn a_late_on_that_raced_the_turn_ending_is_undone() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.engine.overlay_switches.lock().clear();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *h.engine.overlay_gate.lock() = Some(gate.clone());
    let host = h.host.clone();
    let racing = tab.clone();
    let task = tokio::spawn(async move { host.sync_tab(&racing, "s1", true).await });
    // The "on" is in flight when the turn ends, and the release's own "off"
    // has already landed: only the compensating "off" can undo the late "on".
    while !switches(&h).contains(&(tab.clone(), true)) {
        tokio::task::yield_now().await;
    }
    {
        let mut state = h.host.overlay.lock();
        *state.releases.entry("s1".to_string()).or_default() += 1;
        state.live.remove("s1");
    }
    gate.add_permits(16);
    task.await.unwrap();
    h.settle_events().await;
    let log = switches(&h);
    let on = log.iter().position(|s| *s == (tab.clone(), true)).unwrap();
    assert!(
        log[on + 1..]
            .iter()
            .filter(|(t, _)| *t == tab)
            .all(|(_, on)| !on),
        "after the late on, only offs: {log:?}"
    );
    assert_eq!(log.last(), Some(&(tab.clone(), false)), "{log:?}");
    assert!(!h.host.overlay.lock().tabs.contains_key(&tab), "known off");
}

/// A call still running when the turn ends does not switch the overlay
/// back on when it finishes; the next call does.
#[tokio::test]
async fn a_call_that_outlives_the_turn_does_not_bring_the_overlay_back() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    let released_at = h.host.overlay_call_started("s1");
    h.host.turn_ended("s1");
    h.settle_events().await;
    assert_eq!(switches(&h).last(), Some(&(tab.clone(), false)));

    let before = switches(&h).len();
    let deadline =
        crate::browser_automation::budgets::Deadline::after(std::time::Duration::from_secs(5));
    h.host
        .overlay_call_finished("s1", released_at, deadline)
        .await;
    h.settle_events().await;
    assert_eq!(switches(&h).len(), before, "the late call stays dark");
    assert!(!h.host.overlay.lock().live.contains("s1"));

    let next = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(next["ok"], true, "{next}");
    assert_eq!(
        switches(&h).last(),
        Some(&(tab, true)),
        "a call in the next turn shows it"
    );
}

/// One session's turn ending leaves another working session's overlay on.
#[tokio::test]
async fn another_session_s_release_does_not_hide_a_working_session() {
    let (h, _) = harness();
    let a = open_tab(&h).await;
    let reply = h
        .call_as("s2", "new_tab", json!({ "url": "https://example.org/" }))
        .await;
    assert_eq!(reply["ok"], true, "{reply}");
    let b = tab_of(&reply);

    h.engine.overlay_switches.lock().clear();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *h.engine.overlay_gate.lock() = Some(gate.clone());
    let host = h.host.clone();
    let racing = a.clone();
    let task = tokio::spawn(async move { host.sync_tab(&racing, "s1", true).await });
    // s1's "on" is in flight when s2's turn ends.
    while !switches(&h).contains(&(a.clone(), true)) {
        tokio::task::yield_now().await;
    }
    h.host.overlay_release("s2", "turn_ended");
    gate.add_permits(16);
    task.await.unwrap();
    h.settle_events().await;
    let log = switches(&h);
    assert!(log.contains(&(b, false)), "s2's tab goes dark: {log:?}");
    assert!(
        !log.contains(&(a.clone(), false)),
        "s1's tab is never switched off: {log:?}"
    );
    assert_eq!(
        log.iter().rev().find(|(t, _)| *t == a),
        Some(&(a, true)),
        "{log:?}"
    );
    assert!(h.host.overlay.lock().live.contains("s1"));
}

/// An idle timer from before a teardown never hides the overlay of a
/// session reopened with the same id.
#[tokio::test(start_paused = true)]
async fn an_old_idle_timer_does_not_hide_a_reopened_session() {
    let (h, _) = harness();
    let _old = open_tab(&h).await;
    h.host.overlay_forget("s1");
    tokio::time::sleep(crate::browser_automation::budgets::OVERLAY_IDLE * 8 / 9).await;
    let tab = open_tab(&h).await;
    tokio::time::sleep(
        crate::browser_automation::budgets::OVERLAY_IDLE / 9 + std::time::Duration::from_secs(1),
    )
    .await;
    h.settle_events().await;
    assert_eq!(
        switches(&h).last(),
        Some(&(tab, true)),
        "{:?}",
        switches(&h)
    );
    assert!(h.host.overlay.lock().live.contains("s1"));
}

/// With the effect off, calls send no switch to tabs that are not showing it.
#[tokio::test]
async fn with_the_effect_off_calls_send_no_redundant_switches() {
    let (h, policy) = harness();
    policy
        .apply_app(0, AppPolicyOp::SetShowAgentOverlay(false))
        .await
        .expect("the switch saves");
    let _tab = open_tab(&h).await;
    let before = switches(&h).len();
    for _ in 0..3 {
        let call = h.call_as("s1", "snapshot", json!({})).await;
        assert_eq!(call["ok"], true, "{call}");
    }
    assert_eq!(switches(&h).len(), before, "{:?}", switches(&h));
}

/// A retry after a setting change cannot outlive a release that lands while
/// the retry is in flight: whatever races, the last switch is off.
#[tokio::test]
async fn a_retried_on_is_undone_when_the_turn_ends_during_it() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.engine.overlay_switches.lock().clear();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *h.engine.overlay_gate.lock() = Some(gate.clone());
    let host = h.host.clone();
    let racing = tab.clone();
    let task = tokio::spawn(async move { host.sync_tab(&racing, "s1", true).await });
    let wait_for = |n: usize| {
        let h = &h;
        async move {
            while h.engine.overlay_switches.lock().len() < n {
                tokio::task::yield_now().await;
            }
        }
    };
    // First "on" in flight: a setting change (still on) invalidates it.
    wait_for(1).await;
    h.host.overlay.lock().generation += 1;
    gate.add_permits(1);
    // The retry "on" in flight: the turn ends, with its own "off" already
    // landed.
    wait_for(2).await;
    {
        let mut state = h.host.overlay.lock();
        *state.releases.entry("s1".to_string()).or_default() += 1;
        state.live.remove("s1");
    }
    gate.add_permits(16);
    task.await.unwrap();
    let log = switches(&h);
    assert_eq!(
        log[..2],
        [(tab.clone(), true), (tab.clone(), true)],
        "{log:?}"
    );
    assert_eq!(
        log.last(),
        Some(&(tab.clone(), false)),
        "the retry is undone: {log:?}"
    );
    assert!(!h.host.overlay.lock().tabs.contains_key(&tab), "known off");
}

/// The reply does not wait past its deadline, but the sync it started is
/// never cut short: an "on" that lands after the turn ended is still undone.
#[tokio::test]
async fn a_sync_that_outlives_the_reply_still_undoes_a_late_on() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.host.turn_ended("s1");
    h.settle_events().await;
    h.engine.overlay_switches.lock().clear();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *h.engine.overlay_gate.lock() = Some(gate.clone());

    let released_at = h.host.overlay_call_started("s1");
    let deadline =
        crate::browser_automation::budgets::Deadline::after(std::time::Duration::from_millis(1));
    h.host
        .overlay_call_finished("s1", released_at, deadline)
        .await;
    assert_eq!(
        switches(&h),
        [(tab.clone(), true)],
        "the reply returned with the on in flight"
    );
    {
        let mut state = h.host.overlay.lock();
        *state.releases.entry("s1".to_string()).or_default() += 1;
        state.live.remove("s1");
    }
    gate.add_permits(16);
    for _ in 0..64 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), false)),
        "{:?}",
        switches(&h)
    );
    assert!(!h.host.overlay.lock().tabs.contains_key(&tab));
}

/// An "off" that failed is not taken for a known off: the next call sends
/// it again.
#[tokio::test]
async fn a_failed_off_is_sent_again() {
    let (h, policy) = harness();
    let tab = open_tab(&h).await;
    policy
        .apply_app(0, AppPolicyOp::SetShowAgentOverlay(false))
        .await
        .expect("the switch saves");
    *h.engine.overlay_fail_next.lock() = true;
    h.host.overlay_policy_changed().await;
    assert_eq!(switches(&h).last(), Some(&(tab.clone(), false)));

    let before = switches(&h).len();
    let call = h.call_as("s1", "snapshot", json!({})).await;
    assert_eq!(call["ok"], true, "{call}");
    assert_eq!(
        switches(&h)[before..],
        [(tab.clone(), false)],
        "the off goes out again"
    );
    assert!(!h.host.overlay.lock().tabs.contains_key(&tab));
}

/// An "off" that lands after the session started working again does not
/// leave its overlay hidden.
#[tokio::test]
async fn a_late_off_does_not_hide_a_session_that_works_again() {
    let (h, _) = harness();
    let tab = open_tab(&h).await;
    h.engine.overlay_switches.lock().clear();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *h.engine.overlay_gate.lock() = Some(gate.clone());
    h.host.turn_ended("s1");
    while !switches(&h).contains(&(tab.clone(), false)) {
        tokio::task::yield_now().await;
    }
    // A call of the next turn finished while the "off" was in flight.
    h.host.overlay.lock().live.insert("s1".to_string());
    gate.add_permits(16);
    for _ in 0..64 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        switches(&h).last(),
        Some(&(tab.clone(), true)),
        "{:?}",
        switches(&h)
    );
    let mark = h.host.overlay.lock().tabs.get(&tab).copied();
    assert!(matches!(mark, Some(super::TabMark::On(_))), "{mark:?}");
}
