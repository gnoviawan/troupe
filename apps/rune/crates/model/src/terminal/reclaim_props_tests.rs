//! Property for two windows that show the same terminal and replace each other's claim. The test plays the host as
//! `src-tauri/src/pty` does it: a claim given out while nobody is attached replaces all others, else it is one more.

use std::collections::{BTreeSet, VecDeque};

use proptest::prelude::*;

use super::*;

const ID: &str = "pty-1";

#[derive(Debug)]
enum Request {
    Attach(String),
    List(u64),
}

struct Window {
    terminals: Terminals,
    sent: VecDeque<Request>,
    online: bool,
    shown: bool,
    attached: bool,
    claim: String,
    asked: usize,
    /// What the user or the connection did that allows one more ask.
    reasons: usize,
}

#[derive(Clone, Debug)]
enum Step {
    /// A window starts anew with the saved tabs, and is given a claim for each before anything else.
    Start(usize),
    /// The connection of a window is lost, or it comes back.
    Link(usize),
    /// The user looks at the terminal in a window, or away from it.
    Look(usize),
    Use(usize),
    /// The host answers the next request of a window.
    Answer(usize),
}

struct World {
    windows: [Window; 2],
    /// The claims that are valid.
    claims: Vec<String>,
    given: u64,
}

fn found(claim: &str) -> Spawned {
    Spawned { id: ID.into(), shell: "sh".into(), cwd: "/".into(), pid: 1, cols: 80, rows: 24, claim: claim.into() }
}

fn holding(claim: &str) -> Terminals {
    let mut terminals = Terminals::default();
    terminals.spawn(0, "p", None);
    terminals.spawned(0, found(claim));
    terminals
}

impl World {
    /// `list_preserved`: a claim that others keep theirs beside only while someone is attached.
    fn give(&mut self) -> String {
        if !self.windows.iter().any(|window| window.attached) {
            self.claims.clear();
        }
        self.given += 1;
        self.claims.push(format!("claim {}", self.given));
        self.claims.last().unwrap().clone()
    }

    fn new() -> Self {
        let window = || Window {
            terminals: holding("first"),
            sent: VecDeque::new(),
            online: false,
            shown: true,
            attached: false,
            claim: "first".into(),
            asked: 0,
            reasons: 0,
        };
        Self { windows: [window(), window()], claims: vec!["first".into()], given: 0 }
    }

    /// The app's poll in a window.
    fn poll(&mut self, w: usize) {
        let window = &mut self.windows[w];
        let shown: BTreeSet<String> = window.shown.then(|| ID.to_owned()).into_iter().collect();
        for (id, project) in window.terminals.to_reclaim(&shown) {
            assert!(window.shown, "nobody looks at it");
            assert_eq!((id.as_str(), project.as_str()), (ID, "p"));
            window.asked += 1;
            let call = window.asked as u64;
            window.terminals.reclaim(call, ID);
            // Without a link it waits for the next one.
            window.sent.push_back(Request::List(call));
        }
    }

