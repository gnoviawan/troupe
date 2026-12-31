//! Property test for the pane tree: what must hold after anything a user does to tabs and panes (#3012).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::sample::Index;

use super::*;
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

/// One thing a user or an agent does. An [`Index`] picks among the panes, tabs or splits there are.
#[derive(Clone, Debug)]
enum Step {
    /// A tab of a kind opens in a pane, or in the active one.
    Open(u8, u8, Option<Index>),
    /// An agent opens its page beside the chat.
    AgentPage(u8),
    /// A file from the explorer lands on a pane's edge.
    DropFile(u8, Index, Position),
    /// A tab is dragged to a pane.
    Drag(Index, Index, Position),
    Close(Index),
    /// A tab closes from outside: by its agent, or on another device.
    Remove(Index),
    ClosePane(Index),
    Select(Index),
    Focus(Index),
    Fullscreen(Index),
    LeaveFullscreen,
    Launcher(Index),
    HideLauncher,
    /// A chat goes on under another session: its agent was switched, or it was started again.
    Remap(Index, u8),
    /// A divider is released: the shares it was dragged to, of the panes that were there when the drag began.
    Resize(Index, Vec<u8>),
}

/// The kind of a chat in [`Step::Open`].
const CHAT: u8 = 5;

fn position() -> impl Strategy<Value = Position> {
    prop::sample::select(&[Position::Left, Position::Right, Position::Top, Position::Bottom, Position::Center][..])
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let at = any::<Index>;
    prop_oneof![
        5 => (0..6_u8, 0..4_u8, prop::option::of(at())).prop_map(|(kind, n, pane)| Step::Open(kind, n, pane)),
        3 => (0..3_u8, prop::option::of(at())).prop_map(|(n, pane)| Step::Open(CHAT, n, pane)),
        1 => (0..3_u8).prop_map(Step::AgentPage),
        5 => (0..6_u8, at(), position()).prop_map(|(n, pane, position)| Step::DropFile(n, pane, position)),
        5 => (at(), at(), position()).prop_map(|(tab, pane, position)| Step::Drag(tab, pane, position)),
        4 => at().prop_map(Step::Close),
        3 => at().prop_map(Step::Remove),
        1 => at().prop_map(Step::ClosePane),
        1 => at().prop_map(Step::Select),
        2 => at().prop_map(Step::Focus),
        2 => at().prop_map(Step::Fullscreen),
        1 => Just(Step::LeaveFullscreen),
        2 => at().prop_map(Step::Launcher),
        1 => Just(Step::HideLauncher),
        4 => (at(), 0..3_u8).prop_map(|(chat, n)| Step::Remap(chat, n)),
        2 => (at(), shares()).prop_map(|(split, shares)| Step::Resize(split, shares)),
    ]
}

fn shares() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(10..90_u8, 2..5)
}

/// The sizes of a row for the shares it was dragged to.
fn sizes(shares: &[u8]) -> Vec<f64> {
    let total: f64 = shares.iter().map(|share| f64::from(*share)).sum();
    shares.iter().map(|share| f64::from(*share) * 100.0 / total).collect()
}

fn splits(node: &PaneNode) -> Vec<&Split> {
    match node {
        PaneNode::Leaf(_) => Vec::new(),
        PaneNode::Split(split) => std::iter::once(split).chain(split.children.iter().flat_map(splits)).collect(),
    }
}

