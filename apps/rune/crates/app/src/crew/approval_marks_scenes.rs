//! Scenes of a new draft of a message that the person had before them already, for the snapshot
//! runner. Every address in them is made up and leads nowhere.

use serde_json::{Value, json};

use super::approval_more_scenes::LETTER;
use super::approval_picture_scenes::in_group;
use super::approval_scenes::{request, waiting};
use crate::State;

pub(super) const NOW: &str = "Hi Pak Budi,\n\nSorry for the delay. We sent your order again today. It comes on Friday morning.\n\nShipping is free for your next two orders.\n\nBest,\nDina";
pub(super) const BEFORE: &str = "Hi Pak Budi,\n\nSorry for the delay. We sent your order again today. It comes on Thursday.\n\nShipping is free for your next order.\n\nBest,\nDina";
const LONGER: &str = "Hi Pak Budi,\n\nSorry for the very long delay. We sent your order again today. It comes on Friday morning.\n\nShipping is free for your next two orders.\n\nBest,\nDina";
const OTHER: &str = "Dear customer, your parcel 1204 is late because the courier could not read its label. Please wait.";

/// Mia's reply to Pak Budi, after the draft `before`.
pub(super) fn reply(s: &mut State, before: &str, now: &str, change: impl Fn(&mut Value)) {
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", Some(now), None);
    entry["before"] = json!(before);
    change(&mut entry);
    waiting(s, entry, Some(json!({"to": "budi@tokorasa.example", "subject": "Order 1204 is on its way", "body": now})));
}

/// `--scene crew-approval-marks`: four words are new in the draft that Mia asks to send.
pub fn marks_scene(s: &mut State) {
    reply(s, BEFORE, NOW, |_| {});
}

/// `--scene crew-approval-marks-light`: the same in the light theme.
pub fn light_scene(s: &mut State) {
    marks_scene(s);
    s.dark = false;
}

/// `--scene crew-approval-marks-gone`: words went away, and none came.
pub fn gone_scene(s: &mut State) {
    reply(s, LONGER, NOW, |_| {});
}

/// `--scene crew-approval-marks-new`: most of it is new.
pub fn new_scene(s: &mut State) {
    reply(s, OTHER, NOW, |_| {});
}

/// `--scene crew-approval-marks-same`: the same words, with another subject.
pub fn same_scene(s: &mut State) {
    reply(s, NOW, NOW, |entry| entry["alsoChanged"] = json!(true));
}

/// `--scene crew-approval-marks-long`: a letter in Indonesian that is longer than a card shows at
/// once. Of its new words one stands in the part that shows.
pub fn long_scene(s: &mut State) {
    let before = LETTER.replace("dua hari", "tiga hari").replace("besok siang", "lusa");
    reply(s, &before, LETTER, |_| {});
}

/// `--scene crew-approval-marks-check`: in Indonesian, with a link that looks wrong and a new subject.
pub fn check_scene(s: &mut State) {
    let before = "Halo Pak Budi, pesanan 1204 bisa dibayar di kopiarunika.example/pay sebelum hari Kamis. Terima kasih banyak!";
    let now = "Halo Pak Budi, pesanan 1204 bisa dibayar di bit.ly/3kopi sebelum hari Jumat. Terima kasih banyak!";
    reply(s, before, now, |entry| {
        let says = "bit.ly/3kopi is a short link. It hides where it goes.";
        entry["alsoChanged"] = json!(true);
        entry["alwaysAsks"] = json!("check_first");
        entry["findings"] = json!([{"kind": "short", "about": "words", "value": "bit.ly/3kopi", "says": says}]);
        entry["needsScreen"] = json!(true);
        entry["canCheck"] = json!(true);
    });
}

/// The caption of [`super::approval_picture_scenes::post`] as it was before.
fn earlier_caption(entry: &mut Value) {
    let caption = entry["draft"].as_str().expect("a caption");
    entry["before"] = json!(caption.replace("20% off", "10% off").replace("Only 80 bags", "Only 120 bags"));
}

/// `--scene crew-approval-marks-group`: a post with its picture, under the turn of a group that asks.
pub fn group_scene(s: &mut State) {
    in_group(s, earlier_caption);
}

/// `--scene crew-approval-marks-today`: the same post on Today.
pub fn today_scene(s: &mut State) {
    super::approval_picture_scenes::on_today(s, earlier_caption);
}

/// `--scene code-crew-approval-marks`: Mia's chat in Code, where the card is over the message box.
pub fn code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, marks_scene);
    s.show_home_chat_in_code("crew-mia");
}
