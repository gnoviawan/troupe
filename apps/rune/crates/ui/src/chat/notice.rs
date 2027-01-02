//! `ChatErrorNotice`: a failed turn docked at the top of the composer card: "The last turn did not
//! finish." and the error, Details for the code and data, Retry, and Dismiss. `formatAcpAgentError` rewrites rate
//! limits and dropped streams into short advice.

use rune::{El, col, icon, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use crate::composer::dock::{self, Dock, Tone};
use crate::type_::{MONO_TOUCH, MONO_XS};

pub const RATE_LIMIT_MESSAGE: &str = "Connection was rate-limited by the agent service. Wait a moment, then retry.";
pub const STREAM_INTERRUPT_MESSAGE: &str = "Agent connection was interrupted. Wait a moment, then retry.";

/// `\b` around `word` in `hay`.
fn has_word(hay: &str, word: &str) -> bool {
    let boundary = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
    hay.match_indices(word).any(|(at, _)| boundary(hay[..at].chars().next_back()) && boundary(hay[at + word.len()..].chars().next()))
}

/// `[\s_-]?` between `a` and `b`.
fn joined(hay: &str, a: &str, b: &str) -> bool {
    ["", " ", "_", "-", "\t", "\n"].iter().any(|sep| hay.contains(&format!("{a}{sep}{b}")))
}

fn rate_limited(m: &str) -> bool {
    m.contains("enhance_your_calm") || (joined(m, "enhance", "your") && (joined(m, "your", "calm"))) || joined(m, "rate", "limit") || m.contains("too many requests") || has_word(m, "429")
}

fn interrupted(m: &str) -> bool {
    let after = |a: &str, words: &[&str]| words.iter().any(|w| m.contains(&format!("{a} {w}")));
    ["retriableerror", "nghttp2_", "destroyed", "broken pipe", "econnreset", "econnrefused", "disconnected"].iter().any(|n| m.contains(n))
        || m.match_indices("pipe").any(|(at, _)| m[at + 4..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_')))
        || after("stream", &["closed", "ended", "destroyed", "error"])
        || after("connection", &["closed", "lost", "reset", "refused", "aborted"])
        || m.find("connection").is_some_and(|at| m[at..].contains("timed out"))
        || after("agent thread", &["is no longer running", "dropped"])
}

/// `formatAcpAgentError`.
pub fn format_agent_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if rate_limited(&lower) {
        RATE_LIMIT_MESSAGE.to_owned()
    } else if interrupted(&lower) {
        STREAM_INTERRUPT_MESSAGE.to_owned()
    } else {
        raw.to_owned()
    }
}

/// What the notice says and offers.
pub struct Spec<'a> {
    pub key: String,
    pub title: &'a str,
    pub message: String,
    pub code: Option<f64>,
    pub data: Option<&'a Value>,
    /// The error as it came, for Details, when `message` says it in other words.
    pub raw: Option<&'a str>,
    pub details_open: bool,
    /// Retry's label, when a retry is offered.
    pub retry: Option<&'a str>,
    pub phone: bool,
}

/// How the notice answers.
pub struct Actions<S> {
    pub details: Box<dyn Fn(&mut S)>,
    pub retry: Box<dyn Fn(&mut S)>,
    pub dismiss: Box<dyn Fn(&mut S)>,
    /// The way to where this can be put right, and its label. It takes the first place from Retry.
    pub fix: Option<(&'static str, Box<dyn Fn(&mut S)>)>,
}

/// `ChatErrorNotice` in its composer dock.
pub fn error_notice<S: 'static>(t: &'static Tokens, spec: Spec, actions: Actions<S>) -> El {
    error_notice_with(t, spec, actions, None)
}

/// [`error_notice`] for a failure a sign-in mends: Sign in leads, and Retry moves beside it.
pub fn error_notice_with<S: 'static>(t: &'static Tokens, spec: Spec, actions: Actions<S>, sign_in: Option<Box<dyn Fn(&mut S)>>) -> El {
    let c = &t.colors;
    let phone = spec.phone;
    let has_details = spec.code.is_some() || spec.data.is_some() || spec.raw.is_some();
    let Actions { details, retry, dismiss, fix } = actions;
    let toggle = has_details.then(|| {
        let (label, chevron) = if spec.details_open { ("Hide details", &i::CHEVRON_UP) } else { ("Details", &i::CHEVRON_DOWN) };
        dock::ghost(phone, label)
            .trailing(icon(chevron, 14.0).color(c.muted_foreground).a11y_hidden())
            .build(t)
            .key(format!("{}-details", spec.key))
            .expanded(spec.details_open)
            .on_press(move |s: &mut S| details(s))
    });
    let (fix, fix_key) = match sign_in {
        Some(sign_in) => (Some(("Sign in", sign_in)), "sign-in"),
        None => (fix, "fix"),
    };
    let again = spec.retry.map(|label| {
        let button = if fix.is_some() { dock::ghost(phone, label) } else { dock::primary(phone, label) };
        button.build(t).key(format!("{}-retry", spec.key)).on_press(move |s: &mut S| retry(s))
    });
    let fix = fix.map(|(label, press)| {
        dock::primary(phone, label).build(t).key(format!("{}-{fix_key}", spec.key)).on_press(move |s: &mut S| press(s))
    });
    let (aside, primary) = if fix.is_some() { (again, fix) } else { (None, again) };
    Dock {
        role: "alert",
        tone: Tone::Destructive,
        icon: &i::ALERT_CIRCLE,
        title: spec.title,
        text: Some(&spec.message),
        phone,
        secondary: toggle.into_iter().chain(aside).collect(),
        hang: dock::size(phone).1,
        primary,
        dismiss: Some(dock::dismiss(t, "Dismiss error", format!("{}-dismiss", spec.key)).on_press(move |s: &mut S| dismiss(s))),
        below: (has_details && spec.details_open).then(|| detail_well(t, &spec)),
        key: spec.key,
    }
    .build(t)
}

/// The error as it came, its code and its data, on the page's ground.
pub(super) fn detail_well(t: &Tokens, spec: &Spec) -> El {
    let c = &t.colors;
    let font = if spec.phone { MONO_TOUCH } else { MONO_XS };
    let pretty = spec.data.map(|data| serde_json::to_string_pretty(data).unwrap_or_default());
    col()
        .ml(dock::ICON + dock::ICON_GAP)
        .gap(4.0)
        .px(12.0)
        .py(10.0)
        .radius(8.0)
        .fill(c.background)
        .children(spec.raw.map(|raw| {
            let raw = text(raw.to_owned()).font(font).color(c.muted_foreground).wrap_anywhere();
            col().max_h(160.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(raw).thin_bar(t)
        }))
        .children(spec.code.map(|code| text(format!("Code {code}")).font(font).color(c.muted_foreground)))
        .children(pretty.map(|pretty| {
            col().max_h(160.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(text(pretty).font(font).color(c.muted_foreground).wrap_anywhere()).thin_bar(t)
        }))
}