/// The event `step` causes now in the project `home`, or none where the app offers nothing to press.
fn event(home: &str, tree: &ProjectWorkspace, step: &Step) -> Option<Event> {
    let panes: Vec<String> = leaves(&tree.root).iter().map(|leaf| leaf.id.clone()).collect();
    let tabs: Vec<(String, String)> =
        leaves(&tree.root).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| (leaf.id.clone(), tab.id().to_owned()))).collect();
    let pane = |at: &Index| at.get(&panes).clone();
    let tab = |at: &Index| (!tabs.is_empty()).then(|| at.get(&tabs).clone());
    let full = tree.fullscreen_pane_id.clone();
    Some(match step {
        Step::Open(kind, n, at) => {
            let (name, to) = (format!("/{home}/{n}"), at.as_ref().map(pane));
            match kind {
                0 => Event::AddTerminalTab(name, to),
                1 => Event::AddEditorTab(name, to),
                2 => Event::AddBrowserTab(name, to),
                3 => Event::AddGitTab(format!("/{home}"), to),
                4 => Event::AddDiffTab(format!("/{home}"), name, false, to),
                CHAT.. => Event::AddAgentChatTab(name, to),
            }
        }
        Step::AgentPage(n) => Event::OpenAgentBrowserTab(format!("agent-{home}-{n}"), None),
        // A fullscreen pane takes no drop on its edges, and the others are out of sight.
        Step::DropFile(..) if full.is_some() => return None,
        Step::DropFile(n, at, position) => {
            let path = format!("/{home}/{n}");
            let direction = match position {
                Position::Left | Position::Right => Direction::Horizontal,
                Position::Top | Position::Bottom => Direction::Vertical,
                Position::Center => return Some(Event::AddEditorTab(path, Some(pane(at)))),
            };
            let file = Tab::Editor { id: editor_tab_id(&path), file_path: path };
            Event::SplitPane(pane(at), direction, file, Some(*position), None)
        }
        Step::Drag(from, to, position) => {
            let (source, tab) = tab(from)?;
            match full {
                // A chat of a hidden pane, dragged from the rail to the tab bar on screen.
                Some(full) => Event::MoveTabToPane(tab, source, full),
                None if *position == Position::Center => Event::MoveTabToPane(tab, source, pane(to)),
                None => Event::MoveTabToNewSplit(tab, source, pane(to), *position),
            }
        }
        Step::Close(at) => {
            let (pane, tab) = tab(at)?;
            Event::CloseTab(pane, tab)
        }
        Step::Remove(at) => Event::RemoveTab(tab(at)?.1),
        // As for the button below, only the pane on screen can be meant.
        Step::ClosePane(at) => Event::CollapsePane(full.unwrap_or_else(|| pane(at))),
        Step::Select(at) => {
            let (pane, tab) = tab(at)?;
            Event::SetActiveTab(pane, tab)
        }
        Step::Focus(at) => Event::SetActivePane(pane(at)),
        // Only the pane on screen shows its button.
        Step::Fullscreen(at) => Event::TogglePaneFullscreen(full.unwrap_or_else(|| pane(at))),
        Step::LeaveFullscreen => Event::ClearFullscreenPane,
        Step::Launcher(at) => Event::ShowAgentLauncher(pane(at)),
        Step::HideLauncher => Event::HideAgentLauncher,
        Step::Resize(at, shares) => {
            let splits = splits(&tree.root);
            let split = (!splits.is_empty()).then(|| at.get(&splits).id.clone())?;
            Event::UpdatePaneSizes(split, sizes(shares), None)
        }
        Step::Remap(at, n) => {
            let chat = |tab: &Tab| match tab {
                Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
                _ => None,
            };
            let chats: Vec<String> = leaves(&tree.root).iter().flat_map(|leaf| leaf.tabs.iter().filter_map(chat)).collect();
            let from = (!chats.is_empty()).then(|| at.get(&chats).clone())?;
            Event::RemapAgentChatSession(from, format!("/{home}/{n}"), None)
        }
    })
}

/// The first rule `tree` breaks.
fn broken(tree: &ProjectWorkspace) -> Result<(), String> {
    let rule = |holds: bool, name: String| if holds { Ok(()) } else { Err(name) };
    let panes: Vec<&str> = leaves(&tree.root).iter().map(|leaf| leaf.id.as_str()).collect();
    rule(panes.contains(&tree.active_pane_id.as_str()), "the active pane is gone".into())?;
    let launcher = tree.agent_launcher_pane_id.as_deref();
    rule(launcher.is_none_or(|id| panes.contains(&id)), "the launcher covers a pane that is gone".into())?;
    let full = tree.fullscreen_pane_id.as_ref();
    rule(full.is_none_or(|id| *id == tree.active_pane_id), "the active pane is behind the fullscreen one".into())?;
    for Split { id, direction, children, sizes } in splits(&tree.root) {
        rule(children.len() >= 2, format!("split {id} has {} children", children.len()))?;
        rule(sizes.len() == children.len(), format!("split {id} has {} children and sizes {sizes:?}", children.len()))?;
        let whole = (sizes.iter().sum::<f64>() - 100.0).abs() < 0.01 && sizes.iter().all(|size| *size > 0.0);
        rule(whole, format!("split {id} has sizes {sizes:?}"))?;
        let nested = children.iter().any(|child| matches!(child, PaneNode::Split(inner) if inner.direction == *direction));
        rule(!nested, format!("split {id} holds a split of its own direction"))?;
    }
    let mut seen = BTreeSet::new();
    for Leaf { id, tabs, active_tab_id } in leaves(&tree.root) {
        for tab in tabs {
            // A file can be open in several panes, once in each.
            let place = if matches!(tab, Tab::Editor { .. }) { id.as_str() } else { "" };
            rule(seen.insert((place, tab.id())), format!("tab {} is there twice", tab.id()))?;
        }
        let shown = match active_tab_id {
            Some(active) => tabs.iter().any(|tab| tab.id() == active),
            None => tabs.is_empty(),
        };
        rule(shown, format!("pane {id} shows {active_tab_id:?} of {tabs:?}"))?;
    }
    Ok(())
}

