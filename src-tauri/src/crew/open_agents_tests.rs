#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which agents are closed to make room, and which never. The agents answer
//! what the test says they do; `post_tests` runs the same against real ones.

use serde_json::json;

use super::*;
use crate::acp::config::SessionId;
use crate::acp::manager::ReapRecord;
use crate::acp::AgentActivity;
use crate::crew::{installed_for_test, test_member, CrewGroup};
use crate::web::agent_reaper::reap_idle_agents;

const SHOP: &str = "shop-team";

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn group(id: &str) -> Place {
    Place::Group { id: id.into() }
}

fn hire(store: &CrewStore, member: &str) {
    store.upsert_member(test_member(member), None).unwrap();
}

fn save_group(store: &CrewStore, id: &str, members: &[&str]) {
    let group = json!({ "id": id, "name": "Shop team", "members": members });
    let group: CrewGroup = serde_json::from_value(group).unwrap();
    store.upsert_group(group).unwrap();
}

/// An agent that has `chat` and is idle for `idle` seconds.
fn agent_with(acp: &AcpManager, chat: &str, idle: u64) -> (AgentId, Arc<ReapRecord>) {
    let agent = AgentId(format!("agent-of-{chat}"));
    let chats = HashSet::from([chat.to_string()]);
    let record = acp.install_test_agent_with_reap_state(agent.clone(), chats, false, false);
    record.activity.lock().last_active_at = Instant::now()
        .checked_sub(Duration::from_secs(idle))
        .expect("the clock is far enough from its origin");
    (agent, record)
}

/// A store with room for `limit` agents and four members in one group.
struct Shop {
    acp: Arc<AcpManager>,
    store: CrewStore,
    _dir: tempfile::TempDir,
}

impl Shop {
    fn with_room_for(limit: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = CrewStore::open(dir.path());
        store.open_agents.limit = limit;
        let members = ["ana", "ben", "cleo", "dan"];
        for member in members {
            hire(&store, member);
        }
        save_group(&store, SHOP, &members);
        Self {
            acp: Arc::new(AcpManager::new(Vec::new())),
            store,
            _dir: dir,
        }
    }

    /// `member` has a chat for the group, whose agent is idle for `idle`
    /// seconds.
    fn open(&self, member: &str, idle: u64) -> (AgentId, Arc<ReapRecord>) {
        let chat = format!("shop-{member}");
        self.store.chat_in_group(member, SHOP, &chat);
        agent_with(&self.acp, &chat, idle)
    }

    async fn room(&self, member: &str) -> Result<Option<Room>, NoRoom> {
        self.store.room(&self.acp, &id(member), &group(SHOP)).await
    }

    fn is_open(&self, agent: &AgentId) -> bool {
        self.acp.list_agents().contains(agent)
    }
}

#[test]
fn the_memory_of_the_machine_sets_the_limit() {
    let cases = [
        (Some(4 * GIB), 3),
        (Some(8 * GIB), 3),
        (Some(8 * GIB + 1), 5),
        (Some(16 * GIB), 5),
        (Some(16 * GIB + 1), 8),
        (Some(64 * GIB), 8),
        (None, 5),
    ];
    for (memory, limit) in cases {
        assert_eq!(limit_for(memory), limit, "{memory:?}");
    }
}

#[tokio::test]
async fn the_agent_that_is_idle_the_longest_is_closed_first() {
    let shop = Shop::with_room_for(3);
    let (ana, _) = shop.open("ana", 20);
    let (ben, _) = shop.open("ben", 40);
    drop(shop.room("cleo").await.unwrap().expect("a place"));
    assert_eq!(shop.acp.list_agents().len(), 2, "there was a free place");

    let (cleo, _) = shop.open("cleo", 30);
    let room = shop.room("dan").await.unwrap();
    assert!(room.is_some());
    assert!(!shop.is_open(&ben));
    assert!(shop.is_open(&ana) && shop.is_open(&cleo));
}

type Edit = fn(&mut AgentActivity);

#[tokio::test]
async fn an_agent_at_work_is_never_closed() {
    let cases: [(&str, Edit); 4] = [
        ("a turn", |a| a.active_turns = 1),
        ("a sub-agent", |a| a.running_subagents = 1),
        ("a Troupe sub-agent", |a| a.running_orchestrated_runs = 1),
        ("work outside a turn", |a| a.unprompted_sessions = 1),
    ];
    for (what, begin) in cases {
        let shop = Shop::with_room_for(1);
        let (ana, record) = shop.open("ana", 60);
        begin(&mut record.activity.lock());
        assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "{what}");
        assert!(shop.is_open(&ana), "{what}");

        // With two places the idle one goes, though it was active later.
        let mut shop = shop;
        shop.store.open_agents.limit = 2;
        let (ben, _) = shop.open("ben", 1);
        assert!(shop.room("cleo").await.is_ok(), "{what}");
        assert!(shop.is_open(&ana) && !shop.is_open(&ben), "{what}");
    }
}

