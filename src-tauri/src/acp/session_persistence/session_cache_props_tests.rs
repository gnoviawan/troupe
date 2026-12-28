//! Model-based property test for the read-through session cache (#3012, P1.3ab), from
//! 98baa325d (#1665): a salvage rewrote a session log but the cached slash-command list
//! survived, and a scan that read the old log could finish afterwards and seed it again. Every
//! forget now bumps the session's generation, a scan seeds only at the generation it started
//! at, and only through the catalog entry the session is still registered under.
//!
//! Random sequences over two sessions register and unregister them, append from the current
//! writer or a stale one, start scans (which take a ticket) and finish them later in any
//! order, forget, and look up. After every step the cache must agree with a model of the
//! documented rules: a seed lands only when no forget of its session ran since its ticket and
//! its catalog entry is still the registered one, and it never replaces an entry; an append
//! lands only from the registered writer, and a stale writer forgets the session instead; a
//! register or unregister drops the session's entry.

use std::collections::HashMap;

use proptest::prelude::*;
use serde_json::json;

use super::session_cache::{test_catalog_entry, CatalogEntry, ScanTicket, SessionCache};
use crate::acp::session_payload::CommandList;

const SESSIONS: [&str; 2] = ["s1", "s2"];

/// A cached value: `0` is "the log holds no list", any other `n` a list with seq `n`.
fn value(n: u8) -> Option<CommandList> {
    (n != 0).then(|| CommandList {
        commands: json!([format!("cmd-{n}")]),
        commands_seq: u64::from(n),
    })
}

#[derive(Clone, Debug)]
enum Op {
    Register(usize),
    Unregister(usize),
    /// An append through the registered entry, or through any entry ever created.
    Append {
        session: usize,
        stale: Option<usize>,
        value: u8,
    },
    /// A scan that looks the session up and, on a miss, takes a ticket and reads `value`
    /// through the registered entry, or through any entry ever created.
    StartScan {
        session: usize,
        stale: Option<usize>,
        value: u8,
    },
    FinishScan(usize),
    Forget(usize),
}

fn op() -> impl Strategy<Value = Op> {
    let session = 0..SESSIONS.len();
    let stale = proptest::option::weighted(0.25, 0usize..8);
    prop_oneof![
        2 => session.clone().prop_map(Op::Register),
        1 => session.clone().prop_map(Op::Unregister),
        3 => (session.clone(), stale.clone(), 0u8..6)
            .prop_map(|(session, stale, value)| Op::Append { session, stale, value }),
        3 => (session.clone(), stale, 0u8..6)
            .prop_map(|(session, stale, value)| Op::StartScan { session, stale, value }),
        3 => (0usize..8).prop_map(Op::FinishScan),
        2 => session.prop_map(Op::Forget),
    ]
}

struct Scan {
    session: usize,
    entry: usize,
    ticket: ScanTicket,
    /// The session's generation in the model when the scan took its ticket.
    generation: u64,
    value: u8,
}

#[derive(Default)]
struct Model {
    entries: HashMap<usize, u8>,
    generations: HashMap<usize, u64>,
    registered: HashMap<usize, usize>,
}

impl Model {
    fn forget(&mut self, session: usize) {
        *self.generations.entry(session).or_default() += 1;
        self.entries.remove(&session);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_cache_follows_the_documented_rules(ops in proptest::collection::vec(op(), 1..40)) {
        let cache: SessionCache<Option<CommandList>> = SessionCache::default();
        let mut catalog: Vec<CatalogEntry> = Vec::new();
        let mut scans: Vec<Scan> = Vec::new();
        let mut model = Model::default();

        for (step, op) in ops.iter().enumerate() {
            // The entry an append or scan goes through, or none when there is nothing to use.
            let through = |model: &Model, catalog: &[CatalogEntry], session: usize, stale: Option<usize>| {
                match stale {
                    Some(k) if !catalog.is_empty() => Some(k % catalog.len()),
                    _ => model.registered.get(&session).copied(),
                }
            };
            match op.clone() {
                Op::Register(session) => {
                    catalog.push(test_catalog_entry(SESSIONS[session]));
                    let idx = catalog.len() - 1;
                    cache.register(SESSIONS[session], &catalog[idx]);
                    model.registered.insert(session, idx);
                    model.entries.remove(&session);
                }
                Op::Unregister(session) => {
                    cache.unregister(SESSIONS[session]);
                    model.registered.remove(&session);
                    model.entries.remove(&session);
                }
                Op::Append { session, stale, value: n } => {
                    let Some(idx) = through(&model, &catalog, session, stale) else { continue };
                    cache.update(SESSIONS[session], &catalog[idx], |cached| *cached = value(n));
                    if model.registered.get(&session) == Some(&idx) {
                        model.entries.insert(session, n);
                    } else {
                        model.forget(session);
                    }
                }
                Op::StartScan { session, stale, value: n } => {
                    let Some(idx) = through(&model, &catalog, session, stale) else { continue };
                    match cache.lookup(SESSIONS[session]) {
                        Ok(_) => prop_assert!(model.entries.contains_key(&session), "step {step}: a hit the model lacks"),
                        Err(ticket) => {
                            prop_assert!(!model.entries.contains_key(&session), "step {step}: a miss the model holds");
                            let generation = model.generations.get(&session).copied().unwrap_or(0);
                            scans.push(Scan { session, entry: idx, ticket, generation, value: n });
                        }
                    }
                }
                Op::FinishScan(i) => {
                    if scans.is_empty() {
                        continue;
                    }
                    let scan = scans.remove(i % scans.len());
                    let seeded = cache.seed(SESSIONS[scan.session], &catalog[scan.entry], scan.ticket, value(scan.value));
                    let current = model.generations.get(&scan.session).copied().unwrap_or(0) == scan.generation;
                    let registered = model.registered.get(&scan.session) == Some(&scan.entry);
                    if current && registered {
                        let kept = *model.entries.entry(scan.session).or_insert(scan.value);
                        prop_assert_eq!(seeded.ok(), Some(value(kept)), "step {}: the seed must land", step);
                    } else {
                        prop_assert_eq!(seeded.err(), Some(value(scan.value)), "step {}: the seed must be refused", step);
                    }
                }
                Op::Forget(session) => {
                    cache.forget(SESSIONS[session]);
                    model.forget(session);
                }
            }
            for (session, id) in SESSIONS.iter().enumerate() {
                let want = model.entries.get(&session).map(|n| value(*n));
                prop_assert_eq!(cache.lookup(id).ok(), want, "step {} after {:?}: session {}", step, op, id);
            }
        }
    }
}
