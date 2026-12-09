//! The Report a Bug dialog (`ReportBugDialog`): it collects the host's redacted diagnostics when
//! it opens, previews the exact markdown, and files through the host's `gh`
//! (`POST /log/report-bug`). When `gh` is unavailable or fails, the report goes to the clipboard
//! and a prefilled `issues/new` page opens. Boundary logs carry kinds and counts only: never
//! the title, the body or the diagnostics. Screenshots stay on this device. Draft with AI
//! uses the model's one-shot run and never logs the draft.

use std::path::Path;

use client::http::{HttpError, HttpRequest, Method};
use model::acp::{BugReportInput, Event as AcpEvent};
use model::bug_report::{self, Cause, Context, Outcome};
use rune::clipboard::{ClipboardContent, ClipboardImage};
use rune::{El, TextEdit, Tx, col, icon, row, text, text_input};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::{Dialog, ToastKind};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

pub const KEY: &str = "report-bug";

/// One-shot request ids for Draft with AI, apart from the commit generator's.
const DRAFT_BASE: u64 = 0x4252_0000_0000;

/// A screenshot staged for the report. The bytes are a PNG. Nothing here is uploaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: String,
    pub png: Vec<u8>,
}

/// What a `/log/*` reply answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `POST /log/diagnostics`, for the dialog's open number `n`.
    Collect(u64),
    Submit,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Collect {
    #[default]
    Collecting,
    Ready(Context),
    Unavailable,
}

#[derive(Default)]
pub struct BugReportUi {
    pub title: TextEdit,
    pub description: TextEdit,
    pub field_error: Option<&'static str>,
    pub collect: Collect,
    pub preview_open: bool,
    pub submitting: bool,
    /// Bumps with every open, so a late collect of an earlier open is dropped.
    opened: u64,
    /// A fallback waiting for the next frame's clipboard and browser: the markdown and the URL.
    fallback: Option<(String, String, Cause, Option<String>)>,
    /// Each success toast's id with the issue its "Open issue" opens: one entry per filed
    /// report, so a toast still up keeps its own issue when another report is filed.
    issue_toasts: std::collections::BTreeMap<u64, String>,
    /// The filed issue "Open issue" asked for, opened on the next frame.
    pub(crate) open_issue: Option<String>,
    /// Screenshots staged on this device. The report's markdown counts them.
    pub shots: Vec<Shot>,
    /// Draft with AI is in flight.
    pub drafting: bool,
    /// The one-shot request of the draft in flight.
    draft_request: Option<u64>,
    draft_seq: u64,
    /// The next tick opens the screenshot picker.
    pick_shot: bool,
    /// The next tick copies this screenshot.
    copy_shot: Option<usize>,
    /// Every request sent, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(Step, HttpRequest)>,
}

fn log_boundary(message: &str) {
    log::warn!("[ReportBugDialog] {message}");
}

impl State {
    fn bug_send(&mut self, step: Step, request: HttpRequest) {
        #[cfg(test)]
        self.bug.sent.push((step.clone(), request.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, crate::host::Fetch::BugReport(step));
        }
    }

    /// Opens the dialog with an empty draft and starts the diagnostics collect.
    pub(crate) fn open_bug_report(&mut self) {
        let b = &mut self.bug;
        b.opened += 1;
        b.title = TextEdit::new("");
        b.description = TextEdit::new("");
        b.field_error = None;
        b.collect = Collect::Collecting;
        b.preview_open = false;
        b.submitting = false;
        b.shots.clear();
        b.drafting = false;
        let abandon = b.draft_request.take();
        let opened = b.opened;
        self.overlays.open(KEY);
        let request = HttpRequest {
            method: Method::Post,
            path: "/log/diagnostics".into(),
            body: Some(json!({})),
            command_id: None,
        };
        self.bug_send(Step::Collect(opened), request);
        if let Some(request) = abandon {
            self.acp_step(AcpEvent::AbandonOneShot(request));
        }
    }

