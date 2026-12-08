//! The New Worktree dialog (`NewWorktreeModal.tsx`): Project (read-only), Name, the Advanced
//! branch options (New or Existing branch, the branch list with search and remotes, Branch Name
//! and Start Reference), the Path Preview, the Symlink Directories, the live
//! `WorktreeCreationCard` while git runs, the error and not-a-repo notes, and Cancel /
//! Create & open. On a phone the fields and buttons are 44 points tall with 15-point text
//! (`TOUCH_FIELD_CLASS`, `PHONE_MODAL_BUTTON_CLASS`).

use model::worktrees::{self as wt, BranchType};
use rune::{El, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons::named;
use ui::overlay::Modal;
use ui::type_::{MICRO, mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::worktrees::{Dialog, NEW_WORKTREE};

fn glyph(name: &str) -> &'static rune::Icon {
    named(name).expect("bundled icon")
}

/// Sizes that change on a phone.
#[derive(Clone, Copy)]
struct Metrics {
    phone: bool,
}

impl Metrics {
    fn text(self) -> f32 {
        if self.phone { 15.0 } else { 14.0 }
    }
    fn small(self) -> f32 {
        if self.phone { 15.0 } else { 12.0 }
    }
    fn target(self) -> f32 {
        if self.phone { 44.0 } else { 0.0 }
    }
}

/// A field (`bg-secondary border rounded px-3 py-1.5 text-sm`); `read_only` is the Project's.
fn field(t: &Tokens, m: Metrics, edit: &TextEdit, placeholder: &str, label: &str) -> El {
    let c = &t.colors;
    let size = m.text();
    text_input(edit, sans(size, 400.0, size + 6.0))
        .single_line()
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .min_h(m.target())
        .px(12.0)
        .py(7.0)
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, c.border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

fn caption(t: &Tokens, m: Metrics, label: &str) -> El {
    text(label.to_owned())
        .font(sans(m.small(), 500.0, 16.0))
        .color(t.colors.muted_foreground)
        .mb(4.0)
}

/// A field's note under it (`text-3xs text-muted-foreground mt-0.5`).
fn note(t: &Tokens, m: Metrics, words: String) -> El {
    text(words)
        .font(sans(if m.phone { 15.0 } else { MICRO }, 400.0, 18.0))
        .color(t.colors.muted_foreground)
        .mt(2.0)
        .wrap()
        .w_full()
}

/// A disclosure button (`Advanced (branch options)`, `Symlink Directories (n)`).
fn disclosure(t: &Tokens, m: Metrics, key: &str, lead: &str, label: String, open: bool) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.clone())
        .focusable(true)
        .gap(6.0)
        .min_h(m.target())
        .items_center()
        .child(icon(glyph(lead), 12.0).color(c.muted_foreground))
        .child(
            text(label)
                .font(sans(m.small(), 500.0, 16.0))
                .color(c.muted_foreground),
        )
        .child(
            text(if open { "\u{25bc}" } else { "\u{25b6}" })
                .font(sans(MICRO, 400.0, 18.0))
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
}

fn checkbox_row(t: &Tokens, m: Metrics, key: String, label: &str, checked: bool) -> El {
    row()
        .key(key)
        .role("checkbox")
        .label(label.to_owned())
        .checked(checked)
        .focusable(true)
        .gap(6.0)
        .min_h(m.target())
        .items_center()
        .child(ui::git::checkbox(t, checked, false))
        .child(
            text(label.to_owned())
                .font(sans(m.small(), 400.0, 16.0))
                .color(t.colors.foreground),
        )
}

/// A notice box: the error (`destructive`) or the not-a-repo warning.
fn notice(key: &str, words: &str, ink: rune::Color) -> El {
    row()
        .key(key.to_owned())
        .role("alert")
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(4.0)
        .fill(ink.alpha(0.1))
        .border(1.0, ink.alpha(0.2))
        .child(icon(glyph("AlertTriangle"), 12.0).color(ink).mt(2.0))
        .child(
            text(words.to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn advanced(s: &State, t: &'static Tokens, m: Metrics, d: &Dialog) -> El {
    let c = &t.colors;
    let kind = |key: &'static str, label: &'static str, which: BranchType| {
        let on = d.branch_type == which;
        row()
            .key(key)
            .role("radio")
            .label(label)
            .checked(on)
            .focusable(true)
            .grow(1.0)
            .min_h(if m.phone { 44.0 } else { 30.0 })
            .px(12.0)
            .center()
            .radius(4.0)
            .fill(if on { c.primary_fill } else { c.secondary })
            .border(1.0, if on { c.primary } else { c.border })
            .child(text(label).font(sans(m.small(), 500.0, 16.0)).color(if on {
                c.primary_foreground
            } else {
                c.muted_foreground
            }))
            .on_press(move |s: &mut State| s.worktree_dialog(|d| d.branch_type = which))
    };
    let mut out = col().key("advanced-body").w_full().gap(16.0).child(
        col().w_full().child(caption(t, m, "Branch Type")).child(
            row()
                .w_full()
                .gap(8.0)
                .child(kind("branch-new", "New Branch", BranchType::New))
                .child(kind(
                    "branch-existing",
                    "Existing Branch",
                    BranchType::Existing,
                )),
        ),
    );
    match d.branch_type {
        BranchType::Existing => out = out.child(branch_picker(s, t, m, d)),
        BranchType::New => {
            let form = d.form();
            let branch = field(
                t,
                m,
                &d.new_branch,
                &form.branch_placeholder(),
                "Branch Name",
            )
            .key("new-branch")
            .on_edit(|s: &mut State| {
                &mut s
                    .worktrees
                    .dialog
                    .get_or_insert_with(Dialog::default)
                    .new_branch
            })
            .on_submit(|s: &mut State, _tx: &mut Tx| s.create_worktree());
            let start = field(
                t,
                m,
                &d.start_ref,
                "HEAD, main, or a commit hash",
                "Start Reference",
            )
            .key("start-ref")
            .on_edit(|s: &mut State| {
                &mut s
                    .worktrees
                    .dialog
                    .get_or_insert_with(Dialog::default)
                    .start_ref
            })
            .on_submit(|s: &mut State, _tx: &mut Tx| s.create_worktree());
            let optional = |label: &str| {
                text(format!("{label} (optional)"))
                    .font(sans(m.small(), 500.0, 16.0))
                    .color(c.muted_foreground)
                    .spans(vec![
                        rune::Span::new(label.len() + 1, label.len() + 11)
                            .color(c.muted_foreground.alpha(0.6)),
                    ])
                    .mb(4.0)
            };
            out = out
                .child(
                    col()
                        .w_full()
                        .child(optional("Branch Name"))
                        .child(branch)
                        .child(note(t, m, form.branch_hint())),
                )
                .child(
                    col()
                        .w_full()
                        .child(optional("Start Reference"))
                        .child(start)
                        .child(note(t, m, "Defaults to HEAD if not specified".into())),
                );
        }
    }
    out
}

fn branch_picker(_s: &State, t: &'static Tokens, m: Metrics, d: &Dialog) -> El {
    let c = &t.colors;
    let mut picker = col()
        .key("branch-picker")
        .w_full()
        .child(caption(t, m, "Select Branch"));
    if d.branches_loading {
        return picker.child(
            row()
                .key("branches-loading")
                .gap(8.0)
                .py(8.0)
                .items_center()
                .child(
                    ui::Spinner::new()
                        .size(14.0)
                        .decorative()
                        .build(c.muted_foreground, false),
                )
                .child(
                    text("Loading branches...")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                ),
        );
    }
    let search = text_input(
        &d.search,
        sans(if m.phone { 15.0 } else { 12.0 }, 400.0, 16.0),
    )
    .single_line()
    .label("Search branches")
    .placeholder("Search branches...", c.muted_foreground)
    .color(c.foreground)
    .key("branch-search")
    .w_full()
    .min_h(m.target())
    .pl(28.0)
    .pr(12.0)
    .py(4.0)
    .radius(4.0)
    .fill(c.secondary)
    .border(1.0, c.border)
    .focus_within_ring(1.0, -1.0, c.focus_ring)
    .on_edit(|s: &mut State| {
        &mut s
            .worktrees
            .dialog
            .get_or_insert_with(Dialog::default)
            .search
    });
    picker = picker
        .child(
            row().w_full().mb(8.0).items_center().child(search).child(
                icon(glyph("Search"), 12.0)
                    .color(c.muted_foreground)
                    .absolute(8.0, if m.phone { 16.0 } else { 7.0 }),
            ),
        )
        .child(
            checkbox_row(
                t,
                m,
                "show-remote".into(),
                "Show remote branches",
                d.show_remote,
            )
            .mb(8.0)
            .on_press(|s: &mut State| s.worktree_dialog(|d| d.show_remote = !d.show_remote)),
        );
    let rows = wt::visible_branches(&d.branches, d.show_remote, &d.search.text);
    let row_h = if m.phone { 44.0 } else { 26.0 };
    let mut list = col()
        .key("branch-list")
        .w_full()
        .max_h(if m.phone { 224.0 } else { 128.0 })
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .radius(4.0)
        .border(1.0, c.border)
        .fill(c.secondary.alpha(0.5));
    if d.branches_failed {
        list = list.child(
            row()
                .key("branches-failed")
                .w_full()
                .padding(8.0)
                .gap(6.0)
                .center()
                .child(
                    text("Could not load branches.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text("Retry")
                        .key("branches-retry")
                        .role("button")
                        .label("Retry")
                        .focusable(true)
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.foreground)
                        .on_press(|s: &mut State| s.fetch_dialog_branches()),
                ),
        );
    } else if rows.is_empty() {
        list = list.child(
            row().w_full().padding(8.0).center().child(
                text("No branches found")
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            ),
        );
    }
    for (n, b) in rows.into_iter().enumerate() {
        let picked = d.selected_branch == b.name;
        let name = b.name.clone();
        let mut r = row()
            .key(format!("worktree-branch-{n}"))
            .role("option")
            .label(b.name.clone())
            .checked(picked)
            .focusable(true)
            .w_full()
            .h(row_h)
            .px(12.0)
            .items_center()
            .child(
                icon(glyph("GitBranch"), 10.0)
                    .color(c.muted_foreground)
                    .mr(6.0),
            )
            .child(
                text(b.name.clone())
                    .font(sans(m.small(), 400.0, 16.0))
                    .color(if picked {
                        c.foreground
                    } else {
                        c.muted_foreground
                    })
                    .single_line()
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );
        if picked {
            r = r.fill(c.primary.alpha(0.15));
        }
        if b.is_current {
            r = r.child(
                text("current")
                    .font(sans(MICRO, 400.0, 18.0))
                    .color(c.primary)
                    .ml(4.0),
            );
        }
        if b.is_remote {
            r = r.child(
                text("remote")
                    .font(sans(MICRO, 400.0, 18.0))
                    .color(c.muted_foreground)
                    .ml(4.0),
            );
        }
        list = list.child(r.on_press(move |s: &mut State| s.worktree_pick_branch(name.clone())));
    }
    picker.child(list)
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.overlays.is_open(NEW_WORKTREE) {
        return;
    }
    let Some(d) = &s.worktrees.dialog else {
        return;
    };
    let Some(project) = s.project_by_id(&d.project) else {
        return;
    };
    let c = &t.colors;
    let m = Metrics { phone };
    let is_git = project.client.is_git_repo == Some(true);
    let locked = s.projects.store.is_worktree_operation_locked;
    let can_proceed = is_git && !locked;
    let root = project.path.clone().unwrap_or_default();
    let project_name = TextEdit::new(&project.name);
    let read_only = text_input(&project_name, sans(m.text(), 400.0, m.text() + 6.0))
        .single_line()
        .label("Project")
        .color(c.muted_foreground)
        .key("project")
        .w_full()
        .min_h(m.target())
        .px(12.0)
        .py(7.0)
        .radius(4.0)
        .fill(c.secondary.alpha(0.5))
        .border(1.0, c.border);
    let name = field(t, m, &d.name, "e.g. try-new-hero", "Name")
        .key("worktree-name")
        .autofocus()
        .on_edit(|s: &mut State| &mut s.worktrees.dialog.get_or_insert_with(Dialog::default).name)
        .on_submit(|s: &mut State, _tx: &mut Tx| {
            if s.projects.store.is_worktree_operation_locked {
                return;
            }
            s.create_worktree();
        });
    let mut modal = Modal::new(NEW_WORKTREE, "New Worktree")
        .width(520.0)
        .child(
            col()
                .w_full()
                .child(caption(t, m, "Project"))
                .child(read_only),
        )
        .child(
            col()
                .w_full()
                .child(caption(t, m, "Name"))
                .child(name)
                .child(note(
                    t,
                    m,
                    "A separate place to work. Your main project stays untouched.".into(),
                )),
        )
        .child(
            disclosure(
                t,
                m,
                "advanced",
                "GitBranch",
                "Advanced (branch options)".into(),
                d.show_advanced,
            )
            .on_press(|s: &mut State| s.worktree_dialog(|d| d.show_advanced = !d.show_advanced)),
        );
    if d.show_advanced {
        modal = modal.child(advanced(s, t, m, d));
    }
    modal = modal.child(
        col().w_full().child(caption(t, m, "Path Preview")).child(
            row()
                .key("path-preview")
                .w_full()
                .px(12.0)
                .py(6.0)
                .radius(4.0)
                .fill(c.secondary.alpha(0.5))
                .border(1.0, c.border)
                .child(
                    text(wt::path_preview(&root, &d.name.text))
                        .font(mono(MICRO, 400.0, 18.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        ),
    );
    let dirs = project.client.symlink_dirs.clone().unwrap_or_default();
    if !dirs.is_empty() {
        let mut section = col().key("symlinks").w_full().child(
            disclosure(
                t,
                m,
                "symlinks-toggle",
                "Link2",
                format!("Symlink Directories ({})", dirs.len()),
                d.show_symlinks,
            )
            .on_press(|s: &mut State| s.worktree_dialog(|d| d.show_symlinks = !d.show_symlinks)),
        );
        if d.show_symlinks {
            let mut list = col()
                .w_full()
                .mt(6.0)
                .padding(8.0)
                .gap(4.0)
                .radius(4.0)
                .border(1.0, c.border)
                .fill(c.secondary.alpha(0.3));
            for (n, dir) in dirs.iter().enumerate() {
                let dir_key = dir.clone();
                list = list.child(
                    checkbox_row(t, m, format!("symlink-{n}"), dir, d.symlinks.contains(dir))
                        .on_press(move |s: &mut State| {
                            let dir = dir_key.clone();
                            s.worktree_dialog(move |d| {
                                if !d.symlinks.remove(&dir) {
                                    d.symlinks.insert(dir);
                                }
                            });
                        }),
                );
            }
            list = list.child(note(t, m, "Checked directories will be symlinked from the project root into the worktree.".into()).mt(4.0));
            section = section.child(list);
        }
        modal = modal.child(section);
    }
    if let Some(progress) = &d.creating
        && let Some(op) = s.worktrees.ops.get(progress)
    {
        let id = progress.clone();
        let card = ui::chat::worktree_card::card(
            t,
            "worktree-progress",
            &op.card(),
            &op.lines,
            !s.worktrees.collapsed.contains(progress),
            move |s: &mut State| s.toggle_worktree_card(&id),
        );
        modal = modal.child(
            col()
                .w_full()
                .radius(8.0)
                .border(1.0, c.border)
                .fill(c.muted.alpha(0.3))
                .px(8.0)
                .py(6.0)
                .child(card),
        );
    }
    if let Some(error) = &d.error {
        modal = modal.child(notice("worktree-error", error, c.destructive));
    }
    if !is_git {
        modal = modal.child(notice(
            "not-git",
            "This project is not a git repository. Worktrees require a git repo.",
            c.warning,
        ));
    }
    let size = if phone {
        ButtonSize::Default
    } else {
        ButtonSize::Sm
    };
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .size(size)
        .build(t)
        .key("cancel")
        .min_h(m.target())
        .on_press(|s: &mut State| s.close(NEW_WORKTREE));
    let creating = d.creating.is_some();
    let lead = if creating {
        ui::Spinner::new()
            .size(12.0)
            .decorative()
            .build(c.primary_foreground, false)
    } else {
        icon(glyph("Terminal"), 16.0).color(c.primary_foreground)
    };
    // A terminal opens only in the project on screen; another project's create just creates.
    let opens = s.active_project().is_some_and(|a| a.id == project.id);
    let create = Button::new(if creating {
        "Creating..."
    } else if opens {
        "Create & open"
    } else {
        "Create"
    })
    .size(size)
    .leading(lead)
    .disabled(!can_proceed || creating || d.name.text.trim().is_empty())
    .build(t)
    .key("create")
    .min_h(m.target())
    .on_press(|s: &mut State| s.create_worktree());
    modal
        .footer(cancel)
        .footer(create)
        .open(true)
        .on_close(|s: &mut State| s.close(NEW_WORKTREE))
        .build(t, layer);
}