    fn step(&mut self, step: &Step) {
        match *step {
            Step::Start(w) => {
                self.windows[w].attached = false;
                let claim = self.give();
                let window = &mut self.windows[w];
                if !window.online {
                    // What waited for the link goes with the old window: the host was never asked.
                    window.asked -= window.sent.iter().filter(|request| matches!(request, Request::List(_))).count();
                }
                (window.terminals, window.online) = (holding(&claim), true);
                window.sent = VecDeque::from([Request::Attach(claim.clone())]);
                window.claim = claim;
                window.reasons += 1;
            }
            Step::Link(w) => {
                let window = &mut self.windows[w];
                window.online = !window.online;
                if window.online {
                    window.reasons += 1;
                    window.terminals.linked();
                    if window.terminals.get(ID).unwrap().status == Status::Live {
                        window.sent.push_back(Request::Attach(window.claim.clone()));
                    }
                } else {
                    window.attached = false;
                    for request in std::mem::take(&mut window.sent) {
                        if let Request::List(call) = request {
                            window.terminals.reclaim_failed(call);
                        }
                    }
                }
            }
            Step::Look(w) => {
                self.windows[w].shown = !self.windows[w].shown;
                self.windows[w].reasons += 1;
            }
            Step::Use(w) => {
                self.windows[w].terminals.used(ID);
                self.windows[w].reasons += 1;
            }
            Step::Answer(w) => {
                if !self.windows[w].online {
                    return;
                }
                let request = self.windows[w].sent.pop_front();
                let given = if matches!(request, Some(Request::List(_))) { self.give() } else { String::new() };
                let window = &mut self.windows[w];
                match request {
                    None => return,
                    Some(Request::Attach(claim)) if self.claims.contains(&claim) => {
                        window.attached = true;
                        window.terminals.attached(ID);
                    }
                    Some(Request::Attach(_)) => window.terminals.refused(ID, "Unauthorized", Cursor::default()),
                    Some(Request::List(call)) => {
                        let (_, claim, _) = window.terminals.reclaimed(call, Some(found(&given))).expect("it runs");
                        window.claim.clone_from(&claim);
                        window.sent.push_back(Request::Attach(claim));
                    }
                }
            }
        }
        self.poll(0);
        self.poll(1);
    }

    /// The window to answer next so that they get in each other's way the most: an attach that works comes last.
    fn worst(&self) -> usize {
        let works = |window: &Window| match window.sent.front() {
            Some(Request::Attach(claim)) => self.claims.contains(claim),
            Some(Request::List(_)) => false,
            None => true,
        };
        let busy = |w: &usize| self.windows[*w].online && !self.windows[*w].sent.is_empty();
        (0..2).filter(busy).min_by_key(|w| works(&self.windows[*w])).unwrap_or(0)
    }

    fn quiet(&self) -> bool {
        self.windows.iter().all(|window| !window.online || window.sent.is_empty())
    }
}

fn step() -> impl Strategy<Value = Step> {
    let window = || 0..2_usize;
    prop_oneof![
        2 => window().prop_map(Step::Start),
        4 => window().prop_map(Step::Link),
        1 => window().prop_map(Step::Look),
        1 => window().prop_map(Step::Use),
        8 => window().prop_map(Step::Answer),
    ]
}

proptest! {
    /// Two windows with the same tabs must not take a terminal from each other for ever, and none may be left with a dead
    /// terminal that still runs: once the user comes back to it, it works in both.
    #[test]
    fn two_windows_that_replace_each_others_claim_both_get_the_terminal(steps in prop::collection::vec(step(), 1..60)) {
        both_get_it(&steps)?;
    }
}

/// A question that waited for the link while its window was started anew once counted as asked.
#[test]
fn a_window_started_anew_while_offline_gets_the_terminal_too() {
    both_get_it(&[Step::Start(0), Step::Link(1), Step::Answer(1), Step::Start(0), Step::Link(1), Step::Start(1)]).unwrap();
}

fn both_get_it(steps: &[Step]) -> Result<(), TestCaseError> {
    let mut world = World::new();
    for step in steps {
        world.step(step);
    }
    for w in 0..2 {
        if !world.windows[w].online {
            world.step(&Step::Link(w));
        }
        if !world.windows[w].shown {
            world.step(&Step::Look(w));
        }
    }
    let mut answers = 0;
    while !world.quiet() {
        let next = world.worst();
        world.step(&Step::Answer(next));
        answers += 1;
        prop_assert!(answers < 50, "they take it from each other in a loop");
    }
    for w in 0..2 {
        let window = &world.windows[w];
        prop_assert!(window.asked <= window.reasons, "window {} asked {} times for {} reasons", w, window.asked, window.reasons);
    }
    for w in 0..2 {
        world.step(&Step::Use(w));
        while !world.quiet() {
            world.step(&Step::Answer(0));
            world.step(&Step::Answer(1));
        }
        prop_assert!(world.windows[w].attached, "window {} has no output", w);
    }
    prop_assert!(world.windows.iter().all(|window| window.attached), "using it here took it away there");
    Ok(())
}
