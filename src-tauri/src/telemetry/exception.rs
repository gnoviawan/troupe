use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::scrub::{self, Scrubbed};

/// The innermost frames kept; a batch must stay under the Worker's 256 KB.
pub const MAX_FRAMES: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Javascript,
}

impl Lang {
    fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Javascript => "javascript",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    lang: Lang,
    function: Scrubbed,
    filename: Option<Scrubbed>,
    lineno: Option<u32>,
    colno: Option<u32>,
    in_app: bool,
}

impl Frame {
    fn to_wire(&self) -> Value {
        let mut frame = Map::new();
        frame.insert("platform".into(), "custom".into());
        frame.insert("lang".into(), self.lang.as_str().into());
        frame.insert("function".into(), self.function.as_str().into());
        if let Some(filename) = &self.filename {
            frame.insert("filename".into(), filename.as_str().into());
        }
        if let Some(lineno) = self.lineno {
            frame.insert("lineno".into(), lineno.into());
        }
        if let Some(colno) = self.colno {
            frame.insert("colno".into(), colno.into());
        }
        frame.insert("resolved".into(), true.into());
        frame.insert("in_app".into(), self.in_app.into());
        Value::Object(frame)
    }
}

/// One error as PostHog's `$exception` carries it. Every string in it is
/// [`Scrubbed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionReport {
    error_type: Scrubbed,
    message: Scrubbed,
    handled: bool,
    /// Outermost call first and the failing frame last, the order PostHog reads.
    frames: Vec<Frame>,
}

impl ExceptionReport {
    /// A Rust panic. `backtrace` is the `Display` text of a std backtrace.
    pub fn panic(message: &str, location: &str, backtrace: &str) -> Self {
        let mut frames: Vec<Frame> = rust_frames(backtrace);
        if frames.is_empty() {
            frames.extend(location_frame(location));
        }
        Self {
            error_type: scrub::message("panic"),
            message: scrub::message(message),
            handled: false,
            frames: outermost_first(frames),
        }
    }

    pub fn frontend(error: &FrontendError<'_>) -> Self {
        let frames = error.frames.iter().map(web_frame).collect();
        let uncaught = error
            .source
            .is_some_and(|source| source == "window.onerror" || source == "unhandledrejection");
        Self {
            error_type: scrub::message(error.error_type.unwrap_or("Error")),
            message: scrub::message(error.message),
            handled: !uncaught,
            frames: outermost_first(frames),
        }
    }

    pub fn exception_list(&self) -> Value {
        let mut exception = Map::new();
        exception.insert("type".into(), self.error_type.as_str().into());
        exception.insert("value".into(), self.message.as_str().into());
        exception.insert(
            "mechanism".into(),
            json!({ "handled": self.handled, "synthetic": false }),
        );
        if !self.frames.is_empty() {
            let frames: Vec<Value> = self.frames.iter().map(Frame::to_wire).collect();
            exception.insert(
                "stacktrace".into(),
                json!({ "type": "raw", "frames": frames }),
            );
        }
        Value::Array(vec![Value::Object(exception)])
    }
}

/// Keeps the [`MAX_FRAMES`] innermost frames of an innermost-first list and
/// flips it to the order PostHog reads.
fn outermost_first(mut innermost_first: Vec<Frame>) -> Vec<Frame> {
    innermost_first.truncate(MAX_FRAMES);
    innermost_first.reverse();
    innermost_first
}

/// Frames that only the panic path runs. Every frame above the last of them
/// is the hook or the backtrace capture. `std::panicking::try` is left out on
/// purpose: it is the outer `catch_unwind` of a thread or task.
const PANIC_MACHINERY: &[&str] = &[
    "core::panicking::",
    "rust_begin_unwind",
    "__rustc::rust_begin_unwind",
    "std::panicking::begin_panic",
    "std::panicking::rust_panic_with_hook",
];

struct RawFrame {
    function: String,
    file: Option<String>,
    line: Option<u32>,
    col: Option<u32>,
}

/// Parses `   3: path::to::function` lines and their `at file:line:col`
/// continuation lines.
fn parse_backtrace(backtrace: &str) -> Vec<RawFrame> {
    let mut frames: Vec<RawFrame> = Vec::new();
    for line in backtrace.lines() {
        let line = line.trim_start();
        if let Some(location) = line.strip_prefix("at ") {
            if let Some(frame) = frames.last_mut().filter(|frame| frame.file.is_none()) {
                let (file, line, col) = split_location(location);
                frame.file = Some(file.to_string());
                frame.line = line;
                frame.col = col;
            }
        } else if let Some((index, function)) = line.split_once(": ") {
            if !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
                frames.push(RawFrame {
                    function: function.trim().to_string(),
                    file: None,
                    line: None,
                    col: None,
                });
            }
        }
    }
    frames
}

/// `file:line:col`, where the file itself may contain `:` (a Windows drive).
fn split_location(location: &str) -> (&str, Option<u32>, Option<u32>) {
    let mut parts = location.rsplitn(3, ':');
    let last = parts.next();
    let middle = parts.next();
    let rest = parts.next();
    match (
        rest,
        middle.and_then(|v| v.parse().ok()),
        last.and_then(|v| v.parse().ok()),
    ) {
        (Some(file), Some(line), Some(col)) => (file, Some(line), Some(col)),
        _ => match location.rsplit_once(':') {
            Some((file, line)) if line.parse::<u32>().is_ok() => (file, line.parse().ok(), None),
            _ => (location, None, None),
        },
    }
}

