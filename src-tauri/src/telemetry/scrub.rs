use std::sync::LazyLock;

use regex::Regex;

pub const HOME_PATH: &str = "<home>";
pub const EMAIL: &str = "<email>";
pub const BEARER: &str = "Bearer <token>";
pub const GITHUB_TOKEN: &str = "<github-token>";

static GITHUB_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:gh[pousr]|github_pat)_[A-Za-z0-9_]{10,}").expect("github token pattern")
});

static BEARER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+").expect("bearer pattern"));

static EMAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
        .expect("email pattern")
});

static HOME_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:/(?:Users|home)/[^/\s"'<>:]+|/root\b|[A-Za-z]:\\Users\\[^\\\s"'<>:]+)(?:[/\\][^\s"'<>:]*)*"#,
    )
    .expect("home path pattern")
});

pub fn scrub(text: &str) -> String {
    let home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok());
    scrub_with_home(text, home.as_deref())
}

pub fn scrub_with_home(text: &str, home: Option<&str>) -> String {
    let text = GITHUB_TOKEN_RE.replace_all(text, GITHUB_TOKEN);
    let text = BEARER_RE.replace_all(&text, BEARER);
    let text = EMAIL_RE.replace_all(&text, EMAIL);
    let mut text = HOME_PATH_RE.replace_all(&text, HOME_PATH).into_owned();
    if let Some(home) = home.map(str::trim).filter(|home| home.len() > 1) {
        text = text.replace(home, HOME_PATH);
    }
    text
}

pub const PATH: &str = "<path>";
pub const ID: &str = "<id>";
pub const TOKEN: &str = "<token>";
pub const HOST: &str = "<host>";
pub const IP: &str = "<ip>";
/// The ingest Worker rejects longer strings.
pub const MAX_CHARS: usize = 512;

static UNIX_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(^|[\s"'(\[=,:/`])/[A-Za-z0-9._~@%+-][^\s"'<>:,)\]`]*"#)
        .expect("unix path pattern")
});

static WINDOWS_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:\b[A-Za-z]:|\\\\[^\\\s"'<>]+)[\\/][^\s"'<>:,)\]`]*"#)
        .expect("windows path pattern")
});

static TILDE_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(^|[\s"'(\[=,:`])~[/\\][^\s"'<>:,)\]`]*"#).expect("tilde path pattern")
});

static PRIVATE_HOST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:local|localdomain|internal|lan|corp|home|ts\.net)\b",
    )
    .expect("private host pattern")
});

static IPV6_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\[[0-9a-f.]*:[0-9a-f.]*:[0-9a-f:.]*(?:%[\w.]+)?\]|\b(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}\b|\bfe80::[0-9a-f:]*",
    )
        .expect("ipv6 pattern")
});

static USER_AT_HOST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[\w.+-]+@[A-Za-z][\w-]*\b").expect("user at host pattern"));

static URL_HOST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b([a-z][a-z0-9+.-]*://)[^\s/"'<>?#]+"#).expect("url host pattern")
});

static IPV4_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}\b").expect("ipv4 pattern"));

static UUID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b")
        .expect("uuid pattern")
});

static LONG_TOKEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9_=+-]{32,}").expect("long token pattern"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrubbed(String);

impl Scrubbed {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Scrubs one error message, frame function or frame path. On top of
/// [`scrub`] it masks key-shaped text, URL hosts, IP addresses, every
/// absolute path (project paths included), ids and long token-like runs, and
/// cuts to [`MAX_CHARS`].
pub fn message(text: &str) -> Scrubbed {
    let text = crate::acp::manager::stderr_ring::redact_line(text);
    let text = scrub(&text);
    let text = USER_AT_HOST_RE.replace_all(&text, EMAIL);
    let text = URL_HOST_RE.replace_all(&text, format!("${{1}}{HOST}"));
    let text = PRIVATE_HOST_RE.replace_all(&text, HOST);
    let text = IPV6_RE.replace_all(&text, IP);
    let text = IPV4_RE.replace_all(&text, IP);
    let text = TILDE_PATH_RE.replace_all(&text, format!("${{1}}{HOME_PATH}"));
    let text = WINDOWS_PATH_RE.replace_all(&text, PATH);
    let text = UNIX_PATH_RE.replace_all(&text, format!("${{1}}{PATH}"));
    let text = UUID_RE.replace_all(&text, ID);
    let text = LONG_TOKEN_RE.replace_all(&text, |caps: &regex::Captures| {
        let run = &caps[0];
        let digits = run.bytes().filter(u8::is_ascii_digit).count();
        let letters = run.bytes().filter(u8::is_ascii_alphabetic).count();
        if digits >= 4 && letters >= 4 {
            TOKEN.to_string()
        } else {
            run.to_string()
        }
    });
    Scrubbed(truncate_chars(&text, MAX_CHARS))
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}

pub fn precompile_for_panic_hook() {
    let _ = message("/warm C:\\warm 00000000-0000-0000-0000-000000000000");
}
