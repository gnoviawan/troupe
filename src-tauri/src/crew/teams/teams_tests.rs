#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A team from the suggestion to the people that work, with what can go wrong in
//! between.

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use troupe_protocol::ws::{CrewTeamAnswerPayload, CrewTeamGroup, CrewTeamSeat};

use super::*;
use crate::acp::config::AgentId;
use crate::acp::host_mcp::crew_team::{TeamGroupInput, TeamInput, TeamPersonInput};
use crate::crew::told::AgentSession;
use crate::crew::{test_member, CrewStore, MemberId};
use crate::web::prompt_turn::TurnOrigin;

const ROLE: &str = "Read the prices of five shops every morning.\nAsk agus@kopilain.example.";

struct Shop {
    dir: tempfile::TempDir,
    store: Arc<CrewStore>,
}

/// Ana and Ben, who has the name "Ben", and a screen that shows cards.
fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    for (id, name) in [("ana", "Ana"), ("ben", "Ben")] {
        let mut member = test_member(id);
        member.name = name.to_string();
        member.brain.model = Some("large".to_string());
        store.upsert_member(member, None).unwrap();
        let hire = store.state().member(id).unwrap().created_at;
        let chat = format!("{id}-chat");
        let id = MemberId::parse(id).unwrap();
        store.set_member_chat(&id, hire, Some(&chat)).unwrap();
    }
    store.teams.are_shown();
    Shop { dir, store }
}

fn person(name: &str) -> TeamPersonInput {
    TeamPersonInput {
        name: name.to_string(),
        title: "Price research".to_string(),
        role: ROLE.to_string(),
        why: "You ask for prices every morning.".to_string(),
        apps: vec!["Google Sheets".to_string()],
    }
}

/// Scout and Penny, in a group that Ana leads.
fn team() -> TeamInput {
    TeamInput {
        people: vec![person("Scout"), person("Penny")],
        group: Some(TeamGroupInput {
            name: "Market watch".to_string(),
            brief: "Know what the others ask.".to_string(),
            members: vec!["Scout".into(), "penny".into(), "me".into(), "Ben".into()],
            lead: Some("me".to_string()),
        }),
    }
}

/// Yes to `proposal` as it stands on the card.
fn yes(proposal: &CrewTeamProposal) -> CrewTeamAnswerPayload {
    let hire = |one: &troupe_protocol::ws::CrewTeamPerson| CrewTeamHire {
        key: one.key.clone(),
        name: one.name.clone(),
        title: one.title.clone(),
        role: one.role.clone(),
        avatar: None,
    };
    CrewTeamAnswerPayload {
        proposal_id: proposal.id.clone(),
        yes: true,
        people: proposal.people.iter().map(hire).collect(),
        group: proposal.group.clone(),
    }
}

fn no(proposal: &CrewTeamProposal) -> CrewTeamAnswerPayload {
    CrewTeamAnswerPayload {
        proposal_id: proposal.id.clone(),
        yes: false,
        people: Vec::new(),
        group: None,
    }
}

fn hired(key: &str) -> CrewTeamSeat {
    CrewTeamSeat::Person {
        key: key.to_string(),
    }
}

fn member(id: &str) -> CrewTeamSeat {
    CrewTeamSeat::Member { id: id.to_string() }
}

impl Shop {
    fn restarts(&mut self) {
        self.store = Arc::new(CrewStore::open(self.dir.path()));
    }

    fn suggests(&self, team: TeamInput) -> CrewTeamProposal {
        self.store.suggest_team("ana-chat", team).unwrap().proposal
    }

