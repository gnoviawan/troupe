use serde_json::json;

use super::client::ClientKind;
use super::debug_image::DebugImage;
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
        None,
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
    let report = ExceptionReport::panic("boom", "src/telemetry/mod.rs:40:9", "", None);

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
    let report = ExceptionReport::panic("deep", "src/app.rs:0:1", &backtrace, None);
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
    let report = without_source_maps(&FrontendError {
        source: Some("window.onerror"),
        error_type: Some("TypeError"),
        message:
            "Cannot read properties of undefined (reading 'x') at https://my.host.internal/api",
        frames: &frames,
        ..FrontendError::default()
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
    let report = without_source_maps(&FrontendError {
        source: Some("ErrorBoundary:Terminal Pane"),
        error_type: None,
        message: "render failed",
        frames: &[],
        ..FrontendError::default()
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
        None,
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

fn without_source_maps(error: &FrontendError<'_>) -> Option<ExceptionReport> {
    ExceptionReport::frontend(error, false)
}

fn uncaught(message: &str) -> ExceptionReport {
    without_source_maps(&FrontendError {
        source: Some("window.onerror"),
        error_type: None,
        message,
        frames: &[],
        ..FrontendError::default()
    })
    .unwrap()
}

fn panic_value(message: &str) -> serde_json::Value {
    ExceptionReport::panic(message, "src/app.rs:1:1", "", None).exception_list()[0]["value"].clone()
}

#[test]
fn an_ordinary_error_log_line_is_no_exception() {
    for source in [None, Some("renderer"), Some("file-explorer"), Some("acp-store")] {
        let report = without_source_maps(&FrontendError {
            source,
            error_type: None,
            message: "paste move failed for plan.docx",
            frames: &[],
            ..FrontendError::default()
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
    let report = without_source_maps(&FrontendError {
        source: Some("window.onerror"),
        error_type: Some(wide.as_str()),
        message: &"\u{1F600}".repeat(512),
        frames: &frames,
        ..FrontendError::default()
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
        ExceptionReport::panic(message, "src/app.rs:1:1", "", None).exception_list()[0]["value"]
            .clone()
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
    let report = without_source_maps(&FrontendError {
        source: Some("window.onerror"),
        error_type: None,
        message: "x",
        frames: &frames,
        ..FrontendError::default()
    })
    .unwrap();

    assert_eq!(
        report.exception_list()[0]["stacktrace"]["frames"][0]["function"],
        "Error: chat \"<redacted>\" for al"
    );
}

/// The `{:#}` form of a backtrace from a stripped release build.
const ADDRESSED_BACKTRACE: &str = "   0:     0x5939a3fdf80b - <std[5167731717db2e51]::backtrace::Backtrace>::create
   1:     0x5939a3fdb25d - __rustc[4b1ee1ef74718a7b]::rust_begin_unwind
   2:     0x5939a400297c - core[8c5ac2f034688f9a]::panicking::panic_bounds_check
   3:     0x5939a3fc13b5 - <termul_manager_lib[6ab68c262d61f9cf]::acp::Store>::open::<[u8; 4usize]>
   4:     0x5939a3fc0f06 - tokio::runtime::task::harness::poll::h0123456789abcdef
   5:     0x7ac47b69c874 - start_thread
                               at ./nptl/pthread_create.c:447:8
   6:                0x0 - <unknown>
";

fn own_image() -> DebugImage {
    DebugImage {
        debug_id: "eec1180a-1c32-ec49-8790-5d1c135c457e".into(),
        load_address: 0x5939_a3fa_7000,
        size: 415_402,
    }
}

#[test]
fn a_panic_in_our_own_program_carries_what_symbolication_needs() {
    let report = ExceptionReport::panic(
        "boom",
        "src/acp/mod.rs:42:9",
        ADDRESSED_BACKTRACE,
        Some(&own_image()),
    );

    assert_eq!(
        report.exception_list()[0]["stacktrace"]["frames"],
        json!([
            {
                "platform": "custom",
                "lang": "rust",
                "function": "start_thread",
                "filename": "nptl/pthread_create.c",
                "lineno": 447,
                "colno": 8,
                "resolved": true,
                "in_app": false,
            },
            {
                "platform": "native",
                "instruction_addr": "0x5939a3fc0f06",
                "lang": "rust",
                "function": "tokio::runtime::task::harness::poll",
                "resolved": false,
                "in_app": false,
            },
            {
                "platform": "native",
                "instruction_addr": "0x5939a3fc13b5",
                "lang": "rust",
                "function": "<termul_manager_lib::acp::Store>::open::<[u8; 4]>",
                "resolved": false,
                "in_app": true,
            },
        ])
    );
    assert_eq!(
        report.debug_images(),
        Some(json!([{
            "debug_id": "eec1180a-1c32-ec49-8790-5d1c135c457e",
            "image_addr": "0x5939a3fa7000",
            "image_size": 415_402,
        }]))
    );
}

#[test]
fn a_build_without_a_debug_image_reports_the_same_functions_and_no_address() {
    let report = ExceptionReport::panic("boom", "src/acp/mod.rs:42:9", ADDRESSED_BACKTRACE, None);
    let list = report.exception_list();
    let frames = list[0]["stacktrace"]["frames"].as_array().unwrap();

    let functions: Vec<_> = frames.iter().map(|frame| &frame["function"]).collect();
    assert_eq!(
        functions,
        [
            "start_thread",
            "tokio::runtime::task::harness::poll",
            "<termul_manager_lib::acp::Store>::open::<[u8; 4]>",
        ]
    );
    for frame in frames {
        assert_eq!(frame["platform"], "custom");
        assert_eq!(frame["resolved"], true);
        assert!(frame.get("instruction_addr").is_none());
    }
    assert_eq!(report.debug_images(), None);
}

#[test]
fn a_report_with_no_address_in_our_program_names_no_debug_image() {
    let elsewhere = DebugImage {
        load_address: 0x1000,
        ..own_image()
    };
    let addressed =
        ExceptionReport::panic("boom", "src/app.rs:1:1", ADDRESSED_BACKTRACE, Some(&elsewhere));
    let plain = ExceptionReport::panic("boom", "src/app.rs:1:1", "", Some(&own_image()));

    assert_eq!(addressed.debug_images(), None);
    assert_eq!(plain.debug_images(), None);
}

fn web_frames(filenames: &[&str], source_maps_uploaded: bool) -> serde_json::Value {
    let frames: Vec<FrontendFrame> = filenames
        .iter()
        .map(|filename| FrontendFrame {
            function: Some("t".into()),
            filename: Some((*filename).into()),
            lineno: Some(1.0),
            colno: Some(2048.0),
        })
        .collect();
    let error = FrontendError {
        source: Some("window.onerror"),
        error_type: None,
        message: "x",
        frames: &frames,
        ..FrontendError::default()
    };
    let report = ExceptionReport::frontend(&error, source_maps_uploaded).unwrap();
    assert_eq!(report.debug_images(), None);
    report.exception_list()[0]["stacktrace"]["frames"].clone()
}

#[test]
fn a_script_of_ours_is_keyed_by_the_asset_path_its_source_map_is_uploaded_under() {
    // The run after `assets/` looks like a token, so the filename is masked.
    let masked = "assets/highlighted-body-KQOG7T2V-k9TE3lth.js";
    let tauri_url = format!("tauri://localhost/{masked}?v=1");
    let lan_url = "http://192.168.1.4:3000/assets/index-Ab_12.js";
    let frames = web_frames(&[&tauri_url, lan_url], true);

    assert_eq!(
        frames,
        json!([
            {
                "platform": "web:javascript",
                "chunk_id": "assets/index-Ab_12.js",
                "lang": "javascript",
                "function": "t",
                "filename": "assets/index-Ab_12.js",
                "lineno": 1,
                "colno": 2048,
                "resolved": false,
                "in_app": true,
            },
            {
                "platform": "web:javascript",
                "chunk_id": masked,
                "lang": "javascript",
                "function": "t",
                "filename": "assets/<token>.js",
                "lineno": 1,
                "colno": 2048,
                "resolved": false,
                "in_app": true,
            },
        ])
    );
}

#[test]
fn a_build_that_uploads_no_source_maps_keeps_the_readable_frame() {
    assert_eq!(
        web_frames(&["tauri://localhost/assets/index-Ab_12.js"], false),
        json!([{
            "platform": "custom",
            "lang": "javascript",
            "function": "t",
            "filename": "assets/index-Ab_12.js",
            "lineno": 1,
            "colno": 2048,
            "resolved": true,
            "in_app": true,
        }])
    );
}

#[test]
fn a_name_loses_the_parts_that_only_an_addressed_backtrace_prints() {
    let cases = [
        ("cg[1f2e]::run::<3usize>", "cg::run::<3>"),
        ("<cg[1f2e]::A as cg[1f2e]::Tr<7u8>>::go", "<cg::A as cg::Tr<7>>::go"),
        ("cg::f::<-5i32, [i8; 2usize]>", "cg::f::<-5, [i8; 2]>"),
        ("cg::read_u8::<u8, usize>::{closure#0}", "cg::read_u8::<u8, usize>::{closure#0}"),
        ("cg::run::h0123456789abcdef", "cg::run"),
    ];
    for (printed, short) in cases {
        let backtrace = format!("   0:     0x1010 - {printed}\n");
        let report = ExceptionReport::panic("boom", "src/app.rs:1:1", &backtrace, None);
        let list = report.exception_list();
        assert_eq!(list[0]["stacktrace"]["frames"][0]["function"], short);
    }
}

#[test]
fn a_path_that_is_not_a_built_script_gets_no_chunk_id() {
    let long = format!("https://app/assets/{}.js", "a".repeat(201));
    let urls = [
        "https://app/assets/sub/index.js",
        "https://app/assets/my%20notes.js",
        "https://app/assets/index.css",
        "https://app/assets/.js",
        "https://app/src/main.tsx",
        "chrome-extension://abcdefghijkl/assets/index.js",
        "assets/index.js",
        long.as_str(),
    ];
    let frames = web_frames(&urls, true);

    for frame in frames.as_array().unwrap() {
        assert_eq!(frame["platform"], "custom", "{frame}");
        assert!(frame.get("chunk_id").is_none(), "{frame}");
    }
}

#[test]
fn a_rune_desktop_panic_reads_its_rust_backtrace() {
    let backtrace = "\
   0: std::panicking::rust_panic_with_hook
             at /rustc/abc/library/std/src/panicking.rs:1:1
   1: core::panicking::panic_fmt
   2: troupe_app::chat::open
             at /home/alice/troupe/apps/rune/crates/app/src/chat.rs:211:9
   3: rune::app::frame
             at /home/alice/.cargo/git/checkouts/rune-c9b8/413bddc/crates/rune/src/app.rs:9:1";
    let report = without_source_maps(&FrontendError {
        client: Some(ClientKind::RuneDesktop),
        source: Some("rune.panic"),
        message: "index out of bounds",
        location: Some("apps/rune/crates/app/src/chat.rs:211:9"),
        stack: Some(backtrace),
        ..FrontendError::default()
    })
    .unwrap();

    let exception = &report.exception_list()[0];
    assert_eq!(exception["type"], "panic");
    assert_eq!(exception["mechanism"]["handled"], false);
    let frames: Vec<_> = exception["stacktrace"]["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| {
            (
                frame["function"].as_str().unwrap(),
                frame["filename"].as_str().unwrap(),
                frame["in_app"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        frames,
        vec![
            ("rune::app::frame", "413bddc/crates/rune/src/app.rs", false),
            (
                "troupe_app::chat::open",
                "apps/rune/crates/app/src/chat.rs",
                true
            ),
        ]
    );
}

#[test]
fn a_rune_panic_without_source_frames_starts_at_its_location() {
    let wasm = [FrontendFrame {
        function: Some("wasm-function[812]".into()),
        filename: Some("https://my.host.internal/rune/pkg/troupe_web_bg.wasm".into()),
        lineno: None,
        colno: Some(4096.0),
    }];
    let location = Some("apps/rune/crates/app/src/chat.rs:211:9");
    let web = FrontendError {
        source: Some("rune.panic"),
        message: "boom",
        location,
        frames: &wasm,
        ..FrontendError::default()
    };
    let stripped = FrontendError {
        source: Some("rune.recovered-panic"),
        message: "boom",
        location,
        stack: Some("   0: <unknown>\n   1: <unknown>"),
        ..FrontendError::default()
    };

    for (error, outer, handled) in [
        (web, "wasm-function[812]", false),
        (stripped, "<unknown>", true),
    ] {
        let report = without_source_maps(&error).unwrap();
        let exception = &report.exception_list()[0];
        let frames = exception["stacktrace"]["frames"].as_array().unwrap();
        let innermost = &frames[frames.len() - 1];
        assert_eq!(innermost["filename"], "apps/rune/crates/app/src/chat.rs");
        assert_eq!(innermost["lineno"], 211);
        assert_eq!(innermost["in_app"], true);
        assert_eq!(frames[0]["function"], outer);
        assert_eq!(frames[0]["in_app"], false, "{outer}");
        assert_eq!(exception["mechanism"]["handled"], handled);
    }
}
