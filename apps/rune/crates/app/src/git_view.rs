//! The Changes side panel (`components/shell/ChangesPanel.tsx`): the header with the branch
//! button and the stash menu, the commit box, the filter, the staged and unstaged lists; and
//! the git dialogs (`GitPanelDialogs.tsx`): discard, amend, create branch, the branch switch
//! with uncommitted changes, and stash.

use ui::overlay::FieldMenu as _;
use model::workspace::Tab;
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use ui::git::{self as parts, glyph};
use ui::overlay::{ConfirmDialog, ConfirmVariant, Dialog, Menu, MenuItem};
use ui::type_::{TEXT_BASE, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::git::*;
use crate::git_gate::{gated, menu_gated};

/// The panel's body under the shared header, for the active project's working copy.
pub fn changes_panel(s: &State, t: &'static Tokens, touch: bool) -> El {
    let Some(cwd) = s.git_cwd() else {
        return parts::empty_changes(t, Some("not a git repository"));
    };
    let body = col()
        .w_full()
        .child(commit_box(s, t, &cwd, touch, None))
        .child(col().w_full().px(8.0).pt(8.0).pb(2.0).child(
            parts::filter_field(t, &s.session.git.filter, touch, |f| {
                f.key("git-filter").on_edit_menu(|s: &mut State| &mut s.session.git.filter)
            }),
        ))
        .child(crate::git_change_list::change_list(s, t, &cwd, touch, None));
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

/// The commit button's label.
fn commit_label(s: &State, cwd: &str, branch: Option<&str>) -> String {
    if s.session.git.committing {
        "Committing…".to_owned()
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
    let g = &s.session.git;
    let context = g.cache.commit_context(cwd);
    let on_branch = context.is_some_and(|c| c.branch.is_some());
    let upstream = context.is_some_and(|c| c.has_upstream);
    let ahead = context.map_or(0, |c| c.ahead);
    let label = if g.pushing {
        "Pushing…".to_owned()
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
    let g = &s.session.git;
    let placeholder = if s.git_amend(cwd) { "Update commit message" } else { "Summary (required)" };
    let busy = g.committing || g.generating;
    let field = ui::base::panel_styles::panel_field_state(t, s.git_summary(cwd), placeholder, touch, busy).key(format!("{kp}summary")).label("Commit summary".to_owned());
    if busy {
        field
    } else {
        let (edit, submit) = (cwd.to_owned(), cwd.to_owned());
        field
            .on_edit_menu(move |s: &mut State| s.git_draft_mut(&edit).0)
            .on_submit(move |s: &mut State, _tx: &mut Tx| s.git_commit_in(&submit, false))
    }
}

fn description_field(s: &State, t: &'static Tokens, touch: bool, kp: &str, cwd: &str) -> El {
    let c = &t.colors;
    let font = if touch { TEXT_BASE } else { TEXT_XS };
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
    if s.session.git.committing || s.session.git.generating {
        field.disabled(true)
    } else {
        let cwd = cwd.to_owned();
        field.on_edit_menu(move |s: &mut State| s.git_draft_mut(&cwd).1)
    }
}

/// "Amend last commit": off with no commit yet, or while a commit or a generation runs.
fn amend_toggle(s: &State, t: &'static Tokens, has_head: bool, touch: bool, kp: &str, cwd: &str) -> El {
    let c = &t.colors;
    let g = &s.session.git;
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
        .child(text("Amend last commit").font(if touch { TEXT_TOUCH } else { TEXT_XS }).color(ink).single_line());
    let amend = if touch { amend.min_h(44.0) } else { amend };
    if usable {
        let cwd = cwd.to_owned();
        amend.on_press(move |s: &mut State| s.git_toggle_amend_in(&cwd))
    } else {
        amend
    }
}

/// `CommitComposer`'s panel look.
/// `footer` is the Git tab's look: an edge above it instead of the hairline below.
/// `tab` is the Git tab's id, which keys its text fields apart from another Git tab's.
fn commit_box(s: &State, t: &'static Tokens, cwd: &str, touch: bool, tab: Option<&str>) -> El {
    let c = &t.colors;
    let footer = tab.is_some();
    let kp = if footer { "git-tab-" } else { "git-" };
    let fields = tab.map_or_else(|| kp.to_owned(), |id| format!("git-tab-{id}-"));
    let g = &s.session.git;
    let context = g.cache.commit_context(cwd);
    let has_head = context.is_some_and(|c| c.has_head);
    // Each working copy has its own commit message: a Git tab on a worktree commits,
    // amends and generates there.
    let field_h = if touch { 44.0 } else { 32.0 };
    let summary = summary_field(s, t, touch, &fields, cwd).w_full().h(field_h).py((field_h - 16.0) / 2.0);
    let can_generate = s.git_can_generate_in(cwd);
    let ink = c.secondary_foreground;
    // A ghost `xs` Button; the sparkle turns primary while a message generates.
    let generate = Button::new(if g.generating { "Generating…" } else { "Generate message" })
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .leading(icon(glyph("Sparkles"), 12.0).color(if g.generating { c.primary } else { ink }))
        .ink(ink)
        .disabled(!can_generate)
        .build(t)
        .key(format!("{kp}generate"))
        .label("Generate message")
        .help(generate_help(s, cwd));
    let generate = if can_generate {
        let cwd = cwd.to_owned();
        generate.on_press(move |s: &mut State| s.git_generate_message_in(&cwd))
    } else {
        generate
    };
    let commit = Button::new(commit_label(s, cwd, context.and_then(|c| c.branch.as_deref())))
        .size(ButtonSize::Xs)
        .icon(glyph("GitCommit"))
        .disabled(!s.git_can_commit_in(cwd) || !s.writes_admitted())
        .build(t)
        .key(format!("{kp}commit"))
        .help(commit_help(s, cwd))
        .grow(1.0)
        .min_w(0.0)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_commit_in(&cwd, false)
        });
    let commit = gated(s, t, commit).grow(1.0).min_w(0.0);
    let sync = push_state(s, cwd);
    let mut push = Button::new(sync.label)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(glyph("ArrowUp"))
        .disabled(!sync.can || !s.writes_admitted())
        .build(t)
        .key(format!("{kp}push"))
        .help(sync.help)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_push(cwd.clone())
        });
    if sync.behind > 0 {
        push = push.child(text(format!("\u{2193}{}", sync.behind)).font(TEXT_XS).color(c.warning));
    }
    let push = gated(s, t, push);
    let boxed = col().key(format!("{kp}commit-box")).w_full().gap(8.0).padding(12.0);
    let boxed = if footer {
        boxed.fill(c.background.alpha(0.6)).border_sides([1.0, 0.0, 0.0, 0.0], c.border)
    } else {
        boxed.border_sides([0.0, 0.0, 0.5, 0.0], c.border)
    };
    boxed
        .child(summary)
        .child(description_field(s, t, touch, &fields, cwd))
        .child(row().w_full().justify_between().items_center().gap(8.0).child(amend_toggle(s, t, has_head, false, kp, cwd)).child(generate))
        .child(row().w_full().gap(8.0).child(commit).child(push))
}