/// One that waits for an answer nobody gives, or left a server running, would
/// hold up every other member for a day.
#[tokio::test]
async fn an_agent_whose_turn_does_not_go_on_lends_its_place_at_once() {
    let cases: [(&str, Edit); 5] = [
        ("an approval", |a| {
            (a.active_turns, a.pending_permissions) = (1, 1);
        }),
        ("a question", |a| {
            (a.active_turns, a.pending_questions) = (1, 1);
        }),
        ("a form", |a| {
            (a.active_turns, a.pending_elicitations) = (1, 1);
        }),
        ("a command", |a| a.running_background_commands = 1),
        ("a terminal", |a| a.running_terminals = 1),
    ];
    for (what, begin) in cases {
        let shop = Shop::with_room_for(1);
        let (ana, record) = shop.open("ana", 0);
        begin(&mut record.activity.lock());
        let _ben = shop.room("ben").await.expect(what);
        assert!(shop.is_open(&ana), "{what}: its work goes on");
        // It lent one place, and Ben starts in it.
        assert_eq!(shop.room("cleo").await.unwrap_err(), NoRoom, "{what}");
    }
}

#[tokio::test]
async fn an_agent_whose_turn_hangs_lends_its_place_after_two_hours() {
    let shop = Shop::with_room_for(1);
    let (_, record) = shop.open("ana", 0);
    let mut activity = record.activity.lock();
    activity.active_turns = 1;
    let since = activity.last_active_at;
    assert!(!lends(
        &activity,
        since + HANGS_AFTER - Duration::from_secs(1)
    ));
    assert!(lends(&activity, since + HANGS_AFTER));
}

#[tokio::test]
async fn six_open_approvals_stop_nobody_and_a_seventh_does_on_a_full_host() {
    let shop = Shop::with_room_for(1);
    let asks = |chat: String| {
        shop.store.chat_in_group("ana", SHOP, &chat);
        let (_, record) = agent_with(&shop.acp, &chat, 0);
        record.activity.lock().pending_permissions = 1;
    };
    for n in 0..6 {
        asks(format!("shop-ana-{n}"));
    }
    drop(shop.room("ben").await.unwrap().expect("a place"));
    asks("shop-ana-6".to_string());
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom);
    assert_eq!(shop.acp.list_agents().len(), 7, "none was closed");
}

/// The turn begins after the agent was found idle.
#[tokio::test]
async fn an_agent_that_gets_a_turn_right_before_the_stop_stays() {
    let shop = Shop::with_room_for(1);
    let (ana, record) = shop.open("ana", 60);
    *record.turn_begins_at_probe.lock() = Some(3);
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom);
    assert!(shop.is_open(&ana));
}

/// The agent looks idle until its driver gets the prompt.
#[tokio::test]
async fn an_agent_that_is_about_to_get_a_prompt_is_never_closed() {
    let shop = Shop::with_room_for(1);
    let (ana, _) = shop.open("ana", 60);
    let chat = "shop-ana";

    let turn = shop.acp.starting_turns().begin(&ana, chat, None);
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "a prompt");
    drop(turn);
    let moving = shop.acp.begin_host_move(&SessionId(chat.into())).await;
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "a move");
    drop(moving);
    assert!(shop.store.requests.claim_edits(chat));
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "an edit");
    assert!(shop.is_open(&ana));

    // Another try of an edit the agent refused opens the chat again.
    shop.store.requests.edit_refused(chat);
    assert!(shop.room("ben").await.unwrap().is_some());
    assert!(!shop.is_open(&ana));
}

/// An agent that knows no call to open a session again loses it.
#[tokio::test]
async fn an_agent_that_loses_its_chat_is_closed_last() {
    let shop = Shop::with_room_for(2);
    let (ana, _) = shop.open("ana", 60);
    let (ben, _) = shop.open("ben", 10);
    shop.acp.let_test_agent_resume(&ben);
    assert!(shop.room("cleo").await.unwrap().is_some());
    assert!(shop.is_open(&ana) && !shop.is_open(&ben));
}

