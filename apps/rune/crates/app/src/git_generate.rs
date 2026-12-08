//! "Generate message" (`handleGenerateMessage` in `use-git-actions.ts`): read the staged diff
//! of every staged file, check the files and the repository did not move while reading, then
//! ask the selected ACP agent for a summary and description through the model's one-shot run
//! (`generateCommitMessage`: a temporary session, one prompt, then cancel and dispose). The
//! answer fills the commit box unless the repository changed meanwhile.

use model::acp::Event as AcpEvent;
use rune::TextEdit;
use serde_json::Value;
use ui::overlay::ToastKind;

use crate::State;

/// The one-shot run's request ids: apart from every other caller's.
const REQUEST_BASE: u64 = 0x4743_0000_0000;
/// `MAX_COMMIT_MESSAGE_DIFF_CHARS`, in UTF-16 units as JavaScript counts.
const MAX_DIFF_CHARS: usize = 120_000;
const CHANGED: &str = "Staged files or repository changed during generation. Retry";

/// One generation in flight.
#[derive(Clone, Debug)]
pub struct Generation {
    /// `generationToken` when it started; a repository change bumps the current one.
    token: u64,
    cwd: String,
    paths: Vec<String>,
    /// Staged diff reads not answered yet.
    waiting: usize,
    /// The one-shot run's request, once the diff went to the agent.
    request: Option<u64>,
}

/// `1234567` as `toLocaleString` prints it in English: `1,234,567`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `error.message`: the model reports failures the way `String(error)` prints them.
fn message_of(shown: &str) -> &str {
    ["Error: ", "AcpTransportError: "]
        .iter()
        .find_map(|p| shown.strip_prefix(p))
        .unwrap_or(shown)
}