/// `CommitComposer`'s mobile look: Generate is a sparkle inside the summary field, Commit
/// the one primary, and Push moves into a "More actions" menu until an upstream exists.
fn phone_commit_box(s: &State, t: &'static Tokens, cwd: &str, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let g = &s.session.git;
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
        // Beside Push a long branch does not fit; its start still says where this commits.
        .cut()
        .icon(glyph("GitCommit"))
        .disabled(!s.git_can_commit_in(cwd) || !s.writes_admitted())
        .build(t)
        .key("git-commit")
        .help(commit_help(s, cwd))
        .grow(1.0)
        .min_w(0.0)
        .on_press({
            let cwd = cwd.to_owned();
            move |s: &mut State| s.git_commit_in(&cwd, false)
        });
    let commit = gated(s, t, commit).grow(1.0).min_w(0.0);
    let sync = push_state(s, cwd);
    let push = if sync.upstream {
        let mut push = Button::new(sync.label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Touch)
            .icon(glyph("ArrowUp"))
            .disabled(!sync.can || !s.writes_admitted())
            .build(t)
            .key("git-push")
            .help(sync.help)
            .on_press({
                let cwd = cwd.to_owned();
                move |s: &mut State| s.git_push(cwd.clone())
            });
        if sync.behind > 0 {
            push = push.child(text(format!("\u{2193}{}", sync.behind)).font(TEXT_XS).color(c.warning));
        }
        gated(s, t, push)
    } else {
        let trigger = Button::icon_only(glyph("MoreHorizontal"), "More actions", ButtonSize::Touch)
            .variant(ButtonVariant::Outline)
            .build(t)
            .key("git-push-more")
            .help("Publish branch and more actions")
            .on_press(|s: &mut State| s.overlays.open(PUSH_MENU));
        let cwd = cwd.to_owned();
        let mut item = menu_gated(
            s,
            MenuItem::new(sync.label).icon(glyph("ArrowUp")).disabled(!sync.can).on_select(move |s: &mut State| {
                s.close(PUSH_MENU);
                s.git_push(cwd.clone());
            }),
        );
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
    let context = s.session.git.cache.commit_context(cwd);
    let current = context.and_then(|c| c.branch.clone());
    let ahead = context.map_or(0, |c| c.ahead);
    // React's `<Button variant="secondary" size="xs" className="max-w-[160px]">`: the branch
    // name truncates before the ahead count and chevron.
    let mut tail = row().gap(6.0).items_center();
    if ahead > 0 {
        tail = tail.child(text(format!("\u{2191}{ahead}")).font(TEXT_XS).color(c.muted_foreground));
    }
    tail = tail.child(icon(glyph("ChevronDown"), 11.0).color(c.muted_foreground));
    let id = if in_tab { TAB_BRANCH_MENU } else { BRANCH_MENU };
    // While a message generates, the branch actions are off (`disabled={isGenerating}`).
    let generating = s.session.git.generating;
    let trigger = Button::new(current.clone().unwrap_or_else(|| "Detached HEAD".to_owned()))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .leading(icon(glyph("GitBranch"), 13.0).color(c.muted_foreground))
        .trailing(tail)
        .build(t)
        .key(if in_tab { "git-tab-branch-button" } else { "git-branch-button" })
        .label("Switch branch")
        .max_w(160.0)
        .min_w(0.0)
        .on_press(move |s: &mut State| s.overlays.open(id));
    let create_cwd = cwd.to_owned();
    let mut menu = Menu::new(id)
        .width(224.0)
        .open(s.overlays.is_open(id))
        .on_close(move |s: &mut State| s.close(id))
        .item(menu_gated(
            s,
            MenuItem::new("Create new branch…").icon(glyph("Plus")).disabled(generating).on_select(move |s: &mut State| {
                s.close(id);
                s.git_open_dialog(create_cwd.clone(), CREATE_BRANCH);
            }),
        ))
        .separator();
    let branches = s.session.git.cache.branches(cwd);
    if branches.is_empty() {
        menu = menu.item(MenuItem::new("No branches found").disabled(true));
    }
    for branch in branches {
        let name = branch.clone();
        let here = current.as_deref() == Some(branch.as_str());
        let cwd = cwd.to_owned();
        menu = menu.item(menu_gated(
            s,
            MenuItem::new(branch.clone()).picked(here).disabled(generating).on_select(move |s: &mut State| {
                if here {
                    s.close(id);
                } else {
                    s.git_switch_branch(cwd.clone(), name.clone());
                }
            }),
        ));
    }
    menu.build(t, layer, trigger)
}

/// `StashMenu`: stash the changes, then each stash with apply, pop and drop.
fn stash_menu(s: &State, t: &'static Tokens, cwd: &str, layer: &mut Vec<El>, in_tab: bool) -> El {
    let stashes = s.session.git.cache.stashes(cwd);
    let label = if stashes.is_empty() { "Stash changes".to_owned() } else { format!("Stashes ({})", stashes.len()) };
    let trigger = ui::base::panel_styles::panel_icon_button(t, glyph("Archive"), label)
        .key(if in_tab { "git-tab-stash-button" } else { "git-stash-button" });
    let id = if in_tab { TAB_STASH_MENU } else { STASH_MENU };
    let trigger = trigger.on_press(move |s: &mut State| s.overlays.open(id));
    let can_stash = !s.session.git.cache.statuses(cwd).is_empty() && !s.git_busy_in(cwd);
    // `StashMenu`'s `writesOff`: a read-only server or a running git action; `git_stash` also
    // refuses while a commit message generates.
    let writes_off = !s.writes_admitted() || s.session.git.mutating || s.session.git.generating || s.git_write_blocked(cwd);
    let save_cwd = cwd.to_owned();
    let mut menu = Menu::new(id)
        .width(256.0)
        .open(s.overlays.is_open(id))
        .on_close(move |s: &mut State| s.close(id))
        .item(menu_gated(
            s,
            MenuItem::new("Stash changes").icon(glyph("Archive")).disabled(!can_stash).on_select(move |s: &mut State| {
                s.close(id);
                s.git_open_dialog(save_cwd.clone(), STASH_DIALOG);
            }),
        ));
    if !stashes.is_empty() {
        menu = menu.separator().label("Stashes");
    }
    for stash in stashes {
        let index = stash.index;
        let op = |label: &str, glyph_name: &str, op: StashOp| {
            let cwd = cwd.to_owned();
            menu_gated(s, MenuItem::new(label).icon(glyph(glyph_name)).disabled(writes_off).on_select(move |s: &mut State| s.git_stash(cwd.clone(), op, index)))
        };
        let drop = {
            let (cwd, stash) = (cwd.to_owned(), stash.clone());
            menu_gated(s, MenuItem::new("Drop…").icon(glyph("Trash2")).disabled(writes_off).on_select(move |s: &mut State| s.git_ask_drop_stash(cwd.clone(), stash.clone())))
        };
        let sub = format!("{id}-{index}");
        let ops = Menu::new(sub.clone())
            .width(176.0)
            .open(s.overlays.is_open(&sub))
            .on_close({
                let sub = sub.clone();
                move |s: &mut State| s.close(&sub)
            })
            .item(op("Apply", "ClipboardPaste", StashOp::Apply))
            .item(op("Pop", "ArchiveRestore", StashOp::Pop))
            .separator()
            .item(drop.destructive());
        let row = MenuItem::new(format!("stash@{{{index}}}  {}", stash.message)).submenu(ops).on_select(move |s: &mut State| {
            // One stash's actions at a time, as one `DropdownMenuSub` opens at a time.
            if let Some(open) = s.overlays.above(id).first().cloned() {
                s.close(&open);
            }
            s.overlays.open(sub.clone());
        });
        menu = menu.item(row);
    }
    menu.build(t, layer, trigger)
}

/// The dialogs, mounted in the overlay layer.
pub fn dialogs(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let g = &s.session.git;
    if s.overlays.is_open(DISCARD_CONFIRM) {
        let count = g.discard.len();
        let title = if count == 1 {
            format!("Discard changes to \"{}\"?", g.discard[0])
        } else {
            format!("Discard changes to {count} files?")
        };
        ConfirmDialog::new(DISCARD_CONFIRM, title, "This cannot be undone.")
            .variant(ConfirmVariant::Danger)
            .confirm_label("Discard")
            .loading(g.mutating)
            .loading_label("Discarding…")
            .open(true)
            .on_cancel(|s: &mut State| {
                s.session.git.discard.clear();
                s.close(DISCARD_CONFIRM);
            })
            .on_confirm(|s: &mut State| s.git_confirm_discard())
            .build(t, layer);
    }
    if let Some((_, stash)) = g.drop_stash.as_ref().filter(|_| s.overlays.is_open(DROP_STASH_CONFIRM)) {
        ConfirmDialog::new(DROP_STASH_CONFIRM, format!("Drop \"{}\"?", stash.message), "Its changes are deleted. This cannot be undone.")
            .variant(ConfirmVariant::Danger)
            .confirm_label("Drop stash")
            .open(true)
            .on_cancel(|s: &mut State| s.close(DROP_STASH_CONFIRM))
            .on_confirm(|s: &mut State| s.git_confirm_drop_stash())
            .build(t, layer);
    }
    if s.overlays.is_open(AMEND_CONFIRM) {
        ConfirmDialog::new(
            AMEND_CONFIRM,
            "Amend a pushed commit?",
            "The last commit appears to already be pushed. Amending rewrites published history, and updating the remote then takes a force-push.",
        )
        .variant(ConfirmVariant::Danger)
        .confirm_label("Amend anyway")
        .loading(g.committing)
        .loading_label("Amending…")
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
    text(label.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground)
}

fn create_branch(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let name = ui::base::panel_styles::panel_field(t, &s.session.git.new_branch, "e.g. feature/new-login", false)
        .key("git-new-branch")
        .w_full()
        .h(32.0)
        .autofocus()
        .on_edit_menu(|s: &mut State| &mut s.session.git.new_branch)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.git_create_branch());
    let cancel = Button::new("Cancel").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("git-branch-cancel").on_press(|s: &mut State| s.close(CREATE_BRANCH));
    let create = Button::new("Create and switch")
        .size(ButtonSize::Sm)
        .disabled(s.session.git.new_branch.text.trim().is_empty() || s.session.git.generating)
        .build(t)
        .key("git-branch-create")
        .on_press(|s: &mut State| s.git_create_branch());
    Dialog::new(CREATE_BRANCH, "Create new branch")
        .width(425.0)
        .child(col().w_full().gap(4.0).child(caption(t, "Branch name")).child(name))
        .footer(cancel)
        .footer(create)
        .open(true)
        .keep_typed(ui::overlay::typed([&s.session.git.new_branch]))
        .on_close(|s: &mut State| s.close(CREATE_BRANCH))
        .build(t, layer);
}

fn switch_branch(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let name = s.session.git.pending_branch.clone().unwrap_or_default();
    let note = |line: &str| text(line.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).wrap().w_full();
    let cancel = Button::new("Cancel").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("git-switch-cancel").on_press(|s: &mut State| {
        s.session.git.pending_branch = None;
        s.close(SWITCH_BRANCH);
    });
    let stash = Button::new("Stash and switch")
        .size(ButtonSize::Sm)
        .build(t)
        .key("git-switch-stash")
        .on_press(|s: &mut State| s.git_execute_switch(true));
    let bring = Button::new("Bring changes").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("git-switch-bring").on_press(|s: &mut State| s.git_execute_switch(false));
    Dialog::new(SWITCH_BRANCH, "Uncommitted changes")
        .width(425.0)
        .child(note(&format!(
            "You have uncommitted changes on your current branch. How would you like to handle them before switching to {name}?"
        )))
        .child(note("\u{2022} Bring changes: Keep your changes and carry them over to the new branch."))
        .child(note("\u{2022} Stash and switch: Stash your changes on this branch, switch, and try to re-apply them on the new branch."))
        .footer(cancel)
        .footer(bring)
        .footer(stash)
        .open(true)
        .on_close(|s: &mut State| {
            s.session.git.pending_branch = None;
            s.close(SWITCH_BRANCH);
        })
        .build(t, layer);
}

fn stash_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let message = ui::base::panel_styles::panel_field(t, &s.session.git.stash_message, "WIP on current branch…", false)
        .key("git-stash-message")
        .w_full()
        .h(32.0)
        .autofocus()
        .on_edit_menu(|s: &mut State| &mut s.session.git.stash_message)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.git_stash_save());
    let untracked = row()
        .key("git-stash-untracked")
        .role("checkbox")
        .label("Include untracked files")
        .checked(s.session.git.stash_untracked)
        .gap(8.0)
        .items_center()
        .child(parts::checkbox(t, s.session.git.stash_untracked, false))
        .child(text("Include untracked files").font(TEXT_XS).color(t.colors.foreground))
        .on_press(|s: &mut State| s.session.git.stash_untracked = !s.session.git.stash_untracked);
    let cancel = Button::new("Cancel").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("git-stash-cancel").on_press(|s: &mut State| s.close(STASH_DIALOG));
    // Off while a message generates, as the stash save itself is.
    let save = Button::new("Stash").size(ButtonSize::Sm).disabled(s.session.git.generating).build(t).key("git-stash-save").on_press(|s: &mut State| s.git_stash_save());
    Dialog::new(STASH_DIALOG, "Stash changes")
        .width(425.0)
        .child(col().w_full().gap(4.0).child(caption(t, "Message (optional)")).child(message))
        .child(untracked)
        .footer(cancel)
        .footer(save)
        .open(true)
        .keep_typed(ui::overlay::typed([&s.session.git.stash_message]))
        .on_close(|s: &mut State| s.close(STASH_DIALOG))
        .build(t, layer);
}

