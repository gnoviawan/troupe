//! Scenes of a job that others work for too, and of the button that leads back to a card that is
//! scrolled away.

use serde_json::{Value, json};

use super::apart_scenes;
use super::room_scenes::{asked, message, show, turn};
use super::works_scenes::{CHAT, FOUND_TWO, at_work, talk, works};
use crate::State;

const GROUP: &str = "shop-team";

/// Bima's job in Shop team, but for `fields`.
pub(super) fn of_group(fields: &Value) -> Value {
    let mut out = at_work(&json!({"groupId": GROUP, "turnId": "crew-t-bima", "roundTurns": ["crew-t-r1", "crew-t-r2"], "rounds": 2, "rev": 4}));
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// Bima asked Mia in the first round and Raka in the second, where he said nothing himself.
pub(super) fn rounds() -> Vec<Value> {
    let (first, second) = (("t-r1", "Bima"), ("t-r2", "Bima"));
    vec![
        message("@Bima find five suppliers for Gayo beans.", &json!(["bima"])),
        turn(2, "t-bima", "Bima", &json!({"text": FOUND_TWO})),
        turn(3, "t-r1", "Bima", &json!({"text": "Mia knows somebody at Aceh Highland, so I asked her for their prices."})),
        asked(4, "t-mia", first, "Mia", "Ask Aceh Highland for prices", &json!({"text": "Rp 101.000 per kg, 15 kg at least."})),
        turn(5, "t-r2", "Bima", &json!({"text": null})),
        asked(6, "t-raka", second, "Raka", "Find two more farmers in Bener Meriah", &json!({"state": "running", "finishedAt": null})),
    ]
}

/// `--scene crew-group-until-hand-offs`: what Bima handed on stands in the card.
pub fn group_until_hand_offs_scene(s: &mut State) {
    show(s, &rounds(), 1);
    works(s, &[of_group(&json!({}))]);
}

/// `--scene crew-group-until-detailed`: the same with every step.
pub fn group_until_detailed_scene(s: &mut State) {
    group_until_hand_offs_scene(s);
    s.crew.detailed = true;
}

const PLAN: &str = "Here is the plan for the weekend:\n\n- **Friday** roast 14 kg of Gayo Wine and let it rest\n- **Saturday** open at 08:00, with the promo until the 80 bags are gone\n- **Sunday** count what is left and write it into the stock sheet\n\nLeo has the machine on Saturday, Mia the messages, and I am at the counter.";

/// `--scene crew-group-until-away`: the group talked on, and the card is far up.
pub fn group_until_away_scene(s: &mut State) {
    let mut entries = rounds();
    entries.extend((7..12).map(|seq| turn(seq, &format!("t-plan-{seq}"), "Nina", &json!({"text": PLAN}))));
    show(s, &entries, 1);
    works(s, &[of_group(&json!({}))]);
    super::works_group::set_away(s, "beans");
}

/// `--scene crew-group-until-away-light`
pub fn group_until_away_light_scene(s: &mut State) {
    group_until_away_scene(s);
    s.dark = false;
}

/// `--scene code-crew-group-until-away`: the same in the group's tab in Code.
pub fn group_until_away_code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, group_until_away_scene);
    s.open_group_here(GROUP);
}

/// What Bima asked of Mia and Raka in the rounds of the job in the own chat.
pub(super) fn hand_offs(s: &mut State) {
    let to = |id: &str, name: &str, round: &str, state: &str| {
        json!({
            "memberId": id, "memberName": name, "chatId": format!("{id}-teammates"), "fromChatTurnId": round, "fromTurnId": null,
            "state": state, "text": if state == "done" { "Rp 101.000 per kg, 15 kg at least." } else { "" },
        })
    };
    let rows = vec![
        apart_scenes::asked(1, "t-price", "Bima", "Ask Aceh Highland for prices", &to("mia", "Mia", "r1", "done")),
        apart_scenes::asked(2, "t-farmers", "Bima", "Find two more farmers in Bener Meriah", &to("raka", "Raka", "r2", "running")),
    ];
    apart_scenes::hand_offs(s, rows);
}

/// `--scene crew-until-hand-offs`: the card in Bima's own chat, with what he handed on.
pub fn until_hand_offs_scene(s: &mut State) {
    talk(s, true);
    works(s, &[at_work(&json!({}))]);
    hand_offs(s);
}

/// `--scene crew-until-away`: the person and Bima talked on. The row has the job after the chats that
/// were there before.
pub fn until_away_scene(s: &mut State) {
    apart_scenes::apart_scene(s);
    let now = crate::ids::now_ms() as i64;
    let mut rows = vec![("turn:u1".to_owned(), "user", "Find five suppliers for Gayo beans, with their prices."), ("a1".to_owned(), "agent", FOUND_TWO)];
    for n in 2..7 {
        rows.push((format!("turn:u{n}"), "user", "And the plan for the weekend?"));
        rows.push((format!("a{n}"), "agent", PLAN));
    }
    let count = rows.len() as i64;
    let messages = rows.into_iter().zip(1..).map(|((id, role, words), n)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - (count - n) * 60_000});
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert(CHAT.into(), messages.collect());
    works(s, &[at_work(&json!({}))]);
    super::works_group::set_away(s, "beans");
}

/// `--scene code-crew-until-away`: the same under Bima's card in Code.
pub fn code_until_away_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, until_away_scene);
    s.show_home_chat_in_code(CHAT);
}
