//! Scenes of a reply to one message of a teammate, for the snapshot runner: the strip over the words in
//! the box and the quote in the message, in a group and in a teammate's own chat, in Crew and in Code.

use model::crew_via::Reply;
use serde_json::json;

use super::code_scenes::group_tab;
use super::room_scenes::{message, show, turn};
use super::via_scenes::{chat, chat_tab};
use crate::State;
use crate::composer::Host;

const GROUP: &str = "shop-team";
/// What Bima said, as his teammates read it.
const STOCK: &str = "**14 kg** of Gayo Wine are roasted. That's about 90 bags of 150 g, so I'd cap the promo at 80.";
const PHOTO: &str = "The one with the Gayo Wine bags on the counter. It shows the new label, and the light is better than in the other two.";
const TYPED: &str = "Keep ten for the counter, then 80 is right.";

/// Shop team after three answers, and after a reply to the second one when `replied`.
fn group(s: &mut State, replied: bool) {
    let mut entries = vec![
        message("@Nina what is still open for Saturday?", &json!(["nina"])),
        turn(2, "t-open", "Nina", &json!({"text": "Two things: whether 80 bags are enough, and the hour of the post."})),
        turn(3, "t-stock", "Bima", &json!({"text": STOCK})),
        turn(4, "t-post", "Raka", &json!({"text": "The post is ready. It goes out on Saturday at 10:00."})),
    ];
    if replied {
        let quote = Reply::to("Bima", &STOCK.replace('*', "")).expect("scene quote");
        let mut reply = message(&quote.over(TYPED), &json!(["bima"]));
        let at = reply["at"].as_i64().expect("scene time") + 3 * 60_000;
        for (field, value) in [("id", json!("m2")), ("seq", json!(5)), ("rev", json!(5)), ("at", json!(at))] {
            reply[field] = value;
        }
        entries.push(reply);
        entries.push(turn(6, "t-bags", "Bima", &json!({"requestId": "m2", "text": "Done. 80 bags for the promo and 10 for the counter."})));
    }
    show(s, &entries, 0);
}

/// `--scene crew-group-reply`: a reply to Bima, half written.
pub fn group_reply_scene(s: &mut State) {
    group(s, false);
    let to = s.said_by(&model::crew_rooms::scope(GROUP), "t-stock");
    let room = s.crew_ui.rooms.group_mut(GROUP);
    room.reply = to;
    room.draft.insert(TYPED);
}

/// `--scene crew-group-replied`: it went out, and he answered.
pub fn group_replied_scene(s: &mut State) {
    group(s, true);
}

/// `--scene code-crew-group-reply`: the same as a tab in Code.
pub fn code_group_reply_scene(s: &mut State) {
    group_tab(s, group_reply_scene);
}

/// `--scene code-crew-group-replied`.
pub fn code_group_replied_scene(s: &mut State) {
    group_tab(s, group_replied_scene);
}

/// `--scene crew-chat-reply`: a reply in Raka's chat that went out, and the next one with no words yet.
pub fn chat_reply_scene(s: &mut State) {
    let replied = Reply::to("Raka", PHOTO).expect("scene quote").over("Good. Post it at ten.");
    chat(s, &[
        ("turn:u1", "user", "Which photo goes with the Saturday post?", false),
        ("a1", "agent", PHOTO, false),
        ("turn:u2", "user", "And who writes to the market?", false),
        ("a2", "agent", "Mia does. Her mail is ready.", false),
        ("turn:u3", "user", &replied, false),
        ("a3", "agent", "It goes out on Saturday at 10:00, with the market tagged in it.", false),
    ]);
    let to = s.said_by("crew-raka", "a3");
    s.draft_mut(&Host::Chat("crew-raka".into())).reply = to.map(|to| to.quote);
}

/// `--scene code-crew-chat-reply`: the same chat as a tab in Code.
pub fn code_chat_reply_scene(s: &mut State) {
    chat_tab(s, chat_reply_scene);
}

/// `--scene crew-chat-reply-light`: the same in the light theme.
pub fn chat_reply_light_scene(s: &mut State) {
    chat_reply_scene(s);
    s.dark = false;
}

/// `--scene code-crew-chat-reply-light`.
pub fn code_chat_reply_light_scene(s: &mut State) {
    code_chat_reply_scene(s);
    s.dark = false;
}

/// `--scene crew-group-replied-light`.
pub fn group_replied_light_scene(s: &mut State) {
    group_replied_scene(s);
    s.dark = false;
}

/// `--scene crew-group-reply-marked`: a press on the quote led to what Bima said, a moment ago.
pub fn group_marked_scene(s: &mut State) {
    group_replied_scene(s);
    s.mark_message("t-stock", f64::INFINITY);
}

/// `--scene code-crew-chat-reply-marked`: the same in Raka's chat in Code.
pub fn code_chat_marked_scene(s: &mut State) {
    code_chat_reply_scene(s);
    s.mark_message("a1", f64::INFINITY);
}

/// `--scene crew-chat-reply-sheet`: a long press on an answer that is not the last one, on a phone.
pub fn chat_sheet_scene(s: &mut State) {
    chat_reply_scene(s);
    s.draft_mut(&Host::Chat("crew-raka".into())).reply = None;
    s.open_message_sheet(ui::chat::MessageSheet {
        session: "crew-raka".into(),
        message_id: "a1".into(),
        reply: true,
        text: PHOTO.into(),
        excerpt: ui::markdown::Rendered::default(),
        edit: None,
        retry: false,
    });
}