    fn not_suggested(&self, team: TeamInput) -> &'static str {
        self.store.suggest_team("ana-chat", team).unwrap_err().code
    }

    fn answers(&self, said: &CrewTeamAnswerPayload) -> CrewTeamProposal {
        self.store.answer_team(said).unwrap().proposal
    }

    fn refused(&self, said: &CrewTeamAnswerPayload) -> CrewTeamRefused {
        match self.store.answer_team(said) {
            Err(TeamError::Refused(refused)) => *refused,
            other => panic!("not refused: {other:?}"),
        }
    }

    fn names(&self) -> Vec<String> {
        let state = self.store.state();
        state.members.iter().map(|one| one.name.clone()).collect()
    }

    fn role(&self, id: &str) -> String {
        let id = MemberId::parse(id).unwrap();
        self.store.homes().read_role(&id).text
    }

    fn all(&self) -> Vec<CrewTeamProposal> {
        let all: CrewTeams = serde_json::from_value(self.store.teams.value()).unwrap();
        all.proposals
    }

    /// What the next turn of `chat` says of teams. The user `said` something for
    /// it, or nobody did.
    async fn hears(&self, chat: &str, said: Option<&str>) -> String {
        let answering = self.store.answers(chat, Some("turn"), None, said);
        let admitted = self
            .store
            .admit_turn_at(chat, TurnOrigin::User, now_ms())
            .unwrap()
            .unwrap();
        let session = AgentSession::Process(AgentId("one".to_string()));
        let telling = self.store.tell(admitted, session, false, None).await;
        let telling = telling.unwrap();
        let text = telling.text.clone().unwrap_or_default();
        telling.told();
        answering.end();
        let block = text.split_once("<troupe-team>");
        block.map_or_else(String::new, |(_, block)| block.to_string())
    }
}

#[test]
fn nothing_is_there_before_the_press_and_one_press_makes_all_of_it() {
    let shop = shop();
    let proposal = shop.suggests(team());
    assert_eq!(proposal.state, CrewTeamState::Open);
    assert_eq!(proposal.from.chat_id.as_deref(), Some("ana-chat"));
    assert_eq!(shop.names(), ["Ana", "Ben"]);
    assert!(shop.store.state().groups.is_empty());
    assert!(!shop.dir.path().join("crew/scout").exists());

    let made = shop.answers(&yes(&proposal));
    assert_eq!(made.state, CrewTeamState::Made);
    let ids: Vec<_> = made
        .people
        .iter()
        .map(|one| one.member_id.clone())
        .collect();
    assert_eq!(ids, [Some("scout".to_string()), Some("penny".to_string())]);
    assert!(made.people.iter().all(|one| one.role.is_empty()));
    assert_eq!(shop.names(), ["Ana", "Ben", "Scout", "Penny"]);
    assert_eq!(shop.role("scout"), ROLE);
    let state = shop.store.state();
    let group = state.group("market-watch").unwrap();
    assert_eq!(group.members, ["scout", "penny", "ana", "ben"]);
    assert_eq!(group.lead.as_deref(), Some("ana"));
    assert_eq!(group.brief, "Know what the others ask.");
    assert!(group.revision > 0);
}

/// A wish for an app stays words, and the model of who suggested is not copied.
#[test]
fn a_new_teammate_starts_like_one_that_was_hired_by_hand() {
    let shop = shop();
    shop.answers(&yes(&shop.suggests(team())));
    let by_hand: CrewMember = serde_json::from_value(json!({
        "id": "scout", "name": "Scout", "title": "Price research",
        "avatar": null, "brain": { "agentId": "claude-acp", "model": null }
    }))
    .unwrap();
    let hired = shop.store.state().member("scout").unwrap().clone();
    let created_at = hired.created_at;
    assert!(created_at > 0);
    assert_eq!(
        hired,
        CrewMember {
            created_at,
            ..by_hand
        }
    );
}

#[test]
fn a_person_changes_what_they_want_and_leaves_out_who_they_want() {
    let shop = shop();
    let proposal = shop.suggests(team());
    let mut said = yes(&proposal);
    said.people.truncate(1);
    said.people[0].name = "  Scout Kid ".to_string();
    said.people[0].role = "Look at two shops.".to_string();
    said.people[0].avatar = Some("3.1.0.2.0".to_string());
    let made = shop.answers(&said);
    assert_eq!(shop.names(), ["Ana", "Ben", "Scout Kid"]);
    assert_eq!(shop.role("scout-kid"), "Look at two shops.");
    let state = shop.store.state();
    let avatar = state.member("scout-kid").unwrap().avatar.clone();
    assert_eq!(avatar.as_deref(), Some("3.1.0.2.0"));
    assert_eq!(
        state.group("market-watch").unwrap().members,
        ["scout-kid", "ana", "ben"]
    );
    assert_eq!(made.people[0].name, "Scout Kid");
    assert_eq!(made.people[1].member_id, None, "Penny was left out");
}

