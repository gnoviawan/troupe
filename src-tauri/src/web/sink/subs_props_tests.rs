//! Who gets the events of which chat. The relay keeps it twice: the chats of each client, and the
//! clients of each chat. The rules: both say the same, a client that can't follow is put out or
//! told of a gap, and one that left is forgotten. If they broke, a client would wait for events
//! that never come, or the host would keep every phone that ever opened a chat.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::json;
use tokio::sync::mpsc::error::TryRecvError;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::web::ws::tier_of;

const CHATS: [&str; 3] = ["chat-0", "chat-1", "chat-2"];
const SLOTS: usize = 4;

/// Turned round, the chats of each client are the clients of each chat, and neither has an empty
/// entry.
pub(super) fn mirrored(relay: &WsRelaySink) -> Result<HashMap<String, HashSet<ClientId>>, TestCaseError> {
    let clients = relay.clients.lock();
    let subs = relay.session_subs.lock();
    let mut turned: HashMap<String, HashSet<ClientId>> = HashMap::new();
    for (id, client) in clients.iter() {
        prop_assert!(!client.sessions.is_empty(), "client {} is kept without a chat", id);
        for chat in &client.sessions {
            turned.entry(chat.clone()).or_default().insert(*id);
        }
    }
    prop_assert_eq!(&turned, &*subs, "the clients' chats, and the chats' clients");
    Ok(turned)
}

#[derive(Clone, Copy, Debug)]
enum Cursor {
    None,
    /// Some number up to the head.
    At(usize),
    Above(u64),
}

