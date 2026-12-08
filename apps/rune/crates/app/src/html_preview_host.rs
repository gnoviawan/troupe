//! The HTML preview of an `.html` file (`HtmlPreview.tsx`): a host preview session serves
//! the editor's buffer, saved or not, at `/preview/<token>/<entry>` (#2134), and the page
//! loads in a browser pane of the server's browser host (R11's pane, on desktop and web
//! alike), drawn inside the editor tab instead of as a workspace tab. The pane asks the
//! server to show the session by token (`browser_tab_navigate {preview}`): the server
//! builds the page's URL on its own loopback listener, the one own-port path its browser
//! perimeter lets a tab load.
//!
//! A preview pane drawn in a frame keeps its session; one no frame drew (its tab closed,
//! hidden, or switched to Source) closes the session and its browser tab, as React's
//! unmount does. `model::editor::html_preview::Session` decides the calls.
//!
//! The console panel reads the host browser tab's CDP console observations through
//! `browser_tab_console`, the pane equivalent of React's `postMessage` console bridge.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use client::http::{HttpError, HttpRequest, Method};
use model::editor::html_preview::{Effect, Session, Shown};
use rune::{El, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::type_::{mono, sans};

use crate::State;
use crate::host::Fetch;

/// What an `/html-preview/*` reply answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlFetch {
    /// `tab` names the preview instance (its pane), so a reply for a preview that closed
    /// and was shown again does not land on the new one.
    Open {
        path: String,
        tab: String,
        generation: u64,
    },
    Update {
        path: String,
        token: String,
    },
    Close,
}

struct Preview {
    session: Session,
    /// The embedded browser pane's id.
    tab: String,
    /// The console panel shows.
    console_open: bool,
}

#[derive(Default)]
pub struct HtmlPreviews {
    previews: BTreeMap<String, Preview>,
    /// The files whose preview pane the latest `view` pass drew.
    pub(crate) shown_now: RefCell<BTreeSet<String>>,
    /// Drawn files with no session yet that already woke the window once, so a newly
    /// drawn pane opens at once without waking every frame.
    woke: RefCell<BTreeSet<String>>,
    next: u64,
}

/// The buffer's version as one number.
fn version(doc: &model::editor::Doc) -> u64 {
    let (a, b) = doc.version();
    a.rotate_left(32) ^ b
}

fn refusal_code(e: &HttpError) -> String {
    match e {
        HttpError::Refused { code, .. } => code.clone(),
        HttpError::Network(_) => "NETWORK_ERROR".to_owned(),
        HttpError::InProgress => "COMMAND_IN_PROGRESS".to_owned(),
    }
}

/// The bar's note for a refused update.
pub(crate) fn update_error_note(code: &str) -> String {
    format!("The preview could not be updated ({code}). Edit or Reload to try again.")
}

fn post(path: &str, body: Value) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        path: path.to_owned(),
        body: Some(body),
        command_id: None,
    }
}

impl State {
    /// The buffer of `path` and its version, while the file is open and read.
    fn html_buffer(&self, path: &str) -> Option<(u64, String)> {
        let doc = self
            .editors
            .docs
            .docs
            .get(path)
            .filter(|d| d.load == model::editor::Load::Ready)?;
        Some((version(doc), doc.editor.rope().to_string()))
    }

