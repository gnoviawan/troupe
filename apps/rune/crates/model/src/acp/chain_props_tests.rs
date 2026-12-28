//! Property tests for folding a switched conversation into one rail row, from d81e8d86c
//! (#2704) (#3012, P1.2p).
//!
//! An in-chat agent switch starts a new session that `continuedFrom` the old one. The rail
//! shows the chain as one row. The sessions here are any mix of chains, forks (two sessions
//! continuing the same one), cycles, self-links and links to sessions not listed.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, json};

use super::fold_rows;
use crate::acp::types::Object;

const IDS: [&str; 6] = ["s0", "s1", "s2", "s3", "s4", "s5"];

#[derive(Clone, Debug)]
struct Session {
    id: &'static str,
    /// `continuedFrom`: another listed session, itself, an unlisted one, or none.
    from: Option<&'static str>,
    created_at: Option<u8>,
}

fn sessions() -> impl Strategy<Value = Vec<Session>> {
    proptest::sample::subsequence(&IDS[..], 0..=IDS.len())
        .prop_shuffle()
        .prop_flat_map(|ids| {
            let n = ids.len();
            let link = proptest::option::of(select(
                &["s0", "s1", "s2", "s3", "s4", "s5", "gone", ""][..],
            ));
            (
                Just(ids),
                proptest::collection::vec((link, proptest::option::of(0u8..4)), n),
            )
        })
        .prop_map(|(ids, fields)| {
            ids.into_iter()
                .zip(fields)
                .map(|(id, (from, created_at))| Session {
                    id,
                    from,
                    created_at,
                })
                .collect()
        })
}

fn entries(sessions: &[Session]) -> Vec<Object> {
    sessions
        .iter()
        .map(|s| {
            let mut o = Map::new();
            o.insert("id".into(), json!(s.id));
            if let Some(from) = s.from {
                o.insert("continuedFrom".into(), json!(from));
            }
            if let Some(at) = s.created_at {
                o.insert("createdAt".into(), json!(at));
            }
            o
        })
        .collect()
}

proptest! {
    /// From d81e8d86c (#2704): a switched conversation shows as one rail row. Every session
    /// is in exactly one row, so no chat is lost or shown twice. A row ends with its own
    /// session, which is listed, and each session in it continues the one before. Rows come
    /// in the order their sessions are listed.
    #[test]
    fn every_session_is_in_exactly_one_row(sessions in sessions()) {
        let rows = fold_rows(&entries(&sessions));
        let from: BTreeMap<&str, Option<&str>> = sessions.iter().map(|s| (s.id, s.from)).collect();

        let mut seen: Vec<&str> = rows.iter().flatten().map(String::as_str).collect();
        seen.sort_unstable();
        let mut want: Vec<&str> = sessions.iter().map(|s| s.id).collect();
        want.sort_unstable();
        prop_assert_eq!(seen, want, "rows {:?}", rows);

        for row in &rows {
            prop_assert!(!row.is_empty());
            for pair in row.windows(2) {
                prop_assert_eq!(from[pair[1].as_str()], Some(pair[0].as_str()), "row {:?}", row);
            }
        }
        let order: Vec<&str> = rows.iter().filter_map(|r| r.last()).map(String::as_str).collect();
        let listed: Vec<&str> = sessions.iter().map(|s| s.id).filter(|id| order.contains(id)).collect();
        prop_assert_eq!(order, listed);
    }

    /// A plain chain, each session continuing the one before with no fork or loop, is one
    /// row holding the whole chain, oldest first, whatever order the sessions are listed in.
    #[test]
    fn a_plain_chain_is_one_row(len in 1usize..=IDS.len(), order in Just((0..IDS.len()).collect::<Vec<usize>>()).prop_shuffle()) {
        let chain: Vec<Session> = (0..len)
            .map(|i| Session { id: IDS[i], from: i.checked_sub(1).map(|p| IDS[p]), created_at: u8::try_from(i).ok() })
            .collect();
        let listed: Vec<Session> = order.iter().filter(|&&i| i < len).map(|&i| chain[i].clone()).collect();
        let rows = fold_rows(&entries(&listed));
        let whole: Vec<String> = IDS[..len].iter().map(|s| (*s).to_owned()).collect();
        prop_assert_eq!(rows, vec![whole]);
    }

    /// A `continuedFrom` that names the session itself, a session not listed, or nothing
    /// links nothing: the rows are the same as with no `continuedFrom` at all.
    #[test]
    fn a_link_to_itself_or_to_no_listed_session_is_no_link(sessions in sessions()) {
        let listed: Vec<&str> = sessions.iter().map(|s| s.id).collect();
        let plain: Vec<Session> = sessions
            .iter()
            .map(|s| Session {
                from: s.from.filter(|from| *from != s.id && listed.contains(from)),
                ..s.clone()
            })
            .collect();
        prop_assert_eq!(fold_rows(&entries(&sessions)), fold_rows(&entries(&plain)));
    }
}
