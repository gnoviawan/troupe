use client::http::{HttpError, HttpRequest};
use serde_json::json;

use super::*;

fn refused(status: u16, code: &str) -> Result<Value, HttpError> {
    Err(HttpError::Refused {
        status,
        code: code.into(),
        message: String::new(),
    })
}

fn read(path: &str) -> Held {
    Held::Request(HttpRequest::get(path), Fetch::FolderEmpty(path.into()))
}

#[test]
fn only_a_2xx_allows_plaintext_and_only_e2ee_only_refuses_it() {
    assert_eq!(
        probe_verdict(&Ok(json!({ "status": "ok" }))),
        Some(PlaintextHttp::Allowed)
    );
    assert_eq!(
        probe_verdict(&refused(403, "E2EE_ONLY")),
        Some(PlaintextHttp::Refused)
    );
    // An expired Connect session, another refusal, an error status or no reply is not
    // evidence that the edge forwards plaintext.
    for inconclusive in [
        refused(401, "UNAUTHORIZED"),
        refused(403, "FORBIDDEN"),
        refused(503, "HOST_OFFLINE"),
        Err(HttpError::Network("HTTP 502".into())),
        Err(HttpError::Network("connection refused".into())),
    ] {
        assert_eq!(probe_verdict(&inconclusive), None, "{inconclusive:?}");
    }
}

fn refusal_code(admit: &Admit) -> Option<&str> {
    match admit {
        Admit::Refuse(_, HttpError::Refused { code, .. }) => Some(code.as_str()),
        _ => None,
    }
}

#[test]
fn an_unknown_route_holds_requests_behind_one_probe() {
    let mut gate = PlaintextGate::default();
    assert!(gate.set(PlaintextHttp::Unknown).is_empty());
    assert!(matches!(
        gate.admit(read("/a")),
        Admit::Hold { probe: true }
    ));
    assert!(
        matches!(gate.admit(read("/b")), Admit::Hold { probe: false }),
        "one probe at a time"
    );
    let released = gate.settle(&refused(403, "E2EE_ONLY"));
    assert_eq!(released.len(), 2);
    assert_eq!(gate.verdict(), PlaintextHttp::Refused);
    assert_eq!(refusal_code(&gate.admit(read("/c"))), Some(E2EE_ONLY_CODE));
}

#[test]
fn an_inconclusive_probe_sends_nothing_and_backs_off_before_asking_again() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit_at(read("/a"), 0.0),
        Admit::Hold { probe: true }
    ));
    let released = gate.settle_at(&refused(503, "HOST_OFFLINE"), 0.0);
    assert_eq!(released.len(), 1);
    assert_eq!(gate.verdict(), PlaintextHttp::Unknown);
    // The held request is refused, retryably, when admitted again; so is the next one.
    for held in released {
        assert_eq!(
            refusal_code(&gate.admit_at(held, 0.0)),
            Some(RELAY_ADMISSION_UNKNOWN_CODE)
        );
    }
    assert_eq!(
        refusal_code(&gate.admit_at(read("/b"), PROBE_BACKOFF_MIN_MS - 1.0)),
        Some(RELAY_ADMISSION_UNKNOWN_CODE),
        "no probe before every request"
    );
    // After the back-off the relay is asked again.
    assert!(matches!(
        gate.admit_at(read("/c"), PROBE_BACKOFF_MIN_MS),
        Admit::Hold { probe: true }
    ));
    gate.settle_at(
        &Err(HttpError::Network("timed out".into())),
        PROBE_BACKOFF_MIN_MS,
    );
    assert_eq!(
        refusal_code(&gate.admit_at(read("/d"), PROBE_BACKOFF_MIN_MS * 3.0 - 1.0)),
        Some(RELAY_ADMISSION_UNKNOWN_CODE),
        "the back-off doubles"
    );
    gate.learn(&refused(403, "E2EE_ONLY"));
    assert_eq!(
        refusal_code(&gate.admit_at(read("/e"), PROBE_BACKOFF_MIN_MS * 3.0)),
        Some(E2EE_ONLY_CODE),
        "the edge's refusal settles it"
    );
}

#[test]
fn the_bare_health_probe_is_never_held() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    let health = Held::Request(HttpRequest::get("/health"), Fetch::HostHealth);
    assert!(matches!(gate.admit(health), Admit::Send(_)));
}

