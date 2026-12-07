//! The Changes side panel (`components/shell/ChangesPanel.tsx`): the header with the branch
//! button and the stash menu, the commit box, the filter, the staged and unstaged lists; and
//! the git dialogs (`GitPanelDialogs.tsx`): discard, amend, create branch, the branch switch
//! with uncommitted changes, and stash.

use model::git::StatusDetail;
use model::workspace::Tab;
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use ui::git::{self as parts, RowState, glyph};
use ui::overlay::{ConfirmDialog, ConfirmVariant, Dialog, Menu, MenuItem};
use ui::type_::{MICRO, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::git::*;

/// The panel's body under the shared header, for the active project's working copy.
pub fn changes_panel(s: &State, t: &'static Tokens, touch: bool) -> El {
    let Some(cwd) = s.git_cwd() else {
        return parts::empty_changes(t, Some("not a git repository"));
    };
    let body = col()
        .w_full()
        .child(commit_box(s, t, &cwd, touch, false))
        .child(col().w_full().px(8.0).pt(8.0).pb(2.0).child(
            parts::filter_field(t, &s.git.filter, touch)
                .key("git-filter")
                .on_edit(|s: &mut State| &mut s.git.filter),
        ))
        .child(change_list(s, t, &cwd, touch, None));
    col()
        .key("side-panel-changes")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(ui::base::scroll_area::scroll_area(t, "git-changes-scroll", body).grow(1.0).min_h(0.0))
        .child(crate::git_history_view::history_section(s, t, &cwd))
}

/// The header's actions: the branch button and the stash menu.
pub fn header_actions(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Vec<El> {
    let Some(cwd) = s.git_cwd() else {
        return Vec::new();
    };
    surface_actions(s, t, layer, &cwd, false)
}

/// The branch button and the stash menu of the side panel or (`in_tab`) the Git tab. Each
/// surface has its own menu ids, so a panel and a tab on screen together never show a menu
/// twice and each menu anchors to, and returns focus to, the trigger pressed.
fn surface_actions(s: &State, t: &'static Tokens, layer: &mut Vec<El>, cwd: &str, in_tab: bool) -> Vec<El> {
    vec![branch_button(s, t, cwd, layer, in_tab), stash_menu(s, t, cwd, layer, in_tab)]
}

/// `filteredStatuses` split into staged and unstaged rows.
fn lists<'a>(s: &'a State, cwd: &str) -> (Vec<&'a StatusDetail>, Vec<&'a StatusDetail>) {
    let query = s.git.filter.text.to_lowercase();
    s.git
        .cache
        .statuses(cwd)
        .iter()
        .filter(|f| query.is_empty() || f.path.to_lowercase().contains(&query))
        .partition(|f| f.staged)
}

/// What a file row's press does: open the diff tab (the side panel), show the diff in the
/// phone sheet, or show it in the Git tab `Some(id)`.
fn open_row(tab: Option<&str>, cwd: &str, path: String, staged: bool) -> impl Fn(&mut State) + 'static {
    let tab = tab.map(str::to_owned);
    let cwd = cwd.to_owned();
    move |s: &mut State| match &tab {
        Some(id) => s.git_select_in_tab(id, cwd.clone(), path.clone(), staged),
        None => s.git_open_diff(path.clone(), staged),
    }
}

/// A file row's look: active when its file, side and working copy are the ones shown. A
/// partly staged file has a row on each side, and only the side shown is lit.
pub(crate) fn row_state(s: &State, cwd: &str, path: &str, staged: bool) -> RowState {
    let shown = s.git.selected_cwd.as_deref() == Some(cwd)
        && s.git.selected_staged == staged
        && s.git.cache.selected_file.as_deref() == Some(path);
    if shown { RowState::Active } else { RowState::Idle }
}

