use rune_core::machine::Attempt;

use crate::link::{
    HANDSHAKE_S, Link, LinkEffect, LinkEvent, LinkMachine, Liveness, PROBE_S, Probe, Status,
};

fn reconnecting(fx: &[LinkEffect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, LinkEffect::Status(Status::Reconnecting { .. })))
}

fn opened(link: &mut LinkMachine, at: f64) -> Attempt {
    link.step(LinkEvent::Start, 0.0);
    let socket = link.socket().unwrap();
    link.step(LinkEvent::Opened(socket), at);
    socket
}

#[test]
fn a_slow_upgrade_does_not_extend_the_handshake_budget() {
    let mut link = LinkMachine::new(1, Liveness::Heartbeat);
    opened(&mut link, HANDSHAKE_S - 1.0);

    let fx: Vec<_> = link
        .step(LinkEvent::Tick, HANDSHAKE_S + 0.1)
        .into_iter()
        .collect();

    assert!(reconnecting(&fx), "{fx:?}");
}

#[test]
fn an_authenticate_reply_after_the_budget_does_not_go_live() {
    let mut link = LinkMachine::new(1, Liveness::Heartbeat);
    let socket = opened(&mut link, HANDSHAKE_S - 1.0);

    let fx: Vec<_> = link
        .step(LinkEvent::AuthOk(socket), HANDSHAKE_S + 8.0)
        .into_iter()
        .collect();

    assert_eq!(link.live(), None);
    assert!(reconnecting(&fx), "{fx:?}");
}

#[test]
fn a_handshake_inside_the_budget_goes_live() {
    let mut link = LinkMachine::new(1, Liveness::Heartbeat);
    let socket = opened(&mut link, HANDSHAKE_S - 1.0);

    link.step(LinkEvent::AuthOk(socket), HANDSHAKE_S - 0.5);

    assert_eq!(link.live(), Some(socket));
}

fn live(liveness: Liveness) -> (LinkMachine, Attempt) {
    let mut link = LinkMachine::new(1, liveness);
    let socket = opened(&mut link, 0.1);
    link.step(LinkEvent::AuthOk(socket), 0.2);
    (link, socket)
}

#[test]
fn a_silent_heartbeat_socket_is_probed_and_then_replaced() {
    let (mut link, _) = live(Liveness::Heartbeat);
    let mut fx = Vec::new();
    for t in 1..=40 {
        fx.extend(link.step(LinkEvent::Tick, f64::from(t)));
    }
    assert!(fx.iter().any(|e| matches!(e, LinkEffect::Ping(_))));
    assert!(reconnecting(&fx), "{fx:?}");
}

#[test]
fn a_going_away_close_waits_offline_until_start() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    let fx: Vec<_> = link
        .step(LinkEvent::HostGone(socket), 10.0)
        .into_iter()
        .collect();
    assert!(
        fx.iter()
            .any(|e| matches!(e, LinkEffect::Status(Status::HostOffline))),
        "{fx:?}"
    );
    assert!(fx.iter().any(|e| matches!(e, LinkEffect::Down)));
    assert_eq!(link.socket(), None);
    assert!(
        link.step(LinkEvent::Tick, 40.0)
            .into_iter()
            .next()
            .is_none(),
        "no backoff while the host is offline"
    );
    let again: Vec<_> = link.step(LinkEvent::Start, 41.0).into_iter().collect();
    assert!(
        again
            .iter()
            .any(|e| matches!(e, LinkEffect::Status(Status::Connecting))),
        "{again:?}"
    );
    assert!(link.socket().is_some());
}

#[test]
fn a_quiet_close_only_socket_stays_up() {
    let (mut link, socket) = live(Liveness::CloseOnly);
    let mut fx = Vec::new();
    for t in 1..=300 {
        fx.extend(link.step(LinkEvent::Tick, f64::from(t)));
    }
    assert_eq!(fx, vec![]);
    assert_eq!(link.live(), Some(socket));
}

fn probe_quiet(link: &LinkMachine) -> bool {
    matches!(
        link.state,
        Link::Live {
            probe: Probe::Quiet,
            ..
        }
    )
}

fn pinged(fx: &[LinkEffect]) -> bool {
    fx.iter().any(|e| matches!(e, LinkEffect::Ping(_)))
}

