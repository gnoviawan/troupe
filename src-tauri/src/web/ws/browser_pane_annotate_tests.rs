#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use super::*;

fn annotation_payload() -> Value {
    json!({
        "x": 12, "y": 24, "comment": "Move this", "element": "button.primary",
        "elementPath": "main > button.primary", "kind": "feedback", "viewportWidth": 800,
        "boundingBox": { "x": 1, "y": 2, "width": 30, "height": 40 },
        "nearbyText": "page text that must not cross the socket",
        "computedStyles": { "color": "red" }
    })
}

#[test]
fn annotation_sanitizer_keeps_only_copy_and_crop_fields() {
    let out = sanitize_annotation(&annotation_payload(), "ann-1").unwrap();
    assert_eq!(out["id"], "ann-1");
    assert_eq!(out["comment"], "Move this");
    assert_eq!(out["boundingBox"]["width"].as_f64(), Some(30.0));
    assert!(out.get("nearbyText").is_none());
    assert!(out.get("computedStyles").is_none());
    assert!(out.get("url").is_none());
}

#[test]
fn annotation_sanitizer_rejects_oversized_or_malformed_input() {
    let mut bad = annotation_payload();
    bad["comment"] = json!("x".repeat(MAX_COMMENT + 1));
    assert!(sanitize_annotation(&bad, "ann").is_none());
    let mut bad = annotation_payload();
    bad["boundingBox"] = json!({ "x": 0, "y": 0, "width": f64::INFINITY, "height": 10 });
    assert!(
        sanitize_annotation(&bad, "ann").is_some(),
        "a missing valid crop box is simply omitted"
    );
}

