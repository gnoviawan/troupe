//! The editor's saves next to renames, closes and auto save, against a host with a disk
//! (gh-2743, gh-2706). `model::editor`'s own property covers the saves of one file by itself.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::http::HttpError;
use model::editor::{Load, sha256_hex};
use model::explorer::{Effect as ExplorerEffect, Op as ExplorerOp};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

const NAMES: [&str; 2] = ["a.md", "b.md"];
const FOLDERS: [&str; 2] = ["/p/src", "/p/lib"];

#[derive(Clone, Debug)]
enum Step {
    /// Types one letter that was never typed before at the end of a file.
    Type(usize),
    Save(usize),
    Open(usize),
    /// Closes the tab, and answers the unsaved-changes dialog with Don't save or Save.
    Discard(usize),
    SaveAndClose(usize),
    /// Renames the files' folder in the explorer, there or back.
    Rename,
    /// The host carries out one of the requests on the wire, or refuses it.
    Answer { which: Index, ok: bool },
    /// Tenths of a second pass; auto save writes after ten without an edit.
    Wait(u8),
}

fn step() -> impl Strategy<Value = Step> {
    let file = || 0..NAMES.len();
    prop_oneof![
        6 => file().prop_map(Step::Type),
        4 => file().prop_map(Step::Save),
        2 => file().prop_map(Step::Open),
        2 => file().prop_map(Step::Discard),
        1 => file().prop_map(Step::SaveAndClose),
        2 => Just(Step::Rename),
        6 => (any::<Index>(), prop::bool::weighted(0.85)).prop_map(|(which, ok)| Step::Answer { which, ok }),
        3 => (1..30u8).prop_map(Step::Wait),
    ]
}

#[derive(Clone, Debug, PartialEq)]
enum Request {
    Read(String),
    Write { path: String, content: String, expected: Option<String> },
    Rename { from: String, to: String },
}

impl Request {
    fn touches(&self, other: &Request) -> bool {
        let paths = |request: &Request| match request {
            Request::Read(path) | Request::Write { path, .. } => vec![path.clone()],
            Request::Rename { from, to } => vec![from.clone(), to.clone()],
        };
        let under = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'));
        paths(self).iter().any(|a| paths(other).iter().any(|b| under(a, b) || under(b, a)))
    }
}

/// What became of one letter. A letter that a request on the wire carries when its file is
/// closed without saving may still reach the disk, so nothing is claimed about it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Typed,
    /// Typed before a save the user asked for.
    Asked,
    Discarded,
    Unknown,
}

struct World {
    s: State,
    disk: BTreeMap<String, String>,
    wire: VecDeque<Request>,
    seen: (usize, usize),
    /// The folder the files are in, as the explorer shows it.
    folder: usize,
    /// Per letter: its file and its fate.
    letters: BTreeMap<char, (usize, Fate)>,
    /// A request was refused since: a save the user asked for may still wait for another try.
    refused: BTreeSet<usize>,
    /// Files whose tab closes once its save lands.
    leaving: BTreeSet<usize>,
}

impl World {
    fn new(auto_save: bool) -> World {
        let mut s = crate::tests::booted();
        if auto_save {
            s.set_setting("editorAutoSaveDelayMs", json!(1000));
        }
        s.set_setting("editorAutoSave", json!(auto_save));
        s.activate_workspace("project", None);
        s.session.host = Some(crate::host::Host::quiet());
        s.now = 10.0;
        let disk = NAMES.map(|name| (format!("{}/{name}", FOLDERS[0]), "-".to_owned()));
        World { s, disk: disk.into(), wire: VecDeque::new(), seen: (0, 0), folder: 0, letters: BTreeMap::new(), refused: BTreeSet::new(), leaving: BTreeSet::new() }
    }

    fn path(&self, file: usize) -> String {
        format!("{}/{}", FOLDERS[self.folder], NAMES[file])
    }

    fn file_of(path: &str) -> usize {
        NAMES.iter().position(|name| path.ends_with(name)).expect("one of the files")
    }

