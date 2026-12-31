//! The Report a Bug dialog (`ReportBugDialog`): it collects the host's redacted diagnostics when
//! it opens, previews the exact markdown, and files through the host's `gh`
//! (`POST /log/report-bug`). When `gh` is unavailable or fails, the report goes to the clipboard
//! and a prefilled `issues/new` page opens. Boundary logs carry kinds and counts only: never
//! the title, the body or the diagnostics. Screenshots stay on this device. Draft with AI
//! uses the model's one-shot run and never logs the draft.
//!
//! It also holds the crash prompt: when the desktop's panic hook left a `last-crash.txt`, the
//! desktop consumes it and the shell opens "Troupe closed unexpectedly", whose Report a bug
//! button opens this dialog with the crash file and the application log attached. Both are
//! redacted with the host's own rules (`model::bug_report::redact`) before they reach the
//! report, and nothing is sent without the user.

use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use std::path::Path;

use client::http::{HttpError, HttpRequest, Method};
use model::acp::{BugReportInput, Event as AcpEvent};
use model::bug_report::{self, Cause, Context, Outcome};
use rune::clipboard::{ClipboardContent, ClipboardImage};
use rune::{El, TextEdit, Tx, col, icon, row, text, text_input};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::{Dialog, ToastKind};
use ui::type_::{MONO_XS, TEXT_BASE, TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

pub const KEY: &str = "report-bug";
/// The prompt a crash from the previous run opens.
pub const CRASH_KEY: &str = "crash-report";

/// One-shot request ids for Draft with AI, apart from the commit generator's.
const DRAFT_BASE: u64 = 0x4252_0000_0000;

/// A screenshot staged for the report. The bytes are a PNG. Nothing here is uploaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: String,
    pub png: Vec<u8>,
}

/// The crash the previous run left, read by the desktop at launch. It is redacted and consumed
/// (renamed to `.shown` by the desktop's `logs::clear_crash`) before it reaches the shell, so
/// the prompt shows once and holding the text is all this state does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Crash {
    /// `last-crash.txt`, redacted: what closed, the version, the OS, the message and the backtrace.
    pub summary: String,
    /// The tail of the Rune application log, redacted, when it could be read.
    pub log: Option<String>,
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
    /// The previous run's crash while its prompt or attached report is open.
    pub crash: Option<Crash>,
    /// Every request sent, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(Step, HttpRequest)>,
}

/// The end of the application log attached to a crash report.
const LOG_ATTACHMENT_LABEL: &str = "troupe-rune.log tail (the end of the run that closed)";

/// GitHub's issue-body limit, in characters (`body is too long (maximum is 65536 characters)`).
/// The preview, the submit and the clipboard fallback all use this one bounded body.
const ISSUE_BODY_MAX: usize = 65_536;

/// How the room left after the user's text and the screenshots note is split: the crash summary
/// keeps its head, where the message is, and the two log tails share the rest.
const CRASH_SUMMARY_SHARE: usize = 3;

/// A `<details>` block whose fence nothing in `text` can close, as the report's own log tail
/// does.
fn details(summary: &str, text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    format!("<details>\n<summary>{summary}</summary>\n\n{fence}text\n{text}\n{fence}\n\n</details>\n")
}

/// `text`'s head, at most `max` characters: a long crash file keeps its start, where the
/// message is.
fn head(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let end = text.char_indices().nth(max).map_or(text.len(), |(i, _)| i);
    format!("{}…[truncated]", &text[..end])
}

/// `text`'s end, at most `max` characters, starting on a line boundary: a log tail keeps the
/// newest lines.
fn tail_text(text: &str, max: usize) -> String {
    let chars = text.chars().count();
    if chars <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut start = text.char_indices().nth(chars - max).map_or(text.len(), |(i, _)| i);
    // Do not start mid-line: skip the partial first line when the cut did not land on one.
    if start > 0
        && !text[..start].ends_with('\n')
        && let Some(nl) = text[start..].find('\n')
    {
        start += nl + 1;
    }
    format!("[truncated]…{}", &text[start..])
}

