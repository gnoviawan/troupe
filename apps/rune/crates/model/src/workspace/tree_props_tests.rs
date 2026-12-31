//! Property test for the pane tree: what must hold after anything a user does to tabs and panes (#3012).

use std::collections::BTreeSet;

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
    /// A divider is released: the shares it was dragged to, of the panes that were there when the drag began.
    Resize(Index, Vec<u8>),
}

fn position() -> impl Strategy<Value = Position> {
    prop::sample::select(&[Position::Left, Position::Right, Position::Top, Position::Bottom, Position::Center][..])
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let at = any::<Index>;
    prop_oneof![
        5 => (0..6_u8, 0..4_u8, prop::option::of(at())).prop_map(|(kind, n, pane)| Step::Open(kind, n, pane)),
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
        2 => (at(), prop::collection::vec(10..90_u8, 2..5)).prop_map(|(split, shares)| Step::Resize(split, shares)),
    ]
}

fn splits(node: &PaneNode) -> Vec<&Split> {
    match node {
        PaneNode::Leaf(_) => Vec::new(),
        PaneNode::Split(split) => std::iter::once(split).chain(split.children.iter().flat_map(splits)).collect(),
    }
}

/// The event `step` causes now, or none where the app offers nothing to press.
fn event(tree: &ProjectWorkspace, step: &Step) -> Option<Event> {
    let panes: Vec<String> = leaves(&tree.root).iter().map(|leaf| leaf.id.clone()).collect();
    let tabs: Vec<(String, String)> =
        leaves(&tree.root).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| (leaf.id.clone(), tab.id().to_owned()))).collect();
    let pane = |at: &Index| at.get(&panes).clone();
    let tab = |at: &Index| (!tabs.is_empty()).then(|| at.get(&tabs).clone());
    let full = tree.fullscreen_pane_id.clone();
    Some(match step {
        Step::Open(kind, n, at) => {
            let (name, to) = (format!("/p/{n}"), at.as_ref().map(pane));
            match kind {
                0 => Event::AddTerminalTab(name, to),
                1 => Event::AddEditorTab(name, to),
                2 => Event::AddBrowserTab(name, to),
                3 => Event::AddGitTab("/p".into(), to),
                4 => Event::AddDiffTab("/p".into(), name, false, to),
                _ => Event::AddAgentChatTab(name, to),
            }
        }
        Step::AgentPage(n) => Event::OpenAgentBrowserTab(format!("agent-{n}"), None),
        // A fullscreen pane takes no drop on its edges, and the others are out of sight.
        Step::DropFile(..) if full.is_some() => return None,
        Step::DropFile(n, at, position) => {
            let path = format!("/p/{n}");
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
            let total: f64 = shares.iter().map(|share| f64::from(*share)).sum();
            Event::UpdatePaneSizes(split, shares.iter().map(|share| f64::from(*share) * 100.0 / total).collect(), None)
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
            let Some(event) = event(&state.tree, taken) else { continue };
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