    fn text(&self, file: usize) -> Option<String> {
        let doc = self.s.session.editors.docs.docs.get(&self.path(file))?;
        (doc.load == Load::Ready).then(|| doc.editor.text())
    }

    /// Puts what the app sent since on the wire.
    fn collect(&mut self) -> Result<(), TestCaseError> {
        let host = &self.s.session.editor_host;
        let reads = host.reads[self.seen.0..].iter().cloned().map(Request::Read);
        let writes = host.writes[self.seen.1..].iter().cloned();
        let writes = writes.map(|(path, content, expected)| Request::Write { path, content, expected });
        let mut new: Vec<Request> = reads.chain(writes).collect();
        self.seen = (host.reads.len(), host.writes.len());
        for hold in host.renames.iter().filter(|hold| hold.sent) {
            let rename = Request::Rename { from: hold.from.clone(), to: hold.to.clone() };
            if !self.wire.contains(&rename) {
                new.push(rename);
            }
        }
        for request in new {
            // The host may carry these out in any order, so an open file's save and a rename
            // that moves it are never on the wire together.
            let saves = |request: &Request| match request {
                Request::Write { path, content, .. } => {
                    self.s.session.editors.docs.docs.get(path).is_some_and(|doc| doc.saving.as_ref() == Some(content))
                }
                _ => false,
            };
            let moves = |request: &Request| matches!(request, Request::Rename { .. });
            let meets = |other: &Request| (saves(&request) && moves(other) || moves(&request) && saves(other)) && request.touches(other);
            prop_assert!(!self.wire.iter().any(meets), "{request:?} sent next to {:?}", self.wire);
            self.wire.push_back(request);
        }
        Ok(())
    }

    /// The host carries out the request at `at`, and its answer arrives.
    fn answer(&mut self, at: usize, ok: bool) -> Result<(), TestCaseError> {
        let request = self.wire.remove(at).expect("a request");
        let refusal = |code: &str| HttpError::Refused { status: 409, code: code.into(), message: "refused".into() };
        match request {
            Request::Read(path) => {
                let result = match self.disk.get(&path) {
                    Some(text) => Ok(json!({ "content": text, "modifiedAt": 1.0, "contentHash": sha256_hex(text) })),
                    None => Err(refusal("READ_ERROR")),
                };
                self.s.editor_fetched(Fetch::FileRead(path), result);
            }
            Request::Write { path, content, expected } => {
                for letter in content.chars() {
                    let fate = self.letters.get(&letter);
                    prop_assert!(!matches!(fate, Some((_, Fate::Discarded))), "{letter} was discarded, then written");
                }
                let now = self.disk.get(&path);
                prop_assert!(now.is_some(), "a write to {path}, where no file is");
                if let Some(expected) = expected {
                    prop_assert_eq!(expected, sha256_hex(now.expect("a file")), "nobody else changed {}", path);
                }
                let result = if ok {
                    self.disk.insert(path.clone(), content.clone());
                    Ok(Value::Null)
                } else {
                    self.refused.insert(Self::file_of(&path));
                    self.leaving.remove(&Self::file_of(&path));
                    Err(refusal("WRITE_ERROR"))
                };
                self.s.editor_fetched(Fetch::FileWrite { path, content }, result);
            }
            Request::Rename { from, to } => {
                let result = if ok {
                    let moved = std::mem::take(&mut self.disk).into_iter();
                    self.disk = moved.map(|(path, text)| (path.replacen(&from, &to, 1), text)).collect();
                    self.folder = 1 - self.folder;
                    Ok(Value::Null)
                } else {
                    Err(refusal("RENAME_ERROR"))
                };
                self.s.explorer_fetched(Fetch::ExplorerOp(ExplorerOp::Rename { from, to }), result);
            }
        }
        Ok(())
    }

    fn mark(&mut self, file: usize, from: &[Fate], to: Fate) {
        for (of, fate) in self.letters.values_mut() {
            if *of == file && from.contains(fate) {
                *fate = to;
            }
        }
    }