fn change_list(s: &State, t: &'static Tokens, cwd: &str, touch: bool, tab: Option<&str>) -> El {
    let (staged, unstaged) = lists(s, cwd);
    let busy = s.git.busy();
    let active = |path: &str, staged: bool| row_state(s, cwd, path, staged);
    let size = if touch { 16.0 } else { 13.0 };
    // The Git tab's rows keep keys of their own beside the side panel's.
    let kp = if tab.is_some() { "git-tab-" } else { "git-" };
    let mut list = col().key(format!("{kp}change-list")).w_full().px(8.0).pb(8.0).gap(8.0);
    if !staged.is_empty() {
        let all: Vec<String> = staged.iter().map(|f| f.path.clone()).collect();
        let unstage_all = parts::action(t, "Minus", "Unstage all changes", 13.0, busy, false)
            .key(format!("{kp}unstage-all"))
            .on_press({
                let cwd = cwd.to_owned();
                move |s: &mut State| s.git_unstage(cwd.clone(), all.clone())
            });
        let mut section = col().w_full().child(parts::section_header(t, "Staged", staged.len(), 0, vec![unstage_all]));
        for file in &staged {
            let path = file.path.clone();
            let unstage = parts::action(t, "Minus", "Unstage changes", size, busy, false)
                .key(format!("{kp}unstage-{path}"))
                .on_press({
                    let (cwd, path) = (cwd.to_owned(), path.clone());
                    move |s: &mut State| s.git_unstage(cwd.clone(), vec![path.clone()])
                });
            let state = active(&path, true);
            section = section.child(
                parts::file_row(t, &file.path, &file.status, state, touch, vec![unstage])
                    .key(format!("{kp}staged-{path}"))
                    .on_press(open_row(tab, cwd, path, true)),
            );
        }
        list = list.child(section);
    }
    let mut actions = Vec::new();
    if !unstaged.is_empty() {
        let all: Vec<String> = unstaged.iter().map(|f| f.path.clone()).collect();
        let discard = all.clone();
        actions.push(
            parts::action(t, "RotateCcw", "Discard all changes", 13.0, busy, true)
                .key(format!("{kp}discard-all"))
                .on_press({
                    let cwd = cwd.to_owned();
                    move |s: &mut State| s.git_request_discard(cwd.clone(), discard.clone())
                }),
        );
        actions.push(
            parts::action(t, "Plus", "Stage all changes", 13.0, busy, false)
                .key(format!("{kp}stage-all"))
                .on_press({
                    let cwd = cwd.to_owned();
                    move |s: &mut State| s.git_stage(cwd.clone(), all.clone())
                }),
        );
    }
    let mut section = col().w_full().child(parts::section_header(t, "Changes", unstaged.len(), 0, actions));
    if unstaged.is_empty() {
        let error = s.git.cache.errors(cwd).status;
        section = section.child(parts::empty_changes(t, error.as_deref()));
    }
    for file in &unstaged {
        let path = file.path.clone();
        let discard = parts::action(t, "RotateCcw", "Discard changes", size, busy, true)
            .key(format!("{kp}discard-{path}"))
            .on_press({
                let (cwd, path) = (cwd.to_owned(), path.clone());
                move |s: &mut State| s.git_request_discard(cwd.clone(), vec![path.clone()])
            });
        let stage = parts::action(t, "Plus", "Stage changes", size, busy, false)
            .key(format!("{kp}stage-{path}"))
            .on_press({
                let (cwd, path) = (cwd.to_owned(), path.clone());
                move |s: &mut State| s.git_stage(cwd.clone(), vec![path.clone()])
            });
        let state = active(&path, false);
        section = section.child(
            parts::file_row(t, &file.path, &file.status, state, touch, vec![discard, stage])
                .key(format!("{kp}unstaged-{path}"))
                .on_press(open_row(tab, cwd, path, false)),
        );
    }
    list.child(section)
}

/// The commit button's label.
fn commit_label(s: &State, cwd: &str, branch: Option<&str>) -> String {
    if s.git.committing {
        "Committing...".to_owned()
    } else if s.git_amend(cwd) {
        "Amend commit".to_owned()
    } else {
        branch.map_or_else(|| "Commit".to_owned(), |b| format!("Commit to {b}"))
    }
}

/// The sync state the push control carries: whether it can run, its label, and how far the
/// branch is behind.
struct PushState {
    can: bool,
    label: String,
    behind: u32,
    upstream: bool,
    help: &'static str,
}

fn push_state(s: &State, cwd: &str) -> PushState {
    let g = &s.git;
    let context = g.cache.commit_context(cwd);
    let on_branch = context.is_some_and(|c| c.branch.is_some());
    let upstream = context.is_some_and(|c| c.has_upstream);
    let ahead = context.map_or(0, |c| c.ahead);
    let label = if g.pushing {
        "Pushing...".to_owned()
    } else if !upstream {
        "Publish branch".to_owned()
    } else if ahead > 0 {
        format!("Push {ahead}")
    } else {
        "Up to date".to_owned()
    };
    let help = if !on_branch {
        "Not on a branch (detached HEAD)"
    } else if !upstream {
        "Publish this branch to origin"
    } else if ahead > 0 {
        "Push commits to the remote"
    } else {
        "Nothing to push \u{2014} up to date with the remote"
    };
    PushState {
        can: on_branch && (!upstream || ahead > 0) && !g.pushing && !g.committing && !g.generating,
        label,
        behind: context.map_or(0, |c| c.behind),
        upstream,
        help,
    }
}

