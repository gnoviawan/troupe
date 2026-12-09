//! A missing older-page route reads the full transcript once. A failed full
//! read stays an error. A failed page read stays an error too.

use client::ws::Command;
use model::acp::window::PayloadRead;
use model::acp::Effect;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::tests::showing_alpha;
use crate::State;

fn older(session: &str) -> Effect {
    Effect::ReadSessionPayload {
        session_id: session.into(),
        read: PayloadRead::Older { count: 50 },
    }
}

fn err(code: &str, message: &str) -> WsError {
    WsError {
        code: code.into(),
        message: message.into(),
        details: None,
    }
}

fn payload_reads(s: &State) -> Vec<WsRequestType> {
    s.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { kind, .. }
                if matches!(
                    kind,
                    WsRequestType::GetSessionPayload | WsRequestType::GetSessionPayloadBefore
                ) =>
            {
                Some(*kind)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_missing_page_route_reads_the_full_transcript_once() {
    let mut s = showing_alpha();
    for (session, code, message) in [
        (
            "sess-old",
            "not_implemented",
            "`get_session_payload_before` is not implemented by this server",
        ),
        (
            "sess-view",
            "forbidden",
            "`get_session_payload_before` requires write capability; this connection is view-only",
        ),
        ("sess-unsup", "unsupported", "persisted history is unavailable"),
    ] {
        let before = payload_reads(&s);
        s.history_payload_read(older(session), true, Err(err(code, message)));
        let mut after = payload_reads(&s);
        assert_eq!(
            after.split_off(before.len()),
            vec![WsRequestType::GetSessionPayload],
            "{code} falls back to the full transcript"
        );
        assert!(!s.chat.acp.older_failed(session), "{code} has not failed yet");

        let before = payload_reads(&s);
        s.history_payload_read(
            older(session),
            false,
            Err(err("unsupported", "persisted history is unavailable")),
        );
        assert_eq!(payload_reads(&s), before, "{code} does not send the full read again");
        assert!(s.chat.acp.older_failed(session), "{code} keeps the failed full read");
    }
}

#[test]
fn a_failed_page_read_stays_an_error() {
    let mut s = showing_alpha();
    let before = payload_reads(&s);
    s.history_payload_read(
        older("sess-fail"),
        true,
        Err(err("unsupported", "failed to read session payload page")),
    );
    assert_eq!(payload_reads(&s), before);
    assert!(s.chat.acp.older_failed("sess-fail"));
}

#[test]
fn a_forbidden_reply_that_is_not_a_missing_route_stays_an_error() {
    let mut s = showing_alpha();
    let before = payload_reads(&s);
    s.history_payload_read(older("sess-deny"), true, Err(err("forbidden", "not allowed")));
    assert_eq!(payload_reads(&s), before);
    assert!(s.chat.acp.older_failed("sess-deny"));
}