/// Cut `body` to [`ISSUE_BODY_MAX`] on a character boundary: the last stop for a report whose
/// own markdown is over GitHub's limit.
fn fit_issue_body(mut body: String) -> String {
    if body.chars().count() <= ISSUE_BODY_MAX {
        return body;
    }
    let cut = body.char_indices().nth(ISSUE_BODY_MAX).map_or(body.len(), |(i, _)| i);
    body.truncate(cut);
    body
}

/// The crash report sections: the crash file's head, then the application log's tail. Each takes
/// the budget [`State::bug_body`] gives it, so the whole body stays under GitHub's issue-body
/// limit without a cut landing inside a fence.
fn crash_sections(crash: &Crash, summary_budget: usize, log_budget: usize) -> String {
    let summary = head(&crash.summary, summary_budget);
    let log = crash
        .log
        .as_deref()
        .filter(|log| !log.is_empty())
        .map(|log| tail_text(log, log_budget));
    let mut out = String::from("\n### Crash report\n\n");
    out.push_str(&details("last-crash.txt (the run that closed unexpectedly)", &summary));
    out.push_str("\n### Application log\n\n");
    match log {
        Some(log) => out.push_str(&details(LOG_ATTACHMENT_LABEL, &log)),
        None => out.push_str("_The application log (troupe-rune.log) was unavailable._\n"),
    }
    out
}

fn log_boundary(message: &str) {
    log::warn!("[ReportBugDialog] {message}");
}