fn generate_help(s: &State, cwd: &str) -> &'static str {
    if s.git_staged_count_in(cwd) == 0 {
        "Stage files to generate a commit message"
    } else if !s.git_has_usable_agent() {
        "Configure and select an ACP agent"
    } else {
        "Generate a commit message from staged changes"
    }
}

fn commit_help(s: &State, cwd: &str) -> &'static str {
    if s.git_amend(cwd) {
        "Amend the last commit"
    } else if s.git_staged_count_in(cwd) == 0 {
        "Stage files to commit"
    } else {
        "Commit staged changes"
    }
}

/// The summary field, off while a commit or a generation runs.
fn summary_field(s: &State, t: &'static Tokens, touch: bool, kp: &str, cwd: &str) -> El {
    let g = &s.git;
    let placeholder = if s.git_amend(cwd) { "Update commit message" } else { "Summary (required)" };
    let field = ui::base::panel_styles::panel_field(t, s.git_summary(cwd), placeholder, touch).key(format!("{kp}summary")).label("Commit summary".to_owned());
    if g.committing || g.generating {
        field.disabled(true)
    } else {
        let (edit, submit) = (cwd.to_owned(), cwd.to_owned());
        field
            .on_edit(move |s: &mut State| s.git_draft_mut(&edit).0)
            .on_submit(move |s: &mut State, _tx: &mut Tx| s.git_commit_in(&submit, false))
    }
}

fn description_field(s: &State, t: &'static Tokens, touch: bool, kp: &str, cwd: &str) -> El {
    let c = &t.colors;
    let font = if touch { sans(16.0, 400.0, 24.0) } else { sans(MICRO, 400.0, 16.0) };
    let field = rune::text_input(s.git_description(cwd), font)
        .label("Commit description".to_owned())
        .placeholder("Description (optional)".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .key(format!("{kp}description"))
        .w_full()
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border.alpha(0.6))
        .focus_ring(2.0, -1.0, c.focus_ring);
    let field = if touch { field.h(64.0).px(12.0).py(8.0) } else { field.h(56.0).px(10.0).py(6.0) };
    if s.git.committing || s.git.generating {
        field.disabled(true)
    } else {
        let cwd = cwd.to_owned();
        field.on_edit(move |s: &mut State| s.git_draft_mut(&cwd).1)
    }
}

/// "Amend last commit": off with no commit yet, or while a commit or a generation runs.
fn amend_toggle(s: &State, t: &'static Tokens, has_head: bool, touch: bool, kp: &str, cwd: &str) -> El {
    let c = &t.colors;
    let g = &s.git;
    let ink = match (has_head, touch) {
        (true, true) => c.muted_foreground,
        (true, false) => c.secondary_foreground,
        (false, true) => c.muted_foreground.alpha(0.75),
        (false, false) => c.muted_foreground,
    };
    let usable = has_head && !g.committing && !g.generating;
    let on = s.git_amend(cwd);
    let amend = row()
        .key(format!("{kp}amend"))
        .role("checkbox")
        .label("Amend last commit")
        .checked(on)
        .disabled(!usable)
        .help(if has_head { "Amend the last commit instead of creating a new one" } else { "No commit to amend yet" })
        .gap(if touch { 10.0 } else { 8.0 })
        .items_center()
        .min_w(0.0)
        .child(parts::checkbox(t, on, !usable))
        .child(text("Amend last commit").font(sans(if touch { 12.0 } else { MICRO }, 400.0, 16.0)).color(ink).single_line());
    let amend = if touch { amend.min_h(36.0) } else { amend };
    if usable {
        let cwd = cwd.to_owned();
        amend.on_press(move |s: &mut State| s.git_toggle_amend_in(&cwd))
    } else {
        amend
    }
}