/// Opening a 100 MB chat in Rune web blocks the main thread for minutes. The
/// host kept talking; its frames wait in the browser queue behind the timer
/// that fires first. The late tick probes at once, and the queued frames
/// answer it.
#[test]
fn a_stall_then_frames_within_the_probe_keeps_the_link() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    link.step(LinkEvent::Heard(socket), 1.0);

    let fx: Vec<_> = link.step(LinkEvent::Tick, 61.0).into_iter().collect();
    assert!(!reconnecting(&fx), "{fx:?}");
    assert!(
        !probe_quiet(&link),
        "a stalled tick probes right away: {fx:?}"
    );
    link.step(LinkEvent::Heard(socket), 61.1);
    assert!(probe_quiet(&link), "a queued frame answers the probe");
    let fx: Vec<_> = link.step(LinkEvent::Tick, 66.2).into_iter().collect();

    assert!(!reconnecting(&fx), "{fx:?}");
    assert_eq!(link.live(), Some(socket));
}

/// A link that died during the stall is found within the probe window of the
/// late tick, not after a fresh silence window.
#[test]
fn a_stall_then_silence_fails_within_the_probe_window() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    link.step(LinkEvent::Heard(socket), 1.0);

    let fx: Vec<_> = link.step(LinkEvent::Tick, 61.0).into_iter().collect();
    assert!(!probe_quiet(&link), "{fx:?}");
    let fx: Vec<_> = link
        .step(LinkEvent::Tick, 61.0 + PROBE_S)
        .into_iter()
        .collect();

    assert!(reconnecting(&fx), "{fx:?}");
    assert_eq!(link.live(), None);
}

/// A hidden browser tab fires at most one timer a minute, so every tick is
/// late. With a dead socket the link fails on the first late tick past the
/// probe, not never.
#[test]
fn throttled_late_ticks_with_no_frames_fail_the_link() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    link.step(LinkEvent::Heard(socket), 1.0);

    let fx: Vec<_> = link.step(LinkEvent::Tick, 61.0).into_iter().collect();
    assert!(!probe_quiet(&link), "{fx:?}");
    assert!(!reconnecting(&fx), "{fx:?}");
    let fx: Vec<_> = link.step(LinkEvent::Tick, 121.0).into_iter().collect();

    assert!(reconnecting(&fx), "{fx:?}");
    assert_eq!(link.live(), None);
}

/// A stall that lands while a probe waits does not fail the link either.
#[test]
fn a_stall_during_a_probe_does_not_fail_the_link() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    let fx: Vec<_> = link.step(LinkEvent::Tick, 25.2).into_iter().collect();
    assert!(pinged(&fx), "{fx:?}");

    let fx: Vec<_> = link.step(LinkEvent::Tick, 90.0).into_iter().collect();
    link.step(LinkEvent::Heard(socket), 90.1);

    assert!(!reconnecting(&fx), "{fx:?}");
    assert_eq!(link.live(), Some(socket));
}

/// Ticks on schedule with no frame: the probe goes out and the link fails.
#[test]
fn true_silence_still_fails_the_link() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    link.step(LinkEvent::Heard(socket), 1.0);

    let fx: Vec<_> = link.step(LinkEvent::Tick, 26.0).into_iter().collect();
    assert!(pinged(&fx), "{fx:?}");
    let fx: Vec<_> = link.step(LinkEvent::Tick, 31.0).into_iter().collect();

    assert!(reconnecting(&fx), "{fx:?}");
    assert_eq!(link.live(), None);
}

#[test]
fn a_hidden_page_tells_the_host_and_a_shown_page_probes_at_once() {
    let (mut link, socket) = live(Liveness::Heartbeat);

    let hidden: Vec<_> = link
        .step(LinkEvent::Visibility { hidden: true }, 1.0)
        .into_iter()
        .collect();
    assert_eq!(
        hidden,
        vec![LinkEffect::Lifecycle {
            socket,
            background: true
        }]
    );
    assert!(link.hidden());

    let shown: Vec<_> = link
        .step(LinkEvent::Visibility { hidden: false }, 3.0)
        .into_iter()
        .collect();
    assert_eq!(
        shown,
        vec![
            LinkEffect::Lifecycle {
                socket,
                background: false
            },
            LinkEffect::Ping(socket),
            LinkEffect::WakeAt(3.0 + PROBE_S),
        ]
    );
}

#[test]
fn a_link_that_goes_live_while_hidden_signals_background() {
    let mut link = LinkMachine::new(1, Liveness::Heartbeat);
    assert!(
        link.step(LinkEvent::Visibility { hidden: true }, 0.0)
            .is_empty()
    );
    let socket = opened(&mut link, 0.1);

    let fx: Vec<_> = link
        .step(LinkEvent::AuthOk(socket), 0.2)
        .into_iter()
        .collect();

    assert!(
        fx.contains(&LinkEffect::Lifecycle {
            socket,
            background: true
        }),
        "{fx:?}"
    );
}