impl State {
    fn bug_send(&mut self, step: Step, request: HttpRequest) {
        #[cfg(test)]
        self.bug.sent.push((step.clone(), request.clone()));
        if let Some(host) = &mut self.session.host {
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
        // A tick belongs to the last report's screenshot, not to one staged in its place.
        self.session.chat.copy_ticks.retain(|key, _| !key.starts_with(COPY_SHOT));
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

    /// Offers the crash the desktop read at launch, redacted with the host's own rules so the
    /// crash file and the application log never carry a secret or the user's home path into the
    /// report. The prompt opens now and files nothing: its Report a bug button only opens the
    /// report dialog. The crash also goes to the host once the prompt closes, for its error
    /// reports (`client_reports`).
    pub fn offer_crash(&mut self, summary: String, log: Option<String>) {
        let summary = bug_report::redact::redact_text(&summary);
        if summary.trim().is_empty() {
            return;
        }
        log::info!(
            "[ReportBugDialog] crash offered (summary {} chars, log {})",
            summary.chars().count(),
            if log.is_some() { "attached" } else { "none" }
        );
        self.report_crash_file(&summary, false);
        let log = log.map(|log| bug_report::redact::redact_text(&log));
        self.bug.crash = Some(Crash { summary, log });
        self.overlays.open(CRASH_KEY);
    }

    /// Not now: closes the crash prompt and drops the attachment. The desktop consumed the crash
    /// file before offering it, so there is nothing to rename here.
    pub(crate) fn dismiss_crash(&mut self) {
        self.bug.crash = None;
        self.close(CRASH_KEY);
        log::info!("[ReportBugDialog] crash prompt dismissed");
    }

    /// Report a bug: opens the report dialog prefilled, with the crash and the application log
    /// attached to the markdown the user previews and submits.
    pub(crate) fn report_crash(&mut self) {
        self.close(CRASH_KEY);
        self.open_bug_report();
        self.bug.title = TextEdit::new("Troupe closed unexpectedly");
        self.bug.description = TextEdit::new("");
        log::info!("[ReportBugDialog] crash report opened");
    }

    /// A generic close (Escape, Back, the stack popping under a dialog) removes an overlay
    /// without its own close handler. Once neither the prompt nor the report is open, the
    /// attachment is dropped, so a later report never inherits it. The crash file itself was
    /// consumed when the desktop read it, so nothing here touches the disk.
    fn forget_closed_crash(&mut self) {
        if self.bug.crash.is_some() && !self.overlays.is_open(CRASH_KEY) && !self.overlays.is_open(KEY) {
            self.bug.crash = None;
        }
    }

    /// The report markdown: the model's report, plus the crash and app log when attached. Each
    /// section gets a fixed budget in priority order: the user's text and the screenshots note
    /// are never cut, the crash keeps its head, and the two log tails share what is left, each
    /// keeping its newest lines. The body therefore never needs a cut inside a fence and every
    /// fence and `<details>` stays closed.
    fn bug_body(&self) -> String {
        let context = self.bug_context();
        let title = &self.bug.title.text;
        let description = &self.bug.description.text;
        let shots = self.bug.shots.len();
        let crash = self.bug.crash.as_ref();

        // What the body costs with empty tails: the user's text, the environment, the log and
        // crash blocks' own markdown, and the screenshots note. None of it may be cut.
        let mut empty = context.clone();
        empty.log_tail = String::new();
        let fixed = bug_report::markdown(&empty, title, description, shots).chars().count()
            + crash.map_or(0, |crash| crash_sections(crash, 0, 0).chars().count());
        let room = ISSUE_BODY_MAX.saturating_sub(fixed);

        let mut summary_budget = room / CRASH_SUMMARY_SHARE;
        let summary_cost =
            crash.map_or(0, |crash| head(&crash.summary, summary_budget).chars().count());
        let logs_room = room.saturating_sub(summary_cost);

        // The host log tail and the Rune log tail share the rest. With neither, there is
        // nothing left to attach.
        let has_host = context.log_available && !context.log_tail.is_empty();
        let has_rune = crash
            .and_then(|crash| crash.log.as_deref())
            .is_some_and(|log| !log.is_empty());
        let shares = has_host as usize + has_rune as usize;
        let each = logs_room / shares.max(1);
        let (mut host_budget, mut rune_budget) = (0, 0);
        if has_host && has_rune {
            (host_budget, rune_budget) = (each, logs_room - each);
        } else if has_host {
            host_budget = logs_room;
        } else if has_rune {
            rune_budget = logs_room;
        }

        loop {
            let mut bounded = context.clone();
            if has_host {
                bounded.log_tail = tail_text(&context.log_tail, host_budget);
            }
            let mut body = bug_report::markdown(&bounded, title, description, shots);
            if let Some(crash) = crash {
                body.push_str(&crash_sections(crash, summary_budget, rune_budget));
            }
            let over = body.chars().count().saturating_sub(ISSUE_BODY_MAX);
            if over == 0 {
                return body;
            }
            // A dynamic fence grows with backticks in the kept text and a tail prefix costs a
            // few characters, so shrink the section with the most room and rebuild.
            if rune_budget >= host_budget && rune_budget > 0 {
                rune_budget = rune_budget.saturating_sub(over);
            } else if host_budget > 0 {
                host_budget = host_budget.saturating_sub(over);
            } else if summary_budget > 0 {
                summary_budget = summary_budget.saturating_sub(over);
            } else {
                return fit_issue_body(body);
            }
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

    /// Stages PNG bytes, or any image the `image` crate can read.
    pub(crate) fn stage_bug_memory(&mut self, name: &str, bytes: &[u8]) -> bool {
        let Ok(image) = image::load_from_memory(bytes) else { return false };
        let mut png = Vec::new();
        if image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_err() {
            return false;
        }
        log::info!("[ReportBugDialog] staged a screenshot");
        self.bug.shots.push(Shot { name: name.to_owned(), png });
        true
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
                Some("The project working directory is not known yet. Your text was kept."),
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
                Some("The agent could not draft a report. Your text was kept."),
            );
            return;
        }
        self.bug.title.replace_text(title);
        self.bug.description.replace_text(body);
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
        self.bug.crash = None;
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
                title: "Attach files".into(),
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
            if !web::pick(self.waker.clone()) {
                self.bug_shot_rejected();
            }
        }
    }

    /// Unstages a screenshot. The ones after it move up a place, so no tick stays on a place.
    pub(crate) fn remove_bug_shot(&mut self, index: usize) {
        self.bug.shots.remove(index);
        self.session.chat.copy_ticks.retain(|key, _| !key.starts_with(COPY_SHOT));
    }

    /// Copies one staged screenshot as a PNG image.
    pub(crate) fn copy_bug_shot(&mut self, index: usize, tx: &mut Tx) {
        let Some(png) = self.bug.shots.get(index).map(|s| s.png.clone()) else {
            return;
        };
        let (copied, opened) = (png.clone(), self.bug.opened);
        let Some(image) = ClipboardImage::from_png(png) else {
            self.bug_shot_rejected();
            return;
        };
        tx.copy_rich_then(ClipboardContent::default().with_image(image), move |s: &mut State, result, tx: &mut Tx| {
            match result {
                Ok(()) => {
                    log::info!("[ReportBugDialog] copied a screenshot");
                    // The list can have changed while the clipboard answered.
                    if s.bug.opened == opened && s.bug.shots.get(index).is_some_and(|shot| shot.png == copied) {
                        s.mark_copied(&copy_shot_key(index), tx);
                    }
                }
                Err(rune::CopyError::Superseded) => {}
                Err(err) => {
                    log::warn!("[ReportBugDialog] copying a screenshot failed: {err}");
                    s.toasts.push(s.now, ToastKind::Error, "Could not copy the image to the clipboard", None);
                }
            }
        });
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
            Some("The agent could not draft a report. Your text was kept."),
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
        (self.bug.collect != Collect::Collecting).then(|| self.bug_body())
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
        let body = self.bug_body();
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
        let body = self.bug_body();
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
                self.bug.crash = None;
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
        self.forget_closed_crash();
        if self.bug.pick_shot {
            self.bug.pick_shot = false;
            self.pick_bug_shot(tx);
        }
        if let Some(index) = self.bug.copy_shot.take() {
            self.copy_bug_shot(index, tx);
        }
        #[cfg(target_arch = "wasm32")]
        for (name, bytes) in web::take_picked_shots() {
            if !self.stage_bug_memory(&name, &bytes) {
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
                "Report copied, prefilled issue opened",
                format!("{why} Paste the copied report into the issue in your browser."),
            )
        } else {
            (
                "Report copied to clipboard",
                format!(
                    "{why} The browser could not be opened. Paste the report into a new GitHub issue."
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
    let add = ui::quiet_icon_button(t, glyph("Paperclip"), "Attach files", 32.0, 16.0)
        .key("bug-add-shot")
        .disabled(busy)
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
                .child(text("Screenshots").font(TEXT_XS).color(c.muted_foreground))
                .child(add),
        )
        .child(
            text("Screenshots stay on this device. Nothing is uploaded. Copy each image and paste it into the GitHub issue.")
                .font(TEXT_XS)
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
                        .font(TEXT_XS)
                        .color(c.foreground)
                        .grow(1.0),
                )
                .child(
                    Button::new(s.copy_words(&copy_shot_key(i), "Copy").0)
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
                                s.remove_bug_shot(i);
                            }
                        }),
                ),
        );
    }
    block
}

