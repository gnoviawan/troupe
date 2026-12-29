//! The files a member makes in a turn, whichever way that ends. See
//! [`crate::crew::made`].

use super::*;
use crate::acp::events;
use crate::acp::manager::FakeTurn;
use agent_client_protocol::schema::v1::StopReason;
use tokio::sync::oneshot;
use troupe_protocol::ws::CrewMade;

/// What watchers are told of the chat `chat` from now on.
fn told_of(chat: &'static str) -> Arc<Mutex<Vec<CrewMade>>> {
    let told = Arc::new(Mutex::new(Vec::new()));
    let hears = Arc::clone(&told);
    let crew = crate::crew::installed_for_test();
    crew.made.on_change(move |delta| {
        let mut of_chat = delta.clone();
        of_chat.looked.retain(|turn| turn.chat_id == chat);
        of_chat
            .files
            .retain(|row| row.from.chat_id.as_deref() == Some(chat));
        if of_chat != CrewMade::default() {
            hears.lock().push(of_chat);
        }
    });
    told
}

/// The deltas, once there are `count`.
async fn deltas(told: &Mutex<Vec<CrewMade>>, count: usize) -> Vec<CrewMade> {
    for _ in 0..500 {
        if told.lock().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    told.lock().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_turn_is_looked_at_once_whichever_way_it_ends() {
    let (member, chat) = ("made-ends", "chat-made-ends");
    let mut env = member_chat(member, chat, "Sells shoes.").await;
    let (release, released) = oneshot::channel();
    let (enter, entered) = oneshot::channel();
    let turns = vec![
        FakeTurn::Hold {
            release: released,
            entered: enter,
        },
        FakeTurn::Stop(StopReason::Cancelled),
        FakeTurn::Fail("no".to_string()),
        FakeTurn::Timeout,
    ];
    env.agent = AgentId(format!("scripted-{member}"));
    env.acp
        .install_scripted_agent(env.agent.clone(), chat, turns);
    let told = told_of(chat);
    let home = crate::crew::installed_for_test()
        .homes()
        .home_dir(&MemberId::parse(member).unwrap());

    let works = async {
        entered.await.unwrap();
        std::fs::write(home.join("Prices.csv"), "Gayo,95000").unwrap();
        std::fs::write(home.join("notes.txt"), "Ask about June").unwrap();
        let says = serde_json::json!({
            "role": "agent", "content": { "type": "text", "text": "See `Prices.csv`." },
        });
        let sinks = env.acp.sinks();
        events::fan_out(sinks, Some(chat), events::EVENT_MESSAGE_CHUNK, &says);
        release.send(()).unwrap();
    };
    let (ended, ()) = tokio::join!(env.user_turn("Make a price list"), works);
    ended.unwrap();
    let first = deltas(&told, 1).await;
    assert_eq!(first[0].looked.len(), 1);
    let names: Vec<&str> = first[0].files.iter().map(|row| &*row.name).collect();
    assert_eq!(names, ["Prices.csv"], "only what the answer names");
    assert_eq!(first[0].files[0].from.turn_id, first[0].looked[0].turn_id);

    for count in 2..=4 {
        // A turn that goes wrong is one of the cases.
        let _ = env.user_turn("And now?").await;
        let all = deltas(&told, count).await;
        assert_eq!(all.len(), count);
        assert_eq!(all[count - 1].looked.len(), 1);
    }
}
