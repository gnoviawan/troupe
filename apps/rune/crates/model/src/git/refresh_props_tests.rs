//! The Git panel's cache against a repository whose host answers in any order: once everything
//! has settled, the cache holds what the repository holds. A list from before a write never comes
//! back once the write was answered.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};

use super::{Call, Effect, Event, Failure, State, TaskId, step};

const CWD: &str = "/p";
const FILES: [&str; 2] = ["a.rs", "b.rs"];

/// What a write changes, and what its refresh must bring.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Part {
    Status,
    Context,
    Stat,
    Stashes,
    Branches,
    Diff(usize),
}

#[derive(Clone, Copy, Debug)]
enum Write {
    Stage { both: bool },
    Unstage { both: bool },
    Discard,
    Commit,
    Push,
    StashSave,
    StashPop,
    StashDrop,
    Switch,
    Create,
}

#[derive(Clone, Debug)]
enum Op {
    /// A write; the panel allows one at a time.
    Write(Write),
    /// The poll, or the panel opens.
    Refresh,
    ReadLists,
    ReadDiff(usize),
    /// The host carries out one of the calls it has; its answer is on the way.
    Run { which: Index, ok: bool },
    /// One of the answers on the way arrives.
    Arrive(Index),
    /// Seconds pass.
    Wait(u8),
}

fn op() -> impl Strategy<Value = Op> {
    let write = prop_oneof![
        any::<bool>().prop_map(|both| Write::Stage { both }),
        any::<bool>().prop_map(|both| Write::Unstage { both }),
        Just(Write::Discard),
        Just(Write::Commit),
        Just(Write::Push),
        Just(Write::StashSave),
        Just(Write::StashPop),
        Just(Write::StashDrop),
        Just(Write::Switch),
        Just(Write::Create),
    ];
    prop_oneof![
        3 => write.prop_map(Op::Write),
        1 => Just(Op::Refresh),
        2 => Just(Op::ReadLists),
        1 => (0..2usize).prop_map(Op::ReadDiff),
        8 => (any::<Index>(), prop::bool::weighted(0.9)).prop_map(|(which, ok)| Op::Run { which, ok }),
        8 => any::<Index>().prop_map(Op::Arrive),
        1 => (1..40u8).prop_map(Op::Wait),
    ]
}

#[derive(Default)]
struct World {
    state: State,
    now: f64,
    /// How often each part of the repository changed.
    repo: BTreeMap<Part, u32>,
    calls: Vec<(TaskId, Call)>,
    answers: Vec<(TaskId, Result<Value, Failure>)>,
    writing: Option<TaskId>,
    due: Vec<f64>,
    /// The version of the stash and branch lists the write on its way made.
    made: Option<[u32; 2]>,
    /// The version the last answered write made, and what was shown wrongly since.
    floor: [u32; 2],
    went_back: Option<String>,
}

impl World {
    fn event(&mut self, event: Event) -> Option<TaskId> {
        let step = step(&mut self.state, event, self.now);
        for effect in step.effects {
            match effect {
                Effect::Call { task, call } => self.calls.push((task, call)),
                Effect::Settled { task, .. } if self.writing == Some(task) => self.writing = None,
                Effect::ScheduleDiffStat { at, .. } => self.due.push(at),
                _ => {}
            }
        }
        step.task
    }

    fn at(&self, part: Part) -> u32 {
        self.repo.get(&part).copied().unwrap_or(0)
    }