    /// A paste into the dialog. An image is staged. Text still goes into the field.
    pub(crate) fn paste_bug_shot(&mut self, content: &rune::clipboard::ClipboardContent) -> bool {
        if self.bug.submitting || self.bug.drafting {
            return content.image().is_some();
        }
        let Some(image) = content.image() else { return false };
        let n = self.bug.shots.len() + 1;
        let name = if n == 1 {
            "Pasted image.png".to_owned()
        } else {
            format!("Pasted image {n}.png")
        };
        self.bug.shots.push(Shot { name, png: image.png().to_vec() });
        log::info!("[ReportBugDialog] staged a pasted screenshot");
        content.text().trim().is_empty()
    }

    /// Stages a screenshot from a file. A file that is not an image is ignored.
    pub(crate) fn stage_bug_shot(&mut self, path: &Path) -> bool {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return false;
        };
        let Ok(reader) = image::ImageReader::open(path) else {
            return false;
        };
        let Ok(reader) = reader.with_guessed_format() else {
            return false;
        };
        let Ok(image) = reader.decode() else {
            return false;
        };
        let mut png = Vec::new();
        if image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .is_err()
        {
            return false;
        }
        log::info!("[ReportBugDialog] staged a screenshot");
        self.bug.shots.push(Shot { name, png });
        true
    }

    /// Whether `request` is the draft in flight.
    pub(crate) fn is_bug_draft(&self, request: u64) -> bool {
        self.bug.draft_request == Some(request)
    }

    /// Draft with AI (`draftBugReport`). Failures keep the text the user typed.
    pub(crate) fn draft_bug_report(&mut self) {
        if self.bug.drafting || self.bug.submitting || self.bug.collect == Collect::Collecting {
            return;
        }
        if !self.git_has_usable_agent() {
            return;
        }
        let Some(cwd) = self
            .active_project()
            .and_then(|p| p.path.clone())
            .filter(|p| !p.is_empty())
        else {
            self.toasts.push(
                self.now,
                ui::overlay::ToastKind::Error,
                "AI draft unavailable",
                Some("The project working directory is not known yet — your text was kept."),
            );
            return;
        };
        self.bug.draft_seq += 1;
        let request = DRAFT_BASE + self.bug.draft_seq;
        self.bug.drafting = true;
        self.bug.draft_request = Some(request);
        log::info!("[ReportBugDialog] bug report draft started");
        let diagnostics = serde_json::to_value(self.bug_context()).unwrap_or(json!({}));
        self.acp_step(AcpEvent::DraftBugReport(
            BugReportInput {
                cwd,
                user_description: self.bug.description.text.clone(),
                diagnostics,
            },
            request,
        ));
    }

    /// The one-shot run answered. A null answer keeps the user's text.
    pub(crate) fn bug_draft_resolved(&mut self, value: &serde_json::Value) {
        self.bug.drafting = false;
        self.bug.draft_request = None;
        let title = value
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let body = value.get("body").and_then(|v| v.as_str()).unwrap_or("");
        if title.is_empty() {
            log::warn!("[ReportBugDialog] bug report draft failed (details withheld)");
            self.toasts.push(
                self.now,
                ui::overlay::ToastKind::Error,
                "AI draft unavailable",
                Some("The agent could not draft a report — your text was kept."),
            );
            return;
        }
        self.bug.title = TextEdit::new(title);
        self.bug.description = TextEdit::new(body);
        self.bug.field_error = None;
        log::info!("[ReportBugDialog] bug report draft finished");
    }

    /// Closes the dialog unless a submit or a draft is in flight.
    pub(crate) fn close_bug_report(&mut self) {
        if self.bug.submitting || self.bug.drafting {
            return;
        }
        if let Some(request) = self.bug.draft_request.take() {
            self.acp_step(AcpEvent::AbandonOneShot(request));
        }
        self.close(KEY);
    }

    /// The system image picker. A file that is not an image shows a toast.
    pub(crate) fn pick_bug_shot(&mut self, tx: &mut Tx) {
        if self.bug.submitting || self.bug.drafting {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions {
                title: "Add screenshot".into(),
                ..Default::default()
            }
            .filter("Images", &["png", "jpg", "jpeg", "gif"]);
            tx.open_file(options, |s: &mut State, answer, _| match answer {
                Ok(Some(path)) if s.stage_bug_shot(&path) => {}
                Ok(Some(_)) => s.bug_shot_rejected(),
                Ok(None) => log::info!("[ReportBugDialog] screenshot picker cancelled"),
                Err(e) => {
                    log::warn!("[ReportBugDialog] the screenshot picker failed: {e}");
                    s.bug_shot_rejected();
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            if !pick_bug_shot_web(self.waker.clone()) {
                self.bug_shot_rejected();
            }
        }
    }

    /// Copies one staged screenshot as a PNG image.
    pub(crate) fn copy_bug_shot(&mut self, index: usize, tx: &mut Tx) {
        let Some(png) = self.bug.shots.get(index).map(|s| s.png.clone()) else {
            return;
        };
        let Some(image) = ClipboardImage::from_png(png) else {
            self.bug_shot_rejected();
            return;
        };
        tx.copy_rich(ClipboardContent::default().with_image(image));
        log::info!("[ReportBugDialog] copied a screenshot");
    }

    fn bug_shot_rejected(&mut self) {
        self.toasts.push(
            self.now,
            ui::overlay::ToastKind::Error,
            "Could not add that screenshot",
            Some("Choose a PNG, JPEG or GIF image."),
        );
    }

    /// The one-shot run failed. The message can echo the prompt, so it stays out of the log.
    pub(crate) fn bug_draft_failed(&mut self) {
        self.bug.drafting = false;
        self.bug.draft_request = None;
        log::warn!("[ReportBugDialog] bug report draft failed (details withheld)");
        self.toasts.push(
            self.now,
            ui::overlay::ToastKind::Error,
            "AI draft unavailable",
            Some("The agent could not draft a report — your text was kept."),
        );
    }

    /// The context the report is built on: the collected one, or the honest placeholder.
    fn bug_context(&self) -> Context {
        match &self.bug.collect {
            Collect::Ready(context) => context.clone(),
            _ => Context::unavailable(),
        }
    }

    /// The preview: none while the collect runs.
    pub(crate) fn bug_markdown(&self) -> Option<String> {
        (self.bug.collect != Collect::Collecting).then(|| {
            bug_report::markdown(
                &self.bug_context(),
                &self.bug.title.text,
                &self.bug.description.text,
                self.bug.shots.len(),
            )
        })
    }

    pub(crate) fn bug_report_fetched(&mut self, step: Step, result: Result<Value, HttpError>) {
        match step {
            Step::Collect(opened) if opened == self.bug.opened => {
                self.bug.collect = match result
                    .ok()
                    .and_then(|data| serde_json::from_value::<Context>(data).ok())
                {
                    Some(context) => Collect::Ready(context),
                    None => {
                        log::warn!(
                            "[bug-report-api.collectBugReportContext] collect_bug_report_context failed"
                        );
                        Collect::Unavailable
                    }
                };
            }
            Step::Collect(_) => {}
            Step::Submit => self.bug_submitted(result),
        }
    }

    /// Submit report (`submit`): a title is required; the host's `gh` files it.
    pub(crate) fn submit_bug_report(&mut self) {
        let title = model::js_trim(&self.bug.title.text).to_owned();
        if title.is_empty() {
            self.bug.field_error = Some("Give the report a short title.");
            return;
        }
        if self.bug.submitting || self.bug.collect == Collect::Collecting {
            return;
        }
        self.bug.submitting = true;
        self.bug.field_error = None;
        let body = bug_report::markdown(
            &self.bug_context(),
            &self.bug.title.text,
            &self.bug.description.text,
            self.bug.shots.len(),
        );
        let request = HttpRequest {
            method: Method::Post,
            path: "/log/report-bug".into(),
            body: Some(json!({ "title": title, "body": body })),
            command_id: None,
        };
        self.bug_send(Step::Submit, request);
    }

    fn bug_submitted(&mut self, result: Result<Value, HttpError>) {
        self.bug.submitting = false;
        let title = model::js_trim(&self.bug.title.text).to_owned();
        let body = bug_report::markdown(
            &self.bug_context(),
            &self.bug.title.text,
            &self.bug.description.text,
            self.bug.shots.len(),
        );
        let outcome = match result {
            Ok(data) => serde_json::from_value::<Outcome>(data).ok(),
            Err(e) => {
                let code = match &e {
                    HttpError::Refused { code, .. } => code.clone(),
                    _ => "NETWORK_ERROR".into(),
                };
                log::warn!(
                    "[bug-report-api.submitBugReport] submit_bug_report failed (code={code})"
                );
                None
            }
        };
        let (cause, reason) = match outcome {
            Some(Outcome::Submitted { issue_url }) => {
                log::info!("[bug-report-api.submitBugReport] submit_bug_report filed an issue");
                let id = self.toasts.push(
                    self.now,
                    ToastKind::Success,
                    "Bug report filed",
                    Some("The GitHub issue was created."),
                );
                self.toasts.action(id, "Open issue");
                self.bug.issue_toasts.insert(id, issue_url);
                self.close(KEY);
                return;
            }
            Some(Outcome::Unavailable { reason }) => (Cause::Unavailable, Some(reason)),
            Some(Outcome::Failed { reason }) => (Cause::Failed, Some(reason)),
            None => (Cause::Transport, None),
        };
        log_boundary(&format!(
            "submit fell back to clipboard + prefilled issue ({cause:?})"
        ));
        let url = bug_report::issue_url(&self.bug_context(), &title, &body, true);
        self.bug.fallback = Some((body, url, cause, reason));
    }

    /// Runs a waiting fallback: the report onto the clipboard, the prefilled issue in the
    /// browser, and the toast that says so. The dialog stays open.
    pub(crate) fn bug_report_tick(&mut self, tx: &mut Tx) {
        if self.bug.pick_shot {
            self.bug.pick_shot = false;
            self.pick_bug_shot(tx);
        }
        if let Some(index) = self.bug.copy_shot.take() {
            self.copy_bug_shot(index, tx);
        }
        #[cfg(target_arch = "wasm32")]
        for (name, bytes) in take_picked_shots() {
            if !self.stage_bug_bytes(&name, &bytes) {
                self.bug_shot_rejected();
            }
        }
        if let Some(url) = self.bug.open_issue.take()
            && let Err(e) = tx.open_url(&url)
        {
            log_boundary(&format!("opening the filed issue failed ({e})"));
        }
        let Some((body, url, cause, reason)) = self.bug.fallback.take() else {
            return;
        };
        tx.copy(body);
        let opened = match tx.open_url(&url) {
            Ok(()) => true,
            Err(e) => {
                log_boundary(&format!("opening the prefilled issue failed ({e})"));
                false
            }
        };
        let why = bug_report::fallback_cause(cause, reason.as_deref());
        let (title, detail) = if opened {
            (
                "Report copied — prefilled issue opened",
                format!("{why} Paste the copied report into the issue in your browser."),
            )
        } else {
            (
                "Report copied to clipboard",
                format!(
                    "{why} The browser could not be opened — paste the report into a new GitHub issue."
                ),
            )
        };
        self.toasts
            .push(self.now, ToastKind::Info, title, Some(&detail));
    }
}

impl State {
    /// The success toast's "Open issue" (`openerApi.openUrlWithSystemBrowser(issueUrl)`).
    pub(crate) fn run_bug_issue_toast(&mut self, toast: u64) {
        let Some(url) = self.bug.issue_toasts.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        self.bug.open_issue = Some(url);
    }
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn screenshots(s: &State, t: &'static Tokens, busy: bool) -> El {
    let c = &t.colors;
    let add = Button::new("Add screenshot")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .disabled(busy)
        .build(t)
        .key("bug-add-shot")
        .on_press(|s: &mut State| s.bug.pick_shot = !s.bug.submitting && !s.bug.drafting);
    let mut block = col()
        .key("bug-shots")
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(text("Screenshots").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground))
                .child(add),
        )
        .child(
            text("Screenshots stay on this device — nothing is uploaded. Copy each image and paste it into the GitHub issue.")
                .font(sans(11.0, 400.0, 14.0))
                .color(c.muted_foreground)
                .wrap()
                .w_full(),
        );
    for (i, shot) in s.bug.shots.iter().enumerate() {
        let name = shot.name.clone();
        let copy_name = name.clone();
        block = block.child(
            row()
                .key(format!("bug-shot-{i}"))
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(name.clone())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.foreground)
                        .grow(1.0),
                )
                .child(
                    Button::new("Copy")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .disabled(busy)
                        .build(t)
                        .key(format!("bug-shot-copy-{i}"))
                        .label(format!("Copy {copy_name} to clipboard"))
                        .on_press(move |s: &mut State| {
                            if !s.bug.submitting && !s.bug.drafting {
                                s.bug.copy_shot = Some(i);
                            }
                        }),
                )
                .child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .disabled(busy)
                        .build(t)
                        .key(format!("bug-shot-remove-{i}"))
                        .label(format!("Remove {name}"))
                        .on_press(move |s: &mut State| {
                            if !s.bug.submitting && !s.bug.drafting {
                                s.bug.shots.remove(i);
                            }
                        }),
                ),
        );
    }
    block
}