/// `CommitComposer`'s panel look.
/// `footer` is the Git tab's look: an edge above it instead of the hairline below.
fn commit_box(s: &State, t: &'static Tokens, cwd: &str, touch: bool, footer: bool) -> El {
    let c = &t.colors;
    let kp = if footer { "git-tab-" } else { "git-" };
    let g = &s.git;
    let context = g.cache.commit_context(cwd);
    let has_head = context.is_some_and(|c| c.has_head);
    // Each working copy has its own commit message: a Git tab on a worktree commits,
    // amends and generates there.
    let field_h = if touch { 44.0 } else { 32.0 };
    let summary = summary_field(s, t, touch, kp, cwd).w_full().h(field_h).py((field_h - 16.0) / 2.0);
    let can_generate = s.git_can_generate_in(cwd);
    let ink = c.secondary_foreground;
    let generate = row()
        .key(format!("{kp}generate"))
        .role("button")
        .label("Generate message")
        .help(generate_help(s, cwd))
        .disabled(!can_generate)
        .h(26.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .child(icon(glyph("Sparkles"), 12.0).color(if g.generating { c.primary } else { ink }))
        .child(text(if g.generating { "Generating..." } else { "Generate message" }).font(sans(MICRO, 500.0, 16.0)).color(ink).single_line());
    let generate = if can_generate {
        let cwd = cwd.to_owned();
        generate.hover(c.foreground.alpha(0.05)).on_press(move |s: &mut State| s.git_generate_message_in(&cwd))
    } else {
        generate.opacity(0.4)
    };
    let commit = Button::new(commit_label(s, cwd, context.and_then(|c| c.branch.as_deref())))
        .size(ButtonSize::Xs)
        .icon(glyph("GitCommit"))
        .disabled(!s.git_can_commit_in(cwd))
        .build(t)
        .key(format!("{kp}commit"))
        .help(commit_help(s, cwd))
        .h(30.0)
        .grow(1.0)
        .min_w(0.0)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_commit_in(&cwd, false)
        });
    let sync = push_state(s, cwd);
    let mut push = Button::new(sync.label)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(glyph("ArrowUp"))
        .disabled(!sync.can)
        .build(t)
        .key(format!("{kp}push"))
        .help(sync.help)
        .h(30.0)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_push(cwd.clone())
        });
    if sync.behind > 0 {
        push = push.child(text(format!("\u{2193}{}", sync.behind)).font(sans(MICRO, 400.0, 16.0)).color(c.warning));
    }
    let boxed = col().key(format!("{kp}commit-box")).w_full().gap(8.0).padding(12.0);
    let boxed = if footer {
        boxed.fill(c.background.alpha(0.6)).border_sides([1.0, 0.0, 0.0, 0.0], c.border)
    } else {
        boxed.border_sides([0.0, 0.0, 0.5, 0.0], c.border)
    };
    boxed
        .child(summary)
        .child(description_field(s, t, touch, kp, cwd))
        .child(row().w_full().justify_between().items_center().gap(8.0).child(amend_toggle(s, t, has_head, false, kp, cwd)).child(generate))
        .child(row().w_full().gap(8.0).child(commit).child(push))
}

/// `CommitComposer`'s mobile look: Generate is a sparkle inside the summary field, Commit
/// the one primary, and Push moves into a "More actions" menu until an upstream exists.
fn phone_commit_box(s: &State, t: &'static Tokens, cwd: &str, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let g = &s.git;
    let context = g.cache.commit_context(cwd);
    let has_head = context.is_some_and(|c| c.has_head);
    let summary = summary_field(s, t, true, "git-", cwd).w_full().h(44.0).py(14.0).pl(12.0).pr(48.0);
    let can_generate = s.git_can_generate_in(cwd);
    let sparkle = row()
        .key("git-generate")
        .role("button")
        .label("Generate commit message")
        .help(generate_help(s, cwd))
        .disabled(!can_generate)
        .size(44.0, 44.0)
        .center()
        .child(
            row()
                .size(32.0, 32.0)
                .center()
                .radius(6.0)
                .child(icon(glyph("Sparkles"), 15.0).color(if g.generating { c.primary } else { c.muted_foreground })),
        )
        .pin(None, Some(0.0), Some(0.0), None);
    let sparkle = if can_generate {
        let cwd = cwd.to_owned();
        sparkle.on_press(move |s: &mut State| s.git_generate_message_in(&cwd))
    } else {
        sparkle.opacity(0.4)
    };
    let commit = Button::new(commit_label(s, cwd, context.and_then(|c| c.branch.as_deref())))
        .size(ButtonSize::Touch)
        .icon(glyph("GitCommit"))
        .disabled(!s.git_can_commit_in(cwd))
        .build(t)
        .key("git-commit")
        .help(commit_help(s, cwd))
        .h(44.0)
        .px(12.0)
        .grow(1.0)
        .min_w(0.0)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_commit_in(&cwd, false)
        });
    let sync = push_state(s, cwd);
    let push = if sync.upstream {
        let mut push = Button::new(sync.label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Touch)
            .icon(glyph("ArrowUp"))
            .disabled(!sync.can)
            .build(t)
            .key("git-push")
            .help(sync.help)
            .h(44.0)
            .px(12.0)
            .on_press({
                let cwd = cwd.to_owned();
                move |s: &mut State| s.git_push(cwd.clone())
            });
        if sync.behind > 0 {
            push = push.child(text(format!("\u{2193}{}", sync.behind)).font(sans(12.0, 400.0, 16.0)).color(c.warning));
        }
        push
    } else {
        let trigger = Button::new("")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Touch)
            .icon(glyph("MoreHorizontal"))
            .build(t)
            .key("git-push-more")
            .label("More actions")
            .help("Publish branch and more actions")
            .size(44.0, 44.0)
            .on_press(|s: &mut State| s.overlays.open(PUSH_MENU));
        let cwd = cwd.to_owned();
        let mut item = MenuItem::new(sync.label).icon(glyph("ArrowUp")).disabled(!sync.can).on_select(move |s: &mut State| {
            s.close(PUSH_MENU);
            s.git_push(cwd.clone());
        });
        if sync.behind > 0 {
            item = item.shortcut(format!("\u{2193}{}", sync.behind));
        }
        Menu::new(PUSH_MENU)
            .width(224.0)
            .open(s.overlays.is_open(PUSH_MENU))
            .on_close(|s: &mut State| s.close(PUSH_MENU))
            .item(item)
            .build(t, layer, trigger)
    };
    col()
        .key("git-commit-box")
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .fill(c.card.alpha(0.6))
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border.alpha(0.6))
        .child(row().w_full().child(summary).child(sparkle))
        .child(description_field(s, t, true, "git-", cwd))
        .child(amend_toggle(s, t, has_head, true, "git-", cwd))
        .child(row().w_full().gap(8.0).items_center().min_w(0.0).child(commit).child(push))
}

