#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Opening a chat apart from sending to it, against a scripted agent that can
//! refuse to reopen a session. Without a Python interpreter they fail, unless
//! `TERMUL_SKIP_REAL_LOOP_TESTS=1` skips them, which each of them prints.

use std::path::PathBuf;

use super::*;
use crate::acp::chat_turn::live_owner;
use crate::acp::claude_limit::real_loop_tests::Host;
use crate::acp::manager::FakeTurn;
use crate::crew::follow_up::resume_queued;
use crate::crew::follow_up::tests::{answer_with_an_edit, follow_up, until_delivered, TEXT};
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
        pictures: Vec::new(),
        record: "ok".into(),
        turn_id: format!("turn-{}", uuid::Uuid::new_v4()),
        origin: TurnOrigin::User,
        sent_for: None,
        said: None,
        max_wait: Duration::from_secs(10),
        still_wanted: None,
        from_phone: None,
        on_taken: None,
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
            None,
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

    /// Answers the edit of a draft from `chat` and starts to send it, while no
    /// agent has the chat.
    fn edit(&self, chat: &SessionId) {
        self.edit_through(&self.host.relay, chat);
    }

    fn edit_through(&self, relay: &Arc<WsRelaySink>, chat: &SessionId) {
        answer_with_an_edit(&self.store, "group-edit", &chat.0, TEXT);
        let handle = tokio::runtime::Handle::current();
        resume_queued(&self.host.acp, relay, &self.store, &handle);
    }

    /// Waits until the edit no longer goes before the other turns of `chat`.
    async fn until_the_edit_steps_back(&self, chat: &SessionId) {
        let began = std::time::Instant::now();
        while self.store.requests.edit_goes_first(&chat.0) {
            assert!(began.elapsed() < Duration::from_secs(20), "it goes first");
            tokio::time::sleep(Duration::from_millis(10)).await;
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

    shop.edit(&chat);
    until_delivered(&shop.store).await;
    assert!(shop.is_live(&chat).await);
    assert_eq!(shop.reopened(&chat), 1);
    shop.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_that_finds_no_free_place_waits_and_starts_no_agent() {
    let Some(shop) = Shop::with_room_for(1).await else {
        return;
    };
    let place = shop_team();
    let opened = shop.open("ana", &place).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    // Its turn is about to begin, so its agent is not closed.
    let ben = shop.open("ben", &place).await.unwrap();
    assert!(!shop.is_live(&chat).await);

    shop.edit(&chat);
    // Long enough for several tries.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(follow_up(&shop.store), "queued");
    assert_eq!(shop.reopened(&chat), 0);
    assert_eq!(shop.host.acp.list_agents().len(), 1, "only ben's");
    assert!(shop.is_live(&ben.chat).await);
    assert!(shop.store.requests.edit_goes_first(&chat.0));
    shop.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_whose_chat_does_not_open_waits_and_lets_other_turns_go() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let place = shop_team();
    let opened = shop.open("ana", &place).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;
    std::fs::write(&shop.refusal, "-32603").unwrap();

    shop.edit(&chat);
    shop.until_the_edit_steps_back(&chat).await;
    // Long enough for several tries, of which none may start an agent.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(shop.reopened(&chat), 1, "it is not opened over and over");
    assert_eq!(follow_up(&shop.store), "queued");
    assert_eq!(shop.chat_of("ana", &place), Some(chat.0.clone()));
    assert!(shop.host.acp.list_agents().is_empty());

    // Another turn opens the chat, and the edit goes along.
    std::fs::remove_file(&shop.refusal).unwrap();
    let again = shop.open("ana", &place).await.unwrap();
    assert_eq!(again.chat, chat);
    until_delivered(&shop.store).await;
    shop.stop_agents().await;
}

/// Once the chat refused the edit, its agent may be closed like any other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_edit_does_not_start_its_agent_again_at_once() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let opened = shop.open("ana", &shop_team()).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;
    let refuses = (0..20).map(|_| FakeTurn::SpawnFail).collect();
    let chats = std::collections::HashSet::from([chat.0.clone()]);
    let agent = AgentId("refuses-the-edit".into());
    let acp = &shop.host.acp;
    acp.install_test_agent_with_turns(agent, chats, refuses, false);

    // Not the host's own relay: that would count the refused turn as had.
    shop.edit_through(&Arc::new(WsRelaySink::new()), &chat);
    shop.until_the_edit_steps_back(&chat).await;
    shop.stop_agents().await;
    // Long enough for several tries.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(follow_up(&shop.store), "queued");
    assert_eq!(shop.reopened(&chat), 0);
    assert!(acp.list_agents().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_whose_session_is_gone_is_not_delivered() {
    let Some(shop) = Shop::with_room_for(2).await else {
        return;
    };
    let opened = shop.open("ana", &shop_team()).await.unwrap();
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;
    std::fs::write(&shop.refusal, "-32002").unwrap();

    shop.edit(&chat);
    let began = std::time::Instant::now();
    while follow_up(&shop.store) == "queued" {
        assert!(began.elapsed() < Duration::from_secs(20), "it still waits");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(follow_up(&shop.store), "not_delivered");
    assert!(!shop.store.requests.edit_goes_first(&chat.0));
    assert!(shop.host.acp.list_agents().is_empty());
}

/// The agent answers an error that says nothing the host knows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_keeps_failing_to_open_gets_a_new_one() {
    let Some(mut shop) = Shop::with_room_for(2).await else {
        return;
    };
    let store = Arc::get_mut(&mut shop.store).unwrap();
    store.failed_opens.span = Duration::ZERO;
    let place = shop_team();
    let opened = shop.open("ana", &place).await.unwrap();
    assert!(!opened.replaces_lost);
    let chat = shop.turn("ana", opened).await;
    shop.stop_agents().await;

    // A sign-in says nothing about the session, however often it is asked for,
    // and an agent that ends says nothing at all.
    for refusal in ["-32000", "exit"] {
        std::fs::write(&shop.refusal, refusal).unwrap();
        for _ in 0..3 {
            assert!(shop.open("ana", &place).await.is_err(), "{refusal}");
        }
    }
    std::fs::write(&shop.refusal, "-32603").unwrap();
    for _ in 0..2 {
        assert!(shop.open("ana", &place).await.is_err());
        assert_eq!(shop.chat_of("ana", &place), Some(chat.0.clone()));
    }
    let new = shop.open("ana", &place).await.unwrap();
    assert!(new.is_new && new.replaces_lost);
    assert_ne!(new.chat, chat);
    assert_eq!(shop.chat_of("ana", &place), Some(new.chat.0.clone()));
    let new = shop.turn("ana", new).await;
    let again = shop.open("ana", &place).await.unwrap();
    assert_eq!((&again.chat, again.replaces_lost), (&new, false));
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
