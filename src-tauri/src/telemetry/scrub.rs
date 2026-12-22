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

/// Any text on the line up to a double quote, backtick, `:` or placeholder
/// that is not one of the masks made before the path patterns run.
const PATH_REST: &str = r#"(?:[^"`<>:\r\n]|<(?:email|github-token|ip|host)>)*"#;

/// Names may hold spaces, brackets, commas and apostrophes (`deal (1)`,
/// `Alice's Stuff`), so one of those ends a path only when no slash or file
/// extension follows on the line and no word char follows an apostrophe. This
/// can also mask the words after a path; leaking a name is worse.
fn path_regex(head: &str) -> Regex {
    let plain = r#"[^"'`<>:,)\]\r\n]|<(?:email|github-token|ip|host)>|'[\p{L}\p{N}]"#;
    let last = r#"[^"'`<>:,)\]\r\n\s]|'[\p{L}\p{N}]"#;
    let bracket = format!(r"[',)\]]{PATH_REST}(?:[/\\]|\.\w)");
    Regex::new(&format!(
        r"{head}(?:(?:{plain}|{bracket})*(?:{last}|{bracket}))?"
    ))
    .expect("path pattern")
}

static HOME_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    path_regex(r#"(?i)(?:/(?:Users|home)/[^/\s"'<>:]|/root\b|[A-Z]:\\Users\\[^\\\s"'<>:])"#)
});

/// The second form is a sibling whose name extends the root's, as `proj copy`
/// extends `proj`.
static ROOT_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    path_regex(&format!(
        r"(<home>|<project>)(?:[/\\]|[ '(,)\[\]]{PATH_REST}(?:[/\\]|\.\w))"
    ))
});

pub const PROJECT_PATH: &str = "<project>";

/// The home folder and project folders this host knows, replaced literally
/// before any pattern runs: a folder name with a space or an odd case is
/// masked whole, which no pattern can promise.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    /// Longest first, so a project inside the home folder wins over home.
    roots: Vec<(String, &'static str)>,
}