proptest! {
    /// Panes come and go under the user's hands, and agents close tabs at any moment. Whatever the order, the keys must act on
    /// a pane that is there and in sight, every pane must show one of its tabs, and the layout must add up. A close in another
    /// pane must leave the user where they are.
    #[test]
    fn the_panes_stay_sound_after_anything_a_user_does(steps in prop::collection::vec(step_strategy(), 1..50)) {
        let mut ids = Counter(0);
        let mut state = State::new(&mut ids);
        for (n, taken) in steps.iter().enumerate() {
            let Some(event) = event("p", &state.tree, taken) else { continue };
            let before = state.tree.active_pane_id.clone();
            // Not `CollapsePane`: the answer recorded from React moves the focus, and the app never sends it.
            let closes = matches!(event, Event::CloseTab(..) | Event::RemoveTab(_));
            step(&mut state, event.clone(), &mut ids);
            if let Err(rule) = broken(&state.tree) {
                return Err(TestCaseError::fail(format!("{rule}, after step {n}: {event:?}")));
            }
            let stays = !closes || find_leaf(&state.tree.root, &before).is_none() || state.tree.active_pane_id == before;
            prop_assert!(stays, "a close moved the user to another pane, after step {}: {:?}", n, event);
        }
    }
}

/// What happens while the user works in several projects.
#[derive(Clone, Debug)]
enum Walk {
    Here(Step),
    /// The user goes to a project. The first time, its saved layout may be read already.
    Switch(u8, bool),
    /// In a project out of sight: a new terminal is ready, a tab closes from outside, a row gets its sizes.
    ParkedTab(Index, Index),
    ParkedRemove(Index, Index),
    ParkedResize(Index, Index, Vec<u8>),
}

fn walk() -> impl Strategy<Value = Walk> {
    let at = any::<Index>;
    prop_oneof![
        8 => step_strategy().prop_map(Walk::Here),
        3 => (0..3_u8, any::<bool>()).prop_map(|(project, saved)| Walk::Switch(project, saved)),
        2 => (at(), at()).prop_map(|(project, pane)| Walk::ParkedTab(project, pane)),
        2 => (at(), at()).prop_map(|(project, tab)| Walk::ParkedRemove(project, tab)),
        1 => (at(), at(), shares()).prop_map(|(project, split, shares)| Walk::ParkedResize(project, split, shares)),
    ]
}

fn without_launcher(tree: &ProjectWorkspace) -> ProjectWorkspace {
    ProjectWorkspace { agent_launcher_pane_id: None, ..tree.clone() }
}

fn tab_ids(tree: &ProjectWorkspace) -> Vec<String> {
    leaves(&tree.root).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned())).collect()
}

struct Projects {
    state: State,
    ids: Counter,
    /// The layout of each project out of sight, as the user left it.
    left: BTreeMap<String, ProjectWorkspace>,
}

impl Projects {
    fn step(&mut self, event: Event) {
        step(&mut self.state, event, &mut self.ids);
    }

    fn switch(&mut self, to: &str, saved: bool) -> Result<(), TestCaseError> {
        let given = saved.then(|| tree::create_project_workspace(&mut self.ids));
        let (from, before) = (self.state.active_project_id.clone(), self.state.tree.clone());
        self.step(Event::ActivateProject(to.to_owned(), given.clone()));
        self.step(Event::HideAgentLauncher);
        let expected = if from == to {
            Some(given.unwrap_or(before))
        } else {
            self.left.insert(from, before);
            self.left.remove(to).or(given)
        };
        match expected {
            Some(expected) => prop_assert_eq!(&self.state.tree, &without_launcher(&expected), "{} has another layout", to),
            None => prop_assert!(leaves(&self.state.tree.root).len() == 1 && tab_ids(&self.state.tree).is_empty(), "{} is new", to),
        }
        Ok(())
    }

