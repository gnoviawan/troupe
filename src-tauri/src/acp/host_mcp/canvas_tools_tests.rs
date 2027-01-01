use std::sync::mpsc::Receiver;
use std::time::Duration;

use base64::Engine as _;

use super::*;
use crate::acp::host_mcp::canvas::CanvasCallFrame;
use crate::acp::host_mcp::gateway_harness::{mount_renderer, Harness};

const PDF: &[u8] = b"%PDF-1.7 two pages";

/// A canvas whose editor answers every command as `file.exportFramesPdf` does.
fn canvas() -> (Harness, ChildConfig, Receiver<CanvasCallFrame>) {
    let (harness, mut configs) = Harness::new(&[("sess-1", Some("proj-1"))]);
    let data = base64::engine::general_purpose::STANDARD.encode(PDF);
    let seen = mount_renderer(&harness.router(), "conn-a", "proj-1", 1, move |_| {
        Some(Ok(
            json!({"format": "pdf", "pages": 2, "data": data}).to_string()
        ))
    });
    (harness, configs.remove(0), seen)
}

fn export(harness: &Harness, config: &ChildConfig, arguments: Value) -> (bool, String) {
    let called = call_tool(config.clone(), "export".to_string(), arguments);
    let result = serde_json::to_value(harness.runtime.block_on(called)).unwrap();
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    (result["isError"] == true, text.to_string())
}

fn sent(seen: &Receiver<CanvasCallFrame>) -> Option<Value> {
    std::iter::from_fn(|| seen.recv_timeout(Duration::from_millis(500)).ok())
        .find(|frame| frame.method == "engine.execute")
        .map(|frame| serde_json::from_str(&frame.params).unwrap())
}

#[test]
fn frames_pdf_writes_one_pdf_of_a_page_into_the_project() {
    let (harness, config, seen) = canvas();
    let (failed, text) = export(
        &harness,
        &config,
        json!({"framesPdf": true, "page": "18446744073709551615", "path": "out/deck.pdf",
               "format": "PDF", "cmyk": true, "bleed": "3mm", "ids": null}),
    );

    assert!(!failed, "{text}");
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({"format": "pdf", "pages": 2, "path": "out/deck.pdf", "bytes": PDF.len()})
    );
    assert_eq!(
        std::fs::read(harness.cwd.join("out/deck.pdf")).unwrap(),
        PDF
    );
    assert_eq!(
        sent(&seen),
        Some(json!({"command": "file.exportFramesPdf", "params": {
            "page": u64::MAX, "cmyk": true, "bleed": "3mm"
        }}))
    );
}

#[test]
fn frames_pdf_without_a_path_answers_the_file() {
    let (harness, config, seen) = canvas();
    let (failed, text) = export(&harness, &config, json!({"framesPdf": true}));

    assert!(!failed, "{text}");
    let reply: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(reply["pages"], 2);
    assert!(reply["data"].is_string());
    assert_eq!(
        sent(&seen),
        Some(json!({"command": "file.exportFramesPdf", "params": {}}))
    );
}

#[test]
fn frames_pdf_refuses_what_it_would_ignore() {
    let (harness, config, seen) = canvas();
    for (arguments, says) in [
        (json!({"framesPdf": true, "ids": [4]}), "`ids`"),
        (json!({"framesPdf": true, "format": "png"}), "`format`"),
        (json!({"framesPdf": true, "page": "Cover"}), "not a page id"),
        (json!({"framesPdf": true, "path": 4}), "`path`"),
        (json!({"framesPdf": "yes"}), "`framesPdf`"),
        (json!({"page": 4}), "`page`"),
    ] {
        let (failed, text) = export(&harness, &config, arguments);
        assert!(failed && text.contains(says), "{says}: {text}");
    }
    assert_eq!(sent(&seen), None);
}

#[test]
fn an_export_without_frames_pdf_goes_to_figcraft() {
    let (harness, config, seen) = canvas();
    export(
        &harness,
        &config,
        json!({"framesPdf": false, "ids": [4], "format": "pdf"}),
    );

    assert_eq!(
        sent(&seen),
        Some(json!({"command": "file.export", "params": {"ids": [4], "format": "pdf"}}))
    );
}

/// The options that go along must be ones the pinned engine reads.
#[test]
fn the_pinned_engine_makes_a_page_per_frame() {
    let mut engine = figcraft_mcp::Headless::new();
    for x in [0, 200] {
        engine
            .call(
                "engine.execute",
                json!({"command": "node.create", "params": {
                    "type": "frame", "x": x, "width": 100, "height": 100
                }}),
            )
            .unwrap();
    }
    let mut arguments = json!({"framesPdf": true, "cmyk": true, "bleed": "3mm",
        "cropMarks": true, "bleedMarks": true});
    let params = take_frames_pdf(&mut arguments).unwrap();
    let reply = engine
        .call(
            "engine.execute",
            json!({"command": EXPORT_FRAMES_PDF, "params": params}),
        )
        .unwrap();

    assert_eq!(reply["pages"], 2);
}