#[test]
fn a_close_only_link_sends_no_lifecycle_frames() {
    let (mut link, _) = live(Liveness::CloseOnly);
    assert!(
        link.step(LinkEvent::Visibility { hidden: true }, 1.0)
            .is_empty()
    );
    assert!(
        link.step(LinkEvent::Visibility { hidden: false }, 2.0)
            .is_empty()
    );
}

#[test]
fn a_redial_gives_up_the_socket_being_dialed_and_dials_at_once() {
    for signing_in in [false, true] {
        let mut link = LinkMachine::new(1, Liveness::CloseOnly);
        link.step(LinkEvent::Start, 0.0);
        let first = link.socket().unwrap();
        if signing_in {
            link.step(LinkEvent::Opened(first), 0.1);
        }

        let fx: Vec<_> = link.step(LinkEvent::Redial, 1.0).into_iter().collect();

        let second = link.socket().unwrap();
        assert_ne!(second, first);
        assert_eq!(
            fx,
            vec![
                LinkEffect::Close(first),
                LinkEffect::Open(second),
                LinkEffect::WakeAt(1.0 + HANDSHAKE_S),
            ]
        );
    }
}

#[test]
fn a_redial_does_not_wait_out_the_backoff() {
    let (mut link, socket) = live(Liveness::CloseOnly);
    link.step(LinkEvent::Closed(socket), 1.0);
    assert_eq!(link.socket(), None, "waiting to dial");

    let fx: Vec<_> = link.step(LinkEvent::Redial, 1.1).into_iter().collect();

    let next = link.socket().unwrap();
    assert_eq!(
        fx,
        vec![
            LinkEffect::Open(next),
            LinkEffect::WakeAt(1.1 + HANDSHAKE_S),
        ]
    );
}

#[test]
fn a_redial_leaves_a_live_link_alone() {
    let (mut link, socket) = live(Liveness::CloseOnly);

    assert!(link.step(LinkEvent::Redial, 1.0).is_empty());

    assert_eq!(link.live(), Some(socket));
}

#[test]
fn a_redial_asks_again_after_the_old_address_refused() {
    let mut link = LinkMachine::new(1, Liveness::CloseOnly);
    let socket = opened(&mut link, 0.1);
    link.step(
        LinkEvent::AuthRefused {
            socket,
            code: "UNAUTHORIZED".into(),
            message: "no".into(),
            fatal: true,
        },
        0.2,
    );
    assert_eq!(link.socket(), None, "refused");

    let fx: Vec<_> = link.step(LinkEvent::Redial, 1.0).into_iter().collect();

    let next = link.socket().unwrap();
    assert_eq!(
        fx,
        vec![
            LinkEffect::Status(Status::Connecting),
            LinkEffect::Open(next),
            LinkEffect::WakeAt(1.0 + HANDSHAKE_S),
        ]
    );
}

/// `/ws` asks the host whether the socket still lives (`Visibility`), so it keeps it.
#[test]
fn a_heartbeat_link_keeps_its_socket_when_the_page_is_back() {
    let (mut link, socket) = live(Liveness::Heartbeat);
    assert!(link.step(LinkEvent::Returned { away_s: 600.0 }, 600.0).is_empty());
    assert_eq!(link.live(), Some(socket));
}

/// How long the link waits after a socket that was up for `up` seconds drops, when four attempts failed before it.
fn wait_after_a_link_up_for(up: f64) -> f64 {
    let mut link = LinkMachine::new(1, Liveness::Heartbeat);
    link.step(LinkEvent::Start, 0.0);
    let mut now = 0.0;
    for _ in 0..4 {
        link.step(LinkEvent::Closed(link.socket().expect("an attempt")), now);
        now += 20.0;
        link.step(LinkEvent::Tick, now);
    }
    let socket = link.socket().expect("a fifth attempt");
    link.step(LinkEvent::Opened(socket), now);
    link.step(LinkEvent::AuthOk(socket), now);
    assert_eq!(link.live(), Some(socket));
    let fx = link.step(LinkEvent::Closed(socket), now + up);
    fx.into_iter()
        .find_map(|e| match e {
            LinkEffect::Status(Status::Reconnecting { delay_s, .. }) => Some(delay_s),
            _ => None,
        })
        .expect("it reconnects")
}

/// A connection that held for 20 s was a good one, so its drop reconnects at once. One that keeps dropping
/// after a few seconds keeps its longer waits.
#[test]
fn a_link_that_held_for_20_seconds_reconnects_without_the_old_long_wait() {
    for up in [21.0, 47.0] {
        let wait = wait_after_a_link_up_for(up);
        assert!(wait < 1.0, "up for {up} s: back in {wait} s");
    }
    let wait = wait_after_a_link_up_for(5.0);
    assert!(wait > 4.0, "up for 5 s only: the wait stays long, not {wait} s");
}
