//! The working copy under a composer's card: a running chat's read-only label, the
//! launcher's context strip in the desktop foot row (`LauncherContextStrip`: the Workspace
//! pick of Current checkout, Existing worktree or New worktree, then the branch, the worktree
//! or the base branch), and the phone launcher's strip under the card.

use std::rc::Rc;

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Menu, MenuItem, Placement};
use crate::type_::sans;

/// The Workspace pick (`LaunchIsolationMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Current,
    Existing,
    New,
}

/// Which of the strip's selects is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripMenu {
    Workspace,
    Worktree,
    Base,
}

/// A press in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceAct {
    /// Open a select, or close the open one.
    Open(Option<StripMenu>),
    Mode(Mode),
    /// An Existing worktree pick, by worktree id.
    Worktree(String),
    /// A base branch pick.
    Base(String),
}

pub type OnWorkspace<S> = Rc<dyn Fn(&mut S, WorkspaceAct)>;

/// One listed worktree of the Existing picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeChoice {
    pub id: String,
    pub label: String,
    /// Outside the project folder: listed but not pickable.
    pub disabled: bool,
}

/// The interactive strip of a git project's launcher.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workspace {
    pub mode: Mode,
    pub worktrees: Vec<WorktreeChoice>,
    pub existing: Option<String>,
    /// Why Existing worktree is unavailable ("No worktrees yet", outside the folder).
    pub existing_reason: Option<String>,
    /// Why New worktree is unavailable (a read-only server).
    pub new_reason: Option<String>,
    pub base: Option<String>,
    /// Value and label of each base option.
    pub bases: Vec<(String, String)>,
    /// The HEAD is detached and no base is picked: "Detached HEAD - pick a base".
    pub detached: bool,
    pub open: Option<StripMenu>,
}

/// The working copy a composer shows under its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foot {
    /// A running chat's, read-only (`ComposerWorktreeLabel`): "Current checkout · branch", or
    /// the worktree folder's name in its place for a chat in a worktree.
    Chat { worktree: Option<String>, branch: Option<String> },
    /// The launcher's context strip: the Workspace pick and what it needs, for a git project;
    /// `workspace` is None for a folder that is not a git repo, which has no strip.
    Launcher { branch: Option<String>, workspace: Option<Workspace> },
    /// A quick chat's launcher: it runs in a folder the host owns, so it has no strip.
    Quick,
}

/// `ROW_TRIGGER_CLASS`: a 24 px ghost select trigger (12 px icon, medium label, chevron).
fn trigger(t: &Tokens, key: String, lead: &'static rune::Icon, label: Vec<(String, bool)>, aria: &str, phone: bool) -> El {
    let c = &t.colors;
    let (h, size, glyph) = if phone { (40.0, 14.0, 16.0) } else { (24.0, 12.0, 12.0) };
    let mut words = String::new();
    let mut spans = Vec::new();
    for (part, muted) in label {
        let start = words.len();
        words.push_str(&part);
        if muted {
            spans.push(rune::Span::new(start, words.len()).color(c.muted_foreground).weight(400.0));
        }
    }
    row()
        .key(key)
        .role("button")
        .label(aria.to_owned())
        .focusable(true)
        .h(h)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .child(icon(lead, glyph).color(c.secondary_foreground))
        .child(
            text(words)
                .font(sans(size, if phone { 400.0 } else { 500.0 }, size + 4.0))
                .color(c.secondary_foreground)
                .spans(spans)
                .single_line()
                .truncate()
                .min_w(0.0),
        )
        .child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground))
}