    /// The host carries out `call`.
    fn run(&mut self, call: &Call, ok: bool) -> Result<Value, Failure> {
        use Part as P;
        let file = |path: &str| P::Diff(FILES.iter().position(|file| *file == path).expect("a file"));
        let version = |part| self.at(part);
        let changes = match call {
            Call::Status { .. } => return Ok(json!([{ "path": format!("v{}", version(P::Status)), "status": "modified", "staged": false }])),
            Call::CommitContext { .. } => {
                return Ok(json!({
                    "branch": "main", "hasUpstream": true, "ahead": version(P::Context), "behind": 0, "stagedCount": 1,
                    "hasHead": true, "lastSubject": "", "lastBody": "",
                }));
            }
            Call::Head { .. } => return Ok(json!([{ "hash": "abc" }])),
            Call::DiffStat { .. } => return Ok(json!({ "added": version(P::Stat), "removed": 0 })),
            Call::Diff { path, .. } => return Ok(json!(format!("v{}", version(file(path))))),
            Call::StashList { .. } => return Ok(json!([{ "index": 0, "name": "stash@{0}", "message": format!("v{}", version(P::Stashes)) }])),
            Call::BranchList { .. } => return Ok(json!([format!("v{}", version(P::Branches))])),
            Call::Stage { path, .. } | Call::Unstage { path, .. } | Call::Discard { path, .. } => vec![P::Status, P::Context, P::Stat, file(path)],
            Call::Commit { .. } | Call::Push { .. } => vec![P::Status, P::Context, P::Stat],
            Call::StashSave { .. } | Call::StashApply { .. } | Call::StashPop { .. } => vec![P::Status, P::Context, P::Stat, P::Stashes],
            Call::StashDrop { .. } => vec![P::Stashes],
            Call::BranchSwitch { .. } | Call::CreateBranch { .. } => vec![P::Status, P::Context, P::Stat, P::Branches],
            Call::StageHunk { .. } | Call::UnstageHunk { .. } => unreachable!("not asked for"),
        };
        if !ok {
            return Err(Failure::new("refused"));
        }
        for part in changes {
            *self.repo.entry(part).or_default() += 1;
        }
        self.made = Some([self.at(P::Stashes), self.at(P::Branches)]);
        Ok(Value::Null)
    }

    /// The versions of the stash and branch lists on screen.
    fn lists(&self) -> [Option<u32>; 2] {
        let version = |text: &str| text[1..].parse().expect("a version");
        [self.state.stashes(CWD).first().map(|s| version(&s.message)), self.state.branches(CWD).first().map(|b| version(b))]
    }

    fn arrive(&mut self, task: TaskId, answer: Result<Value, Failure>) {
        if answer == Ok(Value::Null)
            && let Some(made) = self.made.take()
        {
            self.floor = made;
        }
        let before = self.lists();
        self.event(Event::Reply(task, answer));
        for (at, now) in self.lists().into_iter().enumerate() {
            if now != before[at] && now.is_some_and(|now| now < self.floor[at]) {
                self.went_back = Some(format!("list {at} shows {now:?} after a write made {:?}", self.floor));
            }
        }
    }

    fn op(&mut self, op: &Op) {
        match op {
            Op::Write(write) => {
                if self.writing.is_some() {
                    return;
                }
                let paths = |both: bool| FILES[..if both { 2 } else { 1 }].iter().map(|file| (*file).to_owned()).collect();
                let cwd = CWD.to_owned();
                let event = match write {
                    Write::Stage { both } => Event::StageFiles(cwd, paths(*both)),
                    Write::Unstage { both } => Event::UnstageFiles(cwd, paths(*both)),
                    Write::Discard => Event::DiscardFiles(cwd, paths(true)),
                    Write::Commit => Event::Commit(cwd, "s".into(), String::new(), false),
                    Write::Push => Event::Push(cwd),
                    Write::StashSave => Event::StashSave(cwd, None, None),
                    Write::StashPop => Event::StashPop(cwd, 0),
                    Write::StashDrop => Event::StashDrop(cwd, 0),
                    Write::Switch => Event::BranchSwitch(cwd, "other".into()),
                    Write::Create => Event::BranchCreate(cwd, "new".into()),
                };
                self.writing = self.event(event);
            }
            Op::Refresh => drop(self.event(Event::RefreshWorkingCopy(CWD.into()))),
            Op::ReadLists => {
                self.event(Event::FetchStashes(CWD.into()));
                self.event(Event::FetchBranches(CWD.into()));
            }
            Op::ReadDiff(file) => drop(self.event(Event::FetchDiff(CWD.into(), FILES[*file].into(), false, None))),
            Op::Run { which, ok } => {
                if !self.calls.is_empty() {
                    let (task, call) = self.calls.remove(which.index(self.calls.len()));
                    let answer = self.run(&call, *ok);
                    self.answers.push((task, answer));
                }
            }
            Op::Arrive(which) => {
                if !self.answers.is_empty() {
                    let (task, answer) = self.answers.remove(which.index(self.answers.len()));
                    self.arrive(task, answer);
                }
            }
            Op::Wait(seconds) => {
                self.now += f64::from(*seconds) * 1000.0;
                let now = self.now;
                let ready = self.due.iter().filter(|at| **at <= now).count();
                self.due.retain(|at| *at > now);
                for _ in 0..ready {
                    self.event(Event::DiffStatDue(CWD.into()));
                }
            }
        }
    }

