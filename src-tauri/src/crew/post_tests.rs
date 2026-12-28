#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Opening a chat apart from sending to it, against a scripted agent that can
//! refuse to reopen a session. Skipped without a Python interpreter.

use std::path::PathBuf;

use super::*;
use crate::acp::chat_turn::live_owner;
use crate::acp::claude_limit::real_loop_tests::Host;
use crate::crew::follow_up::resume_queued;
use crate::crew::follow_up::tests::{answer_with_an_edit, until_delivered, TEXT};
use crate::crew::{test_member, CrewGroup};
use crate::web::prompt_turn::complete_prompt_turn;

struct Shop {
    host: Host,
    store: Arc<CrewStore>,
    config: AgentConfig,
    /// While it exists, the agent reopens nothing and answers the code in it.
    refusal: PathBuf,
    requests: PathBuf,
    _dir: tempfile::TempDir,
}

fn shop_team() -> Place {
    Place::Group { id: "shop".into() }
}

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn a_turn() -> Turn {
    Turn {
        content: "ok".into(),
        record: "ok".into(),
        turn_id: format!("turn-{}", uuid::Uuid::new_v4()),
        origin: TurnOrigin::User,
        sent_for: None,
        max_wait: Duration::from_secs(10),
        still_wanted: None,
    }
}

impl Shop {
    async fn with_room_for(limit: usize) -> Option<Self> {
        Self::with_agent(limit, &[]).await
    }

    /// The scripted agent also gets `env`.
    async fn with_agent(limit: usize, env: &[(&str, &str)]) -> Option<Self> {
        let host = Host::start(&[("default", 10.0)], "default").await?;
        let dir = tempfile::tempdir().unwrap();
        let mut store = CrewStore::open(dir.path());
        store.open_agents.limit = limit;
        for member in ["ana", "ben"] {
            store.upsert_member(test_member(member), None).unwrap();
        }
        let group = serde_json::json!({
            "id": "shop", "name": "Shop team", "members": ["ana", "ben"]
        });
        let group: CrewGroup = serde_json::from_value(group).unwrap();
        store.upsert_group(group).unwrap();
        let refusal = dir.path().join("refusal");
        let requests = dir.path().join("requests");
        let mut all = vec![
            ("MOCK_SESSION_IDS", "unique"),
            ("MOCK_REOPEN_ERROR", refusal.to_str().unwrap()),
            ("MOCK_REQUEST_LOG", requests.to_str().unwrap()),
        ];
        all.extend_from_slice(env);
        let config = host.mock_agent_config(&all);
        Some(Self {
            host,
            store: Arc::new(store),
            config,
            refusal,
            requests,
            _dir: dir,
        })
    }

    async fn open(&self, member: &str, place: &Place) -> Result<Opened, StartError> {
        let config = self.config.clone();
        let resolve = move |_: &str| Some(config.clone());
        let user = TurnOrigin::User;
        open(
            &self.host.acp,
            &self.store,
            &id(member),
            place,
            &resolve,
            user,
        )
        .await
    }

