//! The ids of the requests a client sends. The host remembers each id, and answers a second request
//! under it with the first one's outcome. So the rules: the host accepts every id, no two requests
//! share one, whatever the clients are called, and a request keeps its id when it goes out again. If
//! they broke, a command would be refused, be taken for another window's, or run twice.

use std::collections::BTreeSet;

use proptest::prelude::*;
use serde_json::json;
use troupe_protocol::version::MAX_COMMAND_ID_LEN;

use crate::ledger::{Carrier, Ledger};
use crate::machine::{CallId, Config};
use crate::reconnect_tests::config;

/// `is_valid_command_id` of the host (`src-tauri/src/web/command_ledger.rs`).
fn host_accepts(id: &str) -> bool {
    (1..=MAX_COMMAND_ID_LEN).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Names of clients: any text, names around the length that is used as it is, and names that look
/// like the beginning of another client's ids.
fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => ".{0,300}",
        2 => "[a-zA-Z0-9-]{60,68}",
        1 => "[a-zA-Z0-9-]{69,300}",
        1 => "[ab]?",
        3 => "[ab](-[wt][0-2](-[0-2])?){0,2}",
        1 => "_[0-9a-f]{16}",
        1 => "[ab][._ ][ab]?",
    ]
}

type Client = (String, bool, u64);

fn client() -> impl Strategy<Value = Client> {
    (name(), any::<bool>(), prop_oneof![3 => 0..4u64, 1 => any::<u64>()])
}

fn ledger((name, terminal, seed): &Client) -> Ledger<()> {
    let config = Config { client_instance_id: name.clone(), seed: *seed, ..config() };
    Ledger::new(&config, if *terminal { Carrier::Terminal } else { Carrier::Ws })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn no_two_requests_share_an_id_and_the_host_accepts_each(clients in prop::collection::btree_set(client(), 1..5), count in 1..20u64) {
        let mut ids = BTreeSet::new();
        for client in &clients {
            let mut ledger = ledger(client);
            for call in 1..=count {
                prop_assert!(ledger.add(call, (), json!(null), true));
                let id = ledger.get(call).and_then(|call| call.command_id.clone()).expect("an id");
                prop_assert!(host_accepts(&id), "the host refuses {:?} of {:?}", id, client);
                prop_assert!(ids.insert(id.clone()), "{:?} of {:?} is taken", id, client);
            }
        }
    }

    /// The numbers the app gives its calls say nothing about their order.
    #[test]
    fn a_request_goes_out_again_under_its_id_and_in_its_turn(
        calls in prop::collection::hash_set(any::<CallId>(), 1..15),
        sent in prop::collection::vec(any::<bool>(), 15),
        answered in prop::collection::vec(any::<bool>(), 15),
    ) {
        let calls: Vec<CallId> = calls.into_iter().collect();
        let mut ledger = ledger(&("tab".into(), false, 1));
        for call in &calls {
            prop_assert!(ledger.add(*call, (), json!(call), true));
        }
        prop_assert_eq!(ledger.due(0.0), &calls[..]);
        let id = |ledger: &Ledger<()>, call: CallId| ledger.get(call).and_then(|call| call.command_id.clone());
        let before: Vec<_> = calls.iter().map(|call| id(&ledger, *call)).collect();
        for (at, call) in calls.iter().enumerate().filter(|(at, _)| sent[*at]) {
            ledger.mark_sent(*call, format!("r{at}"));
            if answered[at] {
                ledger.take(*call);
            }
        }
        let open = |at: usize| !(sent[at] && answered[at]);
        let waits: Vec<CallId> = (0..calls.len()).filter(|at| !sent[*at]).map(|at| calls[at]).collect();
        prop_assert_eq!(ledger.due(0.0), waits, "what is on the wire waits for its answer");

        prop_assert!(ledger.down().is_empty(), "each of them can go out again");
        let again: Vec<CallId> = (0..calls.len()).filter(|at| open(*at)).map(|at| calls[at]).collect();
        prop_assert_eq!(ledger.due(0.0), again);
        for at in (0..calls.len()).filter(|at| open(*at)) {
            prop_assert_eq!(id(&ledger, calls[at]), before[at].clone(), "another id would run it twice");
        }
    }
}
