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
