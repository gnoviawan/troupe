//! The working copy under a composer's card: a running chat's read-only label, the
//! launcher's context strip in the desktop foot row (`LauncherContextStrip`: the Workspace
//! pick of Current checkout, Existing worktree or New worktree, then the branch, the worktree
//! or the base branch), and the phone launcher's strip under the card.

use std::rc::Rc;

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Menu, MenuItem, Placement};
use crate::type_::{TEXT_TOUCH, TEXT_XS, TEXT_XS_MEDIUM};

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
    Computer,
    Repo,
    Workspace,
    Worktree,
    Base,
}

/// A press in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceAct {
    /// Open a select, or close the open one.
    Open(Option<StripMenu>),
    /// A target computer pick (`None` = this computer).
    Computer(Option<String>),
    /// A target GitHub repository pick (`None` = current open folder).
    Repo(Option<String>),
    Mode(Mode),
    /// An Existing worktree pick, by worktree id.
    Worktree(String),
    /// A base branch pick.
    Base(String),
}

pub type OnWorkspace<S> = Rc<dyn Fn(&mut S, WorkspaceAct)>;

/// One linked computer in Troupe Connect (`ConnectTargetPickers.tsx`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerChoice {
    pub id: String,
    pub label: String,
    pub status: String,
    pub online: bool,
}

/// One accessible GitHub repository in Troupe Connect (`ConnectTargetPickers.tsx`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoChoice {
    pub full_name: String,
    pub cloned: bool,
}

/// One listed worktree of the Existing picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeChoice {
    pub id: String,
    pub label: String,
    /// Outside the project folder: listed but not pickable.
    pub disabled: bool,
}

/// The interactive strip of a project's launcher.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workspace {
    pub is_git_repo: bool,
    pub computers: Vec<ComputerChoice>,
    pub computer: Option<String>,
    pub current_computer_label: String,
    pub repos: Vec<RepoChoice>,
    pub repo: Option<String>,
    pub current_project_label: Option<String>,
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
    /// A Crew member's home folder, which has no checkout. `connectors` is off in the Crew
    /// workspace, whose chats read as conversations.
    Member { name: String, connectors: bool },
    /// A running chat's, read-only (`ComposerWorktreeLabel`): "Current checkout · branch", or
    /// the worktree folder's name in its place for a chat in a worktree.
    Chat { worktree: Option<String>, branch: Option<String> },
    /// The launcher's context strip: Troupe Connect target pickers plus the Workspace pick and
    /// what it needs; `workspace` is None for a folder that is not a git repo when Connect has
    /// no pickers to show.
    Launcher { branch: Option<String>, workspace: Option<Workspace> },
    /// A quick chat's launcher: it runs in a folder the host owns, so it has no strip.
    Quick,
}

/// `ROW_TRIGGER_CLASS`: a 24 px ghost select trigger (12 px icon, medium label, chevron).
fn trigger(t: &Tokens, key: String, lead: &'static rune::Icon, label: Vec<(String, bool)>, aria: &str, phone: bool) -> El {
    let c = &t.colors;
    // `ROW_TRIGGER_CLASS` on the desktop (12/16, medium); `PHONE_CONTEXT_ROW_CLASS` on the
    // phone: 40 px with `text-sm` (15/24 under React's phone text floor) and regular weight.
    let (h, font, glyph) = if phone { (40.0, TEXT_TOUCH, 16.0) } else { (24.0, TEXT_XS_MEDIUM, 12.0) };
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
                .font(font)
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
    let (h, font, glyph) = if phone { (40.0, TEXT_TOUCH, 16.0) } else { (24.0, TEXT_XS, 12.0) };
    row()
        .key(key)
        .h(h)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .child(icon(lead, glyph).color(c.muted_foreground))
        .child(text(label.to_owned()).font(font).color(c.muted_foreground).single_line().truncate().min_w(0.0))
}

