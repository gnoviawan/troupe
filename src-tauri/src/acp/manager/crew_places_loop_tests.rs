//! Whose chat a member's chat is, through the production driver, at the
//! moments when that is easiest to lose: while the chat is being opened, and
//! once the group, or the member, is gone and work of it still runs.

use super::*;
use crate::crew::chat::open_place_chat;
use crate::crew::place::Place;
use crate::crew::CrewGroup;

fn group_of(id: &str, member: &str) -> CrewGroup {
    let group = json!({
        "id": id, "name": "Shop", "members": [member], "lead": member, "brief": "",
        "approvals": "allowAll",
    });
    serde_json::from_value(group).expect("group")
}

/// The requests in the ledger that `is_it` picks: whose each one is, and its
/// state.
fn requests(is_it: impl Fn(&Value) -> bool) -> Vec<Value> {
    let view = crate::crew::installed_for_test().requests.view();
    let requests = view["requests"].as_array().expect("requests");
    let picked = requests.iter().filter(|request| is_it(request));
    picked
        .map(|request| json!([request["memberId"], request["state"]]))
        .collect()
}

/// The agent uses a tool as soon as the host sets its mode, and answers only
/// once the test lets it. So the request is judged while the chat is in no
/// record yet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_tool_call_of_a_chat_that_is_being_opened_is_the_members() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let crew = crate::crew::installed_for_test();
    let in_group = Place::Group {
        id: "loop-opens-shop".to_string(),
    };
    for (name, place) in [
        ("loop-opens-own", Place::Personal),
        ("loop-opens-in-group", in_group),
        ("loop-opens-for-teammates", Place::Teammates),
        ("loop-opens-for-ideas", Place::Initiative),
    ] {
        let mut member = crate::crew::test_member(name);
        member.approvals = SubagentApprovals::AllowAll;
        member.brain.mode = Some("acts-at-once".to_string());
        crew.upsert_member(member, None).expect("member");
        if let Some(shop) = place.group() {
            crew.upsert_group(group_of(shop, name)).expect("group");
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("agent.py");
        std::fs::write(&script, MOCK_MEMBER).expect("script");
        let config = AgentConfig {
            config_id: None,
            name: "mock".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
            env: HashMap::new(),
            allow_terminal: false,
        };
        let asked = Arc::new(Asked::default());
        let acp = Arc::new(AcpManager::new(vec![asked.clone() as Arc<dyn EventSink>]));
        let opening = {
            let (acp, crew, place) = (acp.clone(), crew.clone(), place.clone());
            tokio::spawn(async move {
                let resolve = move |_: &str| Some(config.clone());
                open_place_chat(&acp, &crew, name, &place, &resolve).await
            })
        };

        let request = first_of(&asked).await;
        assert!(!opening.is_finished(), "{name}: the chat is not open yet");
        let id = request["requestId"].clone();
        assert_eq!(
            requests(|request| request["requestId"] == id),
            [json!([name, "pending"])],
            "{name}"
        );

        let home = MemberId::parse(name).expect("id");
        let home = crew.homes().checked_home(&home).expect("home");
        std::fs::write(home.join("go"), "").expect("go");
        let opened = tokio::time::timeout(Duration::from_secs(30), opening).await;
        let chat = opened.expect("bounded").expect("task").expect("a chat");
        let member = crew.member_working_in(&chat).expect("its member");
        assert_eq!(member.id, name);
        assert_eq!(crew.place_of(&chat), Some(place));
        for agent in acp.list_agents() {
            let _ = acp.kill(&agent).await;
        }
    }
}

/// The sub-agent may do everything by its own profile. Only that the host
/// still knows whose chat started it makes it ask.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_that_outlives_its_place_still_asks() {
    if super::super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let crew = crate::crew::installed_for_test();
    for end in ["leaves", "group-deleted", "let-go"] {
        let name = format!("loop-place-{end}");
        let shop = format!("{name}-shop");
        let member = Member::start(&name).await;
        let id = MemberId::parse(&name).expect("id");
        let hire = crew.state().member(&name).expect("member").created_at;
        crew.set_member_chat(&id, hire, None).expect("no own chat");
        crew.upsert_group(group_of(&shop, &name)).expect("group");
        crew.chat_in_group(&name, &shop, &member.chat.0);
        let helper = member.helper(&format!("{name}-helper")).await;

        let its_member = match end {
            "leaves" => {
                let mut group = group_of(&shop, &name);
                group.members.clear();
                group.lead = None;
                crew.upsert_group(group).expect("left the group");
                json!(name)
            }
            "group-deleted" => {
                crew.delete_group(&shop).expect("deleted");
                json!(name)
            }
            // Nobody's policy is left for it.
            _ => {
                crew.let_go(&name).expect("let go");
                Value::Null
            }
        };
        let acp = &member.acp;
        let turn = acp.start_prompt(&helper.0, helper.1.clone(), said("edit"), None, None);
        turn.await.expect("the helper goes on");
        member.asked().await;
        assert_eq!(
            requests(|request| request["sessionId"] == member.chat.0.as_str()),
            [json!([its_member, "pending"])],
            "{end}"
        );
        for agent in [&helper.0, &member.agent] {
            let _ = acp.kill(agent).await;
        }
    }
}
