//! Each terminal the host lists has a claim record, and no other terminal has one. Without the
//! record nobody gets into a terminal that runs; one too many stays until the host ends.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::*;
use crate::pty::session_protocol::gate_test_support::silent_terminal;

const PROJECT: &str = "a";

#[derive(Clone, Copy, Debug)]
enum Step {
    Start,
    /// A program that ends by itself.
    StartShort,
    StartMissingProgram,
    StartInMissingFolder,
    /// A terminal whose program runs on another host.
    Adopt,
    Kill(usize),
    ForceKill(usize),
    /// A hidden window puts kills off.
    Hide(bool),
    List,
    Reissue(usize),
    Revoke(usize),
    Sweep,
    KillAll,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => Just(Step::Start),
        2 => Just(Step::StartShort),
        2 => Just(Step::StartMissingProgram),
        2 => Just(Step::StartInMissingFolder),
        3 => Just(Step::Adopt),
        3 => any::<usize>().prop_map(Step::Kill),
        2 => any::<usize>().prop_map(Step::ForceKill),
        1 => any::<bool>().prop_map(Step::Hide),
        2 => Just(Step::List),
        1 => any::<usize>().prop_map(Step::Reissue),
        1 => any::<usize>().prop_map(Step::Revoke),
        2 => Just(Step::Sweep),
        1 => Just(Step::KillAll),
    ]
}

fn options(program: &str, args: &[&str]) -> SpawnOptions {
    SpawnOptions {
        project_id: Some(PROJECT.to_string()),
        program: Some(program.to_string()),
        args: Some(args.iter().map(ToString::to_string).collect()),
        ..Default::default()
    }
}

fn listed(manager: &PtyManager) -> BTreeSet<String> {
    manager.terminals.read().keys().cloned().collect()
}

/// Waits until the terminals that were closed are cleaned up.
async fn cleaned_up(manager: &PtyManager) {
    manager.teardown_tasks.close();
    let wait = tokio::time::timeout(Duration::from_secs(20), manager.teardown_tasks.wait());
    wait.await.expect("every closed terminal is cleaned up");
    manager.teardown_tasks.reopen();
}

/// The terminals, each with a claim that opens it or none, and what keeps the adopted ones open.
#[derive(Default)]
struct World {
    claims: Vec<(String, String)>,
    pipes: HashMap<String, std::io::PipeWriter>,
}

impl World {
    fn pick(&self, at: usize) -> Option<(String, String)> {
        (!self.claims.is_empty()).then(|| self.claims[at % self.claims.len()].clone())
    }

    async fn step(&mut self, manager: &PtyManager, step: Step) -> Result<(), TestCaseError> {
        match step {
            Step::Start | Step::StartShort => {
                let options = if matches!(step, Step::Start) { options("sleep", &["300"]) } else { options("true", &[]) };
                let spawned = manager.spawn(options, None).await.expect("a terminal starts");
                self.claims.push((spawned.info.id, spawned.claim));
            }
            Step::StartMissingProgram => {
                let refused = manager.spawn(options("troupe-no-such-program", &[]), None).await;
                prop_assert!(refused.is_err(), "nothing to run");
            }
            Step::StartInMissingFolder => {
                let options = SpawnOptions { cwd: Some("/troupe-no-such-folder".into()), ..options("sleep", &["300"]) };
                prop_assert!(manager.spawn(options, None).await.is_err(), "nowhere to run");
            }
            Step::Adopt => {
                let (spawned, pipe) = silent_terminal(manager).await;
                self.pipes.insert(spawned.info.id.clone(), pipe);
                self.claims.push((spawned.info.id, spawned.claim));
            }
            Step::Kill(at) | Step::ForceKill(at) => {
                let Some((id, _)) = self.pick(at) else { return Ok(()) };
                let there = listed(manager).contains(&id);
                let deferred = matches!(step, Step::Kill(_)) && manager.is_hidden();
                if !deferred {
                    self.pipes.remove(&id);
                }
                let result = if matches!(step, Step::Kill(_)) { manager.kill(&id).await } else { manager.force_kill(&id).await };
                prop_assert_eq!(result.is_ok(), there || deferred);
                prop_assert_eq!(listed(manager).contains(&id), there && deferred);
            }
            Step::Hide(hidden) => manager.set_hidden(hidden),
            Step::List => {
                for terminal in manager.list_preserved(PROJECT, None) {
                    let claim = terminal.claim.expect("nobody is attached, so the claim is new");
                    let known = self.claims.iter_mut().find(|(id, _)| *id == terminal.info.id);
                    known.expect("a terminal that was started").1 = claim;
                }
            }
            Step::Reissue(at) => {
                let Some((id, _)) = self.pick(at) else { return Ok(()) };
                if let Some(claim) = manager.reissue_unbound_claim(&id) {
                    prop_assert!(listed(manager).contains(&id));
                    self.claims.retain(|(known, _)| *known != id);
                    self.claims.push((id, claim));
                }
            }
            Step::Revoke(at) => {
                if let Some((id, claim)) = self.pick(at) {
                    let _ = manager.revoke_claim(&id, &claim);
                }
            }
            Step::Sweep => {
                manager.exit_sweep().remove_expired(Duration::ZERO).await;
            }
            Step::KillAll => {
                self.pipes.clear();
                manager.kill_all().await;
            }
        }
        cleaned_up(manager).await;
        prop_assert_eq!(manager.claims.terminals_for_test(), listed(manager), "after {:?}", step);
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn exactly_the_listed_terminals_have_a_claim_record(steps in prop::collection::vec(step(), 1..14)) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let manager = crate::web::test_pty_manager();
            let mut world = World::default();
            for step in steps {
                world.step(&manager, step).await?;
            }
            world.pipes.clear();
            manager.kill_all().await;
            prop_assert_eq!(manager.claims.terminals_for_test(), BTreeSet::new());
            Ok::<_, TestCaseError>(())
        })?;
    }
}

/// A phone asks for the project's terminals in the moment one is closed. It must not leave a new
/// record for a terminal that is gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_list_made_while_a_terminal_closes_leaves_no_record() {
    let manager = crate::web::test_pty_manager();
    let spawned = manager.spawn(options("sleep", &["300"]), None).await.expect("spawn");
    let instance = manager.get(&spawned.info.id).expect("tracked");
    // The list waits for the size, after it has found the terminal.
    let size = instance.cols.write();
    let holders = Arc::strong_count(&instance);
    let (lister, answered) = (Arc::clone(&manager), std::sync::mpsc::channel());
    let listing = std::thread::spawn(move || {
        let _ = answered.0.send(lister.list_preserved(PROJECT, None).len());
    });
    while Arc::strong_count(&instance) == holders {
        std::thread::sleep(Duration::from_millis(1));
    }
    // The guard may not be held over an await on this thread, so another one closes the terminal.
    let (closer, id, handle) = (Arc::clone(&manager), spawned.info.id.clone(), tokio::runtime::Handle::current());
    let closing = std::thread::spawn(move || {
        handle.block_on(async {
            closer.force_kill(&id).await.expect("it closes");
            cleaned_up(&closer).await;
        });
    });
    closing.join().expect("closed");
    drop(size);
    listing.join().expect("listed");
    assert_eq!(answered.1.recv(), Ok(0), "a closed terminal is not offered");
    assert_eq!(manager.claims.terminals_for_test(), BTreeSet::new());
    assert_eq!(manager.issue_claim(&instance), None, "nor does it get a claim later");
    assert_eq!(manager.claims.terminals_for_test(), BTreeSet::new());
}