/// `BranchSection`'s panel trigger and its menu: create, then every local branch.
fn branch_button(s: &State, t: &'static Tokens, cwd: &str, layer: &mut Vec<El>, in_tab: bool) -> El {
    let c = &t.colors;
    let context = s.git.cache.commit_context(cwd);
    let current = context.and_then(|c| c.branch.clone());
    let ahead = context.map_or(0, |c| c.ahead);
    let mut trigger = row()
        .key(if in_tab { "git-tab-branch-button" } else { "git-branch-button" })
        .role("button")
        .label("Switch branch")
        .h(26.0)
        .max_w(160.0)
        .min_w(0.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .fill(c.secondary)
        .hover(c.secondary.alpha(0.8))
        .child(icon(glyph("GitBranch"), 13.0).color(c.muted_foreground))
        .child(
            text(current.clone().unwrap_or_else(|| "Detached HEAD".to_owned()))
                .font(sans(MICRO, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        );
    if ahead > 0 {
        trigger = trigger.child(text(format!("\u{2191}{ahead}")).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground));
    }
    let id = if in_tab { TAB_BRANCH_MENU } else { BRANCH_MENU };
    // While a message generates, the branch actions are off (`disabled={isGenerating}`).
    let generating = s.git.generating;
    trigger = trigger.child(icon(glyph("ChevronDown"), 11.0).color(c.muted_foreground)).on_press(move |s: &mut State| s.overlays.open(id));
    let create_cwd = cwd.to_owned();
    let mut menu = Menu::new(id)
        .width(224.0)
        .open(s.overlays.is_open(id))
        .on_close(move |s: &mut State| s.close(id))
        .item(MenuItem::new("Create new branch...").icon(glyph("Plus")).disabled(generating).on_select(move |s: &mut State| {
            s.close(id);
            s.git_open_dialog(create_cwd.clone(), CREATE_BRANCH);
        }))
        .separator();
    let branches = s.git.cache.branches(cwd);
    if branches.is_empty() {
        menu = menu.item(MenuItem::new("No branches found").disabled(true));
    }
    for branch in branches {
        let name = branch.clone();
        let here = current.as_deref() == Some(branch.as_str());
        let cwd = cwd.to_owned();
        menu = menu.item(MenuItem::new(branch.clone()).checked(here).disabled(generating).on_select(move |s: &mut State| {
            if here {
                s.close(id);
            } else {
                s.git_switch_branch(cwd.clone(), name.clone());
            }
        }));
    }
    menu.build(t, layer, trigger)
}

/// `StashMenu`: stash the changes, then each stash with apply, pop and drop.
fn stash_menu(s: &State, t: &'static Tokens, cwd: &str, layer: &mut Vec<El>, in_tab: bool) -> El {
    let stashes = s.git.cache.stashes(cwd);
    let label = if stashes.is_empty() { "Stash changes".to_owned() } else { format!("Stashes ({})", stashes.len()) };
    let trigger = ui::base::panel_styles::panel_icon_button(t, glyph("Archive"), label)
        .key(if in_tab { "git-tab-stash-button" } else { "git-stash-button" });
    let id = if in_tab { TAB_STASH_MENU } else { STASH_MENU };
    let trigger = trigger.on_press(move |s: &mut State| s.overlays.open(id));
    let can_stash = !s.git.cache.statuses(cwd).is_empty() && !s.git.busy();
    let generating = s.git.generating;
    let save_cwd = cwd.to_owned();
    let mut menu = Menu::new(id)
        .width(256.0)
        .open(s.overlays.is_open(id))
        .on_close(move |s: &mut State| s.close(id))
        .item(MenuItem::new("Stash changes").icon(glyph("Archive")).disabled(!can_stash).on_select(move |s: &mut State| {
            s.close(id);
            s.git_open_dialog(save_cwd.clone(), STASH_DIALOG);
        }));
    if !stashes.is_empty() {
        menu = menu.separator().label("Stashes");
    }
    for stash in stashes {
        let index = stash.index;
        let op = |label: &str, glyph_name: &str, op: StashOp| {
            let cwd = cwd.to_owned();
            MenuItem::new(label).icon(glyph(glyph_name)).disabled(generating).on_select(move |s: &mut State| s.git_stash(cwd.clone(), op, index))
        };
        let ops = Menu::new(format!("{id}-{index}"))
            .width(176.0)
            .item(op("Apply", "ClipboardPaste", StashOp::Apply))
            .item(op("Pop", "ArchiveRestore", StashOp::Pop))
            .separator()
            .item(op("Drop", "Trash2", StashOp::Drop).destructive());
        menu = menu.item(MenuItem::new(format!("stash@{{{index}}}  {}", stash.message)).submenu(ops));
    }
    menu.build(t, layer, trigger)
}

/// The dialogs, mounted in the overlay layer.
pub fn dialogs(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let g = &s.git;
    if s.overlays.is_open(DISCARD_CONFIRM) {
        let count = g.discard.len();
        let message = if count == 1 {
            format!("Discard changes to \"{}\"? This cannot be undone.", g.discard[0])
        } else {
            format!("Discard changes to {count} files? This cannot be undone.")
        };
        ConfirmDialog::new(DISCARD_CONFIRM, "Discard changes", message)
            .variant(ConfirmVariant::Danger)
            .confirm_label("Discard")
            .loading(g.mutating)
            .open(true)
            .on_cancel(|s: &mut State| {
                s.git.discard.clear();
                s.close(DISCARD_CONFIRM);
            })
            .on_confirm(|s: &mut State| s.git_confirm_discard())
            .build(t, layer);
    }
    if s.overlays.is_open(AMEND_CONFIRM) {
        ConfirmDialog::new(
            AMEND_CONFIRM,
            "Amend pushed commit",
            "The last commit appears to already be pushed. Amending rewrites published history and will require a force-push to update the remote. Continue?",
        )
        .variant(ConfirmVariant::Danger)
        .confirm_label("Amend anyway")
        .loading(g.committing)
        .open(true)
        .on_cancel(|s: &mut State| s.close(AMEND_CONFIRM))
        .on_confirm(|s: &mut State| s.git_confirm_amend())
        .build(t, layer);
    }
    if s.overlays.is_open(CREATE_BRANCH) {
        create_branch(s, t, layer);
    }
    if s.overlays.is_open(SWITCH_BRANCH) {
        switch_branch(s, t, layer);
    }
    if s.overlays.is_open(STASH_DIALOG) {
        stash_dialog(s, t, layer);
    }
}

fn caption(t: &Tokens, label: &str) -> El {
    text(label.to_owned()).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground)
}

fn create_branch(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let name = ui::base::panel_styles::panel_field(t, &s.git.new_branch, "e.g. feature/new-login", false)
        .key("git-new-branch")
        .w_full()
        .h(32.0)
        .autofocus()
        .on_edit(|s: &mut State| &mut s.git.new_branch)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.git_create_branch());
    let cancel = Button::new("Cancel").variant(ButtonVariant::Ghost).size(ButtonSize::Sm).build(t).key("git-branch-cancel").on_press(|s: &mut State| s.close(CREATE_BRANCH));
    let create = Button::new("Create & Switch")
        .size(ButtonSize::Sm)
        .disabled(s.git.new_branch.text.trim().is_empty() || s.git.generating)
        .build(t)
        .key("git-branch-create")
        .on_press(|s: &mut State| s.git_create_branch());
    Dialog::new(CREATE_BRANCH, "Create New Branch")
        .width(425.0)
        .child(col().w_full().gap(4.0).child(caption(t, "Branch name")).child(name))
        .footer(cancel)
        .footer(create)
        .open(true)
        .on_close(|s: &mut State| s.close(CREATE_BRANCH))
        .build(t, layer);
}

