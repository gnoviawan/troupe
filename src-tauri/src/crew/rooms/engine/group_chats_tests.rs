//! Each group is a chat of its own for its member: what one hears and says there
//! is in no other, also for groups from before each had one.

use super::*;

/// The other group that ana is in.
const SHOP: &str = "ana-group";

fn last(prompts: &Prompts) -> String {
    let prompts = prompts.lock();
    let texts = prompts.last().expect("a prompt").iter();
    let texts = texts.filter_map(|block| match block {
        ContentBlock::Text(block) => Some(block.text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_groups_have_two_chats_and_the_members_own_gets_nothing() {
    let host = host_with_history(&["ana"], "ana").await;
    let mut shop = group(&["ana"], Some("ana"));
    shop.id = SHOP.to_string();
    host.crew.upsert_group(shop).unwrap();
    host.crew.chat_in_group("ana", SHOP, &chat_in(SHOP, "ana"));
    let (turns, mut ends) = holds(1);
    let ana = host.agent("ana", turns);

    let in_launch = host.send("Is the launch paid?", &[]).remove(0);
    host.runs(&in_launch).await;
    host.say("ana", "The launch is paid");
    release(&mut ends);
    let in_launch = host.ended(&in_launch.id).await;
    let entries = host.engine.send(SHOP, "Is the shop open?", &[], None);
    let in_shop = host.ended(entries.unwrap()[1].id()).await;
    assert_eq!(in_launch.chat_id, Some(chat_in(GROUP, "ana")));
    assert_eq!(in_shop.chat_id, Some(chat_in(SHOP, "ana")));
    let heard = last(&ana);
    assert!(heard.contains("Is the shop open?"), "{heard}");
    assert!(!heard.contains("launch"), "{heard}");

    let history = host.acp.persistence().unwrap();
    history.flush_all().await.unwrap();
    assert!(history.last_seq(&chat_in(GROUP, "ana")).unwrap() > 0);
    assert_eq!(history.last_seq(&chat_of("ana")).unwrap(), 0);

    // What she said is in that chat already.
    let again = host.send("And the invoice?", &[]).remove(0);
    host.ended(&again.id).await;
    let heard = last(&ana);
    assert!(heard.contains("And the invoice?"), "{heard}");
    assert!(!heard.contains("The launch is paid"), "{heard}");
}

/// The host was updated while a turn waited. The old work stays where it was,
/// and the group's new chat starts with the newest twenty messages.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_from_before_goes_on_in_its_own_chat_and_knows_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let ana = target(&crew.state(), "ana").unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let post = |text: &str| {
        let entries = store.post(GROUP, text, &[], vec![ana.clone()], None, now());
        entries.unwrap()[1].id().to_string()
    };
    let mut old = Vec::new();
    for number in 1..=12 {
        let id = post(&format!("Question {number:02}"));
        store.claim(&id, now()).unwrap().unwrap();
        store.accepted(&id, &chat_of("ana")).unwrap().unwrap();
        let answer = End::Done(Some(format!("Answer {number:02}")));
        store
            .finish(&id, TurnState::Running, answer, now())
            .unwrap()
            .unwrap();
        old.push(store.turn(&id).unwrap().unwrap());
    }
    let waits = post("What is left?");
    drop(store);

    let host = start(dir, crew, Some(Arc::clone(&history)));
    let ana = host.agent("ana", vec![]);
    let turn = host.ended(&waits).await;
    assert_eq!(turn.state, TurnState::Done);
    assert_eq!(turn.chat_id, Some(group_chat_of("ana")));
    let heard = last(&ana);
    assert!(heard.contains("4 earlier messages are left out here."));
    for number in 3..=12 {
        for line in [
            format!("User: Question {number:02}"),
            format!("You: Answer {number:02}"),
        ] {
            assert_eq!(heard.matches(&line).count(), 1, "{line}");
        }
    }
    assert!(!heard.contains("Question 02") && !heard.contains("Answer 02"));

    for before in &old {
        assert_eq!(&host.turn(&before.id), before);
    }
    assert_eq!(history.last_seq(&chat_of("ana")).unwrap(), 0);
    let next = host.send("Thank you", &[]).remove(0);
    host.ended(&next.id).await;
    let heard = last(&ana);
    assert!(!heard.contains("Answer 12"), "it is there by now: {heard}");
}
