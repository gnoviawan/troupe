//! Property test for closing editor tabs of a file that several panes show, from e9f08ca79
//! (#2585) (#3012).

use std::collections::BTreeSet;

use model::Ids;
use model::persistence::OpenFile;
use model::workspace::{self as store, Direction};
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::json;

use super::*;

const PANES: usize = 3;
const FILES: usize = 3;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// The user types in the file.
    Edit(usize),
    /// The user opens the file in the pane.
    Open(usize, usize),
    /// The file's tab is dragged from the first pane to the second.
    Move(usize, usize, usize),
    /// The ✕ of the file's tab in the pane.
    Close(usize, usize),
    /// Close All in the pane's tab menu.
    CloseAll(usize),
    /// The answers of the dialog that is open.
    Save,
    Discard,
    Cancel,
    /// The save of a file ends. Mostly tabs wait for it.
    Lands(Index, bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..FILES).prop_map(Step::Edit),
        2 => (0..PANES, 0..FILES).prop_map(|(pane, file)| Step::Open(pane, file)),
        2 => (0..PANES, 0..PANES, 0..FILES).prop_map(|(from, to, file)| Step::Move(from, to, file)),
        6 => (0..PANES, 0..FILES).prop_map(|(pane, file)| Step::Close(pane, file)),
        1 => (0..PANES).prop_map(Step::CloseAll),
        4 => Just(Step::Save),
        1 => Just(Step::Discard),
        2 => Just(Step::Cancel),
        3 => (any::<Index>(), prop::bool::weighted(0.8)).prop_map(|(at, ok)| Step::Lands(at, ok)),
    ]
}

/// A tab: its pane and its file.
type At = (usize, usize);

/// What the user has asked and not been told the end of.
#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    One(At),
    /// With its token once its files are being saved.
    All(Vec<At>, Option<u64>),
}

struct World {
    ws: Workspace,
    panes: Vec<String>,
    tabs: BTreeSet<At>,
    dirty: BTreeSet<usize>,
    dialog: Option<Dialog>,
    /// Tabs that close once their file is saved.
    closing: Vec<At>,
}

fn path(file: usize) -> String {
    format!("/p/f{file}.md")
}

fn tab(file: usize) -> Tab {
    Tab::Editor { id: store::editor_tab_id(&path(file)), file_path: path(file) }
}

impl World {
    /// Three panes side by side, each with at least one of the files.
    fn new(shown: &[Vec<bool>]) -> Self {
        let mut ws = Workspace::new(Box::new(Counter(0)));
        ws.activate("p", None);
        let mut world = Self { ws, panes: Vec::new(), tabs: BTreeSet::new(), dirty: BTreeSet::new(), dialog: None, closing: Vec::new() };
        for (pane, shown) in shown.iter().enumerate() {
            let files = (0..FILES).filter(|file| shown[*file] || *file == pane % FILES);
            for (at, file) in files.enumerate() {
                world.tabs.insert((pane, file));
                world.open(file);
                let last = world.leaves().last().expect("a pane").id.clone();
                if at == 0 && pane > 0 {
                    world.ws.step(Event::SplitPane(last, Direction::Horizontal, tab(file), None, None));
                } else {
                    world.ws.step(Event::AddTabToPane(last, tab(file), None));
                }
            }
            world.panes.push(world.leaves().last().expect("a pane").id.clone());
        }
        world
    }

    fn leaves(&self) -> Vec<&store::Leaf> {
        store::leaves(self.ws.root())
    }

    /// The file's record, unless it has one.
    fn open(&mut self, file: usize) {
        if self.ws.files.get(&path(file)).is_none() {
            let file = json!({
                "filePath": path(file), "cursorPosition": { "line": 1, "col": 1 }, "scrollTop": 0.0,
                "viewMode": "code", "isDirty": false, "lastModified": 1000.0
            });
            self.ws.files.open.push(serde_json::from_value::<OpenFile>(file).expect("a file"));
        }
    }