    /// Opens and closes sessions for the preview panes drawn, and sends edits once typing
    /// pauses. Returns when the next pending edit is due (`State::now` seconds).
    pub(crate) fn pump_html_previews(&mut self, now: f64) -> Option<f64> {
        let shown = self.html_previews.shown_now.borrow().clone();
        self.html_previews
            .woke
            .borrow_mut()
            .retain(|p| shown.contains(p));
        let gone: Vec<String> = self
            .html_previews
            .previews
            .keys()
            .filter(|p| !shown.contains(*p) || self.html_buffer(p).is_none())
            .cloned()
            .collect();
        for path in gone {
            if let Some(preview) = self.html_previews.previews.remove(&path) {
                self.close_browser_runtime(&preview.tab);
                self.run_html_effects(&path, preview.session.close());
            }
        }
        for path in shown {
            if self.html_previews.previews.contains_key(&path) || self.html_buffer(&path).is_none()
            {
                continue;
            }
            let tab = format!("html-preview-{}", self.html_previews.next);
            self.html_previews.next += 1;
            if !self.open_embedded_browser(&tab) {
                continue;
            }
            log::info!("[editor] html preview opened");
            let (session, effects) = Session::new();
            self.html_previews.previews.insert(
                path.clone(),
                Preview {
                    session,
                    tab,
                    console_open: false,
                },
            );
            self.run_html_effects(&path, effects);
        }
        let mut next: Option<f64> = None;
        let mut console_polls = Vec::new();
        let paths: Vec<String> = self.html_previews.previews.keys().cloned().collect();
        for path in paths {
            let Some(doc) = self.editors.docs.docs.get(&path) else {
                continue;
            };
            let v = version(doc);
            let Some(preview) = self.html_previews.previews.get_mut(&path) else {
                continue;
            };
            let preview_tab = preview.tab.clone();
            let (effects, wait) = preview
                .session
                .tick(now * 1000.0, v, || doc.editor.rope().to_string());
            if let Some(ms) = wait {
                let due = now + ms / 1000.0;
                next = Some(next.map_or(due, |n| n.min(due)));
            }
            self.run_html_effects(&path, effects);
            if let Some(rt) = self.browser.panes.get_mut(&preview_tab) {
                if now >= rt.console_next_poll {
                    rt.console_next_poll = now + if rt.host_tab_id.is_some() { 1.0 } else { 0.5 };
                    if rt.host_tab_id.is_some() {
                        console_polls.push(preview_tab.clone());
                    }
                }
                next =
                    Some(next.map_or(rt.console_next_poll, |n: f64| n.min(rt.console_next_poll)));
            }
        }
        for tab in console_polls {
            self.request_browser_console(&tab);
        }
        next
    }