#[test]
fn a_probed_allowed_verdict_expires_so_e2ee_only_turned_on_later_is_honored() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit_at(read("/a"), 0.0),
        Admit::Hold { probe: true }
    ));
    let released = gate.settle_at(&Ok(serde_json::json!({ "ok": true })), 0.0);
    assert_eq!(released.len(), 1);
    assert!(matches!(
        gate.admit_at(read("/b"), ALLOWED_TTL_MS - 1.0),
        Admit::Send(_)
    ));

    // Past the TTL the next request waits for a fresh probe instead of going out.
    assert!(matches!(
        gate.admit_at(read("/c"), ALLOWED_TTL_MS),
        Admit::Hold { probe: true }
    ));
    let released = gate.settle_at(&refused(403, "E2EE_ONLY"), ALLOWED_TTL_MS);
    assert_eq!(released.len(), 1);
    assert!(matches!(
        gate.admit_at(read("/d"), ALLOWED_TTL_MS + 1.0),
        Admit::Refuse(..)
    ));
}

#[test]
fn a_route_off_the_relay_stays_allowed() {
    // Only routes off a Connect relay are set `Allowed` directly; a relay is always asked.
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Allowed);
    assert!(matches!(
        gate.admit_at(read("/a"), ALLOWED_TTL_MS * 10.0),
        Admit::Send(_)
    ));
}

#[test]
fn a_fleet_listing_never_lifts_a_refusal_the_edge_gave() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    let _ = gate.admit_at(read("/a"), 0.0);
    let _ = gate.settle_at(&refused(403, "E2EE_ONLY"), 0.0);
    assert!(gate.fleet_update(PlaintextHttp::Unknown).is_none());
    assert!(gate.fleet_update(PlaintextHttp::Allowed).is_none());
    assert_eq!(refusal_code(&gate.admit_at(read("/b"), 1.0)), Some(E2EE_ONLY_CODE));

    // The same for a refusal learned from a real request on a probed-allowed route.
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    let _ = gate.admit_at(read("/a"), 0.0);
    let _ = gate.settle_at(&Ok(json!({ "ok": true })), 0.0);
    gate.learn(&refused(403, "E2EE_ONLY"));
    assert!(gate.fleet_update(PlaintextHttp::Unknown).is_none());
    assert_eq!(refusal_code(&gate.admit_at(read("/b"), 1.0)), Some(E2EE_ONLY_CODE));

    // A refusal the fleet made is lifted when the owner turns E2EE-only off: ask again.
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Refused);
    assert!(gate.fleet_update(PlaintextHttp::Unknown).is_some());
    assert!(matches!(gate.admit_at(read("/c"), 1.0), Admit::Hold { probe: true }));
}

#[test]
fn a_fleet_listing_does_not_extend_a_probed_allowed_past_its_ttl() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    let _ = gate.admit_at(read("/a"), 0.0);
    let _ = gate.settle_at(&Ok(json!({ "ok": true })), 0.0);
    assert!(gate.fleet_update(PlaintextHttp::Unknown).is_none(), "the probe's answer stands");
    assert!(matches!(gate.admit_at(read("/b"), 1.0), Admit::Send(_)));
    assert!(
        matches!(gate.admit_at(read("/c"), ALLOWED_TTL_MS), Admit::Hold { probe: true }),
        "the TTL still lapses"
    );
    // E2EE-only turned on in the fleet refuses at once.
    let released = gate.fleet_update(PlaintextHttp::Refused).expect("changed");
    assert_eq!(released.len(), 1, "the held request goes by the new verdict");
}

#[test]
fn a_web_image_through_the_relay_waits_for_the_plaintext_verdict() {
    let image = || Held::WebImage("https://example.com/cat.png".into());
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(gate.admit_at(image(), 0.0), Admit::Hold { probe: true }));
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Refused);
    match gate.admit_at(image(), 0.0) {
        Admit::Refuse(Held::WebImage(url), HttpError::Refused { code, .. }) => {
            assert_eq!(url, "https://example.com/cat.png");
            assert_eq!(code, E2EE_ONLY_CODE);
        }
        other => panic!("expected the image kept off the relay, got {other:?}"),
    }
}

