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
fn a_started_idea_is_the_hosts_post() {
    let text = "Idea · Answer Pak Budi\n\nWrite Pak Budi a reply.";
    // The last one is the second start, after the first was stopped.
    for id in ["turn:idea-7f", "switch-splice:old:turn:idea-7f", "turn:idea-7f-1"] {
        let post = read(id, text).expect("a post");
        assert_eq!((post.kind, post.name, post.body), (Kind::Idea, "Answer Pak Budi", "Write Pak Budi a reply."), "{id}");
        assert!(not_typed(id, false) && not_typed(id, true), "{id}");
    }
}

#[test]
fn what_a_person_wrote_is_never_a_post() {
    let texts = ["From Nina\n\nHe says thanks.", "From the shop · today\n\nHello", "Replies · x\n\nHello", "Group · Shop team\n\nHello", "Routine · Sweep\nHello", "Idea · Sweep\n\nHello"];
    let ids = ["turn:2f1c", "msg-3", "user:seq-4", "turn:crew-edit-r1", "turn:routine-ask-2f1c"];
    for id in ids {
        for text in texts {
            assert_eq!(read(id, text), None, "{id}: {text}");
        }
    }
}

#[test]
fn an_agent_switch_leaves_who_wrote_a_message_as_it_was() {
    let asked = "From Nina\n\nStock";
    for id in ["switch-splice:old:turn:crew-2f1c", "switch-splice:new:switch-splice:old:turn:crew-2f1c"] {
        assert_eq!(read(id, asked).map(|post| post.name), Some("From Nina"), "{id}");
    }
    for id in ["switch-splice:old:turn:2f1c", "switch-splice:old:turn:crew-edit-r1", "switch-splice:old:msg-3"] {
        assert_eq!(read(id, asked), None, "{id}");
    }
}

#[test]
fn a_chat_that_went_on_after_a_limit_says_so() {
    let moved = "Troupe moved this chat from Claude account J. Doe to Home because J. Doe reached its weekly limit. Continue the task.";
    for id in ["turn:claude-limit-1", "turn:codex-limit-1", "turn:antigravity-limit-1", "switch-splice:old:turn:claude-limit-1"] {
        let post = notice(id, moved).expect("a notice");
        assert_eq!((post.kind, post.name, post.body), (Kind::Notice, "Troupe moved this chat from Claude account J. Doe to Home", moved));
        assert_eq!(read(id, moved), None, "every chat can have one, so it is not a crew post");
        assert!(not_typed(id, true) && !not_typed(id, false), "{id}: only a member's chat keeps it from going again");
    }
    assert_eq!(notice("turn:2f1c", moved), None, "a person can write that too");
}