impl Roots {
    pub fn new(home: Option<&str>, projects: &[&str]) -> Self {
        let mut roots: Vec<(String, &'static str)> = projects
            .iter()
            .map(|project| (*project, PROJECT_PATH))
            .chain(home.map(|home| (home, HOME_PATH)))
            .map(|(root, placeholder)| {
                let root = root.trim().trim_end_matches(['/', '\\']);
                (root.to_string(), placeholder)
            })
            .filter(|(root, _)| root.len() > 1)
            .collect();
        roots.sort_by_key(|(root, _)| std::cmp::Reverse(root.len()));
        Self { roots }
    }

    /// `try_lock` on the project registry: this runs in the panic hook, and the
    /// panicking thread may hold that lock.
    pub fn current() -> Self {
        let home = std::env::var("HOME")
            .ok()
            .or_else(|| std::env::var("USERPROFILE").ok());
        let projects = crate::web::project_registry::installed()
            .and_then(|registry| registry.try_project_paths())
            .unwrap_or_default();
        let projects: Vec<&str> = projects.iter().map(String::as_str).collect();
        Self::new(home.as_deref(), &projects)
    }

    fn replace(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (root, placeholder) in &self.roots {
            text = replace_root(&text, root, placeholder);
        }
        ROOT_TAIL_RE.replace_all(&text, "$1").into_owned()
    }
}

/// Matches `root` ignoring ASCII case and treating `/` and `\` alike, as
/// Windows and default macOS volumes do. A match must end at a folder
/// boundary, so `/home/al` never eats `/home/alice`.
fn replace_root(text: &str, root: &str, placeholder: &str) -> String {
    let fold = |b: u8| if b == b'\\' { b'/' } else { b.to_ascii_lowercase() };
    let (bytes, root) = (text.as_bytes(), root.as_bytes());
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut i) = (0, 0);
    while i + root.len() <= bytes.len() {
        let matches = bytes[i..i + root.len()]
            .iter()
            .zip(root)
            .all(|(a, b)| fold(*a) == fold(*b));
        let at_boundary = bytes.get(i + root.len()).is_none_or(|&next| {
            next.is_ascii() && !next.is_ascii_alphanumeric() && !b"._-".contains(&next)
        });
        if matches && at_boundary && text.is_char_boundary(i) {
            out.push_str(&text[copied..i]);
            out.push_str(placeholder);
            i += root.len();
            copied = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

pub fn scrub_with_roots(text: &str, roots: &Roots) -> String {
    let text = roots.replace(text);
    let text = GITHUB_TOKEN_RE.replace_all(&text, GITHUB_TOKEN);
    let text = BEARER_RE.replace_all(&text, BEARER);
    let text = EMAIL_RE.replace_all(&text, EMAIL);
    HOME_PATH_RE.replace_all(&text, HOME_PATH).into_owned()
}

pub const PATH: &str = "<path>";
pub const ID: &str = "<id>";
pub const TOKEN: &str = "<token>";
pub const HOST: &str = "<host>";
pub const IP: &str = "<ip>";
/// The ingest Worker rejects longer strings. It counts UTF-16 units, as JS
/// `length` does.
pub const MAX_UTF16_UNITS: usize = 512;

static UNIX_PATH_RE: LazyLock<Regex> =
    LazyLock::new(|| path_regex(r#"(^|[\s"'(\[=,:/`“‘])/[\p{L}\p{N}._~@%+-]"#));

static WINDOWS_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    path_regex(r#"(?:\b[A-Za-z]:|\\\\(?:[^\\\s"'<>]|<(?:email|github-token)>)+)[\\/]"#)
});

/// `//server/share` and `file://server/share`.
static SLASH_SHARE_RE: LazyLock<Regex> = LazyLock::new(|| {
    path_regex(r#"(?i)(^|[\s"'(\[=,`“‘]|\bfile:)//(?:[^/\s"'<>]|<(?:email|github-token)>)+/"#)
});

static TILDE_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
    path_regex(r#"(^|[\s"'(\[=,:`“‘])(?:~[\w.-]*|\$\{?HOME\}?|%[A-Za-z]+%)[/\\]"#)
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
/// [`scrub_with_roots`] it masks key-shaped text, URL hosts, IP addresses,
/// every absolute path, ids and long token-like runs.
pub fn message(text: &str, roots: &Roots) -> Scrubbed {
    let text = crate::acp::manager::stderr_ring::redact_line(text);
    let text = scrub_with_roots(&text, roots);
    // Before the host and IP masks, which would hide a share's server name.
    let text = WINDOWS_PATH_RE.replace_all(&text, PATH);
    let text = SLASH_SHARE_RE.replace_all(&text, format!("${{1}}{PATH}"));
    let text = USER_AT_HOST_RE.replace_all(&text, EMAIL);
    let text = URL_HOST_RE.replace_all(&text, format!("${{1}}{HOST}"));
    let text = PRIVATE_HOST_RE.replace_all(&text, HOST);
    let text = IPV6_RE.replace_all(&text, IP);
    let text = IPV4_RE.replace_all(&text, IP);
    let text = TILDE_PATH_RE.replace_all(&text, format!("${{1}}{HOME_PATH}"));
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
    Scrubbed(truncate_utf16(&text, MAX_UTF16_UNITS))
}

fn truncate_utf16(text: &str, max_units: usize) -> String {
    let mut units = 0;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            units += c.len_utf16();
            units > max_units
        })
        .map_or(text.len(), |(end, _)| end);
    text[..end].to_string()
}

pub fn precompile_for_panic_hook() {
    let _ = message(
        "/warm C:\\warm ~/warm <home>/warm 00000000-0000-0000-0000-000000000000",
        &Roots::default(),
    );
}
