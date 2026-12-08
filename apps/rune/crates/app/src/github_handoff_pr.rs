//! Fix CI and Resolve comments (CAP-7, CAP-8): once the hand-off's new worktree is made, it is
//! moved onto the PR head (`/github/checkout-pr`) and, for Fix CI, the failed jobs' log tails
//! are read (`/github/check-log`); the first turn is built from them, then the agent starts
//! (`pullRequestTurn`). A refused checkout calls the launch off and removes the worktree
//! (`LaunchAbort`). Resolve comments first asks which unresolved threads to hand off
//! (`ResolveCommentsDialog`).

use std::collections::{BTreeSet, HashMap};

use client::http::{HttpError, HttpRequest, Method};
use model::github::handoff::{self as ho, Action, CheckoutPr};
use model::github::{CheckLog, ChecksResult, ItemDetail, ItemRef, ReviewThread};
use serde_json::{Value, json};
use ui::composer::Send;

use crate::State;

/// The Resolve comments picker's dialog.
pub const RESOLVE_DIALOG: &str = "github-resolve-comments";

/// What the PR step hands the agent.
#[derive(Clone, Debug, PartialEq)]
pub enum PrWork {
    FixCi(ChecksResult),
    /// The threads the user chose; the others never reach the prompt.
    Resolve(Vec<ReviewThread>),
}

/// A Fix CI or Resolve comments launch between its worktree and its agent.
#[derive(Clone, Debug, PartialEq)]
pub struct PrStep {
    pub work: PrWork,
    pub detail: ItemDetail,
    pub at: ItemRef,
    checkout: Option<CheckoutPr>,
    logs: HashMap<u64, CheckLog>,
    /// Replies still out.
    waiting: usize,
}

impl PrStep {
    pub fn new(work: PrWork, detail: ItemDetail, at: ItemRef) -> PrStep {
        PrStep {
            work,
            detail,
            at,
            checkout: None,
            logs: HashMap::new(),
            waiting: 0,
        }
    }
}

/// A PR step request, by the launch it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffFetch {
    pub seq: u64,
    pub what: PrFetch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrFetch {
    Checkout,
    Log(u64),
}

/// The picker's item and the threads switched on (all at first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvePick {
    pub at: ItemRef,
    pub selected: BTreeSet<String>,
}

fn reason(e: &HttpError) -> (String, String) {
    match e {
        HttpError::Refused { code, message, .. } => (code.clone(), message.clone()),
        HttpError::Network(detail) => ("NETWORK_ERROR".into(), detail.clone()),
        HttpError::InProgress => (
            "COMMAND_IN_PROGRESS".into(),
            "the command is still running".into(),
        ),
    }
}

impl State {
    /// The item's checks when they are of its current head (`checksStale` is false).
    pub(crate) fn github_current_checks(&self, at: &ItemRef) -> Option<ChecksResult> {
        let head = self
            .github
            .cache
            .item(at)?
            .data
            .as_ref()?
            .pr
            .as_ref()?
            .head_sha
            .clone();
        self.github
            .cache
            .item_checks(at)?
            .data
            .clone()
            .filter(|c| c.head_sha == head)
    }

