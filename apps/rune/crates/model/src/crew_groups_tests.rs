//! Groups as the host lists them, and what one edit sends back.

use serde_json::{Value, json};

use super::*;
use crate::crew::State;

fn group(value: Value) -> CrewGroupView {
    serde_json::from_value(value).expect("a group")
}

fn shop() -> CrewGroupView {
    group(json!({
        "id": "shop-team", "name": "Shop team", "members": ["nina", "raka", "mia"], "lead": "nina",
        "brief": "We roast on Tuesday.", "hopCap": 4, "approvals": "ask", "archived": false,
        "colour": {"hue": 12},
    }))
}

fn crew() -> Vec<CrewMemberView> {
    serde_json::from_value(json!([
        {"id": "nina", "name": "Nina", "brain": {"agentId": "a", "mode": "bypassPermissions"}},
        {"id": "raka", "name": "Raka", "brain": {"agentId": "a", "mode": "default"}},
        {"id": "mia", "name": "Mia"},
    ]))
    .expect("members")
}

#[test]
fn a_group_with_only_an_id_has_a_default_for_the_rest() {
    let bare = group(json!({"id": "g"}));
    assert_eq!((bare.name.as_str(), bare.brief.as_str()), ("", ""));
    assert_eq!((bare.members.len(), bare.lead.as_deref()), (0, None));
    assert_eq!((bare.hop_cap, bare.approvals.as_deref(), bare.archived), (3, None, false));
}

#[test]
fn null_and_misshapen_fields_read_as_their_defaults() {
    let odd = group(json!({
        "id": "g", "name": null, "members": ["nina", 7, null], "lead": null, "brief": 3,
        "hopCap": "many", "approvals": null, "archived": "yes",
    }));
    assert_eq!(odd.members, ["nina"]);
    assert_eq!((odd.hop_cap, odd.approvals.as_deref(), odd.archived), (3, None, false));
    assert_eq!(group(json!({"id": "g", "hopCap": 99})).hop_cap, 10);
    assert_eq!(group(json!({"id": "g", "hopCap": 0})).hop_cap, 1);
}

#[test]
fn one_odd_group_does_not_hide_the_crew() {
    let mut s = State::default();
    s.apply_watch(json!({
        "members": [{"id": "nina", "name": "Nina"}],
        "groups": ["nonsense", {"name": "No id"}, {"id": "shop-team", "name": "Shop team"}],
    }))
    .expect("the view reads");
    assert_eq!(s.members.len(), 1);
    let ids: Vec<&str> = s.groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["shop-team"]);
    s.apply_watch(json!({"members": [], "groups": null})).expect("no groups");
    assert!(s.groups.is_empty());
}

#[test]
fn an_edit_sends_back_the_fields_this_app_does_not_know() {
    let mut edited = shop();
    edited.apply(&Change::Hops(2));
    assert_eq!(
        serde_json::to_value(&edited).unwrap(),
        json!({
            "id": "shop-team", "name": "Shop team", "members": ["nina", "raka", "mia"], "lead": "nina",
            "brief": "We roast on Tuesday.", "hopCap": 2, "approvals": "ask", "archived": false,
            "colour": {"hue": 12},
        })
    );
    // A word this app does not know survives, and an older host is not sent a setting it lacks.
    let newer = group(json!({"id": "g", "approvals": "sometimes"}));
    assert_eq!(serde_json::to_value(newer).unwrap()["approvals"], "sometimes");
    let older = serde_json::to_value(group(json!({"id": "g"}))).unwrap();
    assert!(older.get("approvals").is_none());
}

#[test]
fn a_field_in_an_odd_shape_goes_back_as_it_came_until_it_is_edited() {
    let mut odd = group(json!({
        "id": "g", "name": "Shop", "members": ["nina", {"id": "raka"}], "lead": {"id": "nina"},
        "brief": ["a", "b"], "hopCap": 99, "approvals": {"mail": "ask"}, "archived": "yes",
    }));
    odd.apply(&Change::Name("Front shop".into()));
    assert_eq!(
        serde_json::to_value(&odd).unwrap(),
        json!({
            "id": "g", "name": "Front shop", "members": ["nina", {"id": "raka"}], "lead": {"id": "nina"},
            "brief": ["a", "b"], "hopCap": 99, "approvals": {"mail": "ask"}, "archived": "yes",
        })
    );
    odd.apply(&Change::Hops(9));
    odd.apply(&Change::Brief("One text.".into()));
    odd.apply(&Change::Add("mia".into()));
    let sent = serde_json::to_value(&odd).unwrap();
    assert_eq!((&sent["hopCap"], &sent["brief"]), (&json!(9), &json!("One text.")));
    assert_eq!(sent["members"], json!(["nina", "mia"]));
}

#[test]
fn a_group_id_comes_from_its_name_and_is_numbered_when_taken() {
    let taken = [group(json!({"id": "shop-team"})), group(json!({"id": "shop-team-2"}))];
    assert_eq!(group_id("Shop team", &[]), "shop-team");
    assert_eq!(group_id("Shop team!", &taken), "shop-team-3");
    assert_eq!(group_id("☕", &[]), "group");
    assert_eq!(group_id("☕", &[group(json!({"id": "group"}))]), "group-2");
    let long = "a".repeat(80);
    let first = group_id(&long, &[]);
    assert_eq!(first.len(), 48);
    let second = group_id(&long, &[group(json!({"id": first}))]);
    assert_eq!(second, format!("{}-2", "a".repeat(46)));
}

