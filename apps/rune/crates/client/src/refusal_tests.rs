//! Every refusal settles the call that asked, with the details the host sent. The frames are
//! the protocol fixtures, which the host's own tests compare with what its handlers write.

use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::reconnect_tests::Host;
use crate::ws::{Command, Output};

const CALL: u64 = 7;

/// A connected client that waits for the answer to one ledgered `kind`.
fn waiting(kind: WsRequestType) -> Host {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Call {
        call: CALL,
        kind,
        payload: json!({}),
        ledgered: true,
    });
    host
}

/// Answers the `kind` that waits with `frame` and returns the refusal its caller got.
fn refused(host: &mut Host, kind: WsRequestType, mut frame: Value) -> Option<WsError> {
    frame["id"] = host.request(kind.as_str())["id"].clone();
    host.frame(frame)
        .into_iter()
        .find_map(|output| match output {
            Output::Reply { call: CALL, result } => result.err(),
            _ => None,
        })
}

#[test]
fn every_refusal_with_details_reaches_its_caller_whole() {
    let entries: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../crates/troupe-protocol/fixtures/handwritten.json"
    ))
    .unwrap();
    let mut codes = Vec::new();
    for entry in entries {
        let err = &entry["frame"]["err"];
        if entry["file"] != "ws-reply.json" || err["details"].is_null() {
            continue;
        }
        let name = entry["name"].as_str().unwrap();
        let request = name.split('.').next().unwrap();
        let kind = WsRequestType::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str() == request)
            .unwrap_or_else(|| panic!("{name} names no request"));
        let mut host = waiting(kind);
        let error = refused(&mut host, kind, entry["frame"].clone())
            .unwrap_or_else(|| panic!("{name}: the call still waits"));
        assert_eq!(serde_json::to_value(&error).unwrap(), *err, "{name}");
        assert_eq!(
            error.project_busy().is_some(),
            error.code == "project_busy",
            "{name}"
        );
        codes.push(error.code);
    }
    for code in ["project_busy", "REVISION_CONFLICT", "VALIDATION_ERROR"] {
        assert!(codes.iter().any(|c| c == code), "no fixture for {code}");
    }
}

#[test]
fn a_reply_no_type_reads_still_settles_its_call() {
    let kind = WsRequestType::CrewRoutineSave;
    // The code and message are used when they can be read.
    let coded = json!({ "ok": "no", "err": { "code": "NEW_CODE", "message": "why", "x": 1 } });
    let error = refused(&mut waiting(kind), kind, coded).unwrap();
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("NEW_CODE", "why")
    );

    // Without them nobody knows whether the command ran.
    for frame in [
        json!({}),
        json!({ "ok": false, "err": "no" }),
        json!({ "ok": 1 }),
    ] {
        let error = refused(&mut waiting(kind), kind, frame.clone())
            .unwrap_or_else(|| panic!("{frame}: the call still waits"));
        assert_eq!(error.code, "outcome_unknown", "{frame}");
    }
}

#[test]
fn a_frame_that_answers_nothing_settles_nothing() {
    let kind = WsRequestType::CrewRoutineSave;
    let mut host = waiting(kind);
    assert!(
        host.frame(json!({ "id": "someone-else", "ok": 1 }))
            .is_empty()
    );
    // A typed frame may carry the id of a request, as a watch frame does.
    let id = host.request(kind.as_str())["id"].clone();
    assert!(
        host.frame(json!({ "id": id, "type": "unknown" }))
            .is_empty()
    );
    let error = refused(&mut host, kind, json!({ "ok": 1 })).unwrap();
    assert_eq!(error.code, "outcome_unknown");
}