    fn removed(&mut self, at: At) {
        self.tabs.remove(&at);
        self.closing.retain(|closing| *closing != at);
        if self.dialog == Some(Dialog::One(at)) {
            self.dialog = None;
        }
        if !self.tabs.iter().any(|(_, file)| *file == at.1) {
            self.dirty.remove(&at.1);
        }
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Edit(file) => {
                if self.dialog.is_none() && let Some(open) = self.ws.files.open.iter_mut().find(|f| f.file_path == path(*file)) {
                    open.is_dirty = true;
                    self.dirty.insert(*file);
                }
            }
            Step::Open(pane, file) => {
                // A pane without tabs is gone.
                if self.dialog.is_none() && self.tabs.iter().any(|at| at.0 == *pane) {
                    self.open(*file);
                    self.ws.closed_files.retain(|closed| closed.path != path(*file));
                    self.ws.step(Event::AddTabToPane(self.panes[*pane].clone(), tab(*file), None));
                    self.tabs.insert((*pane, *file));
                }
            }
            Step::Move(from, to, file) => {
                let at = (*from, *file);
                let there = self.tabs.iter().any(|at| at.0 == *to);
                if self.dialog.is_some() || from == to || !there || !self.tabs.contains(&at) {
                    return;
                }
                self.ws.step(Event::MoveTabToPane(store::editor_tab_id(&path(*file)), self.panes[*from].clone(), self.panes[*to].clone()));
                // One that waits closes where it went, unless it met another tab of the file.
                let waits = self.closing.contains(&at) && !self.tabs.contains(&(*to, *file));
                self.tabs.insert((*to, *file));
                self.removed(at);
                if waits {
                    self.closing.push((*to, *file));
                }
            }
            Step::Close(pane, file) => {
                if self.dialog.is_some() || !self.tabs.contains(&(*pane, *file)) {
                    return;
                }
                self.ws.close_in_pane(&self.panes[*pane].clone(), &store::editor_tab_id(&path(*file)));
                if self.dirty.contains(file) {
                    self.dialog = Some(Dialog::One((*pane, *file)));
                } else {
                    self.removed((*pane, *file));
                }
            }
            Step::CloseAll(pane) => {
                let all: Vec<At> = self.tabs.iter().filter(|at| at.0 == *pane).copied().collect();
                if self.dialog.is_some() || all.is_empty() {
                    return;
                }
                let ids = all.iter().map(|at| store::editor_tab_id(&path(at.1))).collect();
                self.ws.close_many_in_pane(&self.panes[*pane].clone(), ids);
                if all.iter().any(|at| self.dirty.contains(&at.1)) {
                    self.dialog = Some(Dialog::All(all, None));
                } else {
                    all.into_iter().for_each(|at| self.removed(at));
                }
            }
            Step::Save => match self.dialog.take() {
                Some(Dialog::One(at)) => {
                    self.ws.save_and_close();
                    if !self.closing.contains(&at) {
                        self.closing.push(at);
                    }
                }
                Some(Dialog::All(all, None)) => {
                    self.ws.bulk_close_confirm();
                    let token = self.ws.requests.iter().rev().find_map(|request| match request {
                        Request::SaveAndCloseBulk { token, .. } => Some(*token),
                        _ => None,
                    });
                    self.dialog = Some(Dialog::All(all, token));
                }
                other => self.dialog = other,
            },
            Step::Discard => match self.dialog.take() {
                Some(Dialog::One(at)) => {
                    self.ws.discard_and_close();
                    self.removed(at);
                }
                Some(Dialog::All(all, None)) => {
                    self.ws.bulk_close_discard();
                    all.into_iter().for_each(|at| self.removed(at));
                }
                other => self.dialog = other,
            },
            Step::Cancel => match self.dialog.take() {
                Some(Dialog::One(_)) => self.ws.cancel_close(),
                Some(Dialog::All(_, None)) => self.ws.bulk_close_cancel(),
                other => self.dialog = other,
            },
            Step::Lands(which, ok) => self.lands(|count| which.index(count), *ok),
        }
    }

    fn lands(&mut self, which: impl Fn(usize) -> usize, ok: bool) {
        if let Some(Dialog::All(all, Some(token))) = self.dialog.clone() {
            self.dialog = None;
            if ok {
                all.iter().for_each(|at| self.saved_on_disk(at.1));
                self.ws.bulk_close_saved(token);
                all.into_iter().for_each(|at| self.removed(at));
            } else {
                self.ws.bulk_close_failed(token);
            }
            return;
        }
        // Also one that no tab waits for any more.
        let file = if self.closing.is_empty() { which(FILES) } else { self.closing[which(self.closing.len())].1 };
        let done: Vec<At> = self.closing.iter().filter(|at| at.1 == file).copied().collect();
        self.closing.retain(|at| at.1 != file);
        if ok {
            self.saved_on_disk(file);
            self.ws.saved(&path(file));
            done.into_iter().for_each(|at| self.removed(at));
        } else {
            self.ws.save_failed(&path(file));
        }
    }

    /// As the editor host does before it tells the workspace.
    fn saved_on_disk(&mut self, file: usize) {
        self.dirty.remove(&file);
        if let Some(open) = self.ws.files.open.iter_mut().find(|f| f.file_path == path(file)) {
            open.is_dirty = false;
        }
    }

    fn check(&self) -> Result<(), TestCaseError> {
        let shown: BTreeSet<At> = self
            .leaves()
            .into_iter()
            .flat_map(|leaf| {
                let pane = self.panes.iter().position(|id| *id == leaf.id);
                leaf.tabs.iter().filter_map(move |tab| Some((pane?, (0..FILES).find(|file| store::editor_tab_id(&path(*file)) == tab.id())?)))
            })
            .collect();
        prop_assert_eq!(&shown, &self.tabs, "the tabs");
        for file in 0..FILES {
            let open = self.ws.files.get(&path(file)).map(|f| f.is_dirty);
            let expected = self.tabs.iter().any(|at| at.1 == file).then_some(self.dirty.contains(&file));
            prop_assert_eq!(open, expected, "file {}: unsaved, if it is open", file);
            let closed = self.ws.closed_files.iter().filter(|closed| closed.path == path(file)).count();
            prop_assert_eq!(closed, usize::from(expected.is_none()), "file {}: told as closed", file);
        }
        let asks = match &self.dialog {
            Some(Dialog::One(at)) => (Some(path(at.1)), false),
            Some(Dialog::All(..)) => (None, true),
            None => (None, false),
        };
        prop_assert_eq!((self.ws.confirm_close.clone(), self.ws.bulk_close.is_some()), asks, "the dialog");
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A tab closes only in the pane where the user closed it, once its file is saved or its text
    /// is given up, whatever else the user closes meanwhile. The file itself, with its unsaved
    /// text, stays open as long as another pane shows it.
    #[test]
    fn a_file_closes_only_where_the_user_closes_it(
        shown in prop::collection::vec(prop::collection::vec(prop::bool::weighted(0.7), FILES), PANES),
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let mut world = World::new(&shown);
        world.check()?;
        for step in &steps {
            world.step(step);
            world.check()?;
        }
    }
}