#[test]
fn only_a_member_leads_and_a_lead_who_leaves_leads_no_more() {
    let mut g = shop();
    g.apply(&Change::Lead(Some("stranger".into())));
    assert_eq!(g.lead.as_deref(), Some("nina"));
    g.apply(&Change::Lead(Some("mia".into())));
    assert_eq!(g.lead.as_deref(), Some("mia"));
    g.apply(&Change::Remove("raka".into()));
    assert_eq!((g.members.len(), g.lead.as_deref()), (2, Some("mia")));
    g.apply(&Change::Remove("mia".into()));
    assert_eq!((g.members.as_slice(), g.lead.as_deref()), (["nina".to_owned()].as_slice(), None));
    g.apply(&Change::Remove("nina".into()));
    assert_eq!(g.members, ["nina"], "the last member stays");
}

#[test]
fn a_member_is_added_once() {
    let mut g = shop();
    g.apply(&Change::Add("bima".into()));
    g.apply(&Change::Add("bima".into()));
    assert_eq!(g.members, ["nina", "raka", "mia", "bima"]);
    assert_eq!(g.lead.as_deref(), Some("nina"));
}

#[test]
fn a_member_who_comes_back_stands_and_leads_as_before() {
    let back = |id: &str, at, led| Change::PutBack { id: id.into(), at, led };
    let mut g = shop();
    g.apply(&Change::Remove("nina".into()));
    assert_eq!(g.lead, None);
    g.apply(&back("nina", 0, true));
    assert_eq!(g, shop());
    g.apply(&back("nina", 2, false));
    assert_eq!(g, shop(), "nothing to bring back");
    g.apply(&Change::Remove("nina".into()));
    g.apply(&Change::Lead(Some("mia".into())));
    g.apply(&back("nina", 9, true));
    assert_eq!((g.members.last().map(String::as_str), g.lead.as_deref()), (Some("nina"), Some("mia")), "Mia leads by now");
}

#[test]
fn archived_groups_are_kept_apart() {
    let mut old = shop();
    old.id = "month-end".into();
    old.apply(&Change::Archived(true));
    let groups = [old, shop()];
    let (listed, archived) = split_archived(&groups);
    assert_eq!(listed.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["shop-team"]);
    assert_eq!(archived.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["month-end"]);
}

#[test]
fn an_older_host_shows_in_the_groups_it_lists() {
    assert_eq!(host_knows_approvals(&[]), None);
    assert_eq!(host_knows_approvals(&[group(json!({"id": "g"}))]), Some(false));
    assert_eq!(host_knows_approvals(&[shop()]), Some(true));
}

#[test]
fn the_lead_comes_first_and_is_named() {
    let mut g = shop();
    g.apply(&Change::Lead(Some("mia".into())));
    assert_eq!(g.lead_first().collect::<Vec<_>>(), ["mia", "nina", "raka"]);
    assert_eq!(g.summary(&crew()), "3 teammates · Mia leads");
    g.apply(&Change::Lead(None));
    assert_eq!(g.lead_first().collect::<Vec<_>>(), ["nina", "raka", "mia"]);
    assert_eq!(g.summary(&crew()), "3 teammates");
}

#[test]
fn letting_a_member_go_names_the_groups_they_leave() {
    let mut other = shop();
    other.id = "month-end".into();
    other.name = "Month-end".into();
    other.apply(&Change::Lead(None));
    let mut pair = shop();
    pair.name = "Launch".into();
    pair.apply(&Change::Remove("raka".into()));
    let groups = [shop(), other, pair];
    assert_eq!(
        leaving_words(&groups, &crew(), "nina", "Nina"),
        [
            "Nina leaves Shop team. Nobody leads Shop team after that.",
            "Nina leaves Month-end.",
            "Nina leaves Launch. Mia stays in it alone. Nobody leads Launch after that.",
        ]
    );
    assert!(leaving_words(&groups, &crew(), "leo", "Leo").is_empty());
}

#[test]
fn a_group_is_told_of_elsewhere_until_it_keeps_to_itself() {
    assert_eq!(shop().told_elsewhere(), None, "the host does not know the setting");
    let mut told = group(json!({"id": "g", "keepsToItself": false}));
    assert_eq!(told.told_elsewhere(), Some(true));
    told.apply(&Change::ToldElsewhere(false));
    assert_eq!(told.told_elsewhere(), Some(false));
    assert_eq!(serde_json::to_value(&told).expect("json")["keepsToItself"], true);
}

#[test]
fn a_host_that_lists_groups_without_who_answers_does_not_know_it() {
    assert_eq!(host_knows_answers(&[]), None);
    assert_eq!(host_knows_answers(&[shop()]), Some(false));
    let newer = group(json!({"id": "g", "answers": "lead"}));
    assert_eq!(host_knows_answers(&[shop(), newer]), Some(true));
}
