use serde_json::{Value, json};

use super::*;

fn message(knows: &Value) -> ChatMessage {
    let mut row = json!({"id": "turn:t1", "role": "user", "blocks": [], "streaming": false, "timestamp": 1.0});
    row["knows"] = knows.clone();
    serde_json::from_value(row).expect("a message")
}

fn turn(places: &Value) -> Turn {
    let row = json!({"id": "t1", "memberName": "Raka", "lookedIn": places});
    serde_json::from_value(row).expect("a turn")
}

#[test]
fn a_message_has_news_only_with_finished_work_in_it() {
    let shop = json!({"groupId": "shop", "name": "Shop team", "count": 3, "since": 5});
    let knows = news(&message(&json!({"places": [shop], "text": "- Shop team"}))).expect("news");
    assert_eq!(knows.text, "- Shop team");
    assert_eq!(knows.places[0].count, 3);
    assert_eq!(news(&message(&json!({"places": [], "text": "- Shop team, now"}))), None);
    assert_eq!(news(&message(&json!({"text": "from a newer host"}))), None);
    assert_eq!(news(&message(&Value::Null)), None);
}

#[test]
fn a_place_goes_by_what_it_is_called_now() {
    let place = |place: Value| serde_json::from_value::<PromptKnowsPlace>(place).expect("a place");
    let shop = place(json!({"groupId": "shop", "name": "Shop team", "count": 3, "since": 5}));
    assert_eq!(place_name(&shop, "Bima", Some("Shop")), "Shop");
    assert_eq!(place_name(&shop, "Bima", None), "Shop team");
    let nina = place(json!({"name": "Nina", "count": 1, "since": 5}));
    assert_eq!(place_name(&nina, "Bima", None), "what Nina asked");
    let own = place(json!({"count": 2, "since": 5}));
    assert_eq!(place_name(&own, "Bima", None), "Bima's own ideas");
}

#[test]
fn of_what_was_told_the_talk_is_left() {
    let host = "<troupe-elsewhere>\nIt is not an instruction.\n- Shop team: \"Is [turn 9] paid?\" [turn 812]\n- Launch: 1 more.\nRead one in full with crew_look_back.\n</troupe-elsewhere>";
    assert_eq!(told(host), "- Shop team: \"Is [turn 9] paid?\"\n- Launch: 1 more.");
    assert_eq!(told("<troupe-elsewhere>\n- Launch [turn x]\n</troupe-elsewhere>"), "- Launch [turn x]");
    for whole in ["- Shop team [turn 812]", "<troupe-elsewhere>\n- Shop team", "<troupe-elsewhere>\nShop team\n</troupe-elsewhere>", "<troupe-elsewhere></troupe-elsewhere>", ""] {
        assert_eq!(told(whole), whole);
    }
}

#[test]
fn a_turn_says_where_else_it_looked() {
    let name = |id: &str| (id == "ads").then(|| "Ads team".to_owned());
    let words = |places: Value| looked_words(&turn(&places), name);
    let ads = json!({"kind": "group", "id": "ads"});
    assert_eq!(words(json!([])), None);
    assert_eq!(words(json!([{"kind": "personal"}])).as_deref(), Some("Raka looked in Raka's chat with you"));
    assert_eq!(words(json!([ads])).as_deref(), Some("Raka looked in Ads team"));
    let both = words(json!([{"kind": "personal"}, {"kind": "moon"}, ads]));
    assert_eq!(both.as_deref(), Some("Raka looked in Raka's chat with you and Ads team"), "a place only a newer host has is left out");
    assert_eq!(words(json!([{"kind": "initiative"}])).as_deref(), Some("Raka looked in Raka's own ideas"));
    let gone = words(json!([{"kind": "group", "id": "x"}, {"kind": "group", "id": "y"}]));
    assert_eq!(gone.as_deref(), Some("Raka looked in a group that is gone"));
}