    /// Runs one turn in the chat `opened` of `member` to its end.
    async fn turn(&self, member: &str, opened: Opened) -> SessionId {
        let turn = a_turn();
        let (acp, relay) = (&self.host.acp, &self.host.relay);
        let never = CancellationToken::new();
        let sent = send(acp, relay, &self.store, &id(member), opened, turn, &never).await;
        let started = sent.unwrap();
        let running = started.running.expect("a new turn");
        complete_prompt_turn(acp, running).await.unwrap();
        self.host
            .persistence
            .flush_session(&started.chat.0)
            .await
            .unwrap();
        let began = std::time::Instant::now();
        while acp
            .agent_activity(&started.agent)
            .await
            .unwrap()
            .has_evidence()
        {
            assert!(began.elapsed() < Duration::from_secs(10), "never idle");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // What a real spawn saves, for a reopen after the agent is gone.
        let recipe = acp.launch_recipe(&started.chat).unwrap();
        let agents = self.host.state().join(crate::automation::agents::FILE_NAME);
        crate::automation::agents::AgentRegistry::open(agents).record(&recipe.launch.config);
        started.chat
    }

    async fn is_live(&self, chat: &SessionId) -> bool {
        live_owner(&self.host.acp, chat).await.is_some()
    }

    fn chat_of(&self, member: &str, place: &Place) -> Option<String> {
        let state = self.store.state();
        let member = state.member(member).unwrap();
        state.chat_in(member, place).map(str::to_string)
    }

    async fn stop_agents(&self) {
        for agent in self.host.acp.list_agents() {
            let _ = self.host.acp.kill(&agent).await;
        }
    }

    fn reopened(&self, chat: &SessionId) -> usize {
        let log = std::fs::read_to_string(&self.requests).unwrap();
        log.lines()
            .filter(|line| line.contains("session/resume") && line.contains(&chat.0))
            .count()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_closed_for_another_one_reopens_with_its_session() {
    let Some(shop) = Shop::with_room_for(1).await else {
        return;
    };
    let place = shop_team();
    let own = shop.open("ana", &Place::Personal).await.unwrap();
    let own = shop.turn("ana", own).await;
    let first = shop.open("ana", &place).await.unwrap();
    assert!(first.is_new);
    // Until its turn begins nobody else gets the place.
    let waits = shop.open("ben", &place).await;
    assert_eq!(waits.err(), Some(StartError::NoRoom));
    let ana = shop.turn("ana", first).await;

    let ben = shop.open("ben", &place).await.unwrap();
    assert!(!shop.is_live(&ana).await);
    assert!(shop.is_live(&own).await, "a personal chat is never closed");
    shop.turn("ben", ben).await;

    let again = shop.open("ana", &place).await.unwrap();
    assert!(!again.is_new);
    assert_eq!(again.chat, ana);
    assert_eq!(shop.reopened(&ana), 1);
    assert_eq!(shop.host.acp.list_agents().len(), 2);
    assert_eq!(shop.turn("ana", again).await, ana);
    shop.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_session_the_agent_does_not_have_gets_a_new_chat() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let place = shop_team();
    let opened = shop.open("ana", &place).await.unwrap();
    let chat = shop.turn("ana", opened).await;

    // A sign-in, and an error of the agent.
    for code in ["-32000", "-32603"] {
        shop.stop_agents().await;
        std::fs::write(&shop.refusal, code).unwrap();
        let refused = shop.open("ana", &place).await.err();
        let unavailable = StartError::Unavailable("chat_unavailable");
        assert_eq!(refused, Some(unavailable), "{code}");
        assert_eq!(shop.chat_of("ana", &place), Some(chat.0.clone()), "{code}");
        assert!(shop.host.acp.list_agents().is_empty(), "{code}");
    }
    std::fs::remove_file(&shop.refusal).unwrap();
    let again = shop.open("ana", &place).await.unwrap();
    assert_eq!((&again.chat, again.is_new), (&chat, false));
    shop.turn("ana", again).await;

    shop.stop_agents().await;
    std::fs::write(&shop.refusal, "-32002").unwrap();
    let new = shop.open("ana", &place).await.unwrap();
    assert!(new.is_new);
    assert_ne!(new.chat, chat);
    assert_eq!(shop.chat_of("ana", &place), Some(new.chat.0.clone()));
    let state = shop.store.state();
    let chats = state.chats_of(state.member("ana").unwrap());
    let ended = chats.iter().find(|other| other.chat_id == chat.0);
    assert!(ended.unwrap().ended, "the old one stays to be read");
    shop.turn("ana", new).await;
    shop.stop_agents().await;
}

/// Its agent is closed after five minutes, so this is its every other turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_opens_no_session_again_goes_on_in_a_new_chat() {
    let env = [("MOCK_NO_REOPEN", "1")];
    let Some(shop) = Shop::with_agent(2, &env).await else {
        return;
    };
    let place = shop_team();
    let opened = shop.open("ana", &place).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;

    let new = shop.open("ana", &place).await.unwrap();
    assert!(new.is_new);
    assert_ne!(new.chat, chat);
    assert_eq!(shop.chat_of("ana", &place), Some(new.chat.0.clone()));
    shop.turn("ana", new).await;
    shop.stop_agents().await;
}

/// Nobody opens the chat of a group by hand, also not after a restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edited_draft_opens_the_chat_of_a_group_itself() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let opened = shop.open("ana", &shop_team()).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;
    assert!(!shop.is_live(&chat).await);

    answer_with_an_edit(&shop.store, "group-edit", &chat.0, TEXT);
    let (acp, relay) = (&shop.host.acp, &shop.host.relay);
    let handle = tokio::runtime::Handle::current();
    resume_queued(acp, relay, &shop.store, &handle);
    until_delivered(&shop.store).await;
    assert!(shop.is_live(&chat).await);
    assert_eq!(shop.reopened(&chat), 1);
    shop.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_personal_chat_without_its_session_stays_and_the_turn_fails() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let own = Place::Personal;
    let opened = shop.open("ana", &own).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;
    std::fs::write(&shop.refusal, "-32002").unwrap();

    let opened = shop.open("ana", &own).await.unwrap();
    assert_eq!((&opened.chat, opened.is_new), (&chat, false));
    let turn = a_turn();
    let (acp, relay) = (&shop.host.acp, &shop.host.relay);
    let never = CancellationToken::new();
    let sent = send(acp, relay, &shop.store, &id("ana"), opened, turn, &never).await;
    assert_eq!(
        sent.err(),
        Some(StartError::Unavailable("chat_unavailable"))
    );
    assert_eq!(shop.chat_of("ana", &own), Some(chat.0));
}