/// A client may open the chat of a group on the agent of the personal one.
#[tokio::test]
async fn a_chat_that_is_live_on_a_personal_agent_needs_no_place() {
    let shop = Shop::with_room_for(1);
    let hire = shop.store.state().member("ana").unwrap().created_at;
    let personal = shop
        .store
        .set_member_chat(&id("ana"), hire, Some("ana-chat"));
    personal.unwrap();
    shop.store.chat_in_group("ana", SHOP, "shop-ana");
    let both = HashSet::from(["ana-chat".to_string(), "shop-ana".to_string()]);
    let own = AgentId("agent-of-ana".into());
    shop.acp
        .install_test_agent_with_reap_state(own.clone(), both, false, false);
    let (ben, _) = shop.open("ben", 60);

    let ana = shop.room("ana").await.unwrap();
    assert!(ana.is_some());
    assert!(shop.is_open(&ben), "nothing is closed for it");
    // It is held now, and still does not count.
    assert!(shop.room("cleo").await.unwrap().is_some());
    assert!(!shop.is_open(&ben) && shop.is_open(&own));
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_hangs_does_not_hold_up_the_others() {
    let shop = Shop::with_room_for(1);
    let hangs = AgentId("hangs".into());
    shop.acp
        .install_test_agent_that_stops_answering(hangs.clone());
    let (ana, _) = shop.open("ana", 60);
    let room = tokio::time::timeout(Duration::from_secs(60), shop.room("ben")).await;
    assert!(room.expect("an answer").unwrap().is_some());
    assert!(shop.is_open(&hangs) && !shop.is_open(&ana));
}

/// After changes of agents there may be more than one too many.
#[tokio::test]
async fn too_many_open_agents_go_one_by_one_as_they_get_idle() {
    let mut shop = Shop::with_room_for(3);
    let (ana, _) = shop.open("ana", 60);
    let (ben, record) = shop.open("ben", 60);
    record.activity.lock().active_turns = 1;
    shop.store.open_agents.limit = 1;
    assert_eq!(shop.room("cleo").await.unwrap_err(), NoRoom);
    assert!(!shop.is_open(&ana) && shop.is_open(&ben));
    record.activity.lock().active_turns = 0;
    assert!(shop.room("cleo").await.unwrap().is_some());
    assert!(!shop.is_open(&ben));
}

#[tokio::test]
async fn a_personal_chat_needs_no_place_and_does_not_make_one() {
    let shop = Shop::with_room_for(1);
    let hire = shop.store.state().member("ana").unwrap().created_at;
    let personal = shop
        .store
        .set_member_chat(&id("ana"), hire, Some("ana-chat"));
    personal.unwrap();
    let (own, _) = agent_with(&shop.acp, "ana-chat", 60);
    let (other, _) = agent_with(&shop.acp, "no-members-chat", 60);
    let (ben, _) = shop.open("ben", 5);

    let own_place = Place::Personal;
    let room = shop.store.room(&shop.acp, &id("cleo"), &own_place).await;
    assert!(room.unwrap().is_none());
    assert_eq!(shop.acp.list_agents().len(), 3);
    assert!(shop.room("cleo").await.unwrap().is_some());
    assert!(shop.is_open(&own) && shop.is_open(&other) && !shop.is_open(&ben));
}

/// Until its turn begins an agent looks idle, or is not there yet.
#[tokio::test]
async fn a_place_is_kept_until_it_is_let_go() {
    let shop = Shop::with_room_for(1);
    let first = shop.room("ana").await.unwrap();
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "ana starts");
    let same = shop.room("ana").await.unwrap();
    assert!(same.is_some(), "it is hers already");
    drop(first);
    let (ana, _) = shop.open("ana", 60);
    assert_eq!(shop.room("ben").await.unwrap_err(), NoRoom, "ana is open");
    assert!(shop.is_open(&ana));

    drop(same);
    assert!(shop.room("ben").await.unwrap().is_some());
    assert!(!shop.is_open(&ana));
}

#[tokio::test]
async fn a_chat_that_ended_counts_until_its_agent_is_closed() {
    let shop = Shop::with_room_for(1);
    let (old, _) = shop.open("ana", 60);
    save_group(&shop.store, SHOP, &["ben", "cleo", "dan"]);
    assert!(shop.room("ben").await.unwrap().is_some());
    assert!(!shop.is_open(&old));
}

/// The reaper asks the store of the host, so this test does too.
#[tokio::test]
async fn an_agent_for_a_group_is_reaped_after_five_minutes_and_a_personal_one_is_not() {
    let store = installed_for_test();
    hire(&store, "open-agents-ana");
    let hired = store.state().member("open-agents-ana").unwrap().created_at;
    store
        .set_member_chat(&id("open-agents-ana"), hired, Some("open-agents-own"))
        .unwrap();
    save_group(&store, "open-agents-shop", &["open-agents-ana"]);
    store.chat_in_group("open-agents-ana", "open-agents-shop", "open-agents-group");

    let acp = Arc::new(AcpManager::new(Vec::new()));
    let (own, _) = agent_with(&acp, "open-agents-own", 0);
    let (shop, _) = agent_with(&acp, "open-agents-group", 0);
    let half_an_hour = Duration::from_secs(30 * 60);
    let after = |minutes: u64| Instant::now() + Duration::from_secs(minutes * 60);
    assert!(reap_idle_agents(&acp, after(4), half_an_hour)
        .await
        .is_empty());
    // An edit that is about to go there keeps it.
    assert!(store.requests.claim_edits("open-agents-group"));
    assert!(reap_idle_agents(&acp, after(6), half_an_hour)
        .await
        .is_empty());
    assert!(store.requests.next_edit("open-agents-group").is_none());
    assert_eq!(reap_idle_agents(&acp, after(6), half_an_hour).await, [shop]);
    assert_eq!(reap_idle_agents(&acp, after(31), half_an_hour).await, [own]);

    // A shorter window that the owner chose stays.
    let (shop, _) = agent_with(&acp, "open-agents-group", 0);
    let minute = Duration::from_secs(60);
    assert_eq!(reap_idle_agents(&acp, after(2), minute).await, [shop]);
}