fn caption(t: &Tokens, words: &str) -> El {
    text(words.to_owned())
        .font(sans(12.0, 500.0, 16.0))
        .color(t.colors.foreground)
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.overlays.is_open(KEY) {
        return;
    }
    let c = &t.colors;
    let b = &s.bug;
    let busy = b.submitting || b.drafting;
    let field = |edit: &TextEdit, name: &str, placeholder: &str| {
        text_input(edit, sans(if phone { 16.0 } else { 14.0 }, 400.0, 20.0))
            .label(name.to_owned())
            .placeholder(placeholder.to_owned(), c.muted_foreground)
            .color(c.foreground)
            .w_full()
            .px(12.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .focus_within_ring(1.0, -1.0, c.focus_ring)
    };
    let title = field(&b.title, "Title", "Short summary of the bug")
        .single_line()
        .key("bug-title")
        .h(36.0)
        .autofocus()
        .on_input_paste(|s: &mut State, content, _| s.paste_bug_shot(content))
        .on_edit(|s: &mut State| {
            s.bug.field_error = None;
            &mut s.bug.title
        });
    let description = field(
        &b.description,
        "What happened?",
        "Steps to reproduce, what you expected, and what actually happened.",
    )
    .key("bug-description")
    .h(96.0)
    .py(8.0)
    .on_input_paste(|s: &mut State, content, _| s.paste_bug_shot(content))
    .on_edit(|s: &mut State| &mut s.bug.description);
    let chevron = if b.preview_open {
        "ChevronUp"
    } else {
        "ChevronDown"
    };
    let toggle = row()
        .key("bug-preview-toggle")
        .role("button")
        .label("Preview — the exact markdown sent to GitHub")
        .w_full()
        .px(10.0)
        .py(6.0)
        .radius(6.0)
        .items_center()
        .justify_between()
        .fill(c.secondary.alpha(0.3))
        .hover(c.secondary.alpha(0.6))
        .border(1.0, c.border)
        .child(
            text("Preview — the exact markdown sent to GitHub")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        )
        .child(icon(glyph(chevron), 14.0).color(c.muted_foreground))
        .on_press(|s: &mut State| s.bug.preview_open = !s.bug.preview_open);
    let mut body = col()
        .key("bug-body")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(caption(t, "Title"))
                .child(title),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(caption(t, "What happened?"))
                .child(description),
        )
        .child(screenshots(s, t, busy))
        .child(toggle);
    if b.preview_open {
        if b.collect == Collect::Unavailable {
            body = body.child(
                text("Host diagnostics could not be collected — environment fields show as \"unavailable\". The report still works.")
                    .font(sans(11.0, 400.0, 14.0))
                    .color(c.warning)
                    .wrap()
                    .w_full(),
            );
        }
        let preview = s
            .bug_markdown()
            .unwrap_or_else(|| "Collecting diagnostics…".into());
        body = body.child(
            col()
                .key("report-markdown-preview")
                .w_full()
                .h(224.0)
                .padding(10.0)
                .radius(6.0)
                .fill(c.secondary.alpha(0.3))
                .border(1.0, c.border)
                .child(
                    text(preview)
                        .font(mono(11.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap()
                        .w_full(),
                )
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }),
        );
    }
    if let Some(problem) = b.field_error {
        body = body.child(
            text(problem)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive),
        );
    }
    let mut dialog = Dialog::new(KEY, "Report a bug")
        .description("Describe what went wrong. The preview below is the exact markdown sent to GitHub — nothing is filed silently.")
        .width(560.0)
        .child(body);
    if s.git_has_usable_agent() {
        let label = if s.bug.drafting {
            "Drafting…"
        } else {
            "Draft with AI"
        };
        dialog = dialog.footer(
            Button::new(label)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .disabled(
                    busy || s
                        .active_project()
                        .and_then(|p| p.path.as_deref())
                        .unwrap_or("")
                        .is_empty(),
                )
                .build(t)
                .key("bug-draft")
                .on_press(|s: &mut State| s.draft_bug_report()),
        );
    }
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .disabled(busy)
        .build(t)
        .key("bug-cancel")
        .on_press(|s: &mut State| s.close_bug_report());
    let submit = Button::new(if b.submitting {
        "Submitting…"
    } else {
        "Submit report"
    })
    .size(ButtonSize::Sm)
    .disabled(busy || b.collect == Collect::Collecting)
    .build(t)
    .key("bug-submit")
    .on_press(|s: &mut State| s.submit_bug_report());
    dialog
        .footer(cancel)
        .footer(submit)
        .open(true)
        .on_close(|s: &mut State| s.close_bug_report())
        .build(t, layer);
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PICKED_SHOTS: std::cell::RefCell<Vec<(String, Vec<u8>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "wasm32")]
fn take_picked_shots() -> Vec<(String, Vec<u8>)> {
    PICKED_SHOTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// The browser file input. Bytes land on the next tick.
#[cfg(target_arch = "wasm32")]
fn pick_bug_shot_web(wake: Option<rune::Waker>) -> bool {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    let Some(wake) = wake else { return false };
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(body) = document.body() else {
        return false;
    };
    let Some(input) = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return false;
    };
    input.set_type("file");
    input.set_accept("image/png,image/jpeg,image/gif");
    let _ = input.style().set_property("display", "none");
    if body.append_child(&input).is_err() {
        return false;
    }
    let picked = input.clone();
    let on_change = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let file = (event.type_() == "change")
            .then(|| picked.files())
            .flatten()
            .and_then(|list| list.get(0));
        picked.remove();
        let Some(file) = file else { return };
        let name = file.name();
        let wake = wake.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            PICKED_SHOTS.with(|q| q.borrow_mut().push((name, bytes)));
            wake.wake();
        });
    });
    let function = on_change.as_ref().unchecked_ref();
    if input
        .add_event_listener_with_callback("change", function)
        .is_err()
    {
        return false;
    }
    on_change.forget();
    input.click();
    true
}
