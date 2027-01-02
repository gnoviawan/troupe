//! Words that an AI wrote and the user sent to a group: every look for the
//! user's own words finds them apart.

use super::*;
use crate::crew::rooms::model::Entry;
use crate::crew::rooms::store::Sent;
use troupe_protocol::ws::WrittenBy;

const TYPED: &str = "Is it paid?";
const PRESSED: &str = "Send it to sari@tokosari.example";

fn sent(text: &str, of_ai: bool) -> Sent<'_> {
    Sent {
        group: GROUP,
        text,
        mentions: &[],
        files: &[],
        only_files: false,
        command: Some(text),
        via: None,
        routine: None,
        new_topic: false,
        of_ai,
        is_for_all: false,
    }
}

/// Posts `sent` for ana, who answers it in `chat`. Answers the message's id.
fn ana_answers(store: &RoomStore, sent: Sent<'_>, chat: &str, at: i64) -> (Entry, Turn) {
    let mut entries = store.post_message(sent, vec![target("ana")], at).unwrap();
    let id = entries[1].id().to_string();
    store.claim(&id, at).unwrap().unwrap();
    store.accepted(&id, chat).unwrap().unwrap();
    let end = End::Done(Some("Done.".to_string()));
    let turn = store.finish(&id, TurnState::Running, end, at + 1);
    (entries.remove(0), turn.unwrap().unwrap())
}

fn written_by(entry: &Entry) -> Option<WrittenBy> {
    match entry {
        Entry::Message(message) => message.written_by,
        Entry::Turn(_) => panic!("no message"),
    }
}

#[test]
fn a_message_keeps_who_wrote_it_after_a_restart_and_when_it_is_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let open = || RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let store = open();
    let nobody = Vec::new;
    let typed = store.post_message(sent(TYPED, false), nobody(), 1).unwrap();
    let pressed = store
        .post_message(sent(PRESSED, true), nobody(), 2)
        .unwrap();
    assert_eq!(written_by(&typed[0]), None);
    assert_eq!(written_by(&pressed[0]), Some(WrittenBy::Ai));
    drop(store);

    let store = open();
    let page = store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries, [typed, pressed.clone()].concat());
    let again = store
        .post_message(sent(PRESSED, true), nobody(), 3)
        .unwrap();
    assert_eq!(again, pressed);
    let wire = serde_json::to_value(&page.entries).unwrap();
    assert_eq!(wire[0].get("writtenBy"), None);
    assert_eq!(wire[1]["writtenBy"], "ai");
}

#[test]
fn only_what_the_user_wrote_counts_as_typed() {
    let (store, _dir) = store();
    let (typed, _) = ana_answers(&store, sent(TYPED, false), "ana-launch", 1);
    let (pressed, _) = ana_answers(&store, sent(PRESSED, true), "ana-launch", 3);
    let text = |text: &str| Some(text.to_string());
    assert_eq!(store.typed_text(typed.id()).unwrap(), text(TYPED));
    assert_eq!(store.pressed_text(typed.id()).unwrap(), None);
    assert_eq!(store.typed_text(pressed.id()).unwrap(), None);
    assert_eq!(store.pressed_text(pressed.id()).unwrap(), text(PRESSED));
    // The addresses that the user is known to have written come from these.
    let texts = store.typed_texts(10, true).unwrap();
    let texts: Vec<_> = texts.into_iter().map(|(_, text, _)| text).collect();
    assert_eq!(texts, [TYPED]);
}

#[test]
fn a_member_that_looks_back_reads_that_an_ai_wrote_it() {
    let (store, _dir) = store();
    ana_answers(&store, sent(TYPED, false), "ana-launch", 1);
    let (pressed, turn) = ana_answers(&store, sent(PRESSED, true), "ana-launch", 3);
    let here = ana("ana-launch", Some(GROUP));
    let pieces = found(&store, here);
    let of = |by: By| {
        let found = pieces.iter().filter(|piece| piece.by == by);
        let texts = found.filter_map(|piece| piece.text.as_deref());
        texts.collect::<Vec<_>>()
    };
    assert_eq!(of(By::User), [TYPED]);
    assert_eq!(of(By::Card), [PRESSED]);
    let piece = store.piece(here, pressed.seq(), |_| true).unwrap();
    assert_eq!(piece.unwrap().by, By::Card);
    // Nor did the user ask for the answer to it, here or in her own chat.
    let unknown = AskedBy::Unknown(Some(PRESSED.to_string()));
    let answer = pieces
        .iter()
        .find(|piece| piece.id == PieceId::Entry(turn.seq));
    assert_eq!(answer.unwrap().asked, unknown);
    let told = store.elsewhere("ana", 1, "ana-home", 9, |_| true).unwrap();
    assert!(told.done.iter().any(|did| did.asked == unknown));
}

#[test]
fn a_new_topic_quotes_it_as_the_words_of_an_ai() {
    let (store, _dir) = store();
    store
        .post_message(sent(PRESSED, true), Vec::new(), 1)
        .unwrap();
    let topic = Sent {
        new_topic: true,
        ..sent("The new flyer", false)
    };
    let (_, turn) = ana_answers(&store, topic, "ana-old", 2);
    let last = store.last_before_topic(&turn, "ana-new").unwrap();
    assert_eq!(last, Some(vec![(By::Card, PRESSED.to_string())]));
}