fn read_only(t: &Tokens, key: String, lead: &'static rune::Icon, label: &str, phone: bool) -> El {
    let c = &t.colors;
    let (h, size, glyph) = if phone { (40.0, 14.0, 16.0) } else { (24.0, 12.0, 12.0) };
    row()
        .key(key)
        .h(h)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .child(icon(lead, glyph).color(c.muted_foreground))
        .child(text(label.to_owned()).font(sans(size, 400.0, size + 4.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0))
}

fn named(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The strip's items: the Workspace select, then per mode the branch (Current checkout), the
/// worktree select (Existing) or the base-branch select (New).
fn strip<S: 'static>(t: &Tokens, key: &str, branch: Option<&str>, w: &Workspace, on: &OnWorkspace<S>, layer: &mut Vec<El>, phone: bool) -> Vec<El> {
    let (lead, label) = match w.mode {
        Mode::Current => (&i::FOLDER, "Current checkout"),
        Mode::Existing => (named("FolderGit2"), "Existing worktree"),
        Mode::New => (named("FolderPlus"), "New worktree"),
    };
    let toggle = |menu: StripMenu| {
        let on = on.clone();
        let next = if w.open == Some(menu) { None } else { Some(menu) };
        move |s: &mut S| on(s, WorkspaceAct::Open(next))
    };
    let close = {
        let on = on.clone();
        move |s: &mut S| on(s, WorkspaceAct::Open(None))
    };
    let pick = |act: WorkspaceAct| {
        let on = on.clone();
        move |s: &mut S| on(s, act.clone())
    };
    let mode_trigger = trigger(t, format!("{key}-workspace"), lead, vec![(label.to_owned(), false)], "Workspace", phone)
        .on_press(toggle(StripMenu::Workspace));
    let mut existing = MenuItem::new("Existing worktree").checked(w.mode == Mode::Existing).disabled(w.existing_reason.is_some());
    if w.existing_reason.is_none() {
        existing = existing.on_select(pick(WorkspaceAct::Mode(Mode::Existing)));
    }
    let mut new = MenuItem::new("New worktree").checked(w.mode == Mode::New).disabled(w.new_reason.is_some());
    if w.new_reason.is_none() {
        new = new.on_select(pick(WorkspaceAct::Mode(Mode::New)));
    }
    let placement = if phone { Placement::TopStart } else { Placement::BottomStart };
    let mode_menu = Menu::new(format!("{key}-workspace-menu"))
        .name("Workspace")
        .width(192.0)
        .placement(placement)
        .item(MenuItem::new("Current checkout").checked(w.mode == Mode::Current).on_select(pick(WorkspaceAct::Mode(Mode::Current))))
        .item(existing)
        .item(new)
        .open(w.open == Some(StripMenu::Workspace))
        .on_close(close.clone())
        .build(t, layer, mode_trigger);
    let mut out = vec![mode_menu];
    match w.mode {
        Mode::Current => {
            out.push(read_only(t, format!("{key}-branch"), &i::GIT_BRANCH, branch.unwrap_or("Detached HEAD"), phone));
        }
        Mode::Existing => {
            let label = w
                .existing
                .as_ref()
                .and_then(|id| w.worktrees.iter().find(|c| &c.id == id))
                .map_or_else(|| "Select worktree".to_owned(), |c| c.label.clone());
            let shown = trigger(t, format!("{key}-worktree"), &i::GIT_BRANCH, vec![(label, false)], "Worktree", phone)
                .on_press(toggle(StripMenu::Worktree));
            let mut menu = Menu::new(format!("{key}-worktree-menu")).name("Worktree").width(240.0).placement(placement);
            for choice in &w.worktrees {
                let mut item = MenuItem::new(choice.label.clone()).checked(w.existing.as_ref() == Some(&choice.id)).disabled(choice.disabled);
                if !choice.disabled {
                    item = item.on_select(pick(WorkspaceAct::Worktree(choice.id.clone())));
                }
                menu = menu.item(item);
            }
            out.push(menu.open(w.open == Some(StripMenu::Worktree)).on_close(close.clone()).build(t, layer, shown));
        }
        Mode::New => {
            let label = match &w.base {
                Some(b) => vec![("from ".to_owned(), true), (b.clone(), false)],
                None => vec![("Base branch".to_owned(), true)],
            };
            let shown = trigger(t, format!("{key}-base"), &i::GIT_BRANCH, label, "Base branch", phone).on_press(toggle(StripMenu::Base));
            let mut menu = Menu::new(format!("{key}-base-menu")).name("Base branch").width(240.0).placement(placement);
            for (value, label) in &w.bases {
                menu = menu.item(MenuItem::new(label.clone()).checked(w.base.as_ref() == Some(value)).on_select(pick(WorkspaceAct::Base(value.clone()))));
            }
            out.push(menu.open(w.open == Some(StripMenu::Base)).on_close(close).build(t, layer, shown));
            if w.base.is_none() && w.detached {
                out.push(
                    text("Detached HEAD - pick a base")
                        .key(format!("{key}-detached"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.destructive)
                        .px(8.0)
                        .single_line()
                        .truncate(),
                );
            }
        }
    }
    out
}

/// The desktop foot row's working copy: a chat's read-only label, or the launcher's strip.
pub(super) fn worktree<S: 'static>(t: &Tokens, key: &str, foot: &Foot, on: &OnWorkspace<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    match foot {
        Foot::Chat { worktree, branch } => {
            let name = worktree.as_deref().unwrap_or("Current checkout");
            let label = match branch {
                Some(b) => format!("{name} · {b}"),
                None => name.to_owned(),
            };
            let lead = if worktree.is_some() { named("FolderGit2") } else { &i::FOLDER };
            row()
                .key("worktree")
                .h(28.0)
                .px(6.0)
                .gap(8.0)
                .items_center()
                .min_w(0.0)
                .child(icon(lead, 14.0).color(c.muted_foreground))
                .child(text(label).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).truncate())
        }
        Foot::Quick | Foot::Launcher { workspace: None, .. } => row().key("worktree").h(28.0),
        Foot::Launcher { branch, workspace: Some(w) } => row()
            .key("worktree")
            .h(28.0)
            .gap(2.0)
            .items_center()
            .min_w(0.0)
            .children(strip(t, key, branch.as_deref(), w, on, layer, false)),
    }
}

/// The phone launcher's strip (`PHONE_CONTEXT_ROW_CLASS`): the Workspace pick at the start and
/// its branch, worktree or base at the end, 40 points tall with 14-point text and 16-point
/// icons. None for a folder that is not a git repo.
pub(super) fn phone_strip<S: 'static>(t: &Tokens, key: &str, branch: Option<&str>, workspace: Option<&Workspace>, on: &OnWorkspace<S>, layer: &mut Vec<El>) -> Option<El> {
    let w = workspace?;
    let items = strip(t, &format!("{key}-strip"), branch, w, on, layer, true);
    Some(
        row()
            .key(format!("{key}-strip"))
            .w_full()
            .h(40.0)
            .px(6.0)
            .items_center()
            .justify_between()
            .children(items),
    )
}