#[test]
fn the_e2ee_only_refusal_says_what_is_unavailable() {
    match e2ee_only_refusal() {
        HttpError::Refused { status, message, .. } => {
            assert_eq!(status, 403);
            assert_eq!(
                message,
                "This computer only accepts end-to-end encrypted connections, so file and git actions are unavailable through the Troupe Connect relay"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_probe_answer_superseded_by_a_newer_verdict_settles_nothing() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(gate.admit_at(read("/a"), 0.0), Admit::Hold { probe: true }));
    let asked = gate.probe_generation();
    // The fleet turns E2EE-only on while /health is out.
    let released = gate.fleet_update(PlaintextHttp::Refused).expect("changed");
    assert_eq!(released.len(), 1);
    // The late 2xx must not reopen plaintext.
    assert!(gate.settle_probe_at(asked, &Ok(json!({ "ok": true })), 1.0).is_empty());
    assert_eq!(refusal_code(&gate.admit_at(read("/b"), 2.0)), Some(E2EE_ONLY_CODE));

    // An uninterrupted probe still releases its own waiters.
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    let _ = gate.admit_at(read("/a"), 0.0);
    let asked = gate.probe_generation();
    assert_eq!(gate.settle_probe_at(asked, &Ok(json!({ "ok": true })), 1.0).len(), 1);
    assert_eq!(gate.verdict(), PlaintextHttp::Allowed);
}

#[test]
fn an_edge_refusal_expires_so_e2ee_only_turned_off_is_honored() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit_at(read("/a"), 0.0),
        Admit::Hold { probe: true }
    ));
    gate.settle_at(&refused(403, "E2EE_ONLY"), 0.0);
    assert_eq!(
        refusal_code(&gate.admit_at(read("/b"), REFUSED_TTL_MS - 1.0)),
        Some(E2EE_ONLY_CODE)
    );
    // Past the TTL the relay is asked again, and its new answer stands.
    assert!(matches!(
        gate.admit_at(read("/c"), REFUSED_TTL_MS),
        Admit::Hold { probe: true }
    ));
    gate.settle_at(&Ok(json!({ "status": "ok" })), REFUSED_TTL_MS);
    assert!(matches!(
        gate.admit_at(read("/d"), REFUSED_TTL_MS),
        Admit::Send(_)
    ));

    // A refusal a real request got expires the same way.
    gate.learn_at(&refused(403, "E2EE_ONLY"), 100_000.0);
    assert_eq!(
        refusal_code(&gate.admit_at(read("/e"), 100_000.0 + REFUSED_TTL_MS - 1.0)),
        Some(E2EE_ONLY_CODE)
    );
    assert!(matches!(
        gate.admit_at(read("/f"), 100_000.0 + REFUSED_TTL_MS),
        Admit::Hold { probe: true }
    ));
}

#[test]
fn a_401_probe_answers_unauthorized_until_the_connect_session_changes() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit_at(read("/a"), 0.0),
        Admit::Hold { probe: true }
    ));
    gate.settle_at(&refused(401, "UNAUTHORIZED"), 0.0);
    assert_eq!(
        refusal_code(&gate.admit_at(read("/b"), 1.0)),
        Some("UNAUTHORIZED")
    );

    // Signing in again asks the relay at once instead of waiting out the back-off.
    gate.connect_session_changed();
    assert!(matches!(
        gate.admit_at(read("/c"), 1.0),
        Admit::Hold { probe: true }
    ));
}

#[test]
fn requests_held_for_one_relay_are_asked_again_when_the_route_moves_to_another() {
    use crate::host::Host;
    const FIRST: &str = "https://relay-1.example.com/v1/relay/host-1";
    const SECOND: &str = "https://relay-2.example.com/v1/relay/host-1";
    let ok = || Ok(json!({ "status": "ok" }));
    let mut host = Host::quiet_for("host-1", FIRST);
    host.set_plaintext_http(PlaintextHttp::Unknown);
    host.request(HttpRequest::get("/a"), Fetch::FolderEmpty("/a".into()));
    let first_probe = host.probe_tag();

    host.move_to("host-1", SECOND);
    host.set_plaintext_http(PlaintextHttp::Unknown);
    assert_eq!(host.asked("/health"), [FIRST, SECOND]);

    // The first relay's answer says nothing about the second.
    host.answer((first_probe, ok()));
    host.fetched();
    assert!(host.asked("/a").is_empty());

    host.answer((host.probe_tag(), ok()));
    host.fetched();
    assert_eq!(host.asked("/a"), [SECOND]);
}

#[test]
fn a_relay_the_link_left_cannot_refuse_the_direct_address() {
    use crate::host::Host;
    const RELAY: &str = "https://relay.example.com/v1/relay/host-1";
    const LAN: &str = "http://192.168.1.20:8080";
    let mut host = Host::quiet_for("host-1", RELAY);
    host.set_plaintext_http(PlaintextHttp::Unknown);
    host.request(HttpRequest::get("/a"), Fetch::FolderEmpty("/a".into()));
    let probe = host.probe_tag();

    host.move_to("host-1", LAN);
    host.set_plaintext_http(PlaintextHttp::Allowed);
    // The relay answers the probe and a request sent to it only now.
    for late in [probe, Fetch::FolderEmpty("/b".into())] {
        host.answer((late, refused(403, E2EE_ONLY_CODE)));
    }
    host.fetched();

    host.request(HttpRequest::get("/c"), Fetch::FolderEmpty("/c".into()));
    assert_eq!(host.asked("/c"), [LAN]);
}
