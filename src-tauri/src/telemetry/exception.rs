use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::scrub::{self, Roots, Scrubbed};

/// The innermost frames kept; a batch must stay under the Worker's 256 KB.
pub const MAX_FRAMES: usize = 30;
/// The Worker rejects a larger serialized `$exception_list`, and with it the
/// whole batch the report travels in.
pub const MAX_LIST_BYTES: usize = 64 * 1024;
/// Far more than the 512 units kept, so masking still sees whole quotes. The
/// panic hook runs the masks, and nothing else bounds a panic message.
const MAX_SCANNED_BYTES: usize = 4 * 1024;
/// Stands in for quoted text, which can be chat, terminal or file content.
pub const REDACTED: &str = "<redacted>";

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionReport {
    error_type: Scrubbed,
    message: Scrubbed,
    handled: bool,
    /// Outermost call first and the failing frame last, the order PostHog reads.
    frames: Vec<Frame>,
}

impl ExceptionReport {
    pub fn panic(message: &str, location: &str, backtrace: &str) -> Self {
        let roots = Roots::current();
        let mut frames: Vec<Frame> = rust_frames(backtrace, &roots);
        if frames.is_empty() {
            frames.extend(location_frame(location, &roots));
        }
        Self {
            error_type: scrub::message("panic", &roots),
            message: scrub::message(&redact_quoted(without_quoted_input(message)), &roots),
            handled: false,
            frames: outermost_first(frames),
        }
        .within_worker_cap()
    }

    /// `None` for an ordinary error log line: only uncaught errors and error
    /// boundary reports are exceptions.
    pub fn frontend(error: &FrontendError<'_>) -> Option<Self> {
        let source = FrontendSource::of(error.source?)?;
        let roots = Roots::current();
        let frames = error
            .frames
            .iter()
            .take(MAX_FRAMES)
            .map(|frame| web_frame(frame, &roots))
            .collect();
        let report = Self {
            error_type: scrub::message(error.error_type.unwrap_or("Error"), &roots),
            message: scrub::message(&redact_quoted(error.message), &roots),
            handled: source == FrontendSource::Boundary,
            frames: outermost_first(frames),
        };
        Some(report.within_worker_cap())
    }