#[derive(Clone, Debug)]
enum Step {
    /// The connection in a slot opens a chat; the one that was there ends.
    Subscribe(usize, usize, Cursor),
    Publish(usize, &'static str),
    Read(usize, usize),
    Unsubscribe(usize),
    Unregister(usize),
    /// The connection is gone, and the relay does not know it yet.
    DropStream(usize),
    /// The chat is deleted, and one with its id begins.
    Forget(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let cursor = prop_oneof![2 => Just(Cursor::None), 4 => any::<usize>().prop_map(Cursor::At), 1 => (1..4u64).prop_map(Cursor::Above)];
    prop_oneof![
        6 => (0..SLOTS, 0..CHATS.len(), cursor).prop_map(|(slot, chat, cursor)| Step::Subscribe(slot, chat, cursor)),
        8 => (0..CHATS.len()).prop_map(|chat| Step::Publish(chat, "message_chunk")),
        6 => (0..CHATS.len()).prop_map(|chat| Step::Publish(chat, "tool_call")),
        6 => (0..SLOTS, 1..5usize).prop_map(|(slot, count)| Step::Read(slot, count)),
        1 => (0..SLOTS).prop_map(Step::Unsubscribe),
        1 => (0..SLOTS).prop_map(Step::Unregister),
        1 => (0..SLOTS).prop_map(Step::DropStream),
        1 => (0..CHATS.len()).prop_map(Step::Forget),
    ]
}

/// A connection, and what has to be in its stream.
struct Slot {
    id: ClientId,
    stream: Option<EventStream>,
    closing: CancellationToken,
    chat: usize,
    replay: VecDeque<u64>,
    live: VecDeque<u64>,
    room: usize,
    /// A lossy event was dropped, and the client was not told yet.
    gap: bool,
    subscribed: bool,
    put_out: bool,
}

struct World {
    relay: WsRelaySink,
    ring: u64,
    queue: usize,
    heads: [u64; CHATS.len()],
    slots: BTreeMap<usize, Slot>,
}

impl World {
    fn new(ring: usize, queue: usize) -> Self {
        let relay = WsRelaySink::with_capacity(ring, queue);
        for chat in CHATS {
            relay.seed_session_for_test(chat);
        }
        World { relay, ring: ring as u64, queue, heads: [0; CHATS.len()], slots: BTreeMap::new() }
    }

    async fn subscribe(&mut self, at: usize, chat: usize, cursor: Cursor) -> Result<(), TestCaseError> {
        if let Some(old) = self.slots.remove(&at) {
            self.relay.unregister_client(old.id);
        }
        let head = self.heads[chat];
        let last = match cursor {
            Cursor::None => None,
            Cursor::At(at) => Some(at as u64 % (head + 1)),
            Cursor::Above(by) => Some(head + by),
        };
        let epoch = self.relay.log_head(CHATS[chat]).unwrap().log_epoch;
        let closing = CancellationToken::new();
        let (id, stream, result, answered) = self.relay.subscribe(CHATS[chat], last, Some(&epoch), &closing).await;
        let after = last.unwrap_or(head);
        // Without a disk the ring has all there is: the last events, as many as fit.
        if after > head || head - after > self.ring {
            prop_assert_eq!((result, answered), (ReplayResult::Stale, None), "cursor {} of {}", after, head);
            return Ok(());
        }
        prop_assert_eq!(result, ReplayResult::Ok(head - after));
        prop_assert_eq!(answered, Some(LogHead { log_epoch: epoch, head_seq: head }));
        let replay: VecDeque<u64> = (after + 1..=head).collect();
        let room = self.queue + replay.len();
        let slot = Slot { id, stream: Some(stream), closing, chat, replay, live: VecDeque::new(), room, gap: false, subscribed: true, put_out: false };
        self.slots.insert(at, slot);
        Ok(())
    }

    fn publish(&mut self, chat: usize, type_: &'static str) -> Result<(), TestCaseError> {
        let payload = json!({ "sessionId": CHATS[chat], "text": "x" });
        let seq = self.relay.publish(CHATS[chat], type_, payload, tier_of(type_)).seq;
        self.heads[chat] += 1;
        prop_assert_eq!(seq, self.heads[chat]);
        for slot in self.slots.values_mut().filter(|slot| slot.subscribed && slot.chat == chat) {
            if slot.stream.is_some() && slot.live.len() < slot.room {
                slot.live.push_back(seq);
            } else if slot.stream.is_some() && type_ == "message_chunk" {
                slot.gap = true;
            } else {
                // Gone, or too far behind for an event that must not be lost.
                slot.subscribed = false;
                slot.put_out = true;
            }
        }
        Ok(())
    }

    /// Takes up to `count` items; whether there may be more.
    fn read(&mut self, at: usize, count: usize) -> Result<bool, TestCaseError> {
        let Some(slot) = self.slots.get_mut(&at) else { return Ok(false) };
        let Some(stream) = &mut slot.stream else { return Ok(false) };
        for _ in 0..count {
            let got = stream.try_recv();
            if let Some(seq) = slot.replay.pop_front().or_else(|| slot.live.pop_front()) {
                let Ok(StreamItem::Event(event)) = got else {
                    return Err(TestCaseError::fail(format!("{got:?} instead of event {seq}")));
                };
                prop_assert_eq!((event.seq, event.sid.as_deref()), (seq, Some(CHATS[slot.chat])));
            } else if slot.subscribed && slot.gap {
                prop_assert!(matches!(&got, Ok(StreamItem::Gap(chat)) if chat == CHATS[slot.chat]), "{:?} instead of the gap", got);
                slot.gap = false;
            } else {
                let end = if slot.subscribed { TryRecvError::Empty } else { TryRecvError::Disconnected };
                prop_assert_eq!(got.err(), Some(end), "nothing is left to read");
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn leave(&mut self, at: usize, leave: impl Fn(&WsRelaySink, &str, ClientId)) {
        if let Some(slot) = self.slots.get_mut(&at) {
            leave(&self.relay, CHATS[slot.chat], slot.id);
            slot.subscribed = false;
        }
    }

    async fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Subscribe(slot, chat, cursor) => self.subscribe(*slot, *chat, *cursor).await?,
            Step::Publish(chat, type_) => self.publish(*chat, type_)?,
            Step::Read(slot, count) => {
                self.read(*slot, *count)?;
            }
            Step::Unsubscribe(slot) => self.leave(*slot, |relay, chat, id| relay.unsubscribe(chat, id)),
            Step::Unregister(slot) => self.leave(*slot, |relay, _, id| relay.unregister_client(id)),
            Step::DropStream(slot) => {
                if let Some(slot) = self.slots.get_mut(slot) {
                    slot.stream = None;
                }
            }
            Step::Forget(chat) => {
                self.relay.forget_session(CHATS[*chat]).await;
                self.relay.seed_session_for_test(CHATS[*chat]);
                self.heads[*chat] = 0;
                for slot in self.slots.values_mut().filter(|slot| slot.chat == *chat) {
                    slot.subscribed = false;
                }
            }
        }
        self.check()
    }

    fn check(&self) -> Result<(), TestCaseError> {
        let mut subscribed: HashMap<String, HashSet<ClientId>> = HashMap::new();
        for slot in self.slots.values() {
            if slot.subscribed {
                subscribed.entry(CHATS[slot.chat].into()).or_default().insert(slot.id);
            }
            prop_assert_eq!(slot.closing.is_cancelled(), slot.put_out, "only a client that was put out loses its connection");
        }
        prop_assert_eq!(mirrored(&self.relay)?, subscribed, "who is subscribed");
        Ok(())
    }
}

proptest! {
    #[test]
    fn a_chat_and_its_clients_know_the_same_of_each_other(
        ring in 1..6usize,
        queue in 1..4usize,
        steps in prop::collection::vec(step(), 1..60),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let mut world = World::new(ring, queue);
            for step in &steps {
                world.step(step).await?;
            }
            for slot in 0..SLOTS {
                while world.read(slot, 1)? {}
            }
            Ok::<_, TestCaseError>(())
        })?;
    }
}