/// The phone sheet's body (`GitPanel`'s mobile variant): the file list with touch rows, or,
/// with a file selected, that file's diff and a back button. With `fill`, the panel takes the
/// sheet's height (`fill()`), so the list scrolls inside it and the commit composer stays at
/// the sheet's bottom; a short window keeps the sheet's own scroll and the panel's 90 % height
/// so the commit composer can still be scrolled into view.
pub fn phone_panel(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>, fill: bool) -> El {
    // The folder the sheet was opened on: a worktree chat's Open in Git shows its own.
    let Some(cwd) = s.git_sheet_cwd() else {
        return parts::empty_changes(t, Some("not a git repository"));
    };
    let panel_height = (window.1 * 0.9 - 72.0).max(320.0);
    let outer = |e: El| if fill { e.grow(1.0).min_h(0.0) } else { e.h(panel_height) };
    // Only a file selected in this folder: another working copy's selection is not the sheet's.
    if let Some(file) = s.session.git.cache.selected_file.clone().filter(|_| s.session.git.selected_cwd.as_deref() == Some(cwd.as_str())) {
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
            .child(text(file.clone()).font(TEXT_SM_MEDIUM).color(c.foreground).single_line().truncate().min_w(0.0).grow(1.0))
            .on_press(|s: &mut State| {
                s.git_step(model::git::Event::SetSelectedFile(None));
            });
        // The phone header's Inline | Split track (`GitDiffPane variant="mobile"`).
        let back = row().w_full().pr(8.0).items_center().child(back.grow(1.0).min_w(0.0)).child(crate::git_diff_pane::mode_track(s, t, GIT_SHEET));
        let body = crate::git_diff::diff_body(s, t, GIT_SHEET, &cwd, &file, s.session.git.selected_staged);
        return outer(col().key("git-sheet-diff").w_full().child(back).child(body));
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
            parts::filter_field(t, &s.session.git.filter, true, |f| f.key("git-filter").on_edit_menu(|s: &mut State| &mut s.session.git.filter)),
        ))
        .child(crate::git_change_list::change_list(s, t, &cwd, true, None));
    outer(
        col()
            .key("git-sheet-body")
            .w_full()
            .child(header)
            .child(ui::base::scroll_area::scroll_area(t, "git-sheet-scroll", body).grow(1.0).min_h(0.0))
            .child(phone_commit_box(s, t, &cwd, layer)),
    )
}