    /// Sheds the outermost frames until the list fits. Without frames a
    /// report holds two capped strings, far under the cap, so it always fits.
    fn within_worker_cap(mut self) -> Self {
        let mut excess = wire_len(&self.exception_list()).saturating_sub(MAX_LIST_BYTES);
        let mut shed = 0;
        while excess > 0 && shed < self.frames.len() {
            excess = excess.saturating_sub(wire_len(&self.frames[shed].to_wire()) + 1);
            shed += 1;
        }
        self.frames.drain(..shed);
        self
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

fn outermost_first(mut innermost_first: Vec<Frame>) -> Vec<Frame> {
    innermost_first.truncate(MAX_FRAMES);
    innermost_first.reverse();
    innermost_first
}

fn wire_len(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

/// Rust's string-index panics quote the string after one of these markers,
/// and the char-boundary panic also quotes one char of it.
const RUST_QUOTED_INPUT: &[&str] = &["; it is inside ", " of `", " when slicing `"];

fn without_quoted_input(message: &str) -> &str {
    let cut = RUST_QUOTED_INPUT
        .iter()
        .filter_map(|marker| message.find(marker))
        .min();
    cut.map_or(message, |index| message[..index].trim_end())
}

/// Debug formatting, JS errors and JSON echo user text in quotes, so every
/// quoted span and every JSON blob is masked. The words around them stay:
/// "called `Result::unwrap()` on an `Err` value: \"<redacted>\"".
fn redact_quoted(message: &str) -> String {
    let whole = message;
    let message = first_bytes(whole, MAX_SCANNED_BYTES);
    let cut = message.len() < whole.len();
    let mut out = String::with_capacity(message.len());
    let mut i = 0;
    while let Some(c) = message[i..].chars().next() {
        match quoted_span(message, i, cut) {
            Some((end, masked)) => {
                out.push_str(&masked);
                i = end;
            }
            None => {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

fn first_bytes(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The end of the quoted span that opens at `start`, and its masked form.
/// In a `cut` message an open `'` may have lost its closing quote to the cap.
fn quoted_span(message: &str, start: usize, cut: bool) -> Option<(usize, String)> {
    let rest = &message[start..];
    let before = message[..start].chars().next_back();
    let after_alnum = |len: usize| rest[len..].chars().next().is_some_and(char::is_alphanumeric);
    match rest.chars().next()? {
        '{' | '[' if rest.contains('"') => {
            let len = blob_len(rest);
            rest[..len]
                .contains('"')
                .then(|| (start + len, REDACTED.to_string()))
        }
        '"' => {
            let len = double_quoted_len(rest);
            Some((start + len, format!("\"{REDACTED}\"")))
        }
        // An apostrophe inside a word ("can't") opens and closes nothing.
        '\'' if !before.is_some_and(char::is_alphanumeric) => {
            let len = rest
                .match_indices('\'')
                .skip(1)
                .map(|(index, _)| index + 1)
                .find(|&len| !after_alnum(len))
                .or(cut.then_some(rest.len()))?;
            Some((start + len, format!("'{REDACTED}'")))
        }
        '`' if message[..start].trim_end().ends_with(':') => {
            let len = rest[1..].find('`').map_or(rest.len(), |index| index + 2);
            Some((start + len, format!("`{REDACTED}`")))
        }
        _ => None,
    }
}

/// Up to the matching close bracket, or the end of a cut-off message.
fn blob_len(rest: &str) -> usize {
    let mut depth = 0usize;
    let mut i = 0;
    while let Some(c) = rest[i..].chars().next() {
        match c {
            '"' => {
                i += double_quoted_len(&rest[i..]);
                continue;
            }
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    rest.len()
}

/// Past the closing quote, skipping `\"`, or the end of a cut-off message.
fn double_quoted_len(rest: &str) -> usize {
    let mut escaped = false;
    for (index, c) in rest.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return index + 1,
            _ => escaped = false,
        }
    }
    rest.len()
}

/// `std::panicking::try` is left out: it is the outer `catch_unwind` of a
/// thread or task.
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

fn rust_frames(backtrace: &str, roots: &Roots) -> Vec<Frame> {
    let raw = parse_backtrace(backtrace);
    let start = raw
        .iter()
        .rposition(|frame| {
            PANIC_MACHINERY
                .iter()
                .any(|prefix| frame.function.starts_with(prefix))
        })
        .map_or(0, |index| index + 1);
    raw[start..]
        .iter()
        .map(|frame| rust_frame(frame, roots))
        .collect()
}

fn rust_frame(raw: &RawFrame, roots: &Roots) -> Frame {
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
        function: scrub::message(&raw.function, roots),
        filename: file.map(|file| scrub::message(&file, roots)),
        lineno: raw.line,
        colno: raw.col,
        in_app,
    }
}

fn location_frame(location: &str, roots: &Roots) -> Option<Frame> {
    let (file, line, col) = split_location(location);
    if file.is_empty() || file.starts_with('<') {
        return None;
    }
    let file = rust_file(file);
    Some(Frame {
        lang: Lang::Rust,
        function: scrub::message("<panic location>", roots),
        in_app: is_app_file(&file),
        filename: Some(scrub::message(&file, roots)),
        lineno: line,
        colno: col,
    })
}

const APP_ROOTS: &[&str] = &["src-tauri/", "apps/rune/", "crates/"];

/// `src/` is this crate's own source as rustc names it when built in place.
fn is_app_file(file: &str) -> bool {
    file.starts_with("src/") || APP_ROOTS.iter().any(|root| file.starts_with(root))
}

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

const APP_SCHEMES: &[&str] = &["http", "https", "tauri", "asset"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrontendSource {
    /// `window.onerror` and `unhandledrejection`.
    Uncaught,
    /// A React error boundary caught a render error.
    Boundary,
}

impl FrontendSource {
    fn of(source: &str) -> Option<Self> {
        match source {
            "window.onerror" | "unhandledrejection" => Some(Self::Uncaught),
            _ if source.starts_with("ErrorBoundary:") => Some(Self::Boundary),
            _ => None,
        }
    }
}

fn web_frame(frame: &FrontendFrame, roots: &Roots) -> Frame {
    let (filename, in_app) = match frame.filename.as_deref() {
        Some(url) => {
            let (file, in_app) = web_file(url);
            (Some(scrub::message(&file, roots)), in_app)
        }
        None => (None, false),
    };
    Frame {
        lang: Lang::Javascript,
        // A message line can pass for a frame, with its text as the function.
        function: scrub::message(
            &redact_quoted(frame.function.as_deref().unwrap_or("<anonymous>")),
            roots,
        ),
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

pub fn record_frontend(error: &FrontendError<'_>) {
    if let Some(telemetry) = super::installed() {
        telemetry.record_frontend(error);
    }
}