fn switch_branch(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let name = s.git.pending_branch.clone().unwrap_or_default();
    let note = |line: &str| text(line.to_owned()).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).wrap().w_full();
    let cancel = Button::new("Cancel").variant(ButtonVariant::Ghost).size(ButtonSize::Sm).build(t).key("git-switch-cancel").on_press(|s: &mut State| {
        s.git.pending_branch = None;
        s.close(SWITCH_BRANCH);
    });
    let stash = Button::new("Stash & Switch")
        .size(ButtonSize::Sm)
        .build(t)
        .key("git-switch-stash")
        .on_press(|s: &mut State| s.git_execute_switch(true));
    let bring = Button::new("Bring Changes").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("git-switch-bring").on_press(|s: &mut State| s.git_execute_switch(false));
    Dialog::new(SWITCH_BRANCH, "Uncommitted Changes")
        .width(425.0)
        .child(note(&format!(
            "You have uncommitted changes on your current branch. How would you like to handle them before switching to {name}?"
        )))
        .child(note("\u{2022} Bring Changes: Keep your changes and carry them over to the new branch."))
        .child(note("\u{2022} Stash & Switch: Stash your changes on this branch, switch, and try to re-apply them on the new branch."))
        .footer(cancel)
        .footer(bring)
        .footer(stash)
        .open(true)
        .on_close(|s: &mut State| {
            s.git.pending_branch = None;
            s.close(SWITCH_BRANCH);
        })
        .build(t, layer);
}

