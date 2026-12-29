use serde_json::json;

use super::*;

#[test]
fn a_talk_names_its_teammate_or_its_group_and_nothing_else() {
    let list = json!([{ "memberId": "mia", "rev": 7 }, { "groupId": "shop", "rev": 9 }]);
    let talks: Vec<UnseenTalk> = serde_json::from_value(list.clone()).unwrap();
    assert_eq!(talks[0], UnseenTalk { talk: Talk::Member("mia".into()), rev: 7 });
    assert_eq!(talks[1], UnseenTalk { talk: Talk::Group("shop".into()), rev: 9 });
    assert_eq!(json!(talks), list);
    assert!(serde_json::from_value::<UnseenTalk>(json!({ "rev": 7 })).is_err());
}
