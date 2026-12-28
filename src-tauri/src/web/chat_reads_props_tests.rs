//! Property for which chats count as read on every surface (#3012, P1.3ay), from 43dc2954e
//! (#1317): a host restart numbers a chat's log from the start again, under a new log epoch.
//! Read markers ignored the epoch, so a marker from before the restart hid new activity, and a
//! late read from before it cleared activity nobody had seen.
//!
//! Two chats grow, start over under a new epoch, are read and are deleted. Reads come from
//! surfaces that know the current epoch, one from before, or none at all (older clients), and
//! may name an event far behind or past the log's end. Nothing is tracked step by step: the
//! marker must follow from the list of reads since the chat was last deleted.

use proptest::prelude::*;

use super::*;

const CHATS: [&str; 2] = ["one", "two"];

#[derive(Clone, Copy, Debug)]
enum Step {
    /// The chat's log gets this many more events.
    Grow(usize, u64),
    /// Its log starts over, with this many events.
    StartOver(usize, u64),
    /// A read of the event this far before the log's end, or after it. The epoch is this many
    /// behind the current one, or not given.
    Read(usize, i64, Option<usize>),
    Delete(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let chat = || 0..CHATS.len();
    let epoch = prop_oneof![5 => Just(Some(0)), 2 => (1usize..3).prop_map(Some), 2 => Just(None)];
    prop_oneof![
        4 => (chat(), 1u64..5).prop_map(|(c, n)| Step::Grow(c, n)),
        2 => (chat(), 0u64..5).prop_map(|(c, n)| Step::StartOver(c, n)),
        8 => (chat(), -8i64..4, epoch).prop_map(|(c, from, epoch)| Step::Read(c, from, epoch)),
        1 => chat().prop_map(Step::Delete),
    ]
}

/// One chat's log and every read of it since it was last deleted.
#[derive(Default)]
struct Chat {
    /// How often its log started over.
    epoch: usize,
    events: u64,
    /// The epoch the log had, the epoch the read named, the event it named and the log's end.
    reads: Vec<(usize, Option<usize>, u64, u64)>,
}

fn name(epoch: usize) -> String {
    format!("epoch-{epoch}")
}

impl Chat {
    /// The furthest event read in the newest epoch that was read at all. A read counts only
    /// under the epoch the log had then, and only up to the log's end then.
    fn marker(&self) -> Option<ReadMark> {
        let counted = || {
            let known = self.reads.iter().filter(|r| r.1.is_none_or(|e| e == r.0));
            known.map(|r| (r.0, r.2.min(r.3)))
        };
        let (epoch, seq) = counted().max()?;
        Some(ReadMark {
            log_epoch: name(epoch),
            seq,
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_marker_is_the_furthest_read_of_the_newest_log(
        steps in proptest::collection::vec(step(), 0..40),
    ) {
        let host = ChatReads::default();
        let mut chats = [Chat::default(), Chat::default()];
        for step in &steps {
            match *step {
                Step::Grow(c, events) => chats[c].events += events,
                Step::StartOver(c, events) => {
                    chats[c].epoch += 1;
                    chats[c].events = events;
                }
                Step::Delete(c) => {
                    host.forget(CHATS[c]);
                    chats[c].reads.clear();
                }
                Step::Read(c, from_end, behind) => {
                    let chat = &mut chats[c];
                    let head = LogHead { log_epoch: name(chat.epoch), head_seq: chat.events };
                    let named = behind.map(|behind| chat.epoch.saturating_sub(behind));
                    let seq = chat.events.saturating_add_signed(from_end);
                    let before = chat.marker();
                    chat.reads.push((chat.epoch, named, seq, chat.events));
                    let after = chat.marker();

                    let epoch = named.map(name);
                    let outcome = host.mark(CHATS[c], &head, epoch.as_deref(), seq);
                    let expected = if named.is_some_and(|epoch| epoch != chat.epoch) {
                        prop_assert_eq!(&after, &before);
                        let none = ReadMark { log_epoch: name(chat.epoch), seq: 0 };
                        MarkOutcome::OtherEpoch(before.unwrap_or(none))
                    } else {
                        let mark = after.clone().expect("the read counts");
                        if after == before {
                            MarkOutcome::Unchanged(mark)
                        } else {
                            MarkOutcome::Moved(mark)
                        }
                    };
                    prop_assert_eq!(outcome, expected, "{:?} of {:?}", step, steps);
                }
            }
            for (chat, id) in chats.iter().zip(CHATS) {
                prop_assert_eq!(host.get(id), chat.marker(), "{} after {:?}", id, step);
            }
        }
    }
}
