//! Where a link opens (`openLink`, `openTerminalUrl`, "Open in Troupe browser").
//!
//! The "Open links in" setting (`linkOpenMode`) sends an http(s) link to a Troupe
//! browser tab or the system browser. A right-click on a link always offers the
//! Troupe browser, which is the desktop menu item of the same name.

use std::rc::Rc;

use rune::{El, PointerPress, Tx};
use theme::Tokens;
use ui::markdown::Hooks;
use ui::overlay::{Menu, MenuItem};

use crate::State;

pub const MENU: &str = "link-menu";

/// The http(s) URL `text` names, or none. A bare local host (`localhost:4321`)
/// gets an `http://` prefix. Wrappers and trailing punctuation are removed.
pub(crate) fn browsable_url(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    // A destination that already parses keeps path punctuation such as `)`.
    // Sanitize only when the raw text does not parse (a wrapper or a sentence mark).
    url_from(trimmed).or_else(|| url_from(&sanitize(trimmed)))
}

fn sanitize(value: &str) -> String {
    let mut text = value
        .trim()
        .trim_end_matches(|c: char| matches!(c, ']' | ')' | ',' | '.' | ';' | ':' | '!' | '?'))
        .trim()
        .to_owned();
    let pairs = [('`', '`'), ('"', '"'), ('\'', '\''), ('(', ')'), ('[', ']')];
    for (start, end) in pairs {
        if text.starts_with(start) && text.ends_with(end) && text.chars().count() > 2 {
            text = text[start.len_utf8()..text.len() - end.len_utf8()]
                .trim()
                .to_owned();
        }
    }
    for (start, _) in pairs {
        if text.starts_with(start) && text.chars().count() > 1 {
            text = text[start.len_utf8()..].trim().to_owned();
            break;
        }
    }
    text
}

fn url_from(token: &str) -> Option<String> {
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return None;
    }
    let candidate = if has_scheme(token) {
        token.to_owned()
    } else if bare_local(token) {
        format!("http://{token}")
    } else {
        return None;
    };
    let parsed = url::Url::parse(&candidate).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(parsed.to_string())
}