    /// Something happens in the project `at` picks: `event` says what, and `happened` whether its layout shows it.
    fn parked(
        &mut self,
        at: &Index,
        event: impl FnOnce(&str, &ProjectWorkspace) -> Option<Event>,
        happened: impl FnOnce(&ProjectWorkspace) -> bool,
    ) -> Result<(), TestCaseError> {
        let projects: Vec<String> = self.left.keys().cloned().collect();
        if projects.is_empty() {
            return Ok(());
        }
        let project = at.get(&projects);
        let Some(event) = event(project, &self.left[project]) else { return Ok(()) };
        let shown = self.state.tree.clone();
        self.step(event.clone());
        prop_assert_eq!(&self.state.tree, &shown, "the project on screen changed: {:?}", event);
        let now = self.state.parked_trees.get(project).cloned();
        prop_assert!(now.as_ref().is_some_and(happened), "nothing happened in {}: {:?}", project, event);
        self.left.insert(project.clone(), now.unwrap());
        Ok(())
    }

    fn walk(&mut self, n: usize, walk: &Walk) -> Result<(), TestCaseError> {
        match walk {
            Walk::Here(step) => {
                if let Some(event) = event(&self.state.active_project_id, &self.state.tree, step) {
                    self.step(event);
                }
            }
            Walk::Switch(project, saved) => self.switch(&format!("p{project}"), *saved)?,
            Walk::ParkedTab(at, pane) => {
                let id = format!("new-{n}");
                let tab = Tab::Terminal { id: format!("term-{id}"), terminal_id: id };
                let opened = |project: &str, tree: &ProjectWorkspace| {
                    let pane = pane.get(&leaves(&tree.root)).id.clone();
                    Some(Event::AddTabToParkedPane(project.to_owned(), pane, tab.clone()))
                };
                self.parked(at, opened, |tree| tab_ids(tree).iter().filter(|id| *id == tab.id()).count() == 1)?;
            }
            Walk::ParkedRemove(at, tab) => {
                let closed = std::cell::Cell::new(0);
                let remove = |_: &str, tree: &ProjectWorkspace| {
                    let tabs = tab_ids(tree);
                    closed.set(tabs.len());
                    (!tabs.is_empty()).then(|| Event::RemoveTab(tab.get(&tabs).clone()))
                };
                self.parked(at, remove, |tree| tab_ids(tree).len() + 1 == closed.get())?;
            }
            Walk::ParkedResize(at, split, shares) => {
                let resize = |project: &str, tree: &ProjectWorkspace| {
                    let rows: Vec<&Split> = splits(&tree.root).into_iter().filter(|row| row.children.len() == shares.len()).collect();
                    let row = (!rows.is_empty()).then(|| split.get(&rows).id.clone())?;
                    Some(Event::UpdatePaneSizes(row, sizes(shares), Some(project.to_owned())))
                };
                let near = |row: &&Split| row.sizes.len() == shares.len() && row.sizes.iter().zip(sizes(shares)).all(|(a, b)| (a - b).abs() < 0.01);
                self.parked(at, resize, |tree| splits(&tree.root).iter().any(near))?;
            }
        }
        // The projects out of sight are as the user left them, and none is the one on screen.
        prop_assert_eq!(&self.state.parked_trees, &self.left);
        prop_assert!(!self.left.contains_key(&self.state.active_project_id));
        // The app hides the launcher of a project it switches to.
        let trees = self.left.values().map(without_launcher).chain([self.state.tree.clone()]);
        for tree in trees {
            broken(&tree).map_err(|rule| TestCaseError::fail(format!("{rule}, after step {n}: {walk:?}")))?;
        }
        Ok(())
    }
}

proptest! {
    /// A project looks as the user left it when they come back, whatever they did in others meanwhile. What happens in it while
    /// it is out of sight must land there and nowhere else.
    #[test]
    fn each_project_keeps_its_own_layout(steps in prop::collection::vec(walk(), 1..250)) {
        let mut ids = Counter(0);
        let state = State::new(&mut ids);
        let mut projects = Projects { state, ids, left: BTreeMap::new() };
        projects.step(Event::ActivateProject("p0".into(), None));
        for (n, step) in steps.iter().enumerate() {
            projects.walk(n, step)?;
        }
    }
}
