//! The working copy under a composer's card: a running chat's read-only label, the
//! launcher's context strip in the desktop foot row (`LauncherContextStrip`: the Workspace
//! pick of Current checkout, Existing worktree or New worktree, then the branch, the worktree
//! or the base branch), and the phone launcher's, split between the ends of its row.

use std::rc::Rc;

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use model::worktrees::OUTSIDE_PROJECT_ROOT_REASON;

use super::controls::{chevron, chip, off};
use super::foot_fit::{Line, Name, Status, text_width};
use crate::base::button::GHOST_PRESS;
use crate::overlay::{Menu, MenuItem, Placement};
use crate::pointer::TOUCH_TARGET;
use crate::type_::{TEXT_TOUCH, TEXT_XS};

/// How wide a chip grows before its value is cut, as the model chip.
const TRIGGER_MAX_W: f32 = 240.0;
/// The new worktree has no branch to start from until one is picked.
const DETACHED: &str = "Detached HEAD - pick a base";
/// The notice where the row has no room for all of it, and the label of no branch.
const DETACHED_SHORT: &str = "Detached HEAD";
/// A picked repository that is not on the computer yet.
const DOWNLOAD: &str = "Download & start";
/// Between the working copy's items.
pub(super) const GAP: f32 = 2.0;
/// Around a label's words on a desktop, and between them and the picture before them.
pub(super) const LABEL: f32 = 6.0;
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
    /// The shown computer's id in `computers`; its row is the "Current" one.
    pub current_computer: Option<String>,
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
    /// A Crew member's home folder in Code, which has no checkout and no connectors of its own.
    Member { name: String },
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

type Draw<'a> = Box<dyn FnOnce(Shown, &mut Vec<El>) -> El + 'a>;

/// One item of the working copy, drawn once the row knows what it has room for.
struct Item<'a> {
    name: Option<Name>,
    status: Status,
    draw: Draw<'a>,
}

/// Whether an item's name shows, and whether its status is short.
#[derive(Clone, Copy)]
struct Shown {
    named: bool,
    short: bool,
}

/// Where a chat runs: the pickers of it, and what they lead to (the branch, worktree or base).
#[derive(Default)]
pub(super) struct WorkingCopy<'a> {
    picks: Vec<Item<'a>>,
    place: Vec<Item<'a>>,
}

/// Items as they draw, and the least width they take with their gaps.
#[derive(Default)]
pub(super) struct Drawn {
    pub items: Vec<El>,
    pub least: f32,
}

impl WorkingCopy<'_> {
    pub(super) fn line(&self) -> Line {
        let items = self.picks.iter().chain(&self.place);
        let gaps = items.clone().count().saturating_sub(1) as f32 * GAP;
        Line { names: items.filter_map(|i| i.name).collect(), fixed: gaps }
    }

    pub(super) fn status(&self) -> Status {
        self.picks.iter().chain(&self.place).fold(Status::default(), |sum, i| Status { whole: sum.whole + i.status.whole, short: sum.short + i.status.short })
    }

    /// The pickers, and what they lead to, with the names in `named` showing.
    pub(super) fn draw(self, named: &[bool], short: bool, layer: &mut Vec<El>) -> (Drawn, Drawn) {
        let mut named = named.iter().copied();
        let mut draw = |items: Vec<Item>| {
            items.into_iter().fold(Drawn::default(), |mut drawn, i| {
                let named = i.name.is_none() || named.next().unwrap_or(true);
                let least = i.name.map_or(0.0, |n| n.least(named)) + if short { i.status.short } else { i.status.whole };
                drawn.items.push((i.draw)(Shown { named, short }, layer).shrink().min_w(least));
                drawn.least += least + GAP;
                drawn
            })
        };
        let picks = draw(self.picks);
        (picks, draw(self.place))
    }
}

/// A picker's chip: icon, value, what is still to happen, chevron. `aria` names what it picks; its
/// value is read after it. Without its name the chip says it in a tooltip. On the phone, where the
/// row has little width, a named chip has no icon, and a finger gets 44 points.
struct Trigger {
    key: String,
    lead: &'static rune::Icon,
    label: String,
    status: &'static str,
    aria: &'static str,
    open: bool,
    phone: bool,
}

impl Trigger {
    fn font(&self) -> rune::TextStyle {
        if self.phone { TEXT_TOUCH } else { TEXT_XS }
    }

    fn name(&self) -> Name {
        Name::chip(&self.label, self.font(), TRIGGER_MAX_W, 0.0)
    }

    fn status(&self) -> Status {
        let width = if self.status.is_empty() { 0.0 } else { text_width(&format!("· {}", self.status), self.font()) + 6.0 };
        Status { whole: width, short: width }
    }

