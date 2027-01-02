//! Scenes of a card in a teammate's answer in a group, for the snapshot runner.

use serde_json::{Value, json};

use super::{message, show, turn};
use crate::State;
use crate::chat_cards::SETTING;

const CARD: &str = "Two shops still have no story. I would begin with the first one.\n\n```openui\nroot = Card([Title(\"Stories for Saturday\", \"sm\"), Text(\"Each takes about an hour.\", \"sm\"), Select($size, [\"One picture\", \"Three pictures\"], \"How many\"), Row([Button(\"Start on this\", @ToAssistant(\"Start on the story for the Kemang shop\")), Button(\"Show me both first\", @ToAssistant(\"Show me both stories first\"), \"outline\")], 8, \"center\", \"start\", true)])\n$size = \"One picture\"\n```\n";

/// Raka's answer with a card, and what came after it.
fn talk(s: &mut State, after: &[Value]) {
    let mut entries = vec![message("@Raka what is left for Saturday?", &json!(["raka"])), turn(2, "t-raka", "Raka", &json!({"text": CARD}))];
    entries.extend_from_slice(after);
    show(s, &entries, 0);
    s.set_setting(SETTING, json!(true));
    let page = json!({"groupId": "shop-team", "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": true, "takesWrittenBy": true});
    s.crew_room_watched("group:shop-team", &page, false);
}

/// `--scene crew-group-card`: a card whose buttons write to the group.
pub fn card(s: &mut State) {
    talk(s, &[]);
}

/// `--scene crew-group-card-light`: the same in the light theme.
pub fn card_light(s: &mut State) {
    card(s);
    s.dark = false;
}

/// `--scene crew-group-card-pressed`: the words of its first button, as a message to Raka.
pub fn card_pressed(s: &mut State) {
    let mut pressed = message("Start on the story for the Kemang shop", &json!(["raka"]));
    for (field, value) in [("id", json!("m2")), ("seq", json!(3)), ("rev", json!(3)), ("writtenBy", json!("ai"))] {
        pressed[field] = value;
    }
    pressed["at"] = json!(pressed["at"].as_i64().unwrap_or_default() + 120_000);
    let answer = turn(5, "t-raka-2", "Raka", &json!({"requestId": "m2", "text": "On it. You get the first picture in ten minutes."}));
    talk(s, &[pressed, answer]);
}

/// `--scene crew-group-card-off`: a device that may only look. Its buttons can't be pressed.
pub fn card_off(s: &mut State) {
    card(s);
    s.crew_ui.groups.view_only = true;
}
