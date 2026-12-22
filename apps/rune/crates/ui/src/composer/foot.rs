//! The working copy under a composer's card: a running chat's read-only label, the
//! launcher's context strip in the desktop foot row (`LauncherContextStrip`: the Workspace
//! pick of Current checkout, Existing worktree or New worktree, then the branch, the worktree
//! or the base branch), and the phone launcher's, split between the ends of its row.

use std::rc::Rc;

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use model::worktrees::OUTSIDE_PROJECT_ROOT_REASON;

use super::controls::{chevron, chip};
use crate::base::button::GHOST_PRESS;
use crate::overlay::{Menu, MenuItem, PANELS, Placement};
use crate::pointer::TOUCH_TARGET;
use crate::type_::{TEXT_TOUCH, TEXT_XS};

/// How wide a chip grows before its value is cut, as the model chip.
const TRIGGER_MAX_W: f32 = 240.0;
/// The new worktree has no branch to start from until one is picked.
const DETACHED: &str = "Detached HEAD - pick a base";
/// Room for the notice's "Detached HEAD…".
const DETACHED_MIN_W: f32 = 116.0;
/// How tall a menu grows before it scrolls.
const MENU_MAX_H: f32 = 384.0;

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

/// A trigger's words, with a muted tail ("· Download & start").
struct Words {
    label: String,
    tail: &'static str,
}

impl From<&str> for Words {
    fn from(label: &str) -> Self {
        Words { label: label.to_owned(), tail: "" }
    }
}

/// A picker's chip: icon, value, chevron. `aria` names what it picks; its value is read after it.
/// On the phone, where the row has little width, the icon goes and a finger gets 44 points.
fn trigger(t: &Tokens, key: String, lead: &'static rune::Icon, words: Words, aria: &str, open: bool, phone: bool) -> El {
    let c = &t.colors;
    let ink = if open { c.foreground } else { c.muted_foreground };
    let start = words.label.len();
    let value = words.label + words.tail;
    let tail = (value.len() > start).then(|| rune::Span::new(start, value.len()).color(c.muted_foreground));
    let label = text(value.clone())
        .font(if phone { TEXT_TOUCH } else { TEXT_XS })
        .color(ink)
        .spans(tail.into_iter().collect::<Vec<_>>())
        .single_line()
        .truncate()
        .min_w(0.0);
    let trigger = if phone {
        row()
            .key(key)
            .role("button")
            .label(aria.to_owned())
            .focusable(true)
            .items_center()
            .radius(8.0)
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(GHOST_PRESS))
            .h(TOUCH_TARGET)
            .my(-4.0)
            .px(4.0)
            .gap(4.0)
            .child(label)
    } else {
        chip(t, key, aria.to_owned(), open).max_w(TRIGGER_MAX_W).child(icon(lead, 14.0).color(ink).a11y_hidden()).child(label)
    };
    trigger.min_w(0.0).shrink().append_control_description(value).press_on_return().child(chevron(ink))
}

fn read_only(t: &Tokens, key: String, lead: &'static rune::Icon, label: &str, phone: bool) -> El {
    let c = &t.colors;
    let (gap, font) = if phone { (4.0, TEXT_TOUCH) } else { (6.0, TEXT_XS) };
    row()
        .key(key)
        .h(28.0)
        .px(if phone { 4.0 } else { 6.0 })
        .gap(gap)
        .items_center()
        .min_w(0.0)
        .child(icon(lead, 14.0).color(c.muted_foreground))
        .child(text(label.to_owned()).font(font).color(c.muted_foreground).single_line().truncate().min_w(0.0))
}