/// Two panes wait for the file's save, and the user gives up its text in one of them. When the
/// other closes with the save, the file is told as closed once.
#[test]
fn a_file_that_two_panes_waited_for_closes_once() {
    let mut world = World::new(&[vec![false; FILES], vec![true, false, false], vec![false; FILES]]);
    for step in [Step::Edit(0), Step::Close(0, 0), Step::Save, Step::Close(1, 0), Step::Save, Step::Close(1, 0), Step::Discard] {
        world.step(&step);
        world.check().expect("as the user asked");
    }
    world.lands(|_| 0, true);
    world.check().expect("the file is closed");
}

/// The user gives up the file while its save is on the way, and opens it again. The save that
/// lands then was not for the new tab.
#[test]
fn a_file_opened_again_stays_when_an_older_save_lands() {
    let mut world = World::new(&vec![vec![false; FILES]; PANES]);
    world.step(&Step::Open(0, 1));
    for step in [Step::Edit(0), Step::Close(0, 0), Step::Save, Step::Close(0, 0), Step::Discard, Step::Open(0, 0)] {
        world.step(&step);
        world.check().expect("as the user asked");
    }
    world.ws.saved(&path(0));
    world.check().expect("it stays");
}

/// Closes the file with Save in the first pane, and returns the world.
fn waiting(shown: &[Vec<bool>]) -> World {
    let mut world = World::new(shown);
    [Step::Edit(0), Step::Close(0, 0), Step::Save].iter().for_each(|step| world.step(step));
    world
}

