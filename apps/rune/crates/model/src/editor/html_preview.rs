//! The HTML preview of an `.html` file (`HtmlPreview.tsx` and `use-html-preview-session.ts`):
//! a host preview session serves the editor's buffer, saved or not, at
//! `/preview/<token>/<entry>`, and the preview pane loads that page.
//!
//! [`Session`] is the hook's state machine. It opens a session (`POST /html-preview/open`),
//! sends the buffer (`/html-preview/update`) and only then shows the page; each buffer change
//! is sent after a short pause ([`UPDATE_DEBOUNCE_MS`]) and reloads the page; updates go out
//! one at a time; a host that forgot the session (`SESSION_NOT_FOUND`, after a restart) gets
//! a new one; Reload resends the buffer, or retries a failed open.

/// Typing pauses this long before the preview reloads.
pub const UPDATE_DEBOUNCE_MS: f64 = 200.0;

/// The extensions that open with an HTML preview (`textPreviewForPath`).
#[must_use]
pub fn is_html(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")))
}

/// An HTML file's view (`VIEW_MODES_BY_PREVIEW.html`), in toolbar order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Preview,
    /// The default (`DEFAULT_VIEW_MODE.html`).
    #[default]
    Split,
    Source,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Preview, Mode::Split, Mode::Source];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Mode::Preview => "Preview",
            Mode::Split => "Split",
            Mode::Source => "Source",
        }
    }

    /// The mode a phone shows: split does not fit, so it shows its preview half.
    #[must_use]
    pub fn on_phone(self, phone: bool) -> Mode {
        if phone && self == Mode::Split { Mode::Preview } else { self }
    }

    #[must_use]
    pub fn shows_preview(self) -> bool {
        self != Mode::Source
    }

    #[must_use]
    pub fn shows_source(self) -> bool {
        self != Mode::Preview
    }
}

/// `encodeURIComponent`.
#[must_use]
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The page's path on the host (`previewSrc`); `reload` changes it, so the page loads again.
#[must_use]
pub fn preview_src(token: &str, entry: &str, reload: u64) -> String {
    format!("/preview/{token}/{}?r={reload}", encode_component(entry))
}

/// What the preview shows (`PreviewSessionState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Opening,
    Failed,
    /// The page at this host path.
    Open(String),
}

/// What the app does for a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `POST /html-preview/open {path}`; the reply comes back to [`Session::opened`] with
    /// this generation.
    Open { generation: u64 },
    /// `POST /html-preview/update {token, content}`; the reply comes back to
    /// [`Session::updated`].
    Update { token: String, content: String },
    /// `POST /html-preview/close {token}`.
    Close { token: String },
    /// Load the session's page in the preview pane. The server builds the page's
    /// loopback URL from the token (`browser_tab_navigate {preview}`); `reload` changes the
    /// URL so the page loads again.
    Show { token: String, reload: u64 },
    /// A warning for the log (`htmlPreview.open` / `htmlPreview.update` failures).
    Warn(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Opening,
    Failed,
    /// The session exists; the page shows once its first buffer is in.
    Open { token: String, entry: String, ready: bool },
}

/// One file's preview session.
#[derive(Clone, Debug)]
pub struct Session {
    generation: u64,
    phase: Phase,
    /// The buffer version the host last accepted.
    sent: Option<u64>,
    /// The buffer version the host last refused (not `SESSION_NOT_FOUND`): it is not sent
    /// again until the buffer changes, as React's effect only fires on a content change.
    refused: Option<u64>,
    /// Why the host refused the last update, until one lands.
    error: Option<String>,
    /// The update on its way, with its buffer version.
    in_flight: Option<u64>,
    /// The page reloads when the update on its way lands.
    reload_on_land: bool,
    /// The buffer version last seen, and when it changed.
    seen: Option<(u64, f64)>,
    reloads: u64,
}

impl Session {
    /// A session for the file; carry out the effects.
    #[must_use]
    pub fn new() -> (Self, Vec<Effect>) {
        let s = Session { generation: 0, phase: Phase::Opening, sent: None, refused: None, error: None, in_flight: None, reload_on_land: false, seen: None, reloads: 0 };
        (s, vec![Effect::Open { generation: 0 }])
    }

    fn reopen(&mut self, out: &mut Vec<Effect>) {
        if let Phase::Open { token, .. } = &self.phase {
            out.push(Effect::Close { token: token.clone() });
        }
        self.generation += 1;
        self.phase = Phase::Opening;
        self.sent = None;
        self.refused = None;
        self.error = None;
        self.in_flight = None;
        self.reload_on_land = false;
        out.push(Effect::Open { generation: self.generation });
    }