fn named(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The strip's items: optional Troupe Connect Computer + GitHub Repository pickers, then
/// (for a git project) the Workspace select; and what it leads to, the branch, worktree or base.
fn strip<S: 'static>(t: &Tokens, key: &str, branch: Option<&str>, w: &Workspace, on: &OnWorkspace<S>, layer: &mut Vec<El>, phone: bool) -> (Vec<El>, Vec<El>) {
    let pick = |act: WorkspaceAct| {
        let on = on.clone();
        move |s: &mut S| on(s, act.clone())
    };
    let mut picker = |kind: StripMenu, name: &str, aria: &str, width: f32, lead: &'static rune::Icon, words: Words, items: Vec<MenuItem>| {
        let open = w.open == Some(kind);
        let trigger = trigger(t, format!("{key}-{name}"), lead, words, aria, open, phone).on_press(pick(WorkspaceAct::Open((!open).then_some(kind))));
        items
            .into_iter()
            .fold(Menu::new(format!("{key}-{name}-menu")).picker().name(aria), Menu::item)
            .width(width)
            .max_height(MENU_MAX_H)
            .placement(if phone { Placement::TopStart } else { Placement::BottomStart })
            .open(open)
            .on_close(pick(WorkspaceAct::Open(None)))
            .build(t, layer, trigger)
            .min_w(0.0)
            .shrink()
    };
    // A row that is off keeps its place and says why; it takes no press.
    let choice = |label: String, picked: bool, off: bool, act: WorkspaceAct| {
        let item = MenuItem::new(label).picked(picked).disabled(off);
        if off { item } else { item.on_select(pick(act)) }
    };
    let mut out = Vec::new();

    if !w.computers.is_empty() || w.computer.is_some() {
        let current = if w.current_computer_label.is_empty() { "This computer" } else { &w.current_computer_label };
        let shown = match &w.computer {
            Some(id) => w.computers.iter().find(|c| &c.id == id).map_or(id.as_str(), |c| &c.label),
            None => current,
        };
        let monitor = named("Monitor");
        let mut items = vec![choice(current.to_owned(), w.computer.is_none(), false, WorkspaceAct::Computer(None)).icon(monitor).badge("Current")];
        items.extend(w.computers.iter().map(|c| {
            choice(c.label.clone(), w.computer.as_ref() == Some(&c.id), !c.online, WorkspaceAct::Computer(Some(c.id.clone()))).icon(monitor).badge(c.status.clone())
        }));
        out.push(picker(StripMenu::Computer, "computer", "Target computer", 280.0, monitor, shown.into(), items));
    }

    if !w.repos.is_empty() || w.repo.is_some() {
        let words = match &w.repo {
            Some(slug) => {
                let cloned = w.repos.iter().any(|r| &r.full_name == slug && r.cloned);
                Words { label: slug.clone(), tail: if cloned { "" } else { " · Download & start" } }
            }
            None => w.current_project_label.as_deref().unwrap_or("Select GitHub repo").into(),
        };
        let current = w.current_project_label.iter().map(|name| choice(format!("Current folder ({name})"), w.repo.is_none(), false, WorkspaceAct::Repo(None)));
        let repos = w.repos.iter().map(|r| {
            let suffix = if r.cloned { "Ready" } else { "Download on start" };
            choice(format!("{} · {suffix}", r.full_name), w.repo.as_ref() == Some(&r.full_name), false, WorkspaceAct::Repo(Some(r.full_name.clone())))
        });
        let items = current.chain(repos).collect();
        out.push(picker(StripMenu::Repo, "repo", "GitHub repository", 360.0, named("FolderGit2"), words, items));
    }

    if !w.is_git_repo {
        return (out, Vec::new());
    }

    let mode = |mode: Mode, label: &str, reason: Option<&str>| {
        let item = choice(label.to_owned(), w.mode == mode, reason.is_some(), WorkspaceAct::Mode(mode));
        match reason {
            Some(why) => item.description(why).help(why),
            None => item,
        }
    };
    let (lead, label) = match w.mode {
        Mode::Current => (&i::FOLDER, "Current checkout"),
        Mode::Existing => (named("FolderGit2"), "Existing worktree"),
        Mode::New => (named("FolderPlus"), "New worktree"),
    };
    let items = vec![
        mode(Mode::Current, "Current checkout", None),
        mode(Mode::Existing, "Existing worktree", w.existing_reason.as_deref()),
        mode(Mode::New, "New worktree", w.new_reason.as_deref()),
    ];
    out.push(picker(StripMenu::Workspace, "workspace", "Workspace", 300.0, lead, label.into(), items));

    let mut place = Vec::new();
    match w.mode {
        Mode::Current => {
            place.push(read_only(t, format!("{key}-branch"), &i::GIT_BRANCH, branch.unwrap_or("Detached HEAD"), phone));
        }
        Mode::Existing => {
            let picked = w.worktrees.iter().find(|c| w.existing.as_ref() == Some(&c.id));
            let items = w.worktrees.iter().map(|c| {
                let item = choice(c.label.clone(), w.existing.as_ref() == Some(&c.id), c.disabled, WorkspaceAct::Worktree(c.id.clone()));
                if c.disabled { item.help(OUTSIDE_PROJECT_ROOT_REASON) } else { item }
            });
            let words = picked.map_or("Select worktree", |c| &c.label).into();
            place.push(picker(StripMenu::Worktree, "worktree", "Worktree", 320.0, &i::GIT_BRANCH, words, items.collect()));
        }
        Mode::New => {
            let words = match &w.base {
                Some(b) => format!("from {b}").as_str().into(),
                None => "Base branch".into(),
            };
            let mut items: Vec<MenuItem> =
                w.bases.iter().map(|(value, label)| choice(label.clone(), w.base.as_ref() == Some(value), false, WorkspaceAct::Base(value.clone())).icon(&i::GIT_BRANCH)).collect();
            if items.is_empty() {
                items.push(MenuItem::new("No branches yet").disabled(true));
            }
            place.push(picker(StripMenu::Base, "base", "Base branch", 280.0, &i::GIT_BRANCH, words, items));
            if w.base.is_none() && w.detached {
                let notice = text(DETACHED).key(format!("{key}-detached")).font(TEXT_XS).color(t.colors.destructive).px(6.0).single_line().truncate().help(DETACHED);
                // Beside the pickers it takes the room they leave: they name what to pick.
                place.push(if phone { notice.min_w(0.0).shrink() } else { notice.grow(1.0).min_w(DETACHED_MIN_W) });
            }
        }
    }
    (out, place)
}