    fn close(&mut self, file: usize, save: bool) {
        let path = self.path(file);
        let text = self.text(file).unwrap_or_default();
        self.s.sync_drafts(self.s.now);
        self.s.session.workspace.close(&model::workspace::editor_tab_id(&path));
        if self.s.session.workspace.confirm_close.is_none() {
            return;
        }
        if save {
            self.s.session.workspace.save_and_close();
            self.s.session.workspace.requests.pop();
            self.mark(file, &[Fate::Typed], Fate::Asked);
            self.refused.remove(&file);
            self.leaving.insert(file);
            self.s.save_and_close(path);
            return;
        }
        self.s.session.workspace.discard_and_close();
        self.leaving.remove(&file);
        // Only what neither the disk nor a request has can still be kept off the disk.
        let sent: String = self.wire.iter().filter_map(|request| match request {
            Request::Write { content, .. } => Some(content.as_str()),
            _ => None,
        }).chain(self.disk.values().map(String::as_str)).collect();
        for letter in text.chars() {
            if let Some((_, fate)) = self.letters.get_mut(&letter) {
                *fate = if sent.contains(letter) { Fate::Unknown } else { Fate::Discarded };
            }
        }
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Type(file) => {
                let path = self.path(*file);
                let next = char::from_u32('一' as u32 + self.letters.len() as u32).expect("a letter");
                if self.text(*file).is_some() && !self.s.session.editors.docs.docs[&path].read_only() {
                    let end = Mods { ctrl: true, cmd: true, ..Mods::default() };
                    self.s.session.editors.key(&path, &KeyEvent { key: Key::End, mods: end });
                    self.s.session.editors.key(&path, &KeyEvent { key: Key::Text(next.to_string()), mods: Mods::default() });
                    self.letters.insert(next, (*file, Fate::Typed));
                }
            }
            Step::Save(file) => {
                if self.text(*file).is_some() {
                    self.mark(*file, &[Fate::Typed], Fate::Asked);
                    self.refused.remove(file);
                    let path = self.path(*file);
                    self.s.session.editors.save(&path);
                }
            }
            Step::Open(file) => {
                let path = self.path(*file);
                self.leaving.remove(file);
                self.s.open_file(&path);
            }
            Step::Discard(file) => self.close(*file, false),
            Step::SaveAndClose(file) => self.close(*file, true),
            Step::Rename => {
                if self.s.session.editor_host.renames.is_empty() {
                    let [from, to] = [self.folder, 1 - self.folder].map(|folder| FOLDERS[folder].to_owned());
                    self.s.session.explorer.effects.push(ExplorerEffect::Run(ExplorerOp::Rename { from, to }));
                    self.s.run_explorer_effects();
                }
            }
            Step::Answer { which, ok } => {
                // Requests for the same file are carried out in the order they were sent.
                let first = |at: &usize| !self.wire.iter().take(*at).any(|earlier| earlier.touches(&self.wire[*at]));
                let ready: Vec<usize> = (0..self.wire.len()).filter(first).collect();
                if !ready.is_empty() {
                    self.answer(ready[which.index(ready.len())], *ok)?;
                }
            }
            Step::Wait(tenths) => self.s.now += f64::from(*tenths) / 10.0,
        }
        self.end_frame()
    }

    /// What the app does on every frame, in its order.
    fn end_frame(&mut self) -> Result<(), TestCaseError> {
        self.s.run_editor_effects();
        self.s.sync_drafts(self.s.now);
        self.s.sync_editors();
        self.s.auto_save_tick(self.s.now);
        self.collect()?;
        self.check()
    }

    /// Every letter that wasn't discarded is in its file's buffer or on its way.
    fn check(&self) -> Result<(), TestCaseError> {
        for (letter, (file, fate)) in &self.letters {
            if matches!(fate, Fate::Discarded | Fate::Unknown) {
                continue;
            }
            let kept = self.text(*file).is_some_and(|text| text.contains(*letter));
            let own = |path: &str, text: &str| Self::file_of(path) == *file && text.contains(*letter);
            let sent = self.wire.iter().any(|request| matches!(request, Request::Write { path, content, .. } if own(path, content)));
            let stored = self.disk.iter().any(|(path, text)| own(path, text));
            prop_assert!(kept || sent || stored, "{letter} of {} is lost", NAMES[*file]);
        }
        Ok(())
    }

    /// The host answers everything, and time passes.
    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..40 {
            if self.wire.is_empty() {
                self.step(&Step::Wait(20))?;
            } else {
                self.answer(0, true)?;
                self.end_frame()?;
            }
        }
        prop_assert!(self.wire.is_empty(), "still busy: {:?}", self.wire);
        Ok(())
    }
}

