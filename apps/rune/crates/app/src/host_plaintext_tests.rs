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
fn a_completed_reply_other_than_e2ee_only_allows_plaintext() {
    assert_eq!(
        probe_verdict(&Ok(json!({ "status": "ok" }))),
        Some(PlaintextHttp::Allowed)
    );
    assert_eq!(
        probe_verdict(&refused(403, "FORBIDDEN")),
        Some(PlaintextHttp::Allowed)
    );
    assert_eq!(
        probe_verdict(&refused(503, "HOST_OFFLINE")),
        Some(PlaintextHttp::Allowed)
    );
    assert_eq!(
        probe_verdict(&Err(HttpError::Network("HTTP 502".into()))),
        Some(PlaintextHttp::Allowed)
    );
    assert_eq!(
        probe_verdict(&refused(403, "E2EE_ONLY")),
        Some(PlaintextHttp::Refused)
    );
    assert_eq!(
        probe_verdict(&Err(HttpError::Network("connection refused".into()))),
        None
    );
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
    assert!(matches!(gate.admit(read("/c")), Admit::Refuse(_)));
}

#[test]
fn a_probe_with_no_reply_lets_the_edge_decide_and_does_not_probe_again() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit(read("/a")),
        Admit::Hold { probe: true }
    ));
    assert_eq!(
        gate.settle(&Err(HttpError::Network("timed out".into())))
            .len(),
        1
    );
    assert!(
        matches!(gate.admit(read("/b")), Admit::Send(_)),
        "no probe before every request"
    );
    gate.learn(&refused(403, "E2EE_ONLY"));
    assert!(
        matches!(gate.admit(read("/c")), Admit::Refuse(_)),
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
        Admit::Refuse(_)
    ));
}

#[test]
fn an_allowed_verdict_set_from_the_fleet_does_not_expire_on_its_own() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Allowed);
    assert!(matches!(
        gate.admit_at(read("/a"), ALLOWED_TTL_MS * 10.0),
        Admit::Send(_)
    ));
}
