//! Settings → Privacy against `PrivacyPage.tsx`: the state on screen and the request each
//! control sends.

use client::http::{HttpError, Method};
use model::privacy::copy;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::privacy::PrivacyFetch;
use crate::tests::{loaded, present, runtime_with, tap};

const ID: &str = "11111111-2222-4333-8444-555555555555";

fn view(disabled_by: Value, var: Value) -> Value {
    json!({
        "install_id": ID, "anonymous": true, "usage": "undecided", "errors": "denied",
        "noticed_at_ms": 1, "disabled_by": disabled_by, "disabled_by_var": var
    })
}

fn open_page(size: (f32, f32)) -> Runtime<State> {
    let mut s = loaded();
    s.open_settings(Some(model::privacy::PAGE));
    runtime_with(s, size)
}

fn answer(rt: &mut Runtime<State>, result: Result<Value, HttpError>) {
    let seq = rt.state.session.privacy.issued;
    rt.state.privacy_fetched(PrivacyFetch::Consent(seq), result);
    rt.update_if(|_, _| true);
    rt.frame(0.05);
    rt.frame(1.0);
}

fn says(rt: &Runtime<State>, needle: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(needle))
}

fn height(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect[3]
}

fn last_save(rt: &Runtime<State>) -> Option<Value> {
    rt.state.session.privacy.sent.iter().rev().find(|r| r.method == Method::Put).and_then(|r| r.body.clone())
}

#[test]
fn the_page_reads_consent_from_the_host_and_saves_each_change() {
    let mut rt = open_page((1280.0, 1600.0));
    assert!(says(&rt, super::LOADING));
    let read = rt.state.session.privacy.sent.first().expect("a read");
    assert_eq!((read.method, read.path.as_str()), (Method::Get, "/api/telemetry"));

    answer(&mut rt, Ok(view(Value::Null, Value::Null)));
    assert!(says(&rt, ID));
    tap(&mut rt, "telemetry-usage-switch");
    assert_eq!(last_save(&rt), Some(json!({ "usage": "denied", "noticed": true })));
    answer(&mut rt, Ok(view(Value::Null, Value::Null)));
    tap(&mut rt, "telemetry-errors-switch");
    assert_eq!(last_save(&rt), Some(json!({ "errors": "granted", "noticed": true })));
    answer(&mut rt, Ok(view(Value::Null, Value::Null)));
    tap(&mut rt, "telemetry-anonymous-switch");
    assert_eq!(last_save(&rt), Some(json!({ "anonymous": false })));
    answer(&mut rt, Ok(view(Value::Null, Value::Null)));
    tap(&mut rt, "telemetry-reset-id");
    assert_eq!(last_save(&rt), Some(json!({ "reset_install_id": true })));
}

#[test]
fn an_off_switch_locks_every_control_and_names_the_variable() {
    let mut rt = open_page((1280.0, 1600.0));
    answer(&mut rt, Ok(view(json!("env"), json!("TROUPE_TELEMETRY"))));
    assert!(says(&rt, copy("off.word")));
    assert!(says(&rt, "TROUPE_TELEMETRY=off"));
    for key in ["telemetry-anonymous-switch", "telemetry-usage-switch", "telemetry-errors-switch"] {
        tap(&mut rt, key);
    }
    assert_eq!(last_save(&rt), None);
    assert!(!present(&rt, "telemetry-reset-id") && !says(&rt, ID), "no install ID while nothing is sent");

    rt.state.privacy_reload();
    answer(&mut rt, Ok(view(json!("env"), json!("DO_NOT_TRACK"))));
    assert!(says(&rt, "DO_NOT_TRACK"));
}

#[test]
fn a_phone_gets_44_px_targets_and_a_mouse_keeps_the_small_ones() {
    for (size, touch) in [((390.0, 1600.0), true), ((1280.0, 1600.0), false)] {
        let mut rt = open_page(size);
        answer(&mut rt, Err(HttpError::Network("down".into())));
        let mut heights = vec![height(&rt, "privacy-error-retry")];
        tap(&mut rt, "privacy-error-retry");
        answer(&mut rt, Ok(view(Value::Null, Value::Null)));
        heights.extend(["telemetry-reset-id", "privacy-docs"].map(|key| height(&rt, key)));
        assert!(heights.iter().all(|h| (*h >= 44.0) == touch), "{size:?}: {heights:?}");
    }
}

#[test]
fn a_failed_read_offers_try_again_and_a_view_only_device_is_told() {
    let mut rt = open_page((390.0, 1600.0));
    answer(&mut rt, Err(HttpError::Network("down".into())));
    assert!(says(&rt, copy("error.load")));
    tap(&mut rt, "privacy-error-retry");
    answer(&mut rt, Ok(view(Value::Null, Value::Null)));
    assert!(!says(&rt, copy("error.load")));

    tap(&mut rt, "telemetry-usage-switch");
    answer(&mut rt, Err(HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "read only".into() }));
    assert!(says(&rt, copy("viewOnly")));
    let sent = rt.state.session.privacy.sent.len();
    tap(&mut rt, "telemetry-usage-switch");
    assert_eq!(rt.state.session.privacy.sent.len(), sent, "the switches are off");
}
