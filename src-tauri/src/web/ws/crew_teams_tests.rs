//! The card of a team, as a client watches and presses it.

use super::*;
use crate::acp::host_mcp::crew_team::{TeamGroupInput, TeamInput, TeamPersonInput};
use crate::web::ws::crew_teams::watch_teams;

const ANSWER: &str = "crew_team_answer";

type Prompts = Arc<parking_lot::Mutex<Vec<Vec<agent_client_protocol::v1::schema::ContentBlock>>>>;

/// [`host`] and what the agent of the member `name` is sent.
fn host_that_hears(name: &str) -> (Host, Prompts) {
    let host = host(name);
    let agent = crate::acp::AgentId(format!("{name}-agent"));
    let chats = vec![format!("{name}-chat"), format!("{name}-launch")];
    let acp = &host.env.acp;
    let prompts = acp.install_scripted_agent_with_chats(agent, chats, vec![]);
    host.crew.teams.are_shown();
    (host, prompts)
}

/// Somebody called `name`, in a group of the same name with who suggests it.
fn team(name: &str) -> TeamInput {
    TeamInput {
        people: vec![TeamPersonInput {
            name: name.to_string(),
            title: "Price research".to_string(),
            role: "Read the prices of five shops.".to_string(),
            why: "You ask for prices every morning.".to_string(),
            apps: Vec::new(),
        }],
        group: Some(TeamGroupInput {
            name: name.to_string(),
            brief: "Know what the others ask.".to_string(),
            members: vec!["me".to_string(), name.to_string()],
            lead: None,
        }),
    }
}

/// The team `name` that waits in `chat`, as a client sees it.
fn suggest(crew: &CrewStore, chat: &str, name: &str) -> Value {
    json!(crew.suggest_team(chat, team(name)).unwrap().proposal)
}

fn yes(proposal: &Value) -> Value {
    let hire = |one: &Value| {
        json!({
            "key": one["key"], "name": one["name"], "title": one["title"], "role": one["role"]
        })
    };
    let people = proposal["people"].as_array().unwrap();
    json!({
        "proposalId": proposal["id"], "yes": true,
        "people": people.iter().map(hire).collect::<Vec<_>>(),
        "group": proposal["group"],
    })
}

/// The prompts that tell of a team, once there is one and after a while in which
/// another could come.
async fn told(prompts: &Prompts) -> Vec<String> {
    let of_teams = || -> Vec<String> {
        let prompts = prompts.lock();
        let texts = prompts.iter().map(|prompt| json!(prompt).to_string());
        texts
            .filter(|text| text.contains("<troupe-team>"))
            .collect()
    };
    let began = std::time::Instant::now();
    while of_teams().is_empty() {
        assert!(began.elapsed().as_secs() < 20, "nobody was told");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    of_teams()
}

#[tokio::test]
async fn one_press_hires_and_who_suggested_it_goes_on_once() {
    let (host, prompts) = host_that_hears("tm-press");
    let env = &host.env;
    let proposal = suggest(&host.crew, "tm-press-chat", "Tm Scout");
    let press = yes(&proposal);
    let made = ok(env, ANSWER, Some("yes-1"), press.clone()).await;
    assert_eq!(made["state"], "made");
    assert_eq!(made["people"][0]["memberId"], "tm-scout");
    assert_eq!(made["group"]["groupId"], "tm-scout");
    // The answer was lost on the way, and another device pressed too.
    assert_eq!(ok(env, ANSWER, Some("yes-1"), press.clone()).await, made);
    let other = without_ledger(env);
    assert_eq!(ok(&other, ANSWER, Some("yes-2"), press).await, made);
    let crew = host.crew.state();
    let scouts = crew.members.iter().filter(|one| one.name == "Tm Scout");
    assert_eq!(scouts.count(), 1);

    let told = told(&prompts).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("I set up the team you suggested."));
    assert!(told[0].contains("(tm-scout), Price research"), "{told:?}");

    let no = json!({ "proposalId": proposal["id"], "yes": false });
    let late = send_request(env, ANSWER, Some("no-1"), no).await;
    let error = late.err.unwrap();
    assert_eq!(error.code, "REVISION_CONFLICT");
    let details = error.details.unwrap();
    assert_eq!(details["reason"], "closed");
    assert_eq!(details["current"], made);
}