fn stash_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let message = ui::base::panel_styles::panel_field(t, &s.git.stash_message, "WIP on current branch...", false)
        .key("git-stash-message")
        .w_full()
        .h(32.0)
        .autofocus()
        .on_edit(|s: &mut State| &mut s.git.stash_message)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.git_stash_save());
    let untracked = row()
        .key("git-stash-untracked")
        .role("checkbox")
        .label("Include untracked files")
        .checked(s.git.stash_untracked)
        .gap(8.0)
        .items_center()
        .child(parts::checkbox(t, s.git.stash_untracked, false))
        .child(text("Include untracked files").font(sans(12.0, 400.0, 16.0)).color(t.colors.foreground))
        .on_press(|s: &mut State| s.git.stash_untracked = !s.git.stash_untracked);
    let cancel = Button::new("Cancel").variant(ButtonVariant::Ghost).size(ButtonSize::Sm).build(t).key("git-stash-cancel").on_press(|s: &mut State| s.close(STASH_DIALOG));
    // Off while a message generates, as the stash save itself is.
    let save = Button::new("Stash").size(ButtonSize::Sm).disabled(s.git.generating).build(t).key("git-stash-save").on_press(|s: &mut State| s.git_stash_save());
    Dialog::new(STASH_DIALOG, "Stash Changes")
        .width(425.0)
        .child(col().w_full().gap(4.0).child(caption(t, "Message (optional)")).child(message))
        .child(untracked)
        .footer(cancel)
        .footer(save)
        .open(true)
        .on_close(|s: &mut State| s.close(STASH_DIALOG))
        .build(t, layer);
}

