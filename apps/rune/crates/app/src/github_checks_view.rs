//! An item tab's Checks section (`GithubChecksList`): a count per status, the checks that need
//! a look, the rest folded, and the log tail of a failed Actions job.

use model::github::{Check, CheckStatus, ChecksResult, ItemRef, Resource, Status};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::git::glyph;
use ui::type_::{mono, sans};

use crate::State;
use crate::github_logic as logic;

fn small(t: &Tokens, line: impl Into<String>) -> El {
    text(line.into())
        .font(sans(12.0, 400.0, 16.0))
        .color(t.colors.muted_foreground)
}

/// `GithubChecksList`: a count per status, the checks that need a look, the rest folded.
pub fn checks_list(
    t: &'static Tokens,
    at: &ItemRef,
    checks: &Resource<ChecksResult>,
    ui_state: &crate::github::ItemUi,
    s: &State,
) -> El {
    let c = &t.colors;
    let all: Vec<Check> = checks
        .data
        .as_ref()
        .map(|d| d.checks.clone())
        .unwrap_or_default();
    let rows = logic::sorted_checks(&all);
    let mut out = col()
        .key("github-checks")
        .role("region")
        .label("Checks")
        .w_full()
        .gap(8.0);
    if !rows.is_empty() {
        let mut tally = row().gap(12.0).flex_wrap();
        for (status, n) in logic::counts(&rows) {
            let (word, name, tone) = ui::github::check_look(status);
            tally = tally.child(
                row()
                    .gap(4.0)
                    .items_center()
                    .child(icon(glyph(name), 14.0).color(tone.ink(t)))
                    .child(
                        text(format!("{n} {}", word.to_lowercase()))
                            .font(sans(12.0, 400.0, 16.0))
                            .color(tone.ink(t)),
                    ),
            );
        }
        out = out.child(tally);
    }
    if checks.status == Status::Error {
        let what = if checks.data.is_some() {
            "refresh"
        } else {
            "load"
        };
        let tail = checks
            .error
            .as_ref()
            .map_or(".".to_owned(), |e| format!(": {e}"));
        out = out.child(
            text(format!("Couldn't {what} checks{tail}"))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive),
        );
    }
    if checks.data.is_none() && checks.status != Status::Error {
        out = out.child(ui::base::skeleton::skeleton(t).w_full().h(32.0));
    }
    if checks.data.is_some() && rows.is_empty() {
        out = out.child(small(t, "This pull request has no checks."));
    }
    if rows.is_empty() {
        return out;
    }
    let (attention, folded): (Vec<&Check>, Vec<&Check>) =
        rows.iter().partition(|c| logic::needs_attention(c.status));
    let shown = if ui_state.all_checks {
        rows.clone()
    } else {
        attention
    };
    let mut card = col().w_full().radius(12.0).border(1.0, c.border);
    for check in shown {
        card = card.child(check_row(t, at, check, ui_state, s));
    }
    if !folded.is_empty() {
        let words = logic::folded_words(&folded);
        let label = if ui_state.all_checks {
            format!("Hide {words}")
        } else {
            format!("Show {} {words}", folded.len())
        };
        let toggle_at = at.clone();
        card = card.child(
            row()
                .key("github-checks-fold")
                .role("button")
                .label(label.clone())
                .checked(ui_state.all_checks)
                .w_full()
                .min_h(40.0)
                .px(12.0)
                .gap(6.0)
                .center()
                .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
                .hover(c.foreground.alpha(0.03))
                .child(small(t, label))
                .child(icon(glyph("ChevronDown"), 14.0).color(c.muted_foreground))
                .on_press(move |s: &mut State| {
                    let item = s.github_item_ui(&toggle_at);
                    item.all_checks = !item.all_checks;
                }),
        );
    }
    out.child(card)
}

fn check_row(
    t: &'static Tokens,
    at: &ItemRef,
    check: &Check,
    ui_state: &crate::github::ItemUi,
    s: &State,
) -> El {
    let c = &t.colors;
    let mut line = row()
        .w_full()
        .min_h(36.0)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .child(ui::github::check_icon(t, check.status, None, 14.0))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(
                    text(check.name.clone())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.foreground)
                        .single_line()
                        .truncate()
                        .help(check.name.clone()),
                )
                .children(check.workflow.as_ref().map(|w| {
                    text(w.clone())
                        .font(sans(11.0, 400.0, 14.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate()
                })),
        );
    let open = check.job_id.is_some_and(|id| ui_state.logs.contains(&id));
    if let (CheckStatus::Failure, Some(job)) = (check.status, check.job_id) {
        let at = at.clone();
        line = line.child(
            row()
                .key(format!("github-log-{job}"))
                .role("button")
                .label(format!("Log of {}", check.name))
                .checked(open)
                .h(24.0)
                .px(6.0)
                .gap(4.0)
                .items_center()
                .radius(6.0)
                .hover(c.foreground.alpha(0.03))
                .child(icon(glyph("ChevronRight"), 12.0).color(c.muted_foreground))
                .child(
                    text("Log")
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.foreground),
                )
                .on_press(move |s: &mut State| {
                    let opened = s.github_item_ui(&at).logs.insert(job);
                    if opened {
                        s.github_step(model::github::Event::LoadCheckLog(
                            at.cwd.clone(),
                            at.repo,
                            job,
                        ));
                    } else {
                        s.github_item_ui(&at).logs.remove(&job);
                    }
                }),
        );
    }
    if let Some(url) = &check.details_url {
        let url = url.clone();
        line = line.child(
            row()
                .role("link")
                .label(format!("Open {} on GitHub", check.name))
                .help("Open on GitHub".to_owned())
                .w(28.0)
                .h(28.0)
                .center()
                .radius(6.0)
                .hover(c.foreground.alpha(0.03))
                .child(icon(glyph("ExternalLink"), 14.0).color(c.muted_foreground))
                .on_press(move |s: &mut State| s.request_link_open(&url)),
        );
    }
    let mut out = col()
        .w_full()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(line);
    if let (true, Some(job)) = (open, check.job_id) {
        let log = s.github.cache.log(&at.cwd, at.repo, job);
        let body = match (log.and_then(|l| l.data.as_ref()), log.map(|l| l.status)) {
            (Some(data), _) => {
                let mut body = col().w_full().gap(4.0);
                if data.truncated {
                    body = body.child(small(t, "Last lines of the job log"));
                }
                let tail = if data.tail.is_empty() {
                    "The log is empty.".to_owned()
                } else {
                    data.tail.clone()
                };
                body.child(
                    ui::base::scroll_area::scroll_area(
                        t,
                        &format!("github-log-scroll-{job}"),
                        el().padding(8.0)
                            .child(text(tail).font(mono(11.0, 400.0, 18.0)).color(c.foreground)),
                    )
                    .w_full()
                    .max_h(288.0)
                    .radius(6.0)
                    .fill(c.muted),
                )
            }
            (None, Some(Status::Error)) => {
                let tail = log
                    .and_then(|l| l.error.clone())
                    .map_or(".".into(), |e| format!(": {e}"));
                text(format!("Couldn't load the log{tail}"))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.destructive)
            }
            _ => ui::base::skeleton::skeleton(t).w_full().h(96.0),
        };
        out = out.child(el().w_full().px(10.0).pb(10.0).child(body));
    }
    out
}
