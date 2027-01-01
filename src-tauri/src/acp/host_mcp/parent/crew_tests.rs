//! What the asking agent reads for a hand-off that is queued and for one
//! that is refused.

use super::*;
use crate::crew::rooms::model::{NewTurn, Refused, Target};
use crate::crew::rooms::store::{Ask, RoomStore, DB_FILE_NAME};

#[test]
fn an_asker_learns_what_it_may_still_do() {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let target = |id: &str| Target {
        member_id: id.to_string(),
        name: id.to_string(),
        hire: 1,
    };
    let asker = NewTurn::on_message("launch", "a-message", target("ana"));
    let asker = store.queue(&asker, 1).unwrap();
    let hand_off = |barred| {
        let ask = Ask {
            target: target("ben"),
            title: "Check",
            message: "Please check",
            chat_turn: "crew-1",
            barred,
        };
        reply(&store.hand_off(&asker, ask, 3, 2).unwrap())
    };

    let queued = hand_off(None);
    assert!(queued.ok);
    let text = queued.result.unwrap();
    assert!(text["turnId"].is_string());
    let expected = json!({
        "turnId": text["turnId"], "to": "ben", "state": "queued",
        "hop": 1, "hopCap": 3, "handOffsLeft": 4, "note": NOTE
    });
    assert_eq!(text, expected);

    let refused = hand_off(Some(Refused::NotInGroup));
    assert!(!refused.ok);
    assert_eq!(refused.code.as_deref(), Some("not_in_group"));
    let expected = json!({ "code": "not_in_group", "message": Refused::NotInGroup.advice() });
    assert_eq!(refused.result, Some(expected));

    let goes_back = reply(&HandedOff {
        turn: None,
        refused: Some(Refused::WaitsForYou),
        left: 5,
        dropped: Vec::new(),
    });
    assert!(!goes_back.ok);
    assert_eq!(goes_back.code.as_deref(), Some("waits_for_you"));
    let text = goes_back.result.unwrap()["message"].to_string();
    assert!(
        text.contains("Your reply goes to them by itself."),
        "{text}"
    );
}