#[test]
fn the_group_can_be_left_out_and_can_be_all_there_is() {
    let shop = shop();
    let mut said = yes(&shop.suggests(team()));
    said.group = None;
    let made = shop.answers(&said);
    assert!(shop.store.state().groups.is_empty());
    assert_eq!(made.group.unwrap().group_id, None);

    let alone = TeamInput {
        people: Vec::new(),
        group: Some(TeamGroupInput {
            name: "Market watch".to_string(),
            brief: "Prices.".to_string(),
            members: vec!["Scout".into(), "me".into()],
            lead: None,
        }),
    };
    let made = shop.answers(&yes(&shop.suggests(alone)));
    assert_eq!(made.state, CrewTeamState::Made);
    let state = shop.store.state();
    assert_eq!(state.groups.len(), 1);
    assert_eq!(state.groups[0].members, ["scout", "ana"]);
    assert_eq!(state.groups[0].lead, None);
}

/// The member corrects itself: the user saw nothing yet.
#[test]
fn a_member_hears_what_is_wrong_with_its_team_before_the_user_sees_it() {
    let shop = shop();
    let with = |edit: &dyn Fn(&mut TeamInput)| {
        let mut team = team();
        edit(&mut team);
        shop.not_suggested(team)
    };
    assert_eq!(
        with(&|team| team.people[0].name = "ben ".into()),
        "name_taken"
    );
    assert_eq!(
        with(&|team| team.people[1].name = "scout".into()),
        "name_taken"
    );
    let lead = |team: &mut TeamInput| {
        let group = team.group.as_mut().unwrap();
        group.members.pop();
        group.lead = Some("Ben".to_string());
    };
    assert_eq!(with(&lead), "lead_left_out");
    let stranger = |team: &mut TeamInput| {
        team.group.as_mut().unwrap().members.push("Zoe".to_string());
    };
    assert_eq!(with(&stranger), "unknown_teammate");
    let empty = |team: &mut TeamInput| {
        let group = team.group.as_mut().unwrap();
        (group.members, group.lead) = (Vec::new(), None);
    };
    assert_eq!(with(&empty), "invalid_input");
    for edit in [
        (|team| team.people[0].name = "Sc\nout".into()) as fn(&mut TeamInput),
        |team| team.people[0].role = " ".into(),
        |team| team.people[0].role = "x".repeat(8_001),
        |team| team.people[0].why = "x".repeat(241),
        |team| team.people[0].apps = vec!["Mail".into(); 6],
        |team| team.people = (0..11).map(|n| person(&format!("P{n}"))).collect(),
        |team| *team = TeamInput::default(),
    ] {
        assert_eq!(with(&edit), "invalid_input");
    }
    let group = json!({ "id": "other", "name": "market  Watch", "members": ["ben"] });
    let group: CrewGroup = serde_json::from_value(group).unwrap();
    shop.store.upsert_group(group).unwrap();
    assert_eq!(with(&|_| {}), "group_name_taken");
    assert!(shop.all().is_empty());
}

#[test]
fn a_full_crew_says_how_many_it_still_takes() {
    let mut shop = shop();
    Arc::get_mut(&mut shop.store).unwrap().max_members = 3;
    let full = shop.store.suggest_team("ana-chat", team()).unwrap_err();
    assert_eq!(full.code, "crew_full");
    assert!(full.message.contains("room for 1 more"), "{}", full.message);

    Arc::get_mut(&mut shop.store).unwrap().max_members = 4;
    let proposal = shop.suggests(team());
    shop.store.upsert_member(test_member("zoe"), None).unwrap();
    let refused = shop.refused(&yes(&proposal));
    assert_eq!(refused.reason, CrewTeamRefusal::CrewFull);
    assert_eq!(refused.room, Some(1));

    let store = Arc::get_mut(&mut shop.store).unwrap();
    (store.max_members, store.max_groups) = (9, 0);
    let refused = shop.refused(&yes(&proposal));
    assert_eq!(refused.reason, CrewTeamRefusal::TooManyGroups);
}