#[tokio::test]
async fn a_team_from_a_group_goes_on_in_that_group() {
    let (host, prompts) = host_that_hears("tm-group");
    let env = &host.env;
    let proposal = suggest(&host.crew, "tm-group-launch", "Tm Penny");
    let place = json!({ "kind": "group", "id": "tm-group-group" });
    assert_eq!(proposal["from"]["place"], place);
    ok(env, ANSWER, Some("yes-1"), yes(&proposal)).await;
    let told = told(&prompts).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("(tm-penny), Price research"), "{told:?}");
    let page = json!({ "groupId": "tm-group-group" });
    let page = ok(env, "crew_group_messages", None, page).await;
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0]["text"], "I set up the team you suggested.");
    assert_eq!(entries[1]["memberId"], "tm-group");
}

#[tokio::test]
async fn a_refused_press_says_whose_name_it_is_and_a_no_begins_no_turn() {
    let (host, prompts) = host_that_hears("tm-no");
    let env = &host.env;
    let proposal = suggest(&host.crew, "tm-no-chat", "Tm Rani");
    let mut press = yes(&proposal);
    press["people"][0]["name"] = json!("member TM-NO");
    let refused = send_request(env, ANSWER, Some("yes-1"), press).await;
    let error = refused.err.unwrap();
    assert_eq!(error.code, "VALIDATION_ERROR");
    let details = json!({ "reason": "nameTaken", "person": "p1", "memberId": "tm-no" });
    assert_eq!(error.details, Some(details));

    let no = json!({ "proposalId": proposal["id"], "yes": false });
    let refused = ok(env, ANSWER, Some("no-1"), no).await;
    assert_eq!(refused["state"], "refused");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(prompts.lock().is_empty());
    let gone = json!({ "proposalId": "gone", "yes": true });
    assert_eq!(code(env, ANSWER, Some("yes-2"), gone).await, "not_found");
    let wrong = json!({ "proposalId": 7 });
    let wrong = code(env, ANSWER, Some("yes-3"), wrong).await;
    assert_eq!(wrong, "VALIDATION_ERROR");
}

/// A crew of its own: others share the installed one and its file of teams.
fn own_crew(relay: &Arc<WsRelaySink>) -> (tempfile::TempDir, CrewStore) {
    let dir = tempfile::tempdir().unwrap();
    let crew = CrewStore::open(dir.path());
    crate::crew::attach_watch(&crew, Arc::clone(relay));
    crew.upsert_member(crate::crew::test_member("ana"), None)
        .unwrap();
    let hire = crew.state().members[0].created_at;
    let ana = MemberId::parse("ana").unwrap();
    crew.set_member_chat(&ana, hire, Some("ana-chat")).unwrap();
    (dir, crew)
}

#[tokio::test]
async fn a_watching_screen_gets_every_proposal_and_then_members_may_suggest() {
    let mut host = host("tm-watch");
    let (_dir, crew) = own_crew(&host.env.relay);
    let refused = crew.suggest_team("ana-chat", team("Scout")).unwrap_err();
    assert_eq!(refused.code, "no_card");
    assert!(watch_teams("w".to_string(), &crew, &host.env).ok);
    let mut next = || match host.out.try_recv() {
        Ok(Outbound::Watch(frame)) => serde_json::to_value(frame).unwrap(),
        other => panic!("no frame: {:?}", other.is_ok()),
    };
    assert_eq!(next()["state"], json!({ "proposals": [] }));
    let proposal = suggest(&crew, "ana-chat", "Scout");
    let frame = next();
    assert_eq!(frame["scope"], "teams");
    assert_eq!(frame["delta"], json!({ "proposals": [proposal] }));
}

#[tokio::test]
async fn a_screen_that_may_not_press_is_none_to_suggest_a_team_to() {
    let host = host("tm-looks");
    let (_dir, crew) = own_crew(&host.env.relay);
    let name = "remote-read-only".to_string();
    host.env.browser_principal.set(name).unwrap();
    assert!(watch_teams("w".to_string(), &crew, &host.env).ok);
    assert!(!crew.teams.were_shown());
}