    fn draw(self, t: &Tokens, named: bool) -> El {
        let c = &t.colors;
        let font = self.font();
        let ink = if self.open { c.foreground } else { c.muted_foreground };
        let value = if self.status.is_empty() { self.label.clone() } else { format!("{} · {}", self.label, self.status) };
        let status = if named { format!("· {}", self.status) } else { self.status.to_owned() };
        let glyph = icon(self.lead, 14.0).color(ink).a11y_hidden();
        let trigger = if self.phone {
            row()
                .key(self.key)
                .role("button")
                .label(self.aria.to_owned())
                .focusable(true)
                .press_on_return()
                .center()
                .radius(8.0)
                .hover(c.foreground.alpha(0.06))
                .press(c.foreground.alpha(GHOST_PRESS))
                .h(TOUCH_TARGET)
                .min_w(TOUCH_TARGET)
                .my(-4.0)
                .px(4.0)
                .gap(4.0)
                .children((!named).then_some(glyph))
        } else {
            chip(t, self.key, self.aria.to_owned(), self.open).min_w(0.0).child(glyph)
        };
        let trigger = if named { trigger } else { trigger.help(format!("{}: {value}", self.aria)) };
        trigger
            .shrink()
            .append_control_description(value)
            .children(named.then(|| text(self.label).font(font).color(ink).single_line().truncate().min_w(0.0).max_w(TRIGGER_MAX_W)))
            .children((!self.status.is_empty()).then(|| text(status).font(font).color(c.muted_foreground).single_line()))
            .child(chevron(ink))
    }
}

/// A label with no menu: the running chat's working copy, or the launcher's branch. Without room
/// for its `words` it shows its icon; its tooltip says all of it.
fn read_only<'a>(t: &'a Tokens, key: String, lead: &'static rune::Icon, words: String, full: String, phone: bool) -> Item<'a> {
    let c = &t.colors;
    let (gap, px, font) = if phone { (4.0, 4.0, TEXT_TOUCH) } else { (LABEL, LABEL, TEXT_XS) };
    let name = Name::label(&words, font);
    let draw = move |shown: Shown, _: &mut Vec<El>| {
        let label = row().key(key).h(28.0).px(px).gap(gap).items_center().role("group").label(full.clone()).help(full);
        label
            .child(icon(lead, 14.0).color(c.muted_foreground).a11y_hidden())
            .children(shown.named.then(|| text(words).font(font).color(c.muted_foreground).single_line().truncate().min_w(0.0)))
    };
    Item { name: Some(name), status: Status::default(), draw: Box::new(draw) }
}

/// What the pick still needs before a chat can start.
fn notice(t: &Tokens, key: String, phone: bool) -> Item<'_> {
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let width = |words| text_width(words, font) + 12.0;
    let status = Status { whole: width(DETACHED), short: width(DETACHED_SHORT) };
    let draw = move |shown: Shown, _: &mut Vec<El>| {
        text(if shown.short { DETACHED_SHORT } else { DETACHED }).key(key).font(font).color(t.colors.warning).px(6.0).single_line().help(DETACHED)
    };
    Item { name: None, status, draw: Box::new(draw) }
}