fn shows(world: &World, file: usize) -> usize {
    let id = store::editor_tab_id(&path(file));
    world.leaves().iter().filter(|leaf| leaf.tabs.iter().any(|tab| tab.id() == id)).count()
}

#[test]
fn a_tab_that_waits_closes_in_the_new_split_it_was_dragged_to() {
    let mut world = waiting(&vec![vec![true; FILES]; PANES]);
    let (from, to) = (world.panes[0].clone(), world.panes[1].clone());
    world.ws.step(Event::MoveTabToNewSplit(store::editor_tab_id(&path(0)), from, to, model::workspace::Position::Bottom));
    assert_eq!(shows(&world, 0), PANES);
    world.ws.saved(&path(0));
    assert_eq!(shows(&world, 0), PANES - 1);
    let others = store::find_leaf(world.ws.root(), &world.panes[1]).expect("the second pane");
    assert!(others.tabs.iter().any(|tab| tab.id() == store::editor_tab_id(&path(0))), "the second pane keeps its own");
}

/// The app isn't told how a save ends once its project is left. The other project shows a file of
/// the same path.
#[test]
fn a_tab_that_waits_stays_open_when_its_project_is_left() {
    let mut world = World::new(&vec![vec![false; FILES]; PANES]);
    world.ws.activate("q", None);
    world.ws.step(Event::AddEditorTab(path(0), None));
    world.ws.activate("p", None);
    [Step::Edit(0), Step::Close(0, 0), Step::Save].iter().for_each(|step| world.step(step));
    world.ws.activate("q", None);
    world.ws.saved(&path(0));
    assert_eq!(shows(&world, 0), 1, "the other project's own tab");
    world.ws.activate("p", None);
    world.ws.saved(&path(0));
    assert_eq!(shows(&world, 0), 1, "a later save closes nothing");
}

/// File 1 takes the name of file 0, whose tab waits in the same pane: that tab goes, and the
/// renamed file's tab is not the one that was closed.
#[test]
fn a_file_renamed_over_one_that_waits_stays_open() {
    let mut world = World::new(&[vec![false, true, false], vec![false; FILES], vec![false; FILES]]);
    [Step::Edit(0), Step::Close(0, 0), Step::Save].iter().for_each(|step| world.step(step));
    world.ws.step(Event::RenameEditorTab(path(1), path(0)));
    let renamed = shows(&world, 0);
    assert!(renamed > 0);
    world.ws.saved(&path(0));
    assert_eq!(shows(&world, 0), renamed);
}

/// Close without a pane, as a shortcut does, is for the first pane that shows the file.
#[test]
fn a_close_without_a_pane_is_for_the_first_one() {
    let shown = [vec![false; FILES], vec![true, false, false], vec![false; FILES]];
    for again in [false, true] {
        let mut world = World::new(&shown);
        world.step(&Step::Edit(0));
        world.ws.close(&store::editor_tab_id(&path(0)));
        world.ws.save_and_close();
        if again {
            world.ws.close_in_pane(&world.panes[0].clone(), &store::editor_tab_id(&path(0)));
            world.ws.save_and_close();
        }
        world.ws.saved(&path(0));
        assert_eq!(shows(&world, 0), 1, "asked again: {again}");
    }
}
