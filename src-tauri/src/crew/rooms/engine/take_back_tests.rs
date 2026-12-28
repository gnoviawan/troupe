//! A message somebody wants back, on a host with working teammates.

use super::*;

impl Host {
    /// Posts for `mentions` and answers the message's id and its turns.
    fn post(&self, text: &str, mentions: &[&str], command: Option<&str>) -> (String, Vec<Turn>) {
        let mentions: Vec<String> = mentions.iter().map(|id| (*id).to_string()).collect();
        let entries = self.engine.send(GROUP, text, &mentions, command).unwrap();
        let id = entries[0].id().to_string();
        let turns = entries.into_iter().filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        (id, turns.collect())
    }

    /// Who has read the message `id`, by name. Nobody when it is taken back.
    fn take_back(&self, id: &str) -> Vec<String> {
        let readers = self.engine.take_back(GROUP, id).unwrap();
        readers.into_iter().map(|by| by.name).collect()
    }
}

/// Ana is busy, so what she is asked next waits.
#[tokio::test]
async fn no_teammate_is_ever_told_of_a_message_that_was_taken_back() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (running, release, runs) = hold();
    let ana = host.agent("ana", vec![running]);
    let ben = host.agent("ben", vec![]);
    let first = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    let (oops, _) = host.post("Oops, wrong group", &["ana"], None);

    assert!(host.take_back(&oops).is_empty());
    assert!(host.take_back(&oops).is_empty(), "a second press");
    release.send(()).unwrap();
    host.ended(&first.id).await;
    for member in ["ana", "ben"] {
        let next = host.send("What now?", &[member]).remove(0);
        host.ended(&next.id).await;
    }
    assert_eq!(times(&ana, "What now?"), 1);
    assert_eq!(times(&ben, "What now?"), 1);
    assert_eq!(times(&ana, "Oops") + times(&ben, "Oops"), 0);
}

#[tokio::test]
async fn a_message_a_teammate_has_stays_and_the_answer_names_the_teammate() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    let (id, turns) = host.post("Go", &[], None);
    runs.await.unwrap();

    assert_eq!(host.take_back(&id), ["Member ana"]);
    assert_eq!(host.turn(&turns[0].id).state, TurnState::Running);
    let page = host.engine.store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries.len(), 2);
}

/// The queue starts a turn while somebody takes the message back. Either the
/// teammate has it and it stays, or it is gone and nobody hears of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_that_starts_in_the_same_moment_ends_in_one_of_the_two() {
    for round in 0..20 {
        let host = host(&["ana"], Some("ana"));
        let ana = host.agent("ana", vec![]);
        let (id, turns) = host.post("Now or never", &[], None);
        if round % 2 == 0 {
            tokio::task::yield_now().await;
        }
        let readers = host.take_back(&id);
        let kept = host.engine.store.page(GROUP, None, 10).unwrap().entries;
        if readers.is_empty() {
            assert!(kept.is_empty(), "{kept:?}");
            let next = host.send("What now?", &[]).remove(0);
            host.ended(&next.id).await;
            assert_eq!(times(&ana, "Now or never"), 0);
        } else {
            assert_eq!(kept.len(), 2);
            assert_eq!(host.ended(&turns[0].id).await.state, TurnState::Done);
            assert_eq!(times(&ana, "Now or never"), 1);
        }
    }
}

/// The reply to the send was lost, and the message is gone meanwhile.
#[tokio::test]
async fn sending_it_again_with_the_same_command_posts_nothing() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    host.send("Go", &[]);
    runs.await.unwrap();
    let (id, _) = host.post("Oops", &[], Some("send-1"));
    host.take_back(&id);

    let again = host.engine.send(GROUP, "Oops", &[], Some("send-1"));
    assert!(again.unwrap().is_empty());
    let page = host.engine.store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries.len(), 2, "only what ana works on");
}

#[tokio::test]
async fn every_open_conversation_hears_that_it_is_gone() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    host.send("Go", &[]);
    runs.await.unwrap();
    let (id, turns) = host.post("Oops", &[], None);

    let (out, mut frames) = outbound_channel(64, 15);
    let state = std::cell::RefCell::new(Value::Null);
    let watches = host.relay.watches();
    watches
        .subscribe(WatchKind::Crew, &watch::group_scope(GROUP), &out, || {
            let value = watch::group_value(&host.engine.store, GROUP);
            *state.borrow_mut() = value.clone();
            value
        })
        .unwrap();
    assert_eq!(state.borrow()["canTakeBack"], true);
    host.take_back(&id);

    let delta = loop {
        let frame = tokio::time::timeout(ROUND, frames.recv()).await.unwrap();
        if let Some(Outbound::Watch(frame)) = frame {
            match frame.delta_value() {
                Some(delta) if delta.get("removed").is_some() => break delta.clone(),
                _ => {}
            }
        }
    };
    assert_eq!(delta["removed"], json!([id, turns[0].id]));
    // A client that does not know `removed` sees the turn as over.
    assert_eq!(delta["entries"][0]["state"], "stopped");
    assert!(delta["entries"][0]["rev"].as_i64().unwrap() > turns[0].rev);
}