/// The crew may be another one than when the team was suggested.
#[test]
fn a_press_that_cannot_be_says_why_and_the_card_waits() {
    let shop = shop();
    let proposal = shop.suggests(team());
    let said = yes(&proposal);

    let mut zoe = test_member("zoe");
    zoe.name = "SCOUT".to_string();
    shop.store.upsert_member(zoe, None).unwrap();
    let refused = shop.refused(&said);
    assert_eq!(refused.reason, CrewTeamRefusal::NameTaken);
    assert_eq!(refused.person.as_deref(), Some("p1"));
    assert_eq!(refused.member_id.as_deref(), Some("zoe"));
    shop.store.let_go("zoe").unwrap();

    let mut twice = said.clone();
    twice.people[1].name = "Scout".to_string();
    let refused = shop.refused(&twice);
    assert_eq!(refused.reason, CrewTeamRefusal::NameTaken);
    assert_eq!(
        (refused.person.as_deref(), refused.member_id),
        (Some("p2"), None)
    );

    let led_by = |lead: CrewTeamSeat, members: Vec<CrewTeamSeat>| {
        let mut said = said.clone();
        said.people.truncate(1);
        let group = CrewTeamGroup {
            members,
            lead: Some(lead),
            ..said.group.clone().unwrap()
        };
        said.group = Some(group);
        shop.refused(&said).reason
    };
    let penny = led_by(hired("p2"), vec![hired("p1"), hired("p2")]);
    assert_eq!(penny, CrewTeamRefusal::LeadLeftOut);
    let outside = led_by(member("ben"), vec![hired("p1")]);
    assert_eq!(outside, CrewTeamRefusal::LeadLeftOut);
    let empty = led_by(hired("p2"), vec![hired("p2")]);
    assert_eq!(empty, CrewTeamRefusal::EmptyGroup);

    let mut nothing = said.clone();
    (nothing.people, nothing.group) = (Vec::new(), None);
    assert_eq!(shop.refused(&nothing).reason, CrewTeamRefusal::Nothing);

    shop.store.let_go("ben").unwrap();
    let refused = shop.refused(&said);
    assert_eq!(refused.reason, CrewTeamRefusal::MemberGone);
    assert_eq!(refused.member_id.as_deref(), Some("ben"));

    let mut blank = said.clone();
    blank.group = None;
    blank.people[1].name = " ".to_string();
    let blank = shop.store.answer_team(&blank).unwrap_err();
    assert_eq!(blank.code(), "VALIDATION_ERROR");

    assert_eq!(shop.names(), ["Ana"], "nothing of it was made");
    assert_eq!(shop.all(), [proposal]);
}

#[test]
fn the_same_press_again_makes_nobody_twice() {
    let mut shop = shop();
    let proposal = shop.suggests(team());
    let said = yes(&proposal);
    let first = shop.store.answer_team(&said).unwrap();
    assert!(first.is_new);
    for _ in 0..2 {
        let again = shop.store.answer_team(&said).unwrap();
        assert!(!again.is_new);
        assert_eq!(again.proposal, first.proposal);
        shop.restarts();
    }
    assert_eq!(shop.names(), ["Ana", "Ben", "Scout", "Penny"]);
    assert_eq!(shop.store.state().groups.len(), 1);

    let late = shop.refused(&no(&proposal));
    assert_eq!(late.reason, CrewTeamRefusal::Closed);
    assert_eq!(late.current.as_deref(), Some(&first.proposal));
    let unknown = CrewTeamAnswerPayload {
        proposal_id: "none".to_string(),
        ..no(&proposal)
    };
    let unknown = shop.store.answer_team(&unknown).unwrap_err();
    assert_eq!(unknown.code(), "not_found");
}

