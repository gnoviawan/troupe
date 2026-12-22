use serde_json::json;

use super::exception::{ExceptionReport, FrontendError, FrontendFrame, MAX_FRAMES, MAX_LIST_BYTES};

const BACKTRACE: &str = "   0: std::backtrace_rs::backtrace::libunwind::trace
             at /rustc/90b35a6239c3d8bdabc530a6a0816f7ff89a0aaf/library/std/src/../../backtrace/src/backtrace/libunwind.rs:116:5
   1: termul_manager_lib::telemetry::crash::Panic::capture
             at /home/runner/work/troupe/troupe/src-tauri/src/telemetry/crash.rs:60:24
   2: std::panicking::rust_panic_with_hook
             at /rustc/90b35a6239c3d8bdabc530a6a0816f7ff89a0aaf/library/std/src/panicking.rs:841:13
   3: core::panicking::panic_fmt
             at /rustc/90b35a6239c3d8bdabc530a6a0816f7ff89a0aaf/library/core/src/panicking.rs:75:14
   4: termul_manager_lib::acp::open_project
             at /Users/alice/code/troupe/src-tauri/src/acp/mod.rs:42:9
   5: tokio::runtime::task::harness::poll
             at /Users/alice/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.47.1/src/runtime/task/harness.rs:10:3
   6: std::panicking::try
             at /rustc/90b35a6239c3d8bdabc530a6a0816f7ff89a0aaf/library/std/src/panicking.rs:500:1
";

#[test]
fn a_panic_with_home_paths_becomes_a_scrubbed_exception_list() {
    let report = ExceptionReport::panic(
        "failed to open /Users/alice/code/secret-repo/notes.md for alice@example.com",
        "/Users/alice/code/troupe/src-tauri/src/acp/mod.rs:42:9",
        BACKTRACE,
    );

    assert_eq!(
        report.exception_list(),
        json!([{
            "type": "panic",
            "value": "failed to open <home> <email>",
            "mechanism": { "handled": false, "synthetic": false },
            "stacktrace": {
                "type": "raw",
                "frames": [
                    {
                        "platform": "custom",
                        "lang": "rust",
                        "function": "std::panicking::try",
                        "filename": "rustc/library/std/src/panicking.rs",
                        "lineno": 500,
                        "colno": 1,
                        "resolved": true,
                        "in_app": false,
                    },
                    {
                        "platform": "custom",
                        "lang": "rust",
                        "function": "tokio::runtime::task::harness::poll",
                        "filename": "tokio-1.47.1/src/runtime/task/harness.rs",
                        "lineno": 10,
                        "colno": 3,
                        "resolved": true,
                        "in_app": false,
                    },
                    {
                        "platform": "custom",
                        "lang": "rust",
                        "function": "termul_manager_lib::acp::open_project",
                        "filename": "src-tauri/src/acp/mod.rs",
                        "lineno": 42,
                        "colno": 9,
                        "resolved": true,
                        "in_app": true,
                    },
                ],
            },
        }])
    );
}

#[test]
fn a_panic_without_a_backtrace_reports_its_location() {
    let report = ExceptionReport::panic("boom", "src/telemetry/mod.rs:40:9", "");

    assert_eq!(
        report.exception_list()[0]["stacktrace"]["frames"],
        json!([{
            "platform": "custom",
            "lang": "rust",
            "function": "<panic location>",
            "filename": "src/telemetry/mod.rs",
            "lineno": 40,
            "colno": 9,
            "resolved": true,
            "in_app": true,
        }])
    );
}

#[test]
fn a_deep_panic_keeps_only_the_innermost_frames() {
    let backtrace: String = (0..40)
        .map(|n| format!("  {n}: app::f{n}\n             at src/app.rs:{n}:1\n"))
        .collect();
    let report = ExceptionReport::panic("deep", "src/app.rs:0:1", &backtrace);
    let frames = report.exception_list()[0]["stacktrace"]["frames"]
        .as_array()
        .unwrap()
        .clone();

    assert_eq!(frames.len(), MAX_FRAMES);
    assert_eq!(frames[0]["function"], "app::f29");
    assert_eq!(frames[MAX_FRAMES - 1]["function"], "app::f0");
}