fn named(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The strip's items: optional Troupe Connect Computer + GitHub Repository pickers, then
/// (for a git project) the Workspace select and branch/worktree/base-branch select.
fn strip<S: 'static>(t: &Tokens, key: &str, branch: Option<&str>, w: &Workspace, on: &OnWorkspace<S>, layer: &mut Vec<El>, phone: bool) -> Vec<El> {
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
    let placement = if phone { Placement::TopStart } else { Placement::BottomStart };
    let mut out = Vec::new();

    if !w.computers.is_empty() || w.computer.is_some() {
        let selected_label = match &w.computer {
            Some(id) => w
                .computers
                .iter()
                .find(|c| &c.id == id)
                .map_or_else(|| id.clone(), |c| c.label.clone()),
            None if w.current_computer_label.is_empty() => "This computer".to_owned(),
            None => w.current_computer_label.clone(),
        };
        let comp_trigger = trigger(
            t,
            format!("{key}-computer"),
            named("Monitor"),
            vec![(selected_label, false)],
            "Target computer",
            phone,
        )
        .on_press(toggle(StripMenu::Computer));

        let mut comp_menu = Menu::new(format!("{key}-computer-menu"))
            .name("Target computer")
            .width(260.0)
            .placement(placement);
        let current_name = if w.current_computer_label.is_empty() {
            "This computer".to_owned()
        } else {
            w.current_computer_label.clone()
        };
        comp_menu = comp_menu.item(
            MenuItem::new(format!("{current_name} · Current"))
                .checked(w.computer.is_none())
                .on_select(pick(WorkspaceAct::Computer(None))),
        );
        for choice in &w.computers {
            let mut item = MenuItem::new(format!("{} · {}", choice.label, choice.status))
                .checked(w.computer.as_ref() == Some(&choice.id))
                .disabled(!choice.online);
            if choice.online {
                item = item.on_select(pick(WorkspaceAct::Computer(Some(choice.id.clone()))));
            }
            comp_menu = comp_menu.item(item);
        }
        out.push(
            comp_menu
                .open(w.open == Some(StripMenu::Computer))
                .on_close(close.clone())
                .build(t, layer, comp_trigger),
        );
    }

    if !w.repos.is_empty() || w.repo.is_some() {
        let repo_label = match &w.repo {
            Some(slug) => {
                let cloned = w.repos.iter().find(|r| &r.full_name == slug).is_some_and(|r| r.cloned);
                if cloned {
                    vec![(slug.clone(), false)]
                } else {
                    vec![
                        (slug.clone(), false),
                        (" · Download & start".to_owned(), true),
                    ]
                }
            }
            None => vec![(
                w.current_project_label
                    .clone()
                    .unwrap_or_else(|| "Select GitHub repo".to_owned()),
                false,
            )],
        };
        let repo_trigger = trigger(
            t,
            format!("{key}-repo"),
            named("FolderGit2"),
            repo_label,
            "GitHub repository",
            phone,
        )
        .on_press(toggle(StripMenu::Repo));

        let mut repo_menu = Menu::new(format!("{key}-repo-menu"))
            .name("GitHub repository")
            .width(280.0)
            .max_height(384.0)
            .placement(placement);
        if let Some(current) = &w.current_project_label {
            repo_menu = repo_menu.item(
                MenuItem::new(format!("Current folder ({current})"))
                    .checked(w.repo.is_none())
                    .on_select(pick(WorkspaceAct::Repo(None))),
            );
        }
        for repo in &w.repos {
            let suffix = if repo.cloned { "Ready" } else { "Download on start" };
            repo_menu = repo_menu.item(
                MenuItem::new(format!("{} · {suffix}", repo.full_name))
                    .checked(w.repo.as_ref() == Some(&repo.full_name))
                    .on_select(pick(WorkspaceAct::Repo(Some(repo.full_name.clone())))),
            );
        }
        out.push(
            repo_menu
                .open(w.open == Some(StripMenu::Repo))
                .on_close(close.clone())
                .build(t, layer, repo_trigger),
        );
    }

    if !w.is_git_repo {
        return out;
    }

    let (lead, label) = match w.mode {
        Mode::Current => (&i::FOLDER, "Current checkout"),
        Mode::Existing => (named("FolderGit2"), "Existing worktree"),
        Mode::New => (named("FolderPlus"), "New worktree"),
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
    out.push(mode_menu);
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
                        .font(TEXT_XS)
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
        Foot::Member { name, .. } => row().key("crew-member-folder").h(28.0).px(6.0).gap(8.0).items_center()
            .child(icon(&i::FOLDER,14.0).color(c.muted_foreground))
            .child(text(format!("{name}'s folder")).font(TEXT_XS).color(c.muted_foreground)),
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
                .child(text(label).font(TEXT_XS).color(c.muted_foreground).truncate())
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