/// The ids of people who left are never given again.
#[test]
fn a_new_teammate_does_not_get_the_folder_of_one_who_left() {
    let shop = shop();
    shop.answers(&yes(&shop.suggests(team())));
    shop.store.let_go("scout").unwrap();
    let only_scout = TeamInput {
        people: vec![person("Scout"), person("Ümit"), person("猫")],
        group: None,
    };
    let made = shop.answers(&yes(&shop.suggests(only_scout)));
    let ids = made
        .people
        .iter()
        .filter_map(|one| one.member_id.as_deref());
    assert_eq!(ids.collect::<Vec<_>>(), ["scout-2", "mit", "teammate"]);
}

/// The files as they are while the team is being made.
fn while_made(shop: &Shop, said: &CrewTeamAnswerPayload) -> (Vec<u8>, Vec<u8>) {
    let seen = Arc::new(Mutex::new(None));
    let (dir, sees) = (shop.dir.path().to_path_buf(), Arc::clone(&seen));
    shop.store.teams.on_change(move |all| {
        if all["proposals"][0]["state"] == "making" {
            let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
            *sees.lock() = Some((read(FILE_NAME), read("crew.json")));
        }
    });
    shop.answers(said);
    let seen = seen.lock().take();
    seen.expect("the plan is saved first")
}

#[test]
fn a_host_that_stopped_before_anybody_was_hired_shows_the_card_again() {
    let mut shop = shop();
    let proposal = shop.suggests(team());
    let mut said = yes(&proposal);
    said.people[0].name = "Kid".to_string();
    let (teams, crew) = while_made(&shop, &said);
    std::fs::write(shop.dir.path().join(FILE_NAME), teams).unwrap();
    std::fs::write(shop.dir.path().join("crew.json"), crew).unwrap();
    std::fs::remove_dir_all(shop.dir.path().join("crew/kid")).unwrap();
    std::fs::remove_dir_all(shop.dir.path().join("crew/penny")).unwrap();

    shop.restarts();
    assert_eq!(shop.names(), ["Ana", "Ben"]);
    assert_eq!(shop.all(), [proposal], "as it was suggested");
    shop.answers(&said);
    assert_eq!(shop.names(), ["Ana", "Ben", "Kid", "Penny"]);
}

#[test]
fn a_host_that_stopped_after_everybody_was_hired_writes_the_roles() {
    let mut shop = shop();
    let said = yes(&shop.suggests(team()));
    let (teams, _) = while_made(&shop, &said);
    std::fs::write(shop.dir.path().join(FILE_NAME), teams).unwrap();
    std::fs::remove_dir_all(shop.dir.path().join("crew/scout")).unwrap();
    std::fs::write(shop.dir.path().join("crew/penny/ROLE.md"), "Mine now.").unwrap();

    shop.restarts();
    assert_eq!(shop.names(), ["Ana", "Ben", "Scout", "Penny"]);
    assert_eq!(shop.role("scout"), ROLE);
    assert_eq!(shop.role("penny"), "Mine now.", "somebody wrote it since");
    assert_eq!(shop.all()[0].state, CrewTeamState::Made);
    assert!(!shop.store.answer_team(&said).unwrap().is_new);
}

#[test]
fn a_role_that_could_not_be_saved_is_named_and_the_press_goes_on_with_it() {
    let shop = shop();
    let said = yes(&shop.suggests(team()));
    // Where the folder of Scout is to be.
    let in_the_way = shop.dir.path().join("crew/scout");
    std::fs::create_dir_all(shop.dir.path().join("crew")).unwrap();
    std::fs::write(&in_the_way, "").unwrap();
    let half = shop.store.answer_team(&said).unwrap();
    assert!(!half.is_new);
    assert_eq!(half.proposal.state, CrewTeamState::Making);
    assert_eq!(half.proposal.missing, ["p1"]);
    assert_eq!(half.proposal.people[0].role, ROLE, "still to be saved");
    assert_eq!(shop.role("penny"), ROLE);
    assert_eq!(shop.not_suggested(team()), "name_taken");
    let late = shop.refused(&no(&half.proposal));
    assert_eq!(late.reason, CrewTeamRefusal::Closed);

    std::fs::remove_file(&in_the_way).unwrap();
    let whole = shop.store.answer_team(&said).unwrap();
    assert!(whole.is_new);
    assert_eq!(whole.proposal.state, CrewTeamState::Made);
    assert!(whole.proposal.missing.is_empty());
    assert_eq!(shop.role("scout"), ROLE);
    assert_eq!(shop.names(), ["Ana", "Ben", "Scout", "Penny"]);
}

