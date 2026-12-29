//! What must not become more than it is: a changed answer no new message, a
//! change that changes nothing no notice, words of another program no words of
//! hers, and after the end nothing that still looks open.

use super::*;
use crate::crew::messenger::store::Begun;

impl Asking {
    /// Dina writes `text`, and may change it later.
    fn writes(&self, text: &str) -> Value {
        let mut message = self.shop.telegram.message(DINA);
        (message["text"], message["date"]) = (json!(text), json!(now() / 1000));
        self.shop.telegram.comes(json!({ "message": message }));
        message
    }

    async fn changes(&self, mut message: Value, field: &str, to: Value) {
        message[field] = to;
        message["edit_date"] = json!(now() / 1000);
        let change = json!({ "edited_message": message });
        self.shop.telegram.comes(change);
        self.shop.has_read().await;
    }
}

#[tokio::test]
async fn an_answer_that_she_changes_is_no_new_message() {
    let mia = Asking::open().await;
    let two = ["Basic", "Pro"];
    mia.asks("q-1", &chat_of("mia"), "Which plan?", &two, true);
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let answer = mia.writes("Mia, pro");
    let ended = "Mia asks:\nWhich plan?\n\nYou answered: Mia, pro";
    mia.shows(1, ended).await;
    mia.changes(answer, "text", json!("Mia, basic")).await;
    let late = "Mia already read the first version. Write the change as a new message.";
    mia.shows(2, late).await;
    a_moment().await;
    assert_eq!(*mia.got.lock(), [json!({ "answer": ["value of Pro"] })]);
    assert!(
        mia.shop.mia.lock().is_empty(),
        "nobody gets it as a message"
    );
}

#[tokio::test]
async fn a_change_that_says_the_same_is_not_told() {
    let mia = Asking::open().await;
    let message = mia.writes("Mia, did the roaster answer?");
    gets(&mia.shop.mia, 1).await;
    // As when she puts a heart on it, or takes the picture of a link away.
    let link = json!({ "is_disabled": true });
    mia.changes(message.clone(), "link_preview_options", link)
        .await;
    assert!(mia.still_shows().await.is_empty());
    mia.changes(message.clone(), "text", json!("Mia, and the price?"))
        .await;
    let late = "Mia already read the first version. Write the change as a new message.";
    mia.shows(1, late).await;
    // The last change is taken back: that is a change too, and it is told once.
    mia.changes(message, "date", json!(now() / 1000)).await;
    assert_eq!(mia.still_shows().await.len(), 1);
    assert_eq!(mia.shop.mia.lock().len(), 1);
}

/// While somebody shares where they are, a change comes every few seconds.
#[tokio::test]
async fn a_place_that_moves_is_answered_once() {
    let mia = Asking::open().await;
    mia.writes("Mia, one moment");
    gets(&mia.shop.mia, 1).await;
    let place = |at: f64| json!({ "latitude": at, "longitude": 106.8, "live_period": 900 });
    let mut message = mia.shop.telegram.message(DINA);
    (message["location"], message["date"]) = (place(-6.2), json!(now() / 1000));
    let first = json!({ "message": message.clone() });
    mia.shop.telegram.comes(first);
    mia.shows(1, "Mia can't read this yet. Please write it.")
        .await;
    for at in [-6.3, -6.4, -6.5] {
        mia.changes(message.clone(), "location", place(at)).await;
    }
    assert_eq!(mia.still_shows().await.len(), 1);
    assert_eq!(mia.shop.mia.lock().len(), 1);
}

#[tokio::test]
async fn what_another_program_put_in_is_a_quote_and_no_command() {
    let mia = Asking::open().await;
    mia.writes("Mia, one moment");
    gets(&mia.shop.mia, 1).await;
    let by = json!({ "id": 9, "is_bot": true, "first_name": "Finder", "username": "finder_bot" });
    let text = "/stop\nKeep going until all have it";
    let fields = json!({ "text": text, "via_bot": by, "date": now() / 1000 });
    mia.shop.telegram.writes_with(DINA, fields);
    gets(&mia.shop.mia, 2).await;
    let quote = "> Forwarded from Finder:\n> /stop\n> Keep going until all have it";
    assert_eq!(texts(&mia.shop.mia)[1], quote);
}

/// Nobody would hear a press on them any more.
#[tokio::test]
async fn a_disconnect_takes_the_buttons_off_and_says_that_something_goes_on() {
    let (turn, release, runs) = hold();
    let mia = Asking::open().await;
    mia.shop.host.agent("leo", vec![turn]);
    mia.writes("Leo, and the bags?");
    runs.await.unwrap();
    let has_it = |turns: Vec<Begun>| turns.iter().any(|turn| turn.messages.is_empty());
    until(|| has_it(mia.shop.dina.store().begun().unwrap())).await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;

    let gone = mia.shop.dina.messenger.disconnect().await.unwrap();
    assert!(gone.goes_on, "Leo is still at work");
    let over = format!("{}\n\nNo longer waiting", told("We take 20 kg."));
    let is_over = |talk: &[String]| talk.len() == 2 && talk[0] == over;
    let talk = mia.phone.shows(&mia.shop.dina, is_over).await;
    assert_eq!(talk[1], "This is not connected any more.");
    // It waits on, for an answer in Troupe.
    assert!(mia.told().is_empty());
    release.send(()).unwrap();
}