fn has_scheme(token: &str) -> bool {
    let Some(scheme) = token.split_once("://").map(|(s, _)| s) else {
        return false;
    };
    let mut chars = scheme.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

fn bare_local(token: &str) -> bool {
    let (host, rest) = split_host(token);
    if !(rest.is_empty() || rest.starts_with(['/', '?', '#'])) {
        return false;
    }
    let host = host.to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost") && host.len() > ".localhost".len()
        || host == "0.0.0.0"
        || host == "[::1]"
        || ipv4_loopback(&host)
}

fn split_host(token: &str) -> (&str, &str) {
    if let Some(rest) = token.strip_prefix('[')
        && let Some(end) = rest.find(']')
    {
        let host_len = 1 + end + 1;
        let after = strip_port(&token[host_len..]);
        return (&token[..host_len], after);
    }
    let end = token.find(['/', '?', '#']).unwrap_or(token.len());
    let head = &token[..end];
    if let Some((name, port)) = head.rsplit_once(':')
        && !port.is_empty()
        && port.len() <= 5
        && port.chars().all(|c| c.is_ascii_digit())
    {
        return (name, &token[name.len() + 1 + port.len()..]);
    }
    (head, &token[end..])
}

fn strip_port(after: &str) -> &str {
    let Some(rest) = after.strip_prefix(':') else {
        return after;
    };
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 5 {
        after
    } else {
        &rest[digits..]
    }
}

fn ipv4_loopback(host: &str) -> bool {
    let mut parts = host.split('.');
    let Some("127") = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    rest.len() == 3
        && rest
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
}

fn is_web_page(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn origin_of(url: &str) -> String {
    url::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| "(invalid url)".to_owned())
}

/// Right-clicks on Markdown links offer "Open in Troupe browser".
pub(crate) fn bind(hooks: &mut Hooks<State>) {
    hooks.on_link_secondary = Some(Rc::new(|s, url, at, _tx| s.open_link_menu(url, at)));
}

/// React opens a Troupe browser tab only in the desktop app. The web client
/// sends a `troupe` setting to the system browser.
pub(crate) fn troupe_browser_on(web_client: bool) -> bool {
    !web_client
}

pub(crate) fn troupe_browser_here() -> bool {
    troupe_browser_on(cfg!(target_arch = "wasm32"))
}

impl State {
    fn link_mode(&self) -> &str {
        match self.settings.get("linkOpenMode").as_str() {
            Some("troupe") => "troupe",
            _ => "system",
        }
    }

    /// A right-click on an http(s) link, or on text that is exactly one URL.
    /// The desktop app offers a Troupe browser tab. The web client has none
    /// (`canOpenInTroupeBrowser` is the Tauri app).
    pub(crate) fn open_link_menu(&mut self, url: &str, at: PointerPress) {
        if !troupe_browser_here() {
            return;
        }
        let Some(url) = browsable_url(url) else {
            return;
        };
        self.link_menu = Some((url, at));
        self.overlays.open(MENU);
    }

    /// A URL from terminal output. Opens where "Open links in" says, with no confirm.
    pub(crate) fn open_terminal_url(&mut self, url: &str, tx: &mut Tx) {
        if !is_web_page(url) {
            log::warn!("[link] a terminal link is not http or https");
            self.toast_error(
                "Only http/https URLs are supported from terminal output.",
                "",
            );
            return;
        }
        self.open_where_setting_says(url, Some(tx), true);
    }

    /// A confirmed external link (`requestExternalLinkOpen`). Same destination as a terminal URL.
    pub(crate) fn open_confirmed_link(&mut self, url: &str, tx: &mut Tx) {
        self.open_where_setting_says(url, Some(tx), false);
    }

    fn open_where_setting_says(&mut self, url: &str, tx: Option<&mut Tx>, from_terminal: bool) {
        // React's web client has no Troupe browser, so a troupe setting still
        // opens the system browser there (`canOpenInTroupeBrowser`).
        if self.link_mode() == "troupe"
            && troupe_browser_here()
            && is_web_page(url)
            && self.try_troupe_browser(url)
        {
            return;
        }
        let Some(tx) = tx else { return };
        if let Err(e) = tx.open_url(url) {
            log::warn!("[link] the system browser refused a link: {e}");
            if from_terminal {
                self.toast_error("Failed to open URL from terminal output.", "");
            }
        }
    }

    /// Open `url` in a new Troupe browser tab. False, with a toast, when no pane can hold it.
    pub(crate) fn open_in_troupe_browser(&mut self, url: &str) -> bool {
        if !troupe_browser_here() {
            return false;
        }
        let Some(url) = browsable_url(url).or_else(|| is_web_page(url).then(|| url.to_owned()))
        else {
            return false;
        };
        if self.try_troupe_browser(&url) {
            return true;
        }
        self.toast_error(
            "Could not open the link in the Troupe browser",
            "Open a project pane first, then try again.",
        );
        false
    }

    /// Open `url` in a browser tab when a project pane can hold it. No toast.
    fn try_troupe_browser(&mut self, url: &str) -> bool {
        let Some(url) = browsable_url(url).or_else(|| is_web_page(url).then(|| url.to_owned()))
        else {
            return false;
        };
        if self.active_project().is_none() || self.session.workspace.tree().active_pane_id.is_empty() {
            log::warn!("[link] skipped opening a link in the Troupe browser: no active pane");
            return false;
        }
        let origin = origin_of(&url);
        self.open_browser_tab(None, Some(url));
        log::info!("[link] opened {origin} in a Troupe browser tab");
        true
    }
}

/// The open "Open in Troupe browser" menu.
pub(crate) fn menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some((url, at)) = s.link_menu.clone().filter(|_| s.overlays.is_open(MENU)) else {
        return;
    };
    let menu = Menu::new(MENU)
        .width(192.0)
        .at(Some(at))
        .item(
            MenuItem::new("Open in Troupe browser").on_select(move |s: &mut State| {
                s.close(MENU);
                let _ = s.open_in_troupe_browser(&url);
            }),
        )
        .on_close(|s: &mut State| {
            s.close(MENU);
            s.link_menu = None;
        });
    let _ = menu.build(t, layer, rune::el());
}
