//! The diff tab (`components/git/DiffTab.tsx`): one working-tree file's staged or unstaged
//! diff, drawn by `rune-kit`'s `DiffView` from the patch the server returns.

use client::link::Status;
use model::workspace::Tab;
use rune::{El, col, icon, row, text};
use rune_kit::diff::{DiffMode, DiffState, DiffView};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsRequestType;
use ui::git::{glyph, hunk, split_path};
use ui::type_::{MICRO, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::git::WorkingDiffView;
use crate::sync::{CLOSED, Pending};

/// This device's diff layout (`termul.gitDiffViewMode` in React's localStorage): `inline` or
/// `split`.
pub(crate) const MODE_KEY: &str = "git/diff-view-mode";

/// The layout every diff tab shows, kept for this device as React keeps it in localStorage,
/// so it holds across diff refreshes, tabs and restarts.
#[derive(Debug, Default)]
pub struct SavedDiffMode {
    pub mode: DiffMode,
    read: ModeRead,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ModeRead {
    #[default]
    Unasked,
    Asked,
    /// Read, chosen here, or unreadable: a later reply changes nothing.
    Settled,
}

impl State {
    /// The saved layout is read once, as the first diff is about to show.
    pub(crate) fn read_diff_mode(&mut self) {
        let down = matches!(
            self.status,
            Status::Reconnecting { .. } | Status::Halted { .. } | Status::Stopped
        );
        if down || self.git.diff_mode.read != ModeRead::Unasked {
            return;
        }
        self.git.diff_mode.read = ModeRead::Asked;
        let key = self.device_key(MODE_KEY);
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": key }),
            Pending::ReadDiffMode,
        );
    }

    pub(crate) fn diff_mode_loaded(&mut self, saved: Option<Value>) {
        if self.git.diff_mode.read != ModeRead::Asked {
            return;
        }
        self.git.diff_mode.read = ModeRead::Settled;
        let mode = if saved.as_ref().and_then(Value::as_str) == Some("split") {
            DiffMode::Split
        } else {
            DiffMode::Unified
        };
        self.show_diff_mode(mode);
    }

    /// A lost read is asked again on the next link; any other failure keeps inline.
    pub(crate) fn diff_mode_unread(&mut self, code: &str) {
        log::warn!("[git] reading the diff layout failed: {code}");
        if self.git.diff_mode.read == ModeRead::Asked {
            self.git.diff_mode.read = if code == CLOSED {
                ModeRead::Unasked
            } else {
                ModeRead::Settled
            };
        }
    }

    /// The layout toggle: every open diff switches and the choice is saved.
    pub(crate) fn set_diff_mode(&mut self, mode: DiffMode) {
        self.git.diff_mode.read = ModeRead::Settled;
        self.show_diff_mode(mode);
        let value = Value::from(if mode == DiffMode::Split {
            "split"
        } else {
            "inline"
        });
        self.write(MODE_KEY, value, Pending::Write(MODE_KEY.to_owned()));
        log::info!("[git] diff layout changed");
    }

    /// Lay out every open diff as `mode`; a switch drops the line selection, as React's does.
    fn show_diff_mode(&mut self, mode: DiffMode) {
        self.git.diff_mode.mode = mode;
        for diff in self
            .git
            .diff_views
            .values_mut()
            .filter(|diff| diff.view.mode() != mode)
        {
            diff.view.set_mode(mode);
            diff.view.set_selection(None);
        }
    }
}

thread_local! {
    static EMPTY: &'static DiffState = Box::leak(Box::new(DiffState::new(Vec::new())));
}

fn view_of<'a>(s: &'a State, id: &str) -> &'a DiffState {
    s.git
        .diff_views
        .get(id)
        .map_or_else(|| EMPTY.with(|e| *e), |diff| &diff.view)
}

