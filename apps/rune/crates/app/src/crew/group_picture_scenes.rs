//! Scenes of how a picture looks in a group and in a teammate's chat, for the snapshot runner.

use serde_json::{Value, json};
use ui::composer::base64;

use super::group_file_scenes::{GROUP, file, picture, with_files};
use super::room_scenes::{message, show, turn};
use crate::State;

const SHELF: &[u8] = include_bytes!("scene-shelf.png");
const SALES: &[u8] = include_bytes!("scene-sales.png");
const RECEIPT: &[u8] = include_bytes!("scene-receipt.png");
const ICON: &[u8] = include_bytes!("scene-icon.png");

/// A picture file of a message, by its id.
fn png(id: &str) -> Value {
    file(id, &format!("{id}.png"), "image/png", 48_000)
}

/// The person's message `n`, with these pictures. Without words it is only pictures.
fn sent(n: i64, words: &str, pictures: &[&str]) -> Value {
    let files: Vec<Value> = pictures.iter().map(|id| png(id)).collect();
    let mut sent = with_files(message(words, &json!([])), &format!("m{n}"), n * 10, &json!(files));
    sent["at"] = json!(sent["at"].as_i64().unwrap_or_default() + n * 60_000);
    if words.is_empty() {
        sent["text"] = json!(format!("{} pictures", pictures.len()));
        sent["onlyFiles"] = json!(true);
    }
    sent
}

/// Shop team's page with these entries.
fn talk(s: &mut State, entries: &[Value]) {
    show(s, entries, 0);
    let page = json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": true});
    s.crew_room_watched("group:shop-team", &page, false);
}

fn here(s: &mut State, pictures: &[(&str, &[u8])]) {
    for (id, bytes) in pictures {
        picture(s, id, Some(*bytes));
    }
}

/// `--scene crew-group-picture`: one picture without words, and what somebody says to it.
pub fn group_picture_scene(s: &mut State) {
    let answer = turn(12, "t-raka", "Raka", &json!({"text": "That looks tidy. The green bags could go next to each other."}));
    talk(s, &[sent(1, "", &["shelf"]), answer]);
    here(s, &[("shelf", SHELF)]);
}

/// `--scene crew-group-picture-words`: one picture with words.
pub fn group_picture_words_scene(s: &mut State) {
    talk(s, &[sent(1, "This is the shelf as it stands now. What would you change before Saturday?", &["shelf"])]);
    here(s, &[("shelf", SHELF)]);
}

/// `--scene crew-group-picture-words-light`: the same in the light theme.
pub fn group_picture_words_light_scene(s: &mut State) {
    group_picture_words_scene(s);
    s.dark = false;
}

/// `--scene crew-group-pictures`: as many pictures as go with one message.
pub fn group_pictures_scene(s: &mut State) {
    let ids = ["one", "two", "three", "four", "five", "six", "seven", "eight"];
    talk(s, &[sent(1, "All of today's.", &ids)]);
    let bytes = [SHELF, RECEIPT, SALES, SHELF, ICON, SHELF, RECEIPT, SHELF];
    here(s, &ids.into_iter().zip(bytes).collect::<Vec<_>>());
}

/// `--scene crew-group-pictures-shapes`: one that is very wide, one that is very tall and one that
/// is tiny, each alone.
pub fn group_pictures_shapes_scene(s: &mut State) {
    talk(s, &[sent(1, "", &["sales"]), sent(2, "", &["receipt"]), sent(3, "", &["icon"])]);
    here(s, &[("sales", SALES), ("receipt", RECEIPT), ("icon", ICON)]);
}

/// `--scene crew-group-pictures-mixed`: the same three in one message.
pub fn group_pictures_mixed_scene(s: &mut State) {
    talk(s, &[sent(1, "The sales, the receipt and the new icon.", &["sales", "receipt", "icon"])]);
    here(s, &[("sales", SALES), ("receipt", RECEIPT), ("icon", ICON)]);
}

/// `--scene crew-group-pictures-mixed-light`: the same in the light theme.
pub fn group_pictures_mixed_light_scene(s: &mut State) {
    group_pictures_mixed_scene(s);
    s.dark = false;
}

/// `--scene crew-group-pictures-coming`: none of them is here yet.
pub fn group_pictures_coming_scene(s: &mut State) {
    talk(s, &[sent(1, "The front and the back.", &["front", "back"]), sent(2, "", &["shelf"])]);
}

/// `--scene crew-group-pictures-coming-light`: the same in the light theme.
pub fn group_pictures_coming_light_scene(s: &mut State) {
    group_pictures_coming_scene(s);
    s.dark = false;
}

/// `--scene crew-group-pictures-missing`: one of three cannot be read, and one that is alone.
pub fn group_pictures_missing_scene(s: &mut State) {
    talk(s, &[sent(1, "The sales, the receipt and the shelf.", &["sales", "receipt", "shelf"]), sent(2, "", &["alone"])]);
    here(s, &[("sales", SALES), ("shelf", SHELF)]);
    picture(s, "receipt", None);
    picture(s, "alone", None);
}

/// `--scene crew-group-pictures-missing-light`: the same in the light theme.
pub fn group_pictures_missing_light_scene(s: &mut State) {
    group_pictures_missing_scene(s);
    s.dark = false;
}

/// `--scene crew-chat-pictures`: the same places in a teammate's own chat, for what a person sends
/// and for what comes back.
pub fn chat_pictures_scene(s: &mut State) {
    super::scenes::simple_scene(s);
    let image = |bytes: &[u8]| json!({"type": "image", "mimeType": "image/png", "data": base64(bytes)});
    let words = |words: &str| json!({"type": "text", "text": words});
    let said = [
        ("p1", "user", vec![words("Which of these goes on the front page?"), image(SHELF), image(SALES)]),
        ("p2", "agent", vec![words("The shelf. It says at once what the shop is."), image(SHELF)]),
        ("p3", "user", vec![image(SHELF)]),
    ];
    let messages = said.into_iter().enumerate().map(|(n, (id, role, blocks))| {
        let message = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": n as f64});
        serde_json::from_value(message).expect("scene message")
    });
    s.session.chat.acp.tool_calls.remove("crew-mia");
    s.session.chat.acp.messages.insert("crew-mia".into(), messages.collect());
    let wake = s.waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}));
    s.session.chat.images.get_or_insert_with(|| crate::chat_images::ChatImages::new(wake));
}