#[test]
fn a_frontend_error_keeps_asset_paths_and_drops_hosts() {
    let frames = [
        FrontendFrame {
            function: Some("onClick".into()),
            filename: Some("https://my.host.internal:8443/assets/index-abc.js?v=2#top".into()),
            lineno: Some(12.0),
            colno: Some(-1.0),
        },
        FrontendFrame {
            function: None,
            filename: Some("chrome-extension://abcdefghijkl/content.js".into()),
            lineno: Some(3.0),
            colno: Some(4.0),
        },
    ];
    let report = ExceptionReport::frontend(&FrontendError {
        source: Some("window.onerror"),
        error_type: Some("TypeError"),
        message:
            "Cannot read properties of undefined (reading 'x') at https://my.host.internal/api",
        frames: &frames,
    })
    .unwrap();

    assert_eq!(
        report.exception_list(),
        json!([{
            "type": "TypeError",
            "value": "Cannot read properties of undefined (reading '<redacted>') at https://<host>/api",
            "mechanism": { "handled": false, "synthetic": false },
            "stacktrace": {
                "type": "raw",
                "frames": [
                    {
                        "platform": "custom",
                        "lang": "javascript",
                        "function": "<anonymous>",
                        "filename": "chrome-extension://<host>/content.js",
                        "lineno": 3,
                        "colno": 4,
                        "resolved": true,
                        "in_app": false,
                    },
                    {
                        "platform": "custom",
                        "lang": "javascript",
                        "function": "onClick",
                        "filename": "assets/index-abc.js",
                        "lineno": 12,
                        "resolved": true,
                        "in_app": true,
                    },
                ],
            },
        }])
    );
}

#[test]
fn an_error_boundary_report_is_handled_and_may_have_no_frames() {
    let report = ExceptionReport::frontend(&FrontendError {
        source: Some("ErrorBoundary:Terminal Pane"),
        error_type: None,
        message: "render failed",
        frames: &[],
    })
    .unwrap();

    assert_eq!(
        report.exception_list(),
        json!([{
            "type": "Error",
            "value": "render failed",
            "mechanism": { "handled": true, "synthetic": false },
        }])
    );
}

#[test]
fn messages_that_quote_user_input_lose_the_quote() {
    let panic = ExceptionReport::panic(
        "byte index 3 is out of bounds of `my secret prompt`",
        "src/app.rs:1:1",
        "",
    );
    let parse = uncaught("Unexpected token 'm', \"my secret prompt\" is not valid JSON");

    assert_eq!(
        panic.exception_list()[0]["value"],
        "byte index 3 is out of bounds"
    );
    assert_eq!(
        parse.exception_list()[0]["value"],
        "Unexpected token '<redacted>', \"<redacted>\" is not valid JSON"
    );
}

fn uncaught(message: &str) -> ExceptionReport {
    ExceptionReport::frontend(&FrontendError {
        source: Some("window.onerror"),
        error_type: None,
        message,
        frames: &[],
    })
    .unwrap()
}

fn panic_value(message: &str) -> serde_json::Value {
    ExceptionReport::panic(message, "src/app.rs:1:1", "").exception_list()[0]["value"].clone()
}

#[test]
fn an_ordinary_error_log_line_is_no_exception() {
    for source in [None, Some("renderer"), Some("file-explorer"), Some("acp-store")] {
        let report = ExceptionReport::frontend(&FrontendError {
            source,
            error_type: None,
            message: "paste move failed for plan.docx",
            frames: &[],
        });
        assert!(report.is_none(), "{source:?}");
    }
}