fn named(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The strip's items: optional Troupe Connect Computer + GitHub Repository pickers, then
/// (for a git project) the Workspace select; and what it leads to, the branch, worktree or base.
fn strip<'a, S: 'static>(t: &'a Tokens, key: &str, branch: Option<&str>, w: &Workspace, on: &OnWorkspace<S>, phone: bool, locked: bool) -> WorkingCopy<'a> {
    let pick = |act: WorkspaceAct| {
        let on = on.clone();
        move |s: &mut S| on(s, act.clone())
    };
    let picker = |kind: StripMenu, name: &str, aria: &'static str, width: f32, lead: &'static rune::Icon, (label, status): (&str, &'static str), items: Vec<MenuItem>| {
        let open = w.open == Some(kind);
        let trigger = Trigger { key: format!("{key}-{name}"), lead, label: label.to_owned(), status, aria, open, phone };
        let menu = items
            .into_iter()
            .fold(Menu::new(format!("{key}-{name}-menu")).panel().name(aria), Menu::item)
            .width(width)
            .max_height(MENU_MAX_H)
            .placement(if phone { Placement::TopStart } else { Placement::BottomStart })
            .open(open)
            .on_close(pick(WorkspaceAct::Open(None)));
        let toggle = pick(WorkspaceAct::Open((!open).then_some(kind)));
        Item {
            name: Some(trigger.name()),
            status: trigger.status(),
            draw: Box::new(move |shown, layer| {
                let trigger = trigger.draw(t, shown.named);
                menu.build(t, layer, if locked { off(trigger) } else { trigger.on_press(toggle) })
            }),
        }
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
        let is_here = w.computer.is_none() || w.computer == w.current_computer;
        let mut items = vec![choice(current.to_owned(), is_here, false, WorkspaceAct::Computer(None)).icon(monitor).badge("Current")];
        items.extend(w.computers.iter().filter(|c| w.current_computer.as_ref() != Some(&c.id)).map(|c| {
            choice(c.label.clone(), w.computer.as_ref() == Some(&c.id), !c.online, WorkspaceAct::Computer(Some(c.id.clone()))).icon(monitor).badge(c.status.clone())
        }));
        out.push(picker(StripMenu::Computer, "computer", "Target computer", 280.0, monitor, (shown, ""), items));
    }

    if !w.repos.is_empty() || w.repo.is_some() {
        let words = match &w.repo {
            Some(slug) => (slug.as_str(), if w.repos.iter().any(|r| &r.full_name == slug && r.cloned) { "" } else { DOWNLOAD }),
            None => (w.current_project_label.as_deref().unwrap_or("Select GitHub repo"), ""),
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
        return WorkingCopy { picks: out, place: Vec::new() };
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
    out.push(picker(StripMenu::Workspace, "workspace", "Workspace", 300.0, lead, (label, ""), items));

    let mut place = Vec::new();
    match w.mode {
        Mode::Current => {
            let branch = branch.unwrap_or(DETACHED_SHORT).to_owned();
            place.push(read_only(t, format!("{key}-branch"), &i::GIT_BRANCH, branch.clone(), branch, phone));
        }
        Mode::Existing => {
            let picked = w.worktrees.iter().find(|c| w.existing.as_ref() == Some(&c.id));
            let items = w.worktrees.iter().map(|c| {
                let item = choice(c.label.clone(), w.existing.as_ref() == Some(&c.id), c.disabled, WorkspaceAct::Worktree(c.id.clone()));
                if c.disabled { item.help(OUTSIDE_PROJECT_ROOT_REASON) } else { item }
            });
            let words = (picked.map_or("Select worktree", |c| c.label.as_str()), "");
            place.push(picker(StripMenu::Worktree, "worktree", "Worktree", 320.0, &i::GIT_BRANCH, words, items.collect()));
        }
        Mode::New => {
            let words = w.base.as_ref().map_or_else(|| "Base branch".to_owned(), |b| format!("from {b}"));
            let mut items: Vec<MenuItem> =
                w.bases.iter().map(|(value, label)| choice(label.clone(), w.base.as_ref() == Some(value), false, WorkspaceAct::Base(value.clone())).icon(&i::GIT_BRANCH)).collect();
            if items.is_empty() {
                items.push(MenuItem::new("No branches yet").disabled(true));
            }
            place.push(picker(StripMenu::Base, "base", "Base branch", 280.0, &i::GIT_BRANCH, (&words, ""), items));
            if w.base.is_none() && w.detached {
                place.push(notice(t, format!("{key}-detached"), phone));
            }
        }
    }
    WorkingCopy { picks: out, place }
}

/// A composer's working copy: a chat's read-only label, or the launcher's strip. A `narrow` label
/// leaves the branch to its tooltip. The phone shows none for a chat.
pub(super) fn working_copy<'a, S: 'static>(t: &'a Tokens, key: &str, foot: &Foot, narrow: bool, phone: bool, locked: bool, on: &OnWorkspace<S>) -> WorkingCopy<'a> {
    match foot {
        Foot::Member { name } if !phone => {
            let words = format!("{name}'s folder");
            WorkingCopy { picks: vec![read_only(t, "crew-member-folder".to_owned(), &i::FOLDER, words.clone(), words, false)], place: Vec::new() }
        }
        Foot::Chat { worktree, branch } if !phone => {
            let name = worktree.as_deref().unwrap_or("Current checkout").to_owned();
            let full = match branch {
                Some(b) => format!("{name} · {b}"),
                None => name.clone(),
            };
            let lead = if worktree.is_some() { named("FolderGit2") } else { &i::FOLDER };
            let words = if narrow { name } else { full.clone() };
            WorkingCopy { picks: vec![read_only(t, format!("{key}-worktree"), lead, words, full, false)], place: Vec::new() }
        }
        Foot::Launcher { branch, workspace: Some(w) } if phone => strip(t, &format!("{key}-strip"), branch.as_deref(), w, on, true, locked),
        Foot::Launcher { branch, workspace: Some(w) } => strip(t, key, branch.as_deref(), w, on, false, locked),
        _ => WorkingCopy::default(),
    }
}