const COPY_SHOT: &str = "bug-shot-copy-";

/// A staged screenshot's Copy button in [`State::mark_copied`].
fn copy_shot_key(index: usize) -> String {
    format!("{COPY_SHOT}{index}")
}

fn caption(t: &Tokens, words: &str) -> El {
    text(words.to_owned())
        .font(TEXT_XS_MEDIUM)
        .color(t.colors.foreground)
}

/// Most characters of the crash file the prompt previews; the full text goes in the report.
const CRASH_PREVIEW_CHARS: usize = 4000;

/// The crash prompt: what closed unexpectedly, with the report action. The prompt never files a
/// bug report; only the report dialog's Submit does, after the user sees its preview.
fn crash_prompt(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let (true, Some(crash)) = (s.overlays.is_open(CRASH_KEY), &s.bug.crash) else {
        return;
    };
    let c = &t.colors;
    let preview = if crash.summary.chars().count() > CRASH_PREVIEW_CHARS {
        format!("{}…", crash.summary.chars().take(CRASH_PREVIEW_CHARS).collect::<String>())
    } else {
        crash.summary.clone()
    };
    let dismiss = Button::new("Not now")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("crash-dismiss")
        .on_press(|s: &mut State| s.dismiss_crash());
    let report = Button::new("Report a bug")
        .size(ButtonSize::Sm)
        .build(t)
        .key("crash-report")
        .on_press(|s: &mut State| s.report_crash());
    Dialog::new(CRASH_KEY, "Troupe closed unexpectedly")
        .title_icon(icon(glyph("Bug"), 16.0).key("crash-title-icon").color(c.muted_foreground).a11y_hidden())
        .description("Troupe Rune closed unexpectedly on the last start. A bug report attaches the crash details and the application log, and is filed only when you submit it.")
        .width(560.0)
        .child(
            col()
                .key("crash-summary")
                .w_full()
                .h(180.0)
                .padding(10.0)
                .radius(6.0)
                .fill(c.secondary.alpha(0.3))
                .border(1.0, c.border)
                .child(
                    text(preview)
                        .font(MONO_XS)
                        .color(c.muted_foreground)
                        .wrap()
                        .w_full(),
                )
                .scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t),
        )
        .footer(dismiss)
        .footer(report)
        .open(true)
        .on_close(|s: &mut State| s.dismiss_crash())
        .build(t, layer);
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    crash_prompt(s, t, layer);
    if !s.overlays.is_open(KEY) {
        return;
    }
    let c = &t.colors;
    let b = &s.bug;
    let busy = b.submitting || b.drafting;
    let input = |edit: &TextEdit, name: &str, placeholder: &str| {
        text_input(edit, if phone || ui::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
            .label(name.to_owned())
            .placeholder(placeholder.to_owned(), c.muted_foreground)
            .color(c.foreground)
            .w_full()
    };
    let boxed = |e: El| {
        e.px(12.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .focus_within_ring(1.0, -1.0, c.focus_ring)
    };
    let title = boxed(input(&b.title, "Title", "Short summary of the bug"))
        .single_line()
        .key("bug-title")
        .h(36.0)
        .autofocus()
        .on_input_paste(|s: &mut State, content, _| s.paste_bug_shot(content))
        .on_edit_menu(|s: &mut State| &mut s.bug.title)
        // A change clears the error; Copy or Select All from the menu does not.
        .on_input_change(|s: &mut State, _| s.bug.field_error = None);
    let description = input(
        &b.description,
        "What happened?",
        "Steps to reproduce, what you expected, and what actually happened.",
    )
    .key("bug-description")
    .on_input_paste(|s: &mut State, content, _| s.paste_bug_shot(content))
    .on_edit_menu(|s: &mut State| &mut s.bug.description);
    // A fixed-height multi-line field paints its overflow over the rows below; the textarea's
    // four rows scroll inside, as React's `rows={4}` does.
    let description = boxed(col().key("bug-description-box").w_full().h(96.0).py(8.0))
        .child(rune::auto_grow(description, 4, 4));
    let chevron = if b.preview_open {
        "ChevronUp"
    } else {
        "ChevronDown"
    };
    let toggle = row()
        .key("bug-preview-toggle")
        .role("button")
        .label("Preview: the exact markdown sent to GitHub")
        .w_full()
        .px(10.0)
        .py(6.0)
        .radius(6.0)
        .items_center()
        .justify_between()
        .fill(c.secondary.alpha(0.3))
        .hover(c.foreground.alpha(ui::overlay::menu::MENU_HIGHLIGHT))
        .press(c.foreground.alpha(ui::overlay::menu::MENU_PICKED))
        .border(1.0, c.border)
        .child(
            text("Preview: the exact markdown sent to GitHub")
                .font(TEXT_XS)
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
                text("Host diagnostics could not be collected, so environment fields show as \"unavailable\". The report still works.")
                    .font(TEXT_XS)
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
                        .font(MONO_XS)
                        .color(c.muted_foreground)
                        .wrap()
                        .w_full(),
                )
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }).thin_bar(t),
        );
    }
    if let Some(problem) = b.field_error {
        body = body.child(
            text(problem)
                .font(TEXT_XS)
                .color(c.destructive),
        );
    }
    let mut dialog = Dialog::new(KEY, "Report a bug")
        .title_icon(icon(glyph("Bug"), 16.0).key("bug-title-icon").color(c.muted_foreground).a11y_hidden())
        .description("Describe what went wrong. The preview below is the exact markdown sent to GitHub. Nothing is filed silently.")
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
                    busy
                        || b.collect == Collect::Collecting
                        || s.active_project()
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
        .keep_typed(ui::overlay::typed([&b.title, &b.description]) || !b.shots.is_empty())
        .on_close(|s: &mut State| s.close_bug_report())
        .build(t, layer);
}

#[cfg(target_arch = "wasm32")]
#[path = "bug_report_web.rs"]
mod web;