fn run(auto_save: bool, steps: &[Step]) -> Result<(), TestCaseError> {
    let mut world = World::new(auto_save);
    for file in 0..NAMES.len() {
        world.step(&Step::Open(file))?;
    }
    for step in steps {
        world.step(step)?;
    }
    world.settle()?;
    for file in 0..NAMES.len() {
        let path = world.path(file);
        let doc = world.s.session.editors.docs.docs.get(&path);
        prop_assert!(doc.is_none_or(|doc| doc.load == Load::Ready), "{path} never opened");
        prop_assert!(!auto_save || doc.is_none_or(|doc| !doc.is_dirty()), "auto save left {path} unsaved");
        prop_assert!(doc.is_none() || !world.leaving.contains(&file), "{path} is saved, but its tab is still open");
        let disk = &world.disk[&path];
        let clean = doc.filter(|doc| !doc.is_dirty() && doc.draft_conflict.is_none());
        prop_assert!(clean.is_none_or(|doc| doc.editor.text() == *disk), "{path} looks saved, but isn't");
        for (letter, (of, fate)) in &world.letters {
            if *of == file && *fate == Fate::Asked && !world.refused.contains(&file) {
                prop_assert!(disk.contains(*letter), "{letter} was saved, but {path} holds {disk}");
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// Whatever the user does while saves, reads and a rename are on the wire: what was typed
    /// stays in the buffer until it is on its way to the disk, what was saved gets there, and
    /// what was closed without saving never does.
    #[test]
    fn typed_text_is_never_lost_and_discarded_text_is_never_written(
        auto_save: bool,
        steps in prop::collection::vec(step(), 1..40),
    ) {
        run(auto_save, &steps)?;
    }
}

#[test]
fn a_file_reopened_while_its_save_is_on_the_way_shows_what_was_saved() {
    let mut world = World::new(true);
    let b = 1;
    for step in [Step::Open(0), Step::Open(b), Step::Discard(b), Step::Open(b)] {
        world.step(&step).expect("two reads of b are on the way");
    }
    world.answer(1, true).expect("the first one");
    for step in [Step::Type(b), Step::Wait(10), Step::Discard(b), Step::Open(b)] {
        world.step(&step).expect("auto save wrote, and b is open again");
    }
    world.settle().expect("the host answers everything");
    let path = world.path(b);
    assert_eq!(world.text(b).as_deref(), Some(world.disk[&path].as_str()));
    let doc = &world.s.session.editors.docs.docs[&path];
    assert!(!doc.is_dirty() && !doc.external_conflict);
}

#[test]
fn a_reopened_file_that_a_rename_moves_is_read_again_where_it_went() {
    let mut world = World::new(false);
    let b = 1;
    for step in [Step::Open(0), Step::Open(b), Step::Discard(b), Step::Open(b)] {
        world.step(&step).expect("two reads of b are on the way");
    }
    world.answer(1, true).expect("the first one");
    for step in [Step::Type(b), Step::Save(b), Step::Rename, Step::Discard(b), Step::Open(b)] {
        world.step(&step).expect("b is open again, with its save and a rename on the way");
    }
    world.settle().expect("the host answers everything");
    let path = world.path(b);
    assert_eq!(world.text(b).as_deref(), Some(world.disk[&path].as_str()));
}
