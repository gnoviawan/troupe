use super::first_chat;

#[test]
fn the_first_chat_is_told_with_the_name_once_there_is_one() {
    assert_eq!(first_chat("Sari"), "Sari's first chat opens after hiring: Sari says hello and asks one question.");
    assert_eq!(first_chat(""), "Their first chat opens after hiring: they say hello and ask one question.");
}