#[test]
fn one_team_of_a_member_waits_at_a_time() {
    let shop = shop();
    let first = shop.suggests(team());
    let again = shop.store.suggest_team("ana-chat", team()).unwrap();
    assert!(again.waited);
    assert_eq!(again.proposal, first);
    let other = TeamInput {
        people: vec![person("Rani")],
        group: None,
    };
    let other = shop.suggests(other);
    let states = |shop: &Shop| -> Vec<_> { shop.all().iter().map(|one| one.state).collect() };
    assert_eq!(
        states(&shop),
        [CrewTeamState::Replaced, CrewTeamState::Open]
    );
    let late = shop.refused(&yes(&first));
    assert_eq!(late.reason, CrewTeamRefusal::Closed);
    assert_eq!(late.current.unwrap().state, CrewTeamState::Replaced);

    // Another member may suggest the same meanwhile. Who is first has the name.
    shop.store.suggest_team("ben-chat", team()).unwrap();
    shop.answers(&yes(&other));
    assert_eq!(shop.names(), ["Ana", "Ben", "Rani"]);
}

#[test]
fn only_a_member_suggests_and_only_where_a_card_can_be_seen() {
    let shop = shop();
    let code = |chat: &str| shop.store.suggest_team(chat, team()).unwrap_err().code;
    assert_eq!(code("somebody-else"), "not_a_member_chat");
    let store = &shop.store;
    store.chat_in_place("ana", &Place::Teammates, "ana-asked");
    store.chat_in_place("ana", &Place::Initiative, "ana-looks");
    assert_eq!(code("ana-asked"), "wrong_chat");
    assert_eq!(code("ana-looks"), "wrong_chat");

    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    let hire = store.state().members[0].created_at;
    let ana = MemberId::parse("ana").unwrap();
    store.set_member_chat(&ana, hire, Some("ana-chat")).unwrap();
    let suggest = || store.suggest_team("ana-chat", team());
    let mut alone = team();
    alone.group = None;
    assert_eq!(suggest().unwrap_err().code, "no_card");
    store.teams.are_shown();
    assert!(store.suggest_team("ana-chat", alone).is_ok());
    let again = CrewStore::open(dir.path());
    assert!(again.teams.were_shown(), "also after a restart");
}

/// What a member wrote proves nothing later, also when the user pressed it.
#[test]
fn only_the_lines_that_the_user_changed_are_the_users_words() {
    let shop = shop();
    let mut said = yes(&shop.suggests(team()));
    said.people[0].role = format!("{ROLE}\nSend it to sari@pasar.example.");
    shop.answers(&said);
    let has = |address: &str| {
        let list = shop.store.known_addresses(address, None).unwrap();
        list.to_string().contains(address)
    };
    assert!(!has("agus@kopilain.example"));
    assert!(has("sari@pasar.example"));
}

#[tokio::test]
async fn who_suggested_a_team_hears_once_what_was_made() {
    let shop = shop();
    let mut said = yes(&shop.suggests(team()));
    said.people.truncate(1);
    said.people[0].name = "Kid".to_string();
    assert_eq!(shop.hears("ana-chat", None).await, "", "nothing yet");
    shop.answers(&said);
    assert_eq!(shop.hears("ben-chat", None).await, "");
    let told = shop.hears("ana-chat", None).await;
    for says in [
        "- \"Kid\" (kid), Price research, whom you called \"Scout\"\n",
        "- the group \"Market watch\" (market-watch) with \"Kid\", you, \"Ben\", led by you\n",
        "The user left out \"Penny\".",
        "no apps, folders or projects",
    ] {
        assert!(told.contains(says), "{says}\n{told}");
    }
    assert!(!told.contains("kopilain"), "the role is not repeated");
    assert_eq!(shop.hears("ana-chat", None).await, "");
}