    /// The unresolved review threads of `at`'s PR.
    pub(crate) fn github_unresolved_threads(&self, at: &ItemRef) -> Vec<ReviewThread> {
        self.github
            .cache
            .item(at)
            .and_then(|r| r.data.as_ref())
            .and_then(|d| d.pr.as_ref())
            .map(|pr| {
                pr.review_threads
                    .iter()
                    .filter(|t| !t.is_resolved)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Resolve comments: the picker opens with every unresolved thread on.
    pub(crate) fn github_open_resolve(&mut self, at: &ItemRef) {
        let selected = self
            .github_unresolved_threads(at)
            .into_iter()
            .map(|t| t.id)
            .collect();
        self.github.handoff.resolve = Some(ResolvePick {
            at: at.clone(),
            selected,
        });
        self.overlays.open(RESOLVE_DIALOG);
    }

    pub(crate) fn github_toggle_resolve(&mut self, id: &str) {
        if let Some(pick) = &mut self.github.handoff.resolve
            && !pick.selected.remove(id)
        {
            pick.selected.insert(id.to_owned());
        }
    }

    pub(crate) fn github_close_resolve(&mut self) {
        self.github.handoff.resolve = None;
        self.overlays.close(RESOLVE_DIALOG);
    }

    /// The picker's Hand off: only the chosen threads go.
    pub(crate) fn github_confirm_resolve(&mut self) {
        let Some(pick) = self.github.handoff.resolve.clone() else {
            return;
        };
        self.github_close_resolve();
        let threads: Vec<ReviewThread> = self
            .github_unresolved_threads(&pick.at)
            .into_iter()
            .filter(|t| pick.selected.contains(&t.id))
            .collect();
        if threads.is_empty() {
            return;
        }
        self.github_handoff_with(
            &pick.at,
            Action::ResolveComments,
            Some(PrWork::Resolve(threads)),
        );
    }

    /// The launch's checkout is ready: a PR step runs first, anything else starts the agent.
    pub(crate) fn launch_checkout_ready(&mut self) {
        let seq = self.composer.launch_seq;
        let Some(launch) = self.composer.launching.as_mut() else {
            return;
        };
        let cwd = launch.cwd.clone();
        let Some(step) = launch.handoff.as_mut().and_then(|h| h.pr.as_mut()) else {
            return self.launch_spawn();
        };
        let at = step.at.clone();
        let mut requests = vec![(
            PrFetch::Checkout,
            json!({ "cwd": cwd, "repo": at.repo.as_str(), "number": at.number }),
            "/github/checkout-pr",
        )];
        if let PrWork::FixCi(checks) = &step.work {
            for job in ho::checks_to_fetch_logs(checks)
                .iter()
                .filter_map(|c| c.job_id)
            {
                requests.push((
                    PrFetch::Log(job),
                    json!({ "cwd": at.cwd, "repo": at.repo.as_str(), "jobId": job }),
                    "/github/check-log",
                ));
            }
        }
        step.waiting = requests.len();
        log::info!(
            "[github] moving the hand-off's worktree onto the PR head ({} reads)",
            requests.len()
        );
        for (what, body, path) in requests {
            let request = HttpRequest {
                method: Method::Post,
                path: path.into(),
                body: Some(body),
                command_id: None,
            };
            let tag = HandoffFetch { seq, what };
            match &mut self.host {
                Some(host) => host.request(request, crate::host::Fetch::GithubHandoff(tag)),
                #[cfg(test)]
                None => self.github.handoff.sent.push((tag, request)),
                #[cfg(not(test))]
                None => self.github_handoff_fetched(
                    tag,
                    Err(HttpError::Network(crate::worktrees::NOT_CONNECTED.into())),
                ),
            }
        }
    }

    /// A PR step reply. Bodies are never logged.
    pub(crate) fn github_handoff_fetched(
        &mut self,
        tag: HandoffFetch,
        result: Result<Value, HttpError>,
    ) {
        if tag.seq != self.composer.launch_seq {
            return log::info!("[github] dropped a PR step reply of a called-off launch");
        }
        let Some(step) = self
            .composer
            .launching
            .as_mut()
            .and_then(|l| l.handoff.as_mut())
            .and_then(|h| h.pr.as_mut())
        else {
            return;
        };
        step.waiting = step.waiting.saturating_sub(1);
        match (tag.what, result) {
            (PrFetch::Checkout, Ok(v)) => match serde_json::from_value::<CheckoutPr>(v) {
                Ok(checkout) => step.checkout = Some(checkout),
                Err(e) => {
                    return self.handoff_abort(
                        "BAD_REPLY",
                        &format!("Couldn't check out the pull request: {e}"),
                    );
                }
            },
            (PrFetch::Checkout, Err(e)) => {
                let (code, message) = reason(&e);
                // The host decides whether the agent can push, and says why not.
                let why = if code == "GH_FORK_PUSH_BLOCKED" {
                    message
                } else {
                    format!("Couldn't check out the pull request: {message}")
                };
                return self.handoff_abort(&code, &why);
            }
            (PrFetch::Log(job), Ok(v)) => match serde_json::from_value::<CheckLog>(v) {
                Ok(log) => {
                    step.logs.insert(job, log);
                }
                Err(e) => log::warn!("[github] unreadable check log reply ({:?})", e.classify()),
            },
            (PrFetch::Log(_), Err(e)) => log::warn!(
                "[github] a failed job's log could not be read: {}",
                reason(&e).0
            ),
        }
        if step.waiting > 0 {
            return;
        }
        let Some(checkout) = step.checkout.clone() else {
            return;
        };
        let prompt = match &step.work {
            PrWork::FixCi(checks) => ho::fix_ci_prompt(&step.detail, checks, &step.logs, &checkout),
            PrWork::Resolve(threads) => {
                ho::resolve_comments_prompt(&step.detail, threads, &checkout)
            }
        };
        let Some(launch) = self.composer.launching.as_mut() else {
            return;
        };
        launch.send = Send::Text {
            text: ho::render(&prompt),
        };
        if let Some(h) = launch.handoff.as_mut() {
            h.sends = true;
        }
        // The chat's worktree now tracks the PR head branch.
        if let Some(w) = launch.worktree.as_mut() {
            w.branch = checkout.head_ref_name;
        }
        log::info!("[github] the PR step is done; starting the agent");
        self.launch_spawn();
    }

    /// `LaunchAbort`: the launch stops before its agent, its worktree removed.
    fn handoff_abort(&mut self, code: &str, why: &str) {
        log::warn!("[github] hand-off stopped before the agent started (code={code})");
        self.cancel_launch("github-handoff-abort");
        self.toast_error(why, "");
    }
}