    fn settled(&self) -> bool {
        self.calls.is_empty() && self.answers.is_empty() && self.due.is_empty()
    }

    fn check(&self) -> Result<(), TestCaseError> {
        prop_assert_eq!(&self.went_back, &None);
        let shown = |part| format!("v{}", self.at(part));
        let state = &self.state;
        prop_assert_eq!(&state.statuses(CWD)[0].path, &shown(Part::Status), "the changed files");
        prop_assert_eq!(state.commit_context(CWD).expect("a context").ahead, self.at(Part::Context), "the branch state");
        prop_assert_eq!(state.diff_stat(CWD).expect("a stat").added, self.at(Part::Stat), "the line counts");
        prop_assert_eq!(&state.stashes(CWD)[0].message, &shown(Part::Stashes), "the stashes");
        prop_assert_eq!(&state.branches(CWD)[0], &shown(Part::Branches), "the branches");
        for (at, file) in FILES.iter().enumerate() {
            if let Some(diff) = state.diff(CWD, file, false) {
                prop_assert_eq!(diff, shown(Part::Diff(at)), "the diff of {}", file);
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// Whatever is written and read, and in whatever order the answers come: in the end the
    /// panel shows the repository as it is.
    #[test]
    fn the_panel_ends_up_with_what_the_repository_holds(ops in prop::collection::vec(op(), 1..60)) {
        let mut world = World::default();
        world.event(Event::WatchDiffStat(CWD.into()));
        world.op(&Op::Refresh);
        world.op(&Op::ReadLists);
        for op in &ops {
            world.op(op);
        }
        // Answers still out arrive newest first.
        while !world.settled() {
            while let Some((task, call)) = world.calls.pop() {
                let answer = world.run(&call, true);
                world.answers.push((task, answer));
            }
            if let Some((task, answer)) = world.answers.pop() {
                world.arrive(task, answer);
            } else {
                world.op(&Op::Wait(31));
            }
        }
        world.check()?;
    }
}

/// Two reads of one list: the newer one fails, and the older answer comes last.
#[test]
fn an_older_answer_counts_when_the_newer_read_failed() {
    let mut world = World::default();
    world.op(&Op::ReadLists);
    world.op(&Op::ReadLists);
    world.repo.insert(Part::Stashes, 1);
    world.repo.insert(Part::Branches, 1);
    let calls = std::mem::take(&mut world.calls);
    let (older, newer) = calls.split_at(2);
    for (task, _) in newer {
        world.event(Event::Reply(*task, Err(Failure::new("no"))));
    }
    for (task, call) in older {
        let answer = world.run(call, true);
        world.event(Event::Reply(*task, answer));
    }
    assert_eq!(world.state.stashes(CWD)[0].message, "v1");
    assert_eq!(world.state.branches(CWD), ["v1"]);
}
