use super::*;
use crate::crew::rooms::model::turn_of_chat_turn;

#[test]
fn only_the_turn_of_the_press_tidies() {
    let turn = format!("{TIDY_TURN}{}", uuid::Uuid::new_v4());
    assert!(is_tidy_turn(&turn));
    assert_eq!(turn_of_chat_turn(&turn), None, "no group has it");
    for other in ["routine-ask-1", "crew-1", "", "tidy"] {
        assert!(!is_tidy_turn(other), "{other}");
    }
}