#[test]
fn action_sanitizer_accepts_the_overlay_shapes() {
    let area = json!({ "output": serde_json::to_string(&json!({
        "kind": "screenshot_area", "rect": {"x": 1, "y": 2, "width": 30, "height": 40},
        "dpr": 2, "viewportWidth": 800
    })).unwrap() });
    let out = sanitize_action(&area).unwrap();
    assert_eq!(out["kind"], "screenshot_area");
    assert_eq!(out["rect"]["height"].as_f64(), Some(40.0));

    let guides = json!({ "output": serde_json::to_string(&json!({
        "kind": "guides_changed", "stream": "s", "revision": 2, "viewportHeight": 700,
        "guides": [{"id":"g1","axis":"vertical","positionPx":100,"deltaPx":-2,"targetSelector":"main","commented":false}]
    })).unwrap() });
    let out = sanitize_action(&guides).unwrap();
    assert_eq!(out["guides"][0]["positionPx"].as_f64(), Some(100.0));

    let removed = json!({ "output": serde_json::to_string(&json!({
        "kind": "annotations_removed", "ids": ["a", "b"]
    })).unwrap() });
    assert_eq!(
        sanitize_action(&removed).unwrap()["ids"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn outbox_items_require_the_host_nonce_and_acknowledge_valid_ones() {
    let payload = json!({
        "reqId": "r1", "nonce": "secret", "kind": "annotation", "payload": annotation_payload()
    });
    assert!(process_outbox_item(payload.clone(), "wrong").is_none());
    let (ack, item) = process_outbox_item(payload, "secret").unwrap();
    assert_eq!(ack["type"], "outbox_ack");
    assert_eq!(ack["reqId"], "r1");
    assert_eq!(ack["ok"], true);
    assert!(ack["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(item.unwrap()["kind"], "annotation");
}

#[test]
fn multiline_comment_is_preserved_byte_for_byte_and_acknowledged() {
    let comment = "First line\nSecond line\r\nThird\tline";
    let mut payload = annotation_payload();
    payload["comment"] = json!(comment);
    let out = sanitize_annotation(&payload, "ann-multiline").unwrap();
    assert_eq!(out["comment"], comment);

    let envelope = json!({
        "reqId": "r-multiline", "nonce": "secret", "kind": "annotation", "payload": payload
    });
    let (ack, item) = process_outbox_item(envelope, "secret").unwrap();
    assert_eq!(ack["ok"], true);
    assert_eq!(item.unwrap()["annotation"]["comment"], comment);
}

#[test]
fn nul_or_escape_in_a_comment_is_still_rejected() {
    for comment in ["before\0after", "before\u{1b}after"] {
        let mut payload = annotation_payload();
        payload["comment"] = json!(comment);
        assert!(sanitize_annotation(&payload, "ann-control").is_none());

        let envelope = json!({
            "reqId": "r-control", "nonce": "secret", "kind": "annotation", "payload": payload
        });
        let (ack, item) = process_outbox_item(envelope, "secret").unwrap();
        assert_eq!(ack["ok"], false);
        assert!(item.is_none());
    }
}

#[test]
fn command_size_and_clear_ids_are_bounded() {
    let mut ids = Vec::new();
    for n in 0..MAX_CLEAR_IDS + 1 {
        ids.push(format!("id-{n}"));
    }
    let command = BrowserAnnotationCommand::Clear { ids: Some(ids) };
    assert!(validate_command(&command).is_err());
    let ok = BrowserAnnotationCommand::Clear {
        ids: Some(vec!["id-1".into()]),
    };
    assert!(validate_command(&ok).is_ok());
}

#[test]
fn injection_script_carries_no_plain_nonce_marker_and_no_dom_command_bridge() {
    let script = injection_script("tab-test", "nonce-test");
    assert!(script.contains("__TERMUL_TAB_ID__"));
    assert!(
        script.contains("nonce-test"),
        "the nonce is closed over for the overlay transport, never written to window"
    );
    assert!(!script.contains("__TERMUL_AGENTATION_NONCE__"));
    // Commands no longer travel through the shared DOM: no attribute, no
    // event, no listener a page script could feed.
    for script in [script.as_str(), OVERLAY_COMMAND, OVERLAY_MOUNTED] {
        assert!(!script.contains("data-troupe-command"));
        assert!(!script.contains("troupe-annotate-command"));
        assert!(!script.contains("addEventListener('troupe"));
    }
    // The mounted check reads this world's globals, not a page-forgeable
    // element id.
    assert!(!script.contains("getElementById('termul-agentation-host')"));
}

#[test]
fn overlay_command_calls_dispatch_directly_in_the_recorded_context() {
    assert!(OVERLAY_COMMAND.contains("window.__TROUPE_ANNOTATE__"));
    assert!(OVERLAY_COMMAND.contains("api.dispatch(p.command)"));
    assert!(!OVERLAY_COMMAND.contains("setAttribute"));
    assert!(!OVERLAY_COMMAND.contains("dispatchEvent"));
    assert_ne!(ANNOTATE_WORLD, "troupe-pane-controls");
}

#[test]
fn outbox_drain_reads_the_overlay_state_never_a_dom_attribute() {
    assert!(OVERLAY_DRAIN.contains("api.drain()"));
    for dom in [
        "data-troupe-outbox",
        "getAttribute",
        "removeAttribute",
        "getElementById",
    ] {
        assert!(
            !OVERLAY_DRAIN.contains(dom),
            "drain never reads the DOM: {dom}"
        );
    }
}

#[test]
fn outbox_drain_reports_whether_focus_takes_text() {
    // Rune gates its annotate letter shortcuts (C/R/M/P/H) on this flag, as
    // React skips them in inputs, textareas and editable regions. Focus in
    // the overlay (its comment textarea) or in a frame counts as typing.
    for needle in [
        "document.activeElement",
        "shadowRoot.activeElement",
        "'termul-agentation-host'",
        "isContentEditable",
        "tag === 'INPUT'",
        "tag === 'TEXTAREA'",
        "tag === 'IFRAME'",
        "editable: editable",
    ] {
        assert!(OVERLAY_DRAIN.contains(needle), "drain focus check: {needle}");
    }

    let (items, editable) = parse_drain(json!({
        "items": [{ "reqId": "r1", "nonce": "n", "kind": "action", "payload": {} }],
        "editable": true
    }));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["reqId"], "r1");
    assert_eq!(editable, Some(true));

    let (items, editable) = parse_drain(json!({ "items": [], "editable": false }));
    assert!(items.is_empty());
    assert_eq!(editable, Some(false));

    // A malformed result yields no items and an unknown focus, so the client
    // keeps letters going to the page.
    assert_eq!(parse_drain(json!([1, 2])), (Vec::new(), None));
    assert_eq!(
        parse_drain(json!({ "items": "x", "editable": "yes" })),
        (Vec::new(), None)
    );
}

#[test]
fn a_page_forged_envelope_without_the_host_nonce_gets_no_annotation_or_ack() {
    // The nonce now lives only in the isolated world; a page script that
    // fabricates an envelope can only guess it.
    for nonce in ["", "nonce-guess", "secret "] {
        let forged = json!({
            "reqId": "forged-1", "nonce": nonce, "kind": "annotation",
            "payload": annotation_payload()
        });
        assert!(process_outbox_item(forged.clone(), "secret").is_none());
        assert!(overflow_ack(&forged, "secret").is_none());
    }
    let real = json!({
        "reqId": "ov-1", "nonce": "secret", "kind": "annotation",
        "payload": annotation_payload()
    });
    let (ack, item) = process_outbox_item(real, "secret").unwrap();
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["reqId"], "ov-1");
    assert!(item.is_some());
}

#[test]
fn wrap_agentation_toolbar_script_passes_nonce_via_closure_only() {
    let wrapped = wrap_agentation_toolbar_script("/* bundle */", Some("nonce-xyz"));
    assert!(wrapped.starts_with("(function(__troupeBridgeNonce){"));
    assert!(wrapped.ends_with("})(\"nonce-xyz\");"));
    assert!(!wrapped.contains("window.__TERMUL_AGENTATION_NONCE__"));

    let no_nonce = wrap_agentation_toolbar_script("/* bundle */", None);
    assert!(no_nonce.ends_with("})(null);"));
}
