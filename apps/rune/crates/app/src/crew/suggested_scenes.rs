//! Scenes of a routine that a teammate suggested, for the snapshot runner: the card under the answer
//! in each kind of chat, the line after it was turned on, and the row on Today.

use serde_json::{Value, json};

use super::remembered_scenes::change;
use super::room_scenes::{message, show, turn};
use super::routine_scenes::{next_friday, propose, routine, show as show_routines, today};
use crate::State;

const HOUR: i64 = 60 * 60_000;
const DAY: i64 = 24 * HOUR;

/// A routine that `member` suggested in the turn `turn` of `chat`, and that waits.
pub(crate) fn suggested(id: &str, name: &str, cron: &str, member: &str, chat: &str, turn: &str) -> Value {
    let mut out = routine(id, member, name, cron, 0);
    propose(&mut out);
    out["proposedBy"] = json!(member);
    out["from"] = json!({"by": "member", "at": crate::ids::now_ms() as i64, "chatId": chat, "turnId": turn, "place": {"kind": "personal"}});
    out
}

/// The same routine once somebody turned it on, with its next run at `next`.
pub(crate) fn turned_on(mut routine: Value, next: i64) -> Value {
    let fields = json!({"proposed": false, "armed": true, "enabled": true, "revision": 2, "approvedRevision": 2, "nextRunAt": next, "upcoming": [next]});
    routine.as_object_mut().expect("a routine").extend(fields.as_object().expect("fields").clone());
    routine
}

pub(crate) fn promo() -> Value {
    suggested("promo", "Weekend promo post", "0 17 * * 5", "raka", "crew-raka", "u1")
}

fn invoices() -> Value {
    suggested("invoices", "Unpaid invoices", "0 9 * * 1-5", "bima", "crew-bima", "crew-t-bima")
}

/// What Raka and the owner said about the promo.
fn talk(s: &mut State) {
    let now = crate::ids::now_ms() as i64;
    let rows = [
        ("turn:u1", "user", "Write the promo for this weekend, please.", 600_000),
        (
            "a1",
            "agent",
            "Here it is: Gayo Wine, 20% off, only 80 bags, Saturday from 10:00.\n\nYou ask me for this every Friday, so I can write it by myself and show it to you before it goes out. It waits for your yes under this answer.",
            580_000,
        ),
        ("turn:u2", "user", "Nice. Which photo do you take?", 300_000),
        ("a2", "agent", "The one with the Gayo Wine bags on the counter.", 290_000),
    ];
    let messages = rows.into_iter().map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago});
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert("crew-raka".into(), messages.collect());
}

/// `--scene crew-chat-routine-offer`: Raka's own chat, where the first answer suggests a routine.
pub fn chat_routine_offer_scene(s: &mut State) {
    super::chat_knows_scene(s);
    talk(s);
    show_routines(s, vec![promo()]);
}

/// `--scene crew-chat-routine-on`: the same routine some time after it was turned on, over what the
/// same answer left in the notes.
pub fn chat_routine_on_scene(s: &mut State) {
    chat_routine_offer_scene(s);
    show_routines(s, vec![turned_on(promo(), next_friday())]);
    let note = json!({"text": "The weekend promo goes out on Saturday at 10:00"});
    s.crew_remembered_watched(&json!({"changes": [change("c1", 1, "crew-raka", "u1", &note)]}), false);
}

/// `--scene code-crew-chat-routine`: the same chat as a Code tab.
pub fn code_chat_routine_scene(s: &mut State) {
    super::code_chat_knows_scene(s);
    talk(s);
    show_routines(s, vec![promo()]);
}

/// `--scene crew-group-routine`: Bima suggests two routines in one answer in Shop team.
pub fn group_routine_scene(s: &mut State) {
    let bima = "Two are open: Toko Rasa with Rp 1.450.000 and Kedai Pagi with Rp 620.000.\n\nI can look at this every weekday, and count the beans before each roast. Both wait for your yes under this answer.";
    let entries = [
        message("@Bima which invoices are still open? And do we have enough beans for Thursday?", &json!(["bima"])),
        turn(2, "t-bima", "Bima", &json!({"text": bima})),
    ];
    show(s, &entries, 0);
    let beans = suggested("beans", "Count the beans before we roast", "0 8 * * 2,4", "bima", "crew-bima", "crew-t-bima");
    show_routines(s, vec![invoices(), beans]);
}

/// `--scene crew-today-routine-offer`: two that wait, under an idea and what the crew could do
/// without asking.
pub fn today_routine_offer_scene(s: &mut State) {
    super::offers_scene(s);
    let sweep = routine("sweep", "leo", "Morning inbox sweep", "0 8 * * *", today(DAY + 8 * HOUR));
    show_routines(s, vec![sweep, promo(), invoices()]);
}