    fn run_html_effects(&mut self, path: &str, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Open { generation } => {
                    let tab = self
                        .html_previews
                        .previews
                        .get(path)
                        .map(|p| p.tab.clone())
                        .unwrap_or_default();
                    let tag = Fetch::HtmlPreview(HtmlFetch::Open {
                        path: path.to_owned(),
                        tab,
                        generation,
                    });
                    self.html_request(post("/html-preview/open", json!({ "path": path })), tag);
                }
                Effect::Update { token, content } => {
                    let tag = Fetch::HtmlPreview(HtmlFetch::Update {
                        path: path.to_owned(),
                        token: token.clone(),
                    });
                    self.html_request(
                        post(
                            "/html-preview/update",
                            json!({ "token": token, "content": content }),
                        ),
                        tag,
                    );
                }
                Effect::Close { token } => {
                    if let Some(host) = &mut self.host {
                        host.request(
                            post("/html-preview/close", json!({ "token": token })),
                            Fetch::HtmlPreview(HtmlFetch::Close),
                        );
                    }
                }
                Effect::Show { token, reload } => {
                    if let Some(tab) = self.html_previews.previews.get(path).map(|p| p.tab.clone())
                    {
                        self.browser_show_preview(&tab, &token, reload);
                    }
                }
                Effect::Warn(message) => log::warn!("[editor] {message}"),
            }
        }
    }

    /// Sends an `/html-preview/*` call; without a server, it fails at once.
    fn html_request(&mut self, request: HttpRequest, tag: Fetch) {
        match &mut self.host {
            Some(host) => host.request(request, tag),
            None => {
                if let Fetch::HtmlPreview(tag) = tag {
                    self.html_preview_replied(tag, Err(HttpError::Network("no server".to_owned())));
                }
            }
        }
    }

    pub(crate) fn html_preview_replied(
        &mut self,
        tag: HtmlFetch,
        result: Result<Value, HttpError>,
    ) {
        let effects = match tag {
            HtmlFetch::Close => {
                if let Err(e) = result {
                    log::warn!("[editor] html preview close failed: {}", refusal_code(&e));
                }
                return;
            }
            HtmlFetch::Open {
                path,
                tab,
                generation,
            } => {
                let reply = result.map_err(|e| refusal_code(&e)).and_then(|v| {
                    let token = v
                        .get("token")
                        .and_then(Value::as_str)
                        .ok_or("INVALID_REPLY")?;
                    let entry = v
                        .get("entry")
                        .and_then(Value::as_str)
                        .ok_or("INVALID_REPLY")?;
                    Ok((token.to_owned(), entry.to_owned()))
                });
                let reply = reply.map_err(|e: String| e);
                let buffer = self.html_buffer(&path);
                match (
                    self.html_previews
                        .previews
                        .get_mut(&path)
                        .filter(|p| p.tab == tab),
                    buffer,
                ) {
                    (Some(preview), Some((v, content))) => {
                        (path, preview.session.opened(generation, reply, v, content))
                    }
                    // The preview went away while it opened: close what the host opened.
                    _ => match reply {
                        Ok((token, _)) => (path, vec![Effect::Close { token }]),
                        Err(_) => return,
                    },
                }
            }
            HtmlFetch::Update { path, token } => {
                let Some(preview) = self.html_previews.previews.get_mut(&path) else {
                    return;
                };
                let effects = preview
                    .session
                    .updated(&token, result.map(|_| ()).map_err(|e| refusal_code(&e)));
                (path, effects)
            }
        };
        self.run_html_effects(&effects.0, effects.1);
    }

    /// The preview bar's console toggle.
    fn html_preview_toggle_console(&mut self, path: &str) {
        if let Some(preview) = self.html_previews.previews.get_mut(path) {
            preview.console_open = !preview.console_open;
        }
    }

    /// The preview bar's Reload: resend the buffer and load the page again, or reopen.
    fn html_preview_reload(&mut self, path: &str) {
        let Some((v, content)) = self.html_buffer(path) else {
            return;
        };
        let Some(preview) = self.html_previews.previews.get_mut(path) else {
            return;
        };
        let effects = preview.session.reload(v, content);
        self.run_html_effects(path, effects);
    }

    /// The preview pane of the HTML file `path` (`HtmlPreview`): its bar with Reload, then
    /// the page, the failure note, or the loading note.
    pub(crate) fn html_preview_pane(&self, t: &'static Tokens, path: &str, phone: bool) -> El {
        self.html_previews
            .shown_now
            .borrow_mut()
            .insert(path.to_owned());
        let c = &t.colors;
        let preview = self.html_previews.previews.get(path);
        if preview.is_none()
            && self.html_previews.woke.borrow_mut().insert(path.to_owned())
            && let Some(wake) = &self.waker
        {
            // The poll that opens the session ran before this pane was drawn.
            wake();
        }
        let shown = preview.map_or(Shown::Opening, |p| p.session.shown());
        let entries = preview
            .and_then(|p| self.browser.panes.get(&p.tab))
            .map(|rt| rt.console.as_slice())
            .unwrap_or(&[]);
        let errors = entries
            .iter()
            .filter(|entry| entry.level == "error")
            .count();
        let summary = if errors > 0 {
            format!("{} error{}", errors, if errors == 1 { "" } else { "s" })
        } else {
            format!(
                "{} message{}",
                entries.len(),
                if entries.len() == 1 { "" } else { "s" }
            )
        };
        let console_open = preview.is_some_and(|p| p.console_open);
        let console_label = format!(
            "{} console, {}",
            if console_open { "Hide" } else { "Show" },
            summary
        );
        let console_path = path.to_owned();
        let console_count = if errors > 0 {
            summary.clone()
        } else {
            entries.len().to_string()
        };
        let console_ink = if errors > 0 {
            c.destructive
        } else if console_open {
            c.foreground
        } else {
            c.muted_foreground
        };
        let console_toggle = row()
            .key(format!("html-preview-console-toggle-{path}"))
            .role("button")
            .label(console_label)
            .checked(console_open)
            .min_w(if phone { 44.0 } else { 0.0 })
            .h(if phone { 44.0 } else { 24.0 })
            .px(if phone { 12.0 } else { 6.0 })
            .gap(4.0)
            .center()
            .radius(6.0)
            .fill(if console_open {
                c.foreground.alpha(0.06)
            } else {
                rune::Color::TRANSPARENT
            })
            .hover(c.secondary)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .help(if console_open {
                "Hide console"
            } else {
                "Show console"
            })
            .on_press(move |s: &mut State| s.html_preview_toggle_console(&console_path))
            .child(
                rune::icon(&theme::icons::TERMINAL, 14.0)
                    .color(console_ink)
                    .a11y_hidden(),
            )
            .child(
                text(console_count)
                    .font(sans(
                        if phone { 15.0 } else { 12.0 },
                        400.0,
                        if phone { 20.0 } else { 16.0 },
                    ))
                    .color(console_ink),
            );
        let reload_path = path.to_owned();
        let mut reload = ui::shell::rail_button(
            t,
            &theme::icons::ROTATE_CW,
            "Reload preview",
            if phone { 44.0 } else { 24.0 },
            14.0,
            false,
        )
        .key(format!("html-preview-reload-{path}"))
        .help("Reload preview");
        if shown == Shown::Opening && preview.is_some() {
            reload = reload.opacity(0.5).focusable(false);
        } else {
            reload = reload.on_press(move |s: &mut State| s.html_preview_reload(&reload_path));
        }
        let bar = row()
            .key(format!("html-preview-bar-{path}"))
            .w_full()
            .h(if phone { 44.0 } else { 32.0 })
            .px(if phone { 8.0 } else { 6.0 })
            .gap(4.0)
            .items_center()
            .justify_end()
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
        // The host refused the last edit (too large, unreadable): say so instead of
        // silently showing the older page.
        let bar = match preview.and_then(|p| p.session.error()) {
            Some(code) => bar.child(
                text(update_error_note(code))
                    .key(format!("html-preview-error-{path}"))
                    .font(sans(
                        if phone { 15.0 } else { 12.0 },
                        400.0,
                        if phone { 20.0 } else { 16.0 },
                    ))
                    .color(c.destructive)
                    .grow(1.0)
                    .min_w(0.0),
            ),
            None => bar,
        }
        .child(console_toggle)
        .child(reload);
        let note = |message: &str| {
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .padding(16.0)
                .child(
                    text(message.to_owned())
                        .font(sans(
                            if phone { 15.0 } else { 12.0 },
                            400.0,
                            if phone { 20.0 } else { 16.0 },
                        ))
                        .color(c.muted_foreground),
                )
        };
        let page = match (
            &shown,
            preview.and_then(|p| self.browser.panes.get(&p.tab).map(|rt| (p, rt))),
        ) {
            (Shown::Failed, _) => note("The preview could not be loaded. Reload to try again."),
            (Shown::Open(_), Some((p, rt))) if rt.has_frame || rt.host_tab_id.is_some() => {
                self.browser.embedded_now.borrow_mut().insert(p.tab.clone());
                let mut stage = col()
                    .key(format!("html-preview-stage-{path}"))
                    .w_full()
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(0.0)
                    .fill(rune::Color::WHITE)
                    .child(Self::pane_surface(
                        t, &p.tab, &rt.pixels, phone, false, None,
                    ));
                if let Some(overlay) = self.browser_dialog_overlay(t, &p.tab, phone) {
                    stage = stage.child(overlay);
                }
                stage
            }
            (Shown::Open(_), Some((p, rt))) => {
                // The browser tab opens with the page; it draws once it has a frame.
                self.browser.embedded_now.borrow_mut().insert(p.tab.clone());
                match &rt.status_note {
                    Some(why) => note(why),
                    None => note("Loading..."),
                }
            }
            _ => note("Loading..."),
        };
        let mut root = col()
            .key(format!("html-preview-{path}"))
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .fill(c.background)
            .child(bar)
            .child(page);
        if console_open {
            let rows: Vec<El> = entries
                .iter()
                .map(|entry| {
                    let ink = match entry.level.as_str() {
                        "error" => c.destructive,
                        "warn" | "warning" => c.warning,
                        _ => c.muted_foreground,
                    };
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(entry.level.clone())
                                .font(mono(12.0, 400.0, 16.0))
                                .color(ink),
                        )
                        .child(
                            text(entry.text.clone())
                                .font(mono(12.0, 400.0, 16.0))
                                .color(c.secondary_foreground)
                                .min_w(0.0),
                        )
                })
                .collect();
            let body = if rows.is_empty() {
                col().w_full().child(
                    text("No output")
                        .font(mono(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                )
            } else {
                col().w_full().children(rows)
            };
            root = root.child(
                col()
                    .key(format!("html-preview-console-{path}"))
                    .role("log")
                    .label("Preview console")
                    .w_full()
                    .h(128.0)
                    .px(12.0)
                    .py(6.0)
                    .fill(c.card)
                    .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                    .scroll(rune::ScrollSpec { stick_bottom: true })
                    .child(body),
            );
        }
        root
    }
}

#[cfg(test)]
#[path = "html_preview_host_tests.rs"]
mod tests;
