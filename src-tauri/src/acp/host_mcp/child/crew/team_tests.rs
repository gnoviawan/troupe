//! What an agent is given of `crew_team_propose`.

use serde_json::{json, Value};

use super::*;

fn served() -> Value {
    let tools = TermulPlanServer::team_tool_router().list_all();
    assert_eq!(tools.len(), 1);
    serde_json::to_value(&tools[0]).unwrap()
}

/// So no agent asks the user about the call itself: the card asks.
#[test]
fn the_tool_is_marked_closed() {
    let tool = served();
    assert_eq!(tool["name"], "crew_team_propose");
    let marks = &tool["annotations"];
    for mark in ["readOnlyHint", "destructiveHint", "openWorldHint"] {
        assert_eq!(marks[mark], false, "{mark}");
    }
}

/// Every chat of a member carries it.
#[test]
fn what_an_agent_is_told_of_the_tool_stays_short() {
    let tool = served();
    let description = tool["description"].as_str().unwrap().len();
    let schema = tool["inputSchema"].to_string().len();
    assert!(description <= 600, "{description}");
    assert!(schema <= 2_200, "{schema}");
}

#[test]
fn an_agent_may_suggest_only_people_or_only_a_group() {
    let people = json!({ "people": [{ "name": "Scout", "title": "Prices", "role": "Read prices.",
                                      "why": "You ask every day." }] });
    let people: TeamInput = serde_json::from_value(people).unwrap();
    assert!(people.group.is_none() && people.people[0].apps.is_empty());
    let group = json!({ "group": { "name": "Shop", "brief": "Run it.", "members": ["me"] } });
    let group: TeamInput = serde_json::from_value(group).unwrap();
    assert!(group.people.is_empty() && group.group.unwrap().lead.is_none());
}