/// The files and the diffs as the prompt gets them (`--- BEGIN STAGED FILE ---` sections).
pub(crate) fn staged_diff(sections: &[(String, String)]) -> String {
    sections
        .iter()
        .filter(|(_, diff)| !diff.trim().is_empty())
        .map(|(path, diff)| {
            format!("--- BEGIN STAGED FILE: {path} ---\n{diff}\n--- END STAGED FILE: {path} ---")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
        .trim()
        .to_owned()
}

impl State {
    /// `hasUsableAgent`: the composer's selected agent config exists.
    pub fn git_has_usable_agent(&self) -> bool {
        let acp = &self.chat.acp;
        acp.selected_agent_config_id.as_deref().is_some_and(|id| {
            acp.agent_configs
                .iter()
                .any(|config| config.get("id").and_then(Value::as_str) == Some(id))
        })
    }

    pub fn git_staged_count(&self) -> usize {
        self.git_cwd()
            .map_or(0, |cwd| self.git_staged_count_in(&cwd))
    }

    pub fn git_staged_count_in(&self, cwd: &str) -> usize {
        self.git
            .cache
            .commit_context(cwd)
            .map_or(0, |c| c.staged_count as usize)
    }

    /// `canGenerate` on the panel's working copy.
    pub fn git_can_generate(&self) -> bool {
        self.git_cwd()
            .is_some_and(|cwd| self.git_can_generate_in(&cwd))
    }

    /// `canGenerate`.
    pub fn git_can_generate_in(&self, cwd: &str) -> bool {
        self.git_staged_count_in(cwd) > 0
            && !self.git.generating
            && !self.git.committing
            && !self.git.pushing
            && !self.git.mutating
    }

    /// Whether a commit box on `cwd` is on screen: the panel's, or a Git tab's.
    pub(crate) fn git_shows_box(&self, cwd: &str) -> bool {
        let key = model::workspace::normalize_path(cwd);
        let same = |c: &String| model::workspace::normalize_path(c) == key;
        self.git_cwd().as_ref().is_some_and(same) || self.git_other_cwds().iter().any(same)
    }

    /// The staged paths of `cwd`, each once, in status order.
    fn staged_paths(&self, cwd: &str) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for status in self.git.cache.statuses(cwd).iter().filter(|s| s.staged) {
            if !paths.contains(&status.path) {
                paths.push(status.path.clone());
            }
        }
        paths
    }

    /// `handleGenerateMessage` on the panel's working copy.
    #[cfg(test)]
    pub(crate) fn git_generate_message(&mut self) {
        if let Some(cwd) = self.git_cwd() {
            self.git_generate_message_in(&cwd);
        }
    }

    /// `handleGenerateMessage` for `cwd`'s commit box (the panel's or a Git tab's).
    pub(crate) fn git_generate_message_in(&mut self, cwd: &str) {
        if self.git.generating || self.git.committing || self.git.pushing || self.git.mutating {
            return;
        }
        let cwd = cwd.to_owned();
        if !self.git_has_usable_agent() {
            self.toast_error(
                "Configure and select an ACP agent before generating a commit message",
                "",
            );
            return;
        }
        let staged = self.git_staged_count_in(&cwd);
        if staged == 0 {
            self.toast_error("Stage files before generating a commit message", "");
            return;
        }
        self.git.generation_token += 1;
        let token = self.git.generation_token;
        self.git.generating = true;
        log::info!("[git] commit message generation started");
        let paths = self.staged_paths(&cwd);
        if paths.len() != staged {
            self.git_generation_failed("Staged files changed. Refresh Git status and retry");
            return;
        }
        self.git.generation = Some(Generation {
            token,
            cwd: cwd.clone(),
            paths: paths.clone(),
            waiting: paths.len(),
            request: None,
        });
        for path in paths {
            self.git_generation_read(cwd.clone(), path, token);
        }
    }

    /// Drops a staged diff the generation read from the cache, unless a diff view shows it.
    fn forget_generation_diff(&mut self, cwd: &str, path: &str) {
        if !self.git_shown_diff(cwd, path, true) {
            self.git.cache.forget_diff(cwd, path, true);
        }
    }

    /// One staged diff read ended.
    pub(crate) fn git_generation_diff_read(&mut self, token: u64, cwd: &str, path: &str) {
        let Some(run) = self
            .git
            .generation
            .as_mut()
            .filter(|g| g.token == token && g.request.is_none())
        else {
            // A read of a generation already settled: nothing will use it.
            return self.forget_generation_diff(cwd, path);
        };
        run.waiting = run.waiting.saturating_sub(1);
        if run.waiting > 0 {
            return;
        }
        let run = run.clone();
        // Taken out of the cache whatever the outcome: the prompt gets its own copy.
        let mut sections = Vec::with_capacity(run.paths.len());
        let mut failure: Option<String> = None;
        for path in &run.paths {
            match (
                self.git.cache.diff(&run.cwd, path, true),
                self.git.cache.diff_error(&run.cwd, path, true),
            ) {
                (_, Some(error)) => failure = failure.or_else(|| Some(error.to_owned())),
                (Some(diff), None) => sections.push((path.clone(), diff.to_owned())),
                (None, None) => failure = failure.or_else(|| Some(CHANGED.to_owned())),
            }
            self.forget_generation_diff(&run.cwd, path);
        }
        if let Some(error) = failure {
            return self.git_generation_failed(&error);
        }
        let mut latest = self.staged_paths(&run.cwd);
        let mut asked = run.paths.clone();
        latest.sort();
        asked.sort();
        if !self.git_shows_box(&run.cwd)
            || self.git.generation_token != run.token
            || latest != asked
        {
            return self.git_generation_failed(CHANGED);
        }
        let diff = staged_diff(&sections);
        if diff.is_empty() {
            return self
                .git_generation_failed("The staged diff is empty. Refresh Git status and retry");
        }
        let length = diff.encode_utf16().count();
        if length > MAX_DIFF_CHARS {
            let message = format!(
                "The staged diff is too large to generate safely ({} characters; limit {})",
                grouped(length),
                grouped(MAX_DIFF_CHARS)
            );
            return self.git_generation_failed(&message);
        }
        let request = REQUEST_BASE + run.token;
        if let Some(g) = self.git.generation.as_mut() {
            g.request = Some(request);
        }
        self.acp_step(AcpEvent::GenerateCommitMessage(run.cwd, diff, request));
    }

    /// Whether `request` is the generation's one-shot run.
    pub(crate) fn is_generation(&self, request: u64) -> bool {
        self.git
            .generation
            .as_ref()
            .is_some_and(|g| g.request == Some(request))
    }

    /// The agent answered: fill the commit box, unless the repository moved meanwhile.
    pub(crate) fn git_generation_resolved(&mut self, value: &Value) {
        let Some(run) = self.git.generation.take() else {
            return;
        };
        self.git.generating = false;
        if !self.git_shows_box(&run.cwd) || self.git.generation_token != run.token {
            self.toast_error(
                "Repository changed during generation. Generated message was discarded",
                "",
            );
            return;
        }
        let field = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (summary, description, _) = self.git_draft_mut(&run.cwd);
        *summary = TextEdit::new(field("summary"));
        *description = TextEdit::new(field("description"));
        log::info!("[git] commit message generated");
        self.toasts.push(
            self.now,
            ToastKind::Success,
            "Commit message generated",
            None,
        );
    }

    /// The run failed: the model's message, as `error.message`.
    pub(crate) fn git_generation_rejected(&mut self, shown: &str) {
        self.git_generation_failed(message_of(shown));
    }

    fn git_generation_failed(&mut self, message: &str) {
        self.git.generation = None;
        self.git.generating = false;
        log::warn!("[git] commit message generation failed");
        self.toast_error(message, "");
    }
}

#[cfg(test)]
#[path = "git_generate_tests.rs"]
mod tests;