/// The desktop foot row's working copy: a chat's read-only label, or the launcher's strip. A
/// `narrow` label leaves the branch to its tooltip.
pub(super) fn worktree<S: 'static>(t: &Tokens, key: &str, foot: &Foot, narrow: bool, on: &OnWorkspace<S>) -> El {
    let c = &t.colors;
    match foot {
        Foot::Chat { worktree, branch } => {
            let name = worktree.as_deref().unwrap_or("Current checkout");
            let label = match branch {
                Some(b) => format!("{name} · {b}"),
                None => name.to_owned(),
            };
            let words = if narrow { name.to_owned() } else { label.clone() };
            let lead = if worktree.is_some() { named("FolderGit2") } else { &i::FOLDER };
            row()
                .key("worktree")
                .h(28.0)
                .px(6.0)
                .gap(8.0)
                .items_center()
                .min_w(0.0)
                .child(icon(lead, 14.0).color(c.muted_foreground))
                .help(label)
                .child(text(words).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0))
        }
        Foot::Quick | Foot::Launcher { workspace: None, .. } => row().key("worktree").h(28.0),
        Foot::Launcher { branch, workspace: Some(w) } => {
            // The menus mount in the window's own layer: a composer in a split pane is clipped to it.
            let mut menus = Vec::new();
            let (picks, place) = strip(t, key, branch.as_deref(), w, on, &mut menus, false);
            let strip = row().key("worktree").h(28.0).gap(2.0).items_center().min_w(0.0).children(picks).children(place);
            menus.into_iter().fold(strip, |strip, menu| strip.portal(PANELS, menu))
        }
    }
}

/// The phone launcher's working copy: the pickers for the start of the row, and what they lead to
/// (the branch, worktree or base) for its end. Both empty for a chat, and for a folder that is not
/// a git repo.
pub(super) fn phone_strip<S: 'static>(t: &Tokens, key: &str, foot: &Foot, on: &OnWorkspace<S>, layer: &mut Vec<El>) -> (Vec<El>, Vec<El>) {
    let Foot::Launcher { branch, workspace: Some(w) } = foot else {
        return (Vec::new(), Vec::new());
    };
    strip(t, &format!("{key}-strip"), branch.as_deref(), w, on, layer, true)
}