fn rust_frames(backtrace: &str) -> Vec<Frame> {
    let raw = parse_backtrace(backtrace);
    let start = raw
        .iter()
        .rposition(|frame| {
            PANIC_MACHINERY
                .iter()
                .any(|prefix| frame.function.starts_with(prefix))
        })
        .map_or(0, |index| index + 1);
    raw[start..].iter().map(rust_frame).collect()
}

fn rust_frame(raw: &RawFrame) -> Frame {
    let file = raw.file.as_deref().map(rust_file);
    let in_app = file.as_deref().map_or_else(
        || {
            ["termul_manager_lib::", "troupe_server::"]
                .iter()
                .any(|krate| raw.function.starts_with(krate))
        },
        is_app_file,
    );
    Frame {
        lang: Lang::Rust,
        function: scrub::message(&raw.function),
        filename: file.map(|file| scrub::message(&file)),
        lineno: raw.line,
        colno: raw.col,
        in_app,
    }
}

fn location_frame(location: &str) -> Option<Frame> {
    let (file, line, col) = split_location(location);
    if file.is_empty() || file.starts_with('<') {
        return None;
    }
    let file = rust_file(file);
    Some(Frame {
        lang: Lang::Rust,
        function: scrub::message("<panic location>"),
        in_app: is_app_file(&file),
        filename: Some(scrub::message(&file)),
        lineno: line,
        colno: col,
    })
}

/// Where Troupe's own sources sit inside a checkout.
const APP_ROOTS: &[&str] = &["src-tauri/", "apps/rune/", "crates/"];

/// `src/` is this crate's own source as rustc names it when built in place.
fn is_app_file(file: &str) -> bool {
    file.starts_with("src/") || APP_ROOTS.iter().any(|root| file.starts_with(root))
}

/// A source path as the build machine saw it, cut to the part that names
/// the source: `src-tauri/src/...` for Troupe, `<crate>-<version>/...` for a
/// dependency, `rustc/library/...` for std. Anything else is left for
/// [`scrub::message`] to mask.
fn rust_file(path: &str) -> String {
    let unified = path.replace('\\', "/");
    let path = unified.strip_prefix("./").unwrap_or(&unified);
    for anchor in ["/registry/src/", "/git/checkouts/"] {
        if let Some(index) = path.find(anchor) {
            let rest = &path[index + anchor.len()..];
            return rest
                .split_once('/')
                .map_or_else(String::new, |(_, tail)| tail.to_string());
        }
    }
    if let Some(index) = path.find("/rustc/") {
        let rest = &path[index + "/rustc/".len()..];
        return rest
            .split_once('/')
            .map_or_else(|| "rustc".to_string(), |(_, tail)| format!("rustc/{tail}"));
    }
    for root in APP_ROOTS {
        if let Some(index) = path.find(&format!("/{root}")) {
            return path[index + 1..].to_string();
        }
    }
    path.to_string()
}

/// A stack frame the renderer parsed from `Error.stack`.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FrontendFrame {
    #[serde(default)]
    pub function: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub lineno: Option<f64>,
    #[serde(default)]
    pub colno: Option<f64>,
}

pub struct FrontendError<'a> {
    pub source: Option<&'a str>,
    pub error_type: Option<&'a str>,
    pub message: &'a str,
    pub frames: &'a [FrontendFrame],
}

/// Schemes the app's own bundle loads from. Only their path is kept, so the
/// host name a browser used never leaves.
const APP_SCHEMES: &[&str] = &["http", "https", "tauri", "asset"];

fn web_frame(frame: &FrontendFrame) -> Frame {
    let (filename, in_app) = match frame.filename.as_deref() {
        Some(url) => {
            let (file, in_app) = web_file(url);
            (Some(scrub::message(&file)), in_app)
        }
        None => (None, false),
    };
    Frame {
        lang: Lang::Javascript,
        function: scrub::message(frame.function.as_deref().unwrap_or("<anonymous>")),
        filename,
        lineno: frame.lineno.and_then(position),
        colno: frame.colno.and_then(position),
        in_app,
    }
}

fn position(value: f64) -> Option<u32> {
    (0.0..=f64::from(u32::MAX))
        .contains(&value)
        .then_some(value as u32)
}

/// `https://host:port/assets/index-abc.js?v=1` becomes `assets/index-abc.js`.
fn web_file(url: &str) -> (String, bool) {
    let Some((scheme, rest)) = url.split_once("://") else {
        return (url.to_string(), false);
    };
    if !APP_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()) {
        return (url.to_string(), false);
    }
    let path = rest.split_once('/').map_or("", |(_, path)| path);
    let path = path.split(['?', '#']).next().unwrap_or_default();
    (path.to_string(), true)
}

/// A renderer error forwarded at level `error` also becomes an `$exception`;
/// warn and info lines stay in the log only.
pub fn record_frontend(level: Option<&str>, error: &FrontendError<'_>) {
    if matches!(level, Some("warn" | "info")) {
        return;
    }
    if super::installed().is_some_and(|telemetry| telemetry.errors_allowed()) {
        super::record(super::catalog::TelemetryEvent::Exception(
            ExceptionReport::frontend(error),
        ));
    }
}