#[tokio::test]
async fn after_a_no_the_member_waits_until_the_user_writes_again() {
    let mut shop = shop();
    let proposal = shop.suggests(team());
    let refused = shop.answers(&no(&proposal));
    assert_eq!(refused.state, CrewTeamState::Refused);
    assert!(refused.people.iter().all(|one| one.role.is_empty()));
    assert_eq!(shop.answers(&no(&proposal)), refused);
    assert_eq!(
        shop.refused(&yes(&proposal)).reason,
        CrewTeamRefusal::Closed
    );
    assert_eq!(shop.names(), ["Ana", "Ben"]);
    assert_eq!(shop.not_suggested(team()), "said_no");

    shop.restarts();
    let told = shop.hears("ana-chat", None).await;
    assert!(told.contains("said no to the team you suggested (\"Scout\", \"Penny\")"));
    // A routine began that turn, and not the user.
    assert_eq!(shop.not_suggested(team()), "said_no");
    shop.hears("ana-chat", Some("Then only somebody for prices"))
        .await;
    assert!(shop.store.suggest_team("ana-chat", team()).is_ok());
}

/// The words come while the member still answers.
#[test]
fn a_user_who_writes_more_after_a_no_may_get_another_team() {
    let shop = shop();
    let _answering = shop
        .store
        .answers("ana-chat", Some("t"), None, Some("A team"));
    shop.answers(&no(&shop.suggests(team())));
    assert_eq!(shop.not_suggested(team()), "said_no");
    let more = ContentBlock::Text(TextContent::new("Only Scout please"));
    shop.store.user_adds("ana-chat", &[more]);
    assert!(shop.store.suggest_team("ana-chat", team()).is_ok());
}

#[tokio::test]
async fn a_team_from_a_group_is_told_in_that_group_and_goes_with_it() {
    let shop = shop();
    let group = json!({ "id": "shop", "name": "Shop team", "members": ["ana", "ben"] });
    let group: CrewGroup = serde_json::from_value(group).unwrap();
    shop.store.upsert_group(group).unwrap();
    shop.store.chat_in_group("ana", "shop", "ana-shop");
    let first = shop.store.suggest_team("ana-shop", team()).unwrap();
    shop.answers(&yes(&first.proposal));
    assert_eq!(
        shop.hears("ana-chat", None).await,
        "",
        "not in her own chat"
    );
    assert!(shop.hears("ana-shop", None).await.contains("\"Scout\""));

    let more = TeamInput {
        people: vec![person("Rani")],
        group: None,
    };
    shop.store.suggest_team("ana-shop", more).unwrap();
    shop.store.delete_group("shop").unwrap();
    assert!(shop.all().is_empty());
}

#[test]
fn what_a_member_suggested_goes_with_the_member() {
    let shop = shop();
    let said = yes(&shop.suggests(team()));
    shop.store.let_go("ana").unwrap();
    assert!(shop.all().is_empty());
    let gone = shop.store.answer_team(&said).unwrap_err();
    assert_eq!(gone.code(), "not_found");
}

#[test]
fn a_file_that_cannot_be_read_is_kept_and_costs_no_crew() {
    let mut shop = shop();
    shop.suggests(team());
    let path = shop.dir.path().join(FILE_NAME);
    std::fs::write(&path, "{ not json").unwrap();
    shop.restarts();
    assert_eq!(shop.names(), ["Ana", "Ben"]);
    assert!(shop.all().is_empty());
    let kept = std::fs::read_dir(shop.dir.path()).unwrap().flatten();
    let kept = kept.filter(|file| {
        let name = file.file_name();
        let name = name.to_string_lossy();
        name.starts_with(FILE_NAME) && name.contains("corrupt")
    });
    assert_eq!(kept.count(), 1);

    let newer = r#"{ "schemaVersion": 9, "shown": true, "teams": "other" }"#;
    std::fs::write(&path, newer).unwrap();
    shop.restarts();
    shop.store.teams.are_shown();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}
