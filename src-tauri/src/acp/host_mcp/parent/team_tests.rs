#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a member reads after it suggested a team.

use super::*;
use crate::acp::host_mcp::crew_team::TeamPersonInput;
use crate::acp::host_mcp::gateway_harness::Harness;

fn team(name: &str) -> Option<TeamInput> {
    let person = TeamPersonInput {
        name: name.to_string(),
        title: "Price research".to_string(),
        role: "Read the prices of five shops.".to_string(),
        why: "You ask for prices.".to_string(),
        apps: Vec::new(),
    };
    Some(TeamInput {
        people: vec![person],
        group: None,
    })
}

#[test]
fn a_member_suggests_from_the_chat_that_is_at_work_and_hears_what_to_do_then() {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::test_member("mcp-team");
    let view = crew.upsert_member(member, None).unwrap();
    let hire = view.state.member("mcp-team").unwrap().created_at;
    let member = crate::crew::MemberId::parse("mcp-team").unwrap();
    crew.set_member_chat(&member, hire, Some("mcp-team-chat"))
        .unwrap();
    crew.teams.are_shown();
    let (harness, configs) = Harness::new(&[
        ("mcp-team-chat", None),
        ("mcp-team-of-nobody", Some("proj-1")),
    ]);
    let suggest = |at: usize, chat: &str, input: Option<TeamInput>| {
        let agent = &configs[at].agent_id;
        let told = harness.server().suggest_team(agent, chat, input);
        harness.runtime.block_on(told)
    };
    let of_nobody = suggest(1, "mcp-team-of-nobody", team("Mcp Scout"));
    assert_eq!(of_nobody.code.unwrap(), "not_a_member_chat");
    assert!(!suggest(0, "mcp-team-chat", None).ok);

    let first = suggest(0, "mcp-team-chat", team("Mcp Scout"));
    assert!(first.ok);
    let first = first.result.unwrap();
    assert_eq!(first["note"], NOTE);
    let again = suggest(0, "mcp-team-chat", team("Mcp Scout"))
        .result
        .unwrap();
    assert_eq!(again["proposalId"], first["proposalId"]);
    assert_eq!(again["note"], WAITS);
    let state = crew.state();
    assert!(!state.members.iter().any(|one| one.name == "Mcp Scout"));
    let taken = suggest(0, "mcp-team-chat", team("member mcp-TEAM"));
    assert_eq!(taken.code.unwrap(), "name_taken");

    // A second chat of the same agent at work: nobody knows which one asks.
    let agent = &configs[0].agent_id;
    harness.server().begin_turn(agent, "mcp-team-group");
    let two = suggest(0, "mcp-team-chat", team("Mcp Penny"));
    assert_eq!(two.code.unwrap(), "no_turn");
}
