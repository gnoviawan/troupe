//! The phone Git History tab (`GitHistoryPanel`'s `MobileGitHistory`): a title, a 44 px
//! refresh, a full-width filter, and two-line rows beside the lane graph. The desktop table
//! stays in `git_history_view`.

use model::git::graph::MOBILE_GEOMETRY;
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::Spinner;
use ui::git::glyph;
use ui::type_::{mono, sans};

use crate::State;
use crate::git_history::{self, Read, now_ms, relative_time};
use crate::git_history_view::{lane_graph, layout_of, ref_chip};

/// The phone history tab for working copy `cwd`.
pub fn body(s: &State, t: &'static Tokens, id: &str, cwd: &str) -> El {
    let c = &t.colors;
    // A refresh of a loaded list keeps `Read::Ready`, so the in-flight set is what disables
    // the button. The first load has no rows yet and is busy too.
    let refreshing = s.history.log_pending.contains(cwd);
    let loading = refreshing
        || !matches!(
            s.history.log.get(cwd),
            Some(Read::Ready(_)) | Some(Read::Failed(_))
        );
    let refresh_cwd = cwd.to_owned();
    let mut refresh = row()
        .key("git-history-phone-refresh")
        .role("button")
        .label("Refresh history")
        .help("Refresh history".to_owned())
        .w(44.0)
        .h(44.0)
        .center()
        .radius(6.0);
    refresh = if loading {
        refresh.disabled(true).opacity(0.5)
    } else {
        refresh.on_press(move |s: &mut State| s.refresh_log(&refresh_cwd))
    };
    let mark = if loading {
        el().key("git-history-phone-refresh-busy").child(
            Spinner::new()
                .size(16.0)
                .decorative()
                .build(c.foreground, false),
        )
    } else {
        icon(glyph("RefreshCw"), 16.0).color(c.foreground)
    };
    refresh = refresh.child(mark);
    let edit_cwd = cwd.to_owned();
    let filter = text_input(&s.history_filters(cwd).query, sans(16.0, 400.0, 24.0))
        .single_line()
        .label("Filter commits")
        .placeholder("Filter commits...".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .h(44.0)
        .pl(36.0)
        .pr(12.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border.alpha(0.6))
        .on_edit(move |s: &mut State| {
            &mut s.history.filters.entry(edit_cwd.clone()).or_default().query
        });
    let head = col()
        .w_full()
        .px(12.0)
        .py(12.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(icon(glyph("History"), 15.0).color(c.primary))
                        .child(
                            text("Git History")
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground),
                        ),
                )
                .child(refresh),
        )
        .child(
            el().w_full().child(filter).child(
                el().absolute(12.0, 15.0)
                    .a11y_hidden()
                    .child(icon(glyph("Search"), 14.0).color(c.muted_foreground)),
            ),
        );
    col()
        .key(format!("tab-body-{id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(c.background)
        .child(head)
        .child(list(s, t, id, cwd))
}

fn list(s: &State, t: &'static Tokens, id: &str, cwd: &str) -> El {
    let filters = s.history_filters(cwd);
    let query = filters.query.text.trim().to_owned();
    // The author pick is on the desktop toolbar and is stored for this folder. It shortens
    // the rows, so the full-list graph stays hidden, as `history_tab` does.
    let filtering = !query.is_empty() || filters.author.is_some();
    match s.history.log.get(cwd) {
        None | Some(Read::Loading) => note(t, "Loading history..."),
        Some(Read::Failed(_)) => empty(t, true),
        Some(Read::Ready(commits)) if commits.is_empty() => empty(t, false),
        Some(Read::Ready(commits)) => {
            let visible = s.visible_commits(cwd);
            let layout = layout_of(commits);
            let geometry = MOBILE_GEOMETRY;
            let graph_w = geometry.column_width(layout.lane_count);
            let now = now_ms();
            let mut rows = col().key(format!("git-history-phone-rows-{id}")).w_full();
            if filtering && visible.is_empty() {
                let line = if query.is_empty() {
                    "No commits match this filter.".to_owned()
                } else {
                    format!("No commits match \"{query}\"")
                };
                rows = rows.child(
                    text(line)
                        .font(sans(14.0, 400.0, 20.0))
                        .color(t.colors.muted_foreground)
                        .align(rune::Align::Center)
                        .wrap()
                        .w_full()
                        .px(16.0)
                        .py(32.0),
                );
            } else {
                let inset = if filtering { 12.0 } else { graph_w };
                for commit in &visible {
                    rows = rows.child(row_view(t, commit, inset, geometry.row_height, now));
                }
            }
            if !filtering {
                let height = geometry.column_height(&layout);
                rows = rows.min_h(height).child(
                    lane_graph(t, id, &layout, &geometry)
                        .size(graph_w, height)
                        .pin(Some(0.0), Some(0.0), None, None),
                );
            }
            ui::base::scroll_area::scroll_area(t, &format!("git-history-phone-scroll-{id}"), rows)
                .grow(1.0)
                .min_h(0.0)
        }
    }
}

/// `HistoryEmptyState` on the phone list.
fn empty(t: &Tokens, failed: bool) -> El {
    let c = &t.colors;
    let detail = if failed {
        "This folder may not be a Git repository, or git is unavailable."
    } else {
        "There are no commits to show yet. Make your first commit to see it here."
    };
    col()
        .key("git-history-empty")
        .w_full()
        .grow(1.0)
        .center()
        .px(32.0)
        .child(
            col()
                .items_center()
                .max_w(260.0)
                .child(
                    row()
                        .mb(16.0)
                        .size(48.0, 48.0)
                        .center()
                        .radius(24.0)
                        .fill(c.secondary)
                        .a11y_hidden()
                        .child(icon(glyph("History"), 24.0).color(c.muted_foreground.alpha(0.5))),
                )
                .child(
                    text("No commit history")
                        .role("heading")
                        .font(sans(14.0, 500.0, 20.0))
                        .color(c.foreground)
                        .mb(4.0),
                )
                .child(
                    text(detail.to_owned())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .align(rune::Align::Center)
                        .wrap()
                        .max_w(260.0),
                ),
        )
}

fn note(t: &Tokens, line: &str) -> El {
    col().w_full().grow(1.0).center().child(
        text(line.to_owned())
            .font(sans(14.0, 400.0, 20.0))
            .color(t.colors.muted_foreground),
    )
}

/// One phone row: the subject, then refs, author, age and the short hash.
fn row_view(t: &Tokens, commit: &git_history::Commit, inset: f32, height: f32, now: f64) -> El {
    let c = &t.colors;
    let subject = if commit.subject.is_empty() {
        "(no message)".to_owned()
    } else {
        commit.subject.clone()
    };
    let mut meta = row().w_full().gap(8.0).items_center().min_w(0.0);
    if !commit.refs.is_empty() {
        // `max-w` and `overflow-hidden` on the refs group (`GitHistoryPanel`): chips stay
        // inside it, and the group yields so the author, age and hash stay visible.
        meta = meta.child(
            row()
                .gap(6.0)
                .items_center()
                .max_w(160.0)
                .shrink()
                .clip_rounded(0.0)
                .children(commit.refs.iter().map(|raw| ref_chip(t, raw))),
        );
    }
    meta = meta
        .child(
            text(commit.author.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(
            text(relative_time(&commit.date, now))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line(),
        )
        .child(
            text(commit.short_hash.clone())
                .font(mono(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line(),
        );
    col()
        .key(format!("git-phone-commit-{}", commit.hash))
        .w_full()
        .h(height)
        .pl(inset)
        .pr(12.0)
        .justify_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border.alpha(0.4))
        .help(format!("{} — {subject}", commit.short_hash))
        .child(
            text(subject)
                .font(sans(14.0, 400.0, 20.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_h(20.0),
        )
        .child(meta)
}

#[cfg(test)]
#[path = "git_history_phone_tests.rs"]
mod tests;