/// The phone sheet's body (`GitPanel`'s mobile variant): the file list with touch rows, or,
/// with a file selected, that file's diff and a back button.
pub fn phone_panel(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) -> El {
    let height = (window.1 * 0.9 - 72.0).max(320.0);
    // The folder the sheet was opened on: a worktree chat's Open in Git shows its own.
    let Some(cwd) = s.git_sheet_cwd() else {
        return parts::empty_changes(t, Some("not a git repository"));
    };
    // Only a file selected in this folder: another working copy's selection is not the sheet's.
    if let Some(file) = s.git.cache.selected_file.clone().filter(|_| s.git.selected_cwd.as_deref() == Some(cwd.as_str())) {
        let c = &t.colors;
        let back = row()
            .key("git-sheet-back")
            .role("button")
            .label("Back to changes")
            .min_h(44.0)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(icon(glyph("ChevronLeft"), 16.0).color(c.muted_foreground))
            .child(text(file.clone()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).single_line().truncate().min_w(0.0))
            .on_press(|s: &mut State| {
                s.git_step(model::git::Event::SetSelectedFile(None));
            });
        let body = crate::git_diff::diff_body(s, t, GIT_SHEET, &cwd, &file, s.git.selected_staged);
        return col().key("git-sheet-diff").w_full().h(height).child(back).child(body);
    }
    let mut actions = surface_actions(s, t, layer, &cwd, false);
    let branch = actions.remove(0);
    let header = row()
        .key("git-sheet-header")
        .w_full()
        .min_h(56.0)
        .pl(4.0)
        .gap(4.0)
        .items_center()
        .child(branch)
        .child(row().grow(1.0))
        .children(actions);
    let body = col()
        .w_full()
        .child(col().w_full().px(8.0).pb(8.0).child(
            parts::filter_field(t, &s.git.filter, true).key("git-filter").on_edit(|s: &mut State| &mut s.git.filter),
        ))
        .child(change_list(s, t, &cwd, true, None));
    col()
        .key("git-sheet-body")
        .w_full()
        .h(height)
        .child(header)
        .child(ui::base::scroll_area::scroll_area(t, "git-sheet-scroll", body).grow(1.0).min_h(0.0))
        .child(phone_commit_box(s, t, &cwd, layer))
}

/// The Git pane tab's body (`GitPanel` on desktop): the changes column (branch and stash,
/// the filter, the lists, the commit composer) beside the selected file's diff.
pub fn tab_body(s: &State, t: &'static Tokens, tab: &Tab, layer: &mut Vec<El>) -> Option<El> {
    let Tab::Git { id, cwd } = tab else {
        return None;
    };
    let c = &t.colors;
    let wrap = |body: El| col().key(format!("tab-body-{id}")).w_full().grow(1.0).min_h(0.0).fill(c.background).child(body);
    // `GitPanel cwd={tab.cwd}`: the tab's own working copy, which a worktree tab sets apart
    // from the project's root.
    if cwd.is_empty() {
        return Some(wrap(parts::empty_changes(t, Some("not a git repository"))));
    }
    let header = row()
        .key("git-tab-header")
        .w_full()
        .h(40.0)
        .pl(8.0)
        .pr(6.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .children(surface_actions(s, t, layer, cwd, true).into_iter().enumerate().flat_map(|(i, action)| {
            // The branch button first, the stash control at the far end.
            if i == 1 { vec![row().grow(1.0), action] } else { vec![action] }
        }));
    let filter = col().w_full().px(8.0).pb(8.0).child(
        parts::filter_field(t, &s.git.filter, false).key("git-tab-filter").on_edit(|s: &mut State| &mut s.git.filter),
    );
    let list = ui::base::scroll_area::scroll_area(t, "git-tab-scroll", change_list(s, t, cwd, false, Some(id))).grow(1.0).min_h(0.0);
    let side = col()
        .key("git-tab-changes")
        .w(320.0)
        .h_full()
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], c.border)
        .child(header)
        .child(filter)
        .child(list)
        .child(commit_box(s, t, cwd, false, true));
    let selected = s.git.cache.selected_file.clone().filter(|_| s.git.selected_cwd.as_deref() == Some(cwd.as_str()));
    let detail = match selected {
        Some(file) => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(crate::git_diff::header(t, id, &file, s.git.selected_staged))
            .child(crate::git_diff::diff_body(s, t, id, cwd, &file, s.git.selected_staged)),
        None => select_a_file(t),
    };
    let pane = col().key("git-tab-diff").grow(1.0).min_w(0.0).h_full().fill(c.card.alpha(0.3)).child(detail);
    Some(wrap(row().w_full().grow(1.0).min_h(0.0).child(side).child(pane)))
}

/// The diff side with no file picked.
fn select_a_file(t: &Tokens) -> El {
    let c = &t.colors;
    col()
        .w_full()
        .grow(1.0)
        .center()
        .padding(32.0)
        .child(
            col()
                .size(48.0, 48.0)
                .mb(16.0)
                .radius(24.0)
                .center()
                .fill(c.secondary)
                .child(icon(glyph("GitBranch"), 24.0).color(c.muted_foreground.alpha(0.5))),
        )
        .child(text("Select a file to see changes").font(sans(14.0, 500.0, 20.0)).color(c.foreground).mb(4.0))
        .child(
            text("Click on any modified file in the sidebar to view the diff and manage your changes.")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
                .max_w(240.0)
                .align(rune::Align::Center),
        )
}