    #[must_use]
    pub fn shown(&self) -> Shown {
        match &self.phase {
            Phase::Opening | Phase::Open { ready: false, .. } => Shown::Opening,
            Phase::Failed => Shown::Failed,
            Phase::Open { token, entry, ready: true } => Shown::Open(preview_src(token, entry, self.reloads)),
        }
    }

    /// The code of the host's last refused update, until one lands.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn show(&self) -> Option<Effect> {
        match &self.phase {
            Phase::Open { token, ready: true, .. } => Some(Effect::Show { token: token.clone(), reload: self.reloads }),
            _ => None,
        }
    }

    fn send(&mut self, version: u64, content: String) -> Option<Effect> {
        let Phase::Open { token, .. } = &self.phase else { return None };
        self.in_flight = Some(version);
        Some(Effect::Update { token: token.clone(), content })
    }

    /// The open reply for `generation`: `Ok((token, entry))` or the host's code.
    pub fn opened(&mut self, generation: u64, reply: Result<(String, String), String>, version: u64, content: String) -> Vec<Effect> {
        if generation != self.generation || self.phase != Phase::Opening {
            // A session nobody waits for any more.
            return reply.map(|(token, _)| vec![Effect::Close { token }]).unwrap_or_default();
        }
        match reply {
            Ok((token, entry)) => {
                self.phase = Phase::Open { token, entry, ready: false };
                self.send(version, content).into_iter().collect()
            }
            Err(code) => {
                self.phase = Phase::Failed;
                vec![Effect::Warn(format!("html preview open failed: {code}"))]
            }
        }
    }

    /// The reply to the update for `token`: Ok, or the host's code.
    pub fn updated(&mut self, token: &str, reply: Result<(), String>) -> Vec<Effect> {
        let Phase::Open { token: current, ready, .. } = &mut self.phase else { return Vec::new() };
        if current != token {
            return Vec::new();
        }
        let version = self.in_flight.take();
        let reload = std::mem::take(&mut self.reload_on_land);
        match reply {
            Ok(()) => {
                self.sent = version;
                self.refused = None;
                self.error = None;
                if !*ready {
                    *ready = true;
                } else if reload {
                    self.reloads += 1;
                } else {
                    return Vec::new();
                }
                self.show().into_iter().collect()
            }
            Err(code) => {
                let mut out = vec![Effect::Warn(format!("html preview update failed: {code}"))];
                if code == "SESSION_NOT_FOUND" {
                    self.reopen(&mut out);
                    return out;
                }
                self.refused = version;
                self.error = Some(code);
                if !*ready {
                    *ready = true;
                    out.extend(self.show());
                }
                out
            }
        }
    }

    /// Each frame, with the buffer's version and a way to read it: sends a change once
    /// typing has paused. Returns the effects and, while a change waits, how long until it
    /// is due (ms).
    pub fn tick(&mut self, now: f64, version: u64, content: impl FnOnce() -> String) -> (Vec<Effect>, Option<f64>) {
        match self.seen {
            Some((v, _)) if v == version => {}
            _ => self.seen = Some((version, now)),
        }
        let ready = matches!(self.phase, Phase::Open { ready: true, .. });
        if !ready || self.in_flight.is_some() || self.sent == Some(version) || self.refused == Some(version) {
            return (Vec::new(), None);
        }
        let since = self.seen.map_or(now, |(_, at)| at);
        let due = since + UPDATE_DEBOUNCE_MS;
        if now < due {
            return (Vec::new(), Some(due - now));
        }
        self.reload_on_land = true;
        (self.send(version, content()).into_iter().collect(), None)
    }

    /// The Reload button: resend the buffer and reload the page, or open again.
    pub fn reload(&mut self, version: u64, content: String) -> Vec<Effect> {
        let mut out = Vec::new();
        match &self.phase {
            Phase::Open { ready: true, .. } if self.in_flight.is_none() => {
                self.reload_on_land = true;
                out.extend(self.send(version, content));
            }
            Phase::Open { ready: true, .. } => self.reload_on_land = true,
            _ => self.reopen(&mut out),
        }
        out
    }

    /// The preview went away: close the host session.
    #[must_use]
    pub fn close(self) -> Vec<Effect> {
        match self.phase {
            Phase::Open { token, .. } => vec![Effect::Close { token }],
            _ => Vec::new(),
        }
    }

    /// The generation an open reply must carry.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

#[cfg(test)]
#[path = "html_preview_tests.rs"]
mod tests;
