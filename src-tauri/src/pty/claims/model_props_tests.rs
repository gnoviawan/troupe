//! A model of the whole terminal claim registry (#3012, P1.3o), around 22ef32b97 (#851):
//! a credential works only for its own terminal, while it is live, from the project it was
//! issued for. Rotating replaces every live credential, revoking stops all of them, and both
//! advance the generation so writes begun under the old one are refused.
//!
//! A run is a random sequence of operations on two terminals, with credentials picked from
//! every one issued so far or forged (empty, wrong, one character too long, cut short). The
//! oracle is a per-terminal model: the live credentials (the primary first), the project
//! binding, the generation and whether the claim is revoked.

use proptest::prelude::*;
use proptest::sample::Index;

use super::TerminalClaimRegistry;

const TERMINALS: [&str; 2] = ["t1", "t2"];
const PROJECTS: [Option<&str>; 3] = [Some("a"), Some("b"), None];
/// The cap on live credentials per terminal: the primary plus seven shared.
const CAP: usize = 8;

#[derive(Clone, Debug)]
enum Cred {
    /// One issued so far, by index into every credential issued in the run.
    Issued(Index),
    Empty,
    /// 64 hex characters nobody was issued.
    Wrong,
    /// An issued credential with one more character: longer than any credential.
    Oversized(Index),
    /// An issued credential without its last character.
    Truncated(Index),
}

#[derive(Clone, Debug)]
enum Op {
    Issue(usize, usize),
    Share(usize, usize),
    Verify(usize, Cred, usize),
    Rotate(usize, Cred, usize),
    Revoke(usize, Cred, usize),
    Remove(usize),
    /// A write that captured the generation `back` changes ago (`None`: the test-only path).
    Write(usize, Option<usize>),
}

