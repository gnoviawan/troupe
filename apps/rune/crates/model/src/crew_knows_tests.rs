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
    assert_eq!(place_words(&shop, Some("Shop"), "Tuesday"), "Shop, 3 new since Tuesday");
    assert_eq!(place_words(&shop, None, "Tuesday"), "Shop team, 3 new since Tuesday");
    let nina = place(json!({"name": "Nina", "count": 1, "since": 5}));
    assert_eq!(place_words(&nina, None, "14:05"), "what Nina asked, 1 new since 14:05");
    let own = place(json!({"count": 2, "since": 5}));
    assert_eq!(place_words(&own, None, "yesterday"), "own ideas, 2 new since yesterday");
}

#[test]
fn a_turn_says_where_else_it_looked() {
    let name = |id: &str| (id == "ads").then(|| "Ads team".to_owned());
    let words = |places: Value| looked_words(&turn(&places), name);
    let ads = json!({"kind": "group", "id": "ads"});
    assert_eq!(words(json!([])), None);
    assert_eq!(words(json!([{"kind": "personal"}])).as_deref(), Some("Raka looked in their chat with you"));
    assert_eq!(words(json!([ads])).as_deref(), Some("Raka looked in Ads team"));
    let both = words(json!([{"kind": "personal"}, {"kind": "moon"}, ads]));
    assert_eq!(both.as_deref(), Some("Raka looked in their chat with you and Ads team"), "a place only a newer host has is left out");
    let gone = words(json!([{"kind": "group", "id": "x"}, {"kind": "group", "id": "y"}]));
    assert_eq!(gone.as_deref(), Some("Raka looked in a group that is gone"));
}