/// The body of a diff tab, or `None` for another kind.
pub fn tab_body(s: &State, t: &'static Tokens, tab: &Tab) -> Option<El> {
    let Tab::Diff {
        id,
        cwd,
        path,
        staged,
    } = tab
    else {
        return None;
    };
    let header = header(t, id, path, *staged);
    let body = diff_body(s, t, id, cwd, path, *staged);
    Some(
        col()
            .key(format!("tab-body-{id}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(header)
            .child(body),
    )
}

/// The diff's header: the file, its folder and the side shown.
pub fn header(t: &Tokens, id: &str, path: &str, staged: bool) -> El {
    let c = &t.colors;
    let (name, dir) = split_path(path);
    let side = if staged { "Staged" } else { "Unstaged" };
    row()
        .key(format!("diff-header-{id}"))
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(icon(glyph("FileDiff"), 13.0).color(c.muted_foreground))
        .child(
            text(name.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground)
                .single_line(),
        )
        .child(
            text(dir.to_owned())
                .font(sans(MICRO, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(
            text(side)
                .font(sans(MICRO, 400.0, 16.0))
                .color(c.muted_foreground),
        )
}

/// The diff of one file side under view key `id`: the view, its read failure, or a note.
pub fn diff_body(
    s: &State,
    t: &'static Tokens,
    id: &str,
    cwd: &str,
    path: &str,
    staged: bool,
) -> El {
    let c = &t.colors;
    match (
        s.git.diff_views.get(id),
        s.git.cache.diff_error(cwd, path, staged),
    ) {
        (Some(diff), _) if diff.text.trim().is_empty() => note(t, "No changes to show"),
        (Some(_), _) => {
            let (get, get_mut, select_id) = (id.to_owned(), id.to_owned(), id.to_owned());
            let (ann_id, ann_cwd, ann_path) = (id.to_owned(), cwd.to_owned(), path.to_owned());
            let split = s.git.diff_mode.mode == DiffMode::Split;
            let toggle = Button::new(if split { "Inline" } else { "Side-by-side" })
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .build(t)
                .key(format!("diff-mode-{id}"))
                .on_press(move |s: &mut State| {
                    s.set_diff_mode(if split {
                        DiffMode::Unified
                    } else {
                        DiffMode::Split
                    })
                });
            let view = DiffView::new(
                move |s: &State| view_of(s, &get),
                move |s: &mut State| {
                    &mut s
                        .git
                        .diff_views
                        .entry(get_mut.clone())
                        .or_insert_with(WorkingDiffView::empty)
                        .view
                },
            )
            .annotation(move |s, annotation| {
                hunk_annotation(s, t, &ann_id, &ann_cwd, &ann_path, staged, annotation)
            })
            // React's side-by-side view has no line selection.
            .on_select(move |s: &mut State, _, _| {
                if let Some(diff) = s
                    .git
                    .diff_views
                    .get_mut(&select_id)
                    .filter(|diff| diff.view.mode() == DiffMode::Split)
                {
                    diff.view.set_selection(None);
                }
            })
            .key(format!("diff-view-{id}"))
            .build(s, theme::kit(s.theme, s.dark))
            .grow(1.0)
            .min_h(0.0);
            col().grow(1.0).min_h(0.0).child(toggle).child(view)
        }
        (None, Some(error)) => {
            let (cwd, path, staged) = (cwd.to_owned(), path.to_owned(), staged);
            col()
                .grow(1.0)
                .w_full()
                .center()
                .gap(12.0)
                .child(
                    text(format!("Couldn't load the diff: {error}"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.destructive)
                        .wrap(),
                )
                .child(
                    Button::new("Retry")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key(format!("diff-retry-{id}"))
                        .on_press(move |s: &mut State| {
                            s.read_diff(cwd.clone(), path.clone(), staged)
                        }),
                )
        }
        (None, None) => note(t, "Loading diff..."),
    }
}

/// The controls `rune-kit` draws under the first line of a hunk (`HunkActionBar`): the hunk's
/// button and, while the hunk has selected changes, the selected-lines button. React puts
/// them on the hunk header; the diff widget's annotation row is the extension point it exposes.
fn hunk_annotation(
    s: &State,
    t: &'static Tokens,
    view_id: &str,
    cwd: &str,
    path: &str,
    staged: bool,
    annotation: &rune_kit::diff::Annotation,
) -> El {
    let Some(index) = annotation
        .id
        .strip_prefix("hunk-action-")
        .and_then(|i| i.parse::<usize>().ok())
    else {
        return col();
    };
    let Some(diff) = s.git.diff_views.get(view_id) else {
        return col();
    };
    let Some(action) = diff.hunks.get(index) else {
        return col();
    };
    let verb = if staged { "Unstage" } else { "Stage" };
    let busy = s.git.busy();
    let press = |patch: String| {
        let (view_id, cwd, path) = (view_id.to_owned(), cwd.to_owned(), path.to_owned());
        move |s: &mut State| {
            if let Some(diff) = s.git.diff_views.get_mut(&view_id) {
                diff.view.set_selection(None);
            }
            if staged {
                s.git_unstage_hunk(cwd.clone(), path.clone(), patch.clone());
            } else {
                s.git_stage_hunk(cwd.clone(), path.clone(), patch.clone());
            }
        }
    };
    let label = format!("{verb} hunk");
    let whole = hunk::button(t, &label, &label, busy)
        .key(format!("git-hunk-{view_id}-{index}"))
        .on_press(press(action.patch.clone()));
    let mut bar = row()
        .w_full()
        .h(24.0)
        .items_center()
        .gap(8.0)
        .pl(64.0)
        .child(whole);
    if let Some(selected) = hunk::selected(&diff.view, action, path, staged) {
        let label = format!("{verb} selected lines");
        let shown = format!("{verb} selected ({})", selected.count);
        let button = hunk::button(t, &label, &shown, busy || selected.patch.is_none())
            .key(format!("git-lines-{view_id}-{index}"));
        bar = bar.child(match selected.patch {
            Some(patch) => button.on_press(press(patch)),
            None => button,
        });
    }
    bar
}

fn note(t: &Tokens, line: &str) -> El {
    col().grow(1.0).w_full().center().child(
        text(line.to_owned())
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground),
    )
}