fn cred() -> impl Strategy<Value = Cred> {
    prop_oneof![
        8 => any::<Index>().prop_map(Cred::Issued),
        1 => Just(Cred::Empty),
        1 => Just(Cred::Wrong),
        1 => any::<Index>().prop_map(Cred::Oversized),
        1 => any::<Index>().prop_map(Cred::Truncated),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    let t = 0..TERMINALS.len();
    let p = 0..PROJECTS.len();
    prop_oneof![
        2 => (t.clone(), p.clone()).prop_map(|(t, p)| Op::Issue(t, p)),
        3 => (t.clone(), p.clone()).prop_map(|(t, p)| Op::Share(t, p)),
        5 => (t.clone(), cred(), p.clone()).prop_map(|(t, c, p)| Op::Verify(t, c, p)),
        2 => (t.clone(), cred(), p.clone()).prop_map(|(t, c, p)| Op::Rotate(t, c, p)),
        1 => (t.clone(), cred(), p.clone()).prop_map(|(t, c, p)| Op::Revoke(t, c, p)),
        1 => t.clone().prop_map(Op::Remove),
        2 => (t, proptest::option::of(0usize..3)).prop_map(|(t, back)| Op::Write(t, back)),
    ]
}

#[derive(Clone, Debug)]
struct Record {
    live: Vec<String>,
    project: Option<&'static str>,
    generation: u64,
    revoked: bool,
}

/// The documented binding rule: both bound to the same project, or both unbound.
fn binds(bound: Option<&str>, presented: Option<&str>) -> bool {
    match (bound, presented) {
        (Some(bound), Some(presented)) => bound == presented,
        (None, None) => true,
        _ => false,
    }
}

/// Whether `claim` from `project` passes the model's check on `record`.
fn passes(record: Option<&Record>, claim: &str, project: Option<&str>) -> bool {
    record.is_some_and(|r| {
        !r.revoked && binds(r.project, project) && r.live.iter().any(|c| c == claim)
    })
}

fn present(cred: &Cred, issued: &[String]) -> String {
    let pick = |i: &Index| (!issued.is_empty()).then(|| i.get(issued).clone());
    match cred {
        Cred::Issued(i) => pick(i).unwrap_or_default(),
        Cred::Empty => String::new(),
        Cred::Wrong => "0".repeat(64),
        Cred::Oversized(i) => pick(i).map(|c| c + "0").unwrap_or_else(|| "0".repeat(65)),
        Cred::Truncated(i) => pick(i)
            .map(|c| c[..c.len() - 1].to_owned())
            .unwrap_or_default(),
    }
}

proptest! {
    #[test]
    fn the_registry_follows_its_model(ops in proptest::collection::vec(op(), 1..60)) {
        let registry = TerminalClaimRegistry::new();
        let mut model: [Option<Record>; 2] = [None, None];
        // Every generation each terminal has had, newest last, for captured writes.
        let mut generations: [Vec<u64>; 2] = [Vec::new(), Vec::new()];
        let mut issued: Vec<String> = Vec::new();

        for op in ops {
            match &op {
                Op::Issue(t, p) => {
                    let credential = registry.issue(TERMINALS[*t], PROJECTS[*p]);
                    prop_assert_eq!(credential.len(), 64);
                    prop_assert!(credential.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
                    prop_assert!(!issued.contains(&credential), "a credential was issued twice");
                    model[*t] = Some(Record { live: vec![credential.clone()], project: PROJECTS[*p], generation: 0, revoked: false });
                    generations[*t].push(0);
                    issued.push(credential);
                }
                Op::Share(t, p) => {
                    let result = registry.issue_shared(TERMINALS[*t], PROJECTS[*p]);
                    let allowed = model[*t].as_ref().is_some_and(|r| !r.revoked && binds(r.project, PROJECTS[*p]));
                    prop_assert_eq!(result.is_ok(), allowed, "{:?}", op);
                    if let Ok(credential) = result {
                        let record = model[*t].as_mut().expect("allowed");
                        if record.live.len() >= CAP {
                            record.live.remove(1);
                        }
                        record.live.push(credential.clone());
                        issued.push(credential);
                    }
                }
                Op::Verify(t, c, p) => {
                    let claim = present(c, &issued);
                    prop_assert_eq!(
                        registry.verify(TERMINALS[*t], &claim, PROJECTS[*p]).is_ok(),
                        passes(model[*t].as_ref(), &claim, PROJECTS[*p]),
                        "{:?}", op
                    );
                }
                Op::Rotate(t, c, p) => {
                    let claim = present(c, &issued);
                    let result = registry.rotate(TERMINALS[*t], &claim, PROJECTS[*p]);
                    prop_assert_eq!(result.is_ok(), passes(model[*t].as_ref(), &claim, PROJECTS[*p]), "{:?}", op);
                    if let Ok(credential) = result {
                        let record = model[*t].as_mut().expect("passed");
                        record.live = vec![credential.clone()];
                        record.generation += 1;
                        generations[*t].push(record.generation);
                        issued.push(credential);
                    }
                }
                Op::Revoke(t, c, p) => {
                    let claim = present(c, &issued);
                    let result = registry.revoke(TERMINALS[*t], &claim, PROJECTS[*p]);
                    prop_assert_eq!(result.is_ok(), passes(model[*t].as_ref(), &claim, PROJECTS[*p]), "{:?}", op);
                    if result.is_ok() {
                        let record = model[*t].as_mut().expect("passed");
                        record.revoked = true;
                        record.generation += 1;
                        generations[*t].push(record.generation);
                    }
                }
                Op::Remove(t) => {
                    registry.remove(TERMINALS[*t]);
                    model[*t] = None;
                }
                Op::Write(t, back) => {
                    let captured = match back {
                        None => None,
                        Some(back) => match generations[*t].len().checked_sub(1 + back) {
                            Some(i) => Some(generations[*t][i]),
                            None => continue,
                        },
                    };
                    let current = model[*t].as_ref().map(|r| r.generation);
                    // A removed terminal lets the write through to fail on its own; otherwise
                    // the captured generation must be the current one.
                    let holds = match (captured, current) {
                        (_, None) | (None, _) => true,
                        (Some(captured), Some(current)) => captured == current,
                    };
                    // The write runs only when the generation holds, not run and then discarded.
                    let mut ran = false;
                    let answer = registry.with_matching_generation(TERMINALS[*t], captured, || ran = true);
                    prop_assert_eq!(answer.is_some(), holds, "{:?}", op);
                    prop_assert_eq!(ran, holds, "the write ran: {:?}", op);
                }
            }
            for (t, terminal) in TERMINALS.iter().enumerate() {
                let record = model[t].as_ref();
                prop_assert_eq!(registry.generation(terminal), record.map(|r| r.generation), "{} after {:?}", terminal, op);
                prop_assert_eq!(registry.holder_count(terminal), record.map_or(0, |r| r.live.len()), "{} after {:?}", terminal, op);
            }
        }
    }

    /// No live credential works on the other terminal, from any project.
    #[test]
    fn a_credential_never_opens_another_terminal(p in 0..PROJECTS.len(), q in 0..PROJECTS.len(), share in any::<bool>()) {
        let registry = TerminalClaimRegistry::new();
        let mut credential = registry.issue("t1", PROJECTS[p]);
        registry.issue("t2", PROJECTS[p]);
        if share {
            credential = registry.issue_shared("t1", PROJECTS[p]).expect("own project");
        }
        prop_assert!(registry.verify("t1", &credential, PROJECTS[p]).is_ok());
        prop_assert!(registry.verify("t2", &credential, PROJECTS[q]).is_err());
        prop_assert!(registry.rotate("t2", &credential, PROJECTS[q]).is_err());
        prop_assert!(registry.revoke("t2", &credential, PROJECTS[q]).is_err());
    }
}
