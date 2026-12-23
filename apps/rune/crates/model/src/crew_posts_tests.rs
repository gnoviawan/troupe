use super::*;

const TURN: &str = "turn:crew-2f1c";

fn post(text: &str) -> (Kind, &str, &str) {
    let post = read(TURN, text).expect("a post");
    (post.kind, post.name, post.body)
}

#[test]
fn the_hosts_posts_say_what_they_are() {
    assert_eq!(post("Group · Shop team\n\nCount the beans."), (Kind::Group, "Shop team", "Count the beans."));
    assert_eq!(post("From Nina · Shop team\n\nStock\n\nHow many?"), (Kind::HandOff, "From Nina · Shop team", "Stock\n\nHow many?"));
    assert_eq!(post("From Nina\n\nStock"), (Kind::HandOff, "From Nina", "Stock"), "whoever is on the crew now");
    assert_eq!(post("Replies · Raka, Bima\n\n- Bima: Stock"), (Kind::HandOff, "Replies · Raka, Bima", "- Bima: Stock"));
    let more = "The user lets you try 3 more hand-offs.";
    assert_eq!(post(more), (Kind::HandOff, more, ""), "a line without a marker is the host's too");
    let run = read("turn:routine-r1", "Routine · Sweep\nSort it.").expect("a post");
    assert_eq!((run.kind, run.name, run.body), (Kind::Routine, "Sweep", "Sort it."));
}

#[test]
fn what_a_person_wrote_is_never_a_post() {
    let texts = ["From Nina\n\nHe says thanks.", "From the shop · today\n\nHello", "Replies · x\n\nHello", "Group · Shop team\n\nHello", "Routine · Sweep\nHello"];
    let ids = ["turn:2f1c", "msg-3", "user:seq-4", "turn:crew-edit-r1", "turn:routine-ask-2f1c"];
    for id in ids {
        for text in texts {
            assert_eq!(read(id, text), None, "{id}: {text}");
        }
    }
}