#[test]
fn every_quoted_span_and_json_blob_in_a_message_is_redacted() {
    let cases = [
        (
            "called `Result::unwrap()` on an `Err` value: \"my secret prompt about layoffs\"",
            "called `Result::unwrap()` on an `Err` value: \"<redacted>\"",
        ),
        (
            "failed to parse {\"prompt\":\"merge Acme with Initech\",\"n\":[1,{\"a\":\"b\"}]} at 3",
            "failed to parse <redacted> at 3",
        ),
        (
            "bad reply [\"Plan the Acme acquisition\"",
            "bad reply <redacted>",
        ),
        (
            "chat \"Plan the \\\"Acme\\\" acquisition\" not found",
            "chat \"<redacted>\" not found",
        ),
        (
            "server 'Acme internal' can't start",
            "server '<redacted>' can't start",
        ),
        (
            "thread panicked: `Acme layoffs`",
            "thread panicked: `<redacted>`",
        ),
        (
            "Custom { kind: Other, error: \"acme secret\" }",
            "Custom <redacted>",
        ),
        (
            "called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound }",
            "called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound }",
        ),
        ("index [0] out of range, don't retry", "index [0] out of range, don't retry"),
    ];
    for (input, expected) in cases {
        assert_eq!(panic_value(input), expected, "panic: {input}");
        assert_eq!(uncaught(input).exception_list()[0]["value"], expected, "js: {input}");
    }
}

#[test]
fn a_report_of_wide_frames_sheds_outer_frames_to_fit_the_worker_cap() {
    let wide = "\u{65E5}".repeat(600);
    let frames: Vec<FrontendFrame> = (0..MAX_FRAMES)
        .map(|n| FrontendFrame {
            function: Some(format!("f{n}{wide}")),
            filename: Some(format!("https://app/{wide}.js")),
            lineno: Some(1.0),
            colno: Some(1.0),
        })
        .collect();
    let report = ExceptionReport::frontend(&FrontendError {
        source: Some("window.onerror"),
        error_type: Some(wide.as_str()),
        message: &"\u{1F600}".repeat(512),
        frames: &frames,
    })
    .unwrap();
    let list = report.exception_list();
    let kept = list[0]["stacktrace"]["frames"].as_array().unwrap();

    assert!(serde_json::to_vec(&list).unwrap().len() <= MAX_LIST_BYTES);
    assert!(kept.len() < MAX_FRAMES, "some frames were shed");
    let innermost = kept.last().unwrap()["function"].as_str().unwrap();
    assert!(innermost.starts_with("f0"), "the failing frame stays");
    let value = list[0]["value"].as_str().unwrap();
    assert!(value.encode_utf16().count() <= 512);
}

#[test]
fn every_rust_string_slice_panic_loses_the_quoted_string() {
    let value_of = |message: &str| {
        ExceptionReport::panic(message, "src/app.rs:1:1", "").exception_list()[0]["value"].clone()
    };

    assert_eq!(
        value_of("begin <= end (4 <= 2) when slicing `my secret prompt`"),
        "begin <= end (4 <= 2)"
    );
    assert_eq!(
        value_of(
            "byte index 2 is not a char boundary; it is inside 'é' (bytes 1..3) of `héllo secret`"
        ),
        "byte index 2 is not a char boundary"
    );
    assert_eq!(
        value_of("byte index 9 is out of bounds of `my secret`[...]"),
        "byte index 9 is out of bounds"
    );
}

#[test]
fn a_huge_message_of_unclosed_brackets_is_masked_quickly() {
    let hostile = "\u{1b}[31m ".repeat(100_000);
    let started = std::time::Instant::now();
    let value = panic_value(&hostile);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(value.as_str().unwrap().encode_utf16().count(), 512);
}

#[test]
fn a_quote_cut_off_by_the_scan_cap_is_still_masked() {
    let text = "\u{65E5}".repeat(5_000);
    assert_eq!(
        panic_value(&format!("chat \"{text}\" gone")),
        "chat \"<redacted>\""
    );
    assert_eq!(
        panic_value(&format!("can't read '{text}' given")),
        "can't read '<redacted>'"
    );
}

#[test]
fn quoted_text_in_a_frame_function_is_masked() {
    let frames = [FrontendFrame {
        function: Some("Error: chat \"secret plan\" for al".into()),
        filename: Some("devbox".into()),
        lineno: Some(22.0),
        colno: Some(5.0),
    }];
    let report = ExceptionReport::frontend(&FrontendError {
        source: Some("window.onerror"),
        error_type: None,
        message: "x",
        frames: &frames,
    })
    .unwrap();

    assert_eq!(
        report.exception_list()[0]["stacktrace"]["frames"][0]["function"],
        "Error: chat \"<redacted>\" for al"
    );
}