/// The Git pane tab's body (`GitPanel` on desktop): the changes column (branch and stash,
/// the filter, the lists, the commit composer) beside the selected file's diff.
pub fn tab_body(s: &State, t: &'static Tokens, tab: &Tab, layer: &mut Vec<El>) -> Option<El> {
    let Tab::Git { id, cwd } = tab else {
        return None;
    };
    let c = &t.colors;
    let wrap = |body: El| col().key(format!("tab-body-{id}")).w_full().grow(1.0).min_h(0.0).fill(ui::glass::pane(c.background)).child(body);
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
        parts::filter_field(t, &s.session.git.filter, false, |f| {
            f.key(format!("git-tab-{id}-filter")).on_edit_menu(|s: &mut State| &mut s.session.git.filter)
        }),
    );
    let list = ui::base::scroll_area::scroll_area(t, "git-tab-scroll", crate::git_change_list::change_list(s, t, cwd, false, Some(id))).grow(1.0).min_h(0.0);
    let side = col()
        .key("git-tab-changes")
        .w(320.0)
        .h_full()
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], c.border)
        .child(header)
        .child(filter)
        .child(list)
        .child(commit_box(s, t, cwd, false, Some(id.as_str())));
    let selected = s.session.git.cache.selected_file.clone().filter(|_| s.session.git.selected_cwd.as_deref() == Some(cwd.as_str()));
    let detail = match selected {
        Some(file) => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(crate::git_diff::header(s, t, id, &file, s.session.git.selected_staged))
            .child(crate::git_diff::diff_body(s, t, id, cwd, &file, s.session.git.selected_staged)),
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
        .child(text("Select a file to see changes").font(TEXT_SM_MEDIUM).color(c.foreground).mb(4.0))
        .child(
            text("Click on any modified file in the sidebar to view the diff and manage your changes.")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap()
                .max_w(240.0)
                .align(rune::Align::Center),
        )
}
