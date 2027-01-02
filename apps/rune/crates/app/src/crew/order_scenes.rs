//! Snapshot scenes of a group in which several are at it at once: the answers in the order they were
//! sent, who is still at work under all of them, and the emoji on a message.

use serde_json::{Value, json};

use super::super::super::group_file_scenes::{file, picture, with_files};
use super::super::super::group_picture_scenes::SHELF;
use super::super::{at, message, requested, show, steps, turn, with, writing};
use super::{GROUP, in_group};
use crate::State;
use crate::crew::group_turn::at_work::Fold;

const ASK: &str = "@Raka write the post for Saturday. @Bima how much Gayo Wine is left?";
const BEANS: &str = "14 kg of Gayo Wine roasted. That's about 90 bags of 150 g.";
const POST: &str = "Here is the post for Saturday 10:00. It says 80 bags, so that we keep ten for the shop.";

/// A turn that began so many seconds ago, and goes on.
fn works(seq: i64, name: &str, ago: i64, fields: &Value) -> Value {
    let all = json!({"state": "running", "startedAt": crate::ids::now_ms() as i64 - ago * 1000, "finishedAt": null});
    turn(seq, &format!("t-{}", name.to_lowercase()), name, &with(all, fields))
}

fn waits(seq: i64, name: &str, waits_for: &Value) -> Value {
    let all = json!({"state": "queued", "waiting": "busy", "working": 6, "waitsFor": waits_for, "startedAt": null, "finishedAt": null});
    turn(seq, &format!("t-{}", name.to_lowercase()), name, &all)
}

/// What the member of `turn` does now.
fn does(s: &mut State, turn: &str, title: &str) {
    steps(s, turn, &json!([{"id": format!("s-{turn}"), "title": title, "kind": "read", "status": "in_progress", "startedAt": at(0)}]));
}

/// The person's message `n`, later than the one before it.
fn next(n: i64, seq: i64, text: &str) -> Value {
    with(message(text, &json!([])), &json!({"id": format!("m{n}"), "seq": seq, "rev": seq, "at": at(seq)}))
}

fn read(seq: i64, id: &str, name: &str, request: &str, emoji: &str) -> Value {
    turn(seq, id, name, &json!({"mayPass": true, "quiet": true, "requestId": request, "reaction": emoji}))
}

/// `--scene crew-group-order`: Raka and Bima were asked at once, and both work.
pub fn both_work(s: &mut State) {
    let entries = [message(ASK, &json!(["raka", "bima"])), works(2, "Raka", 130, &json!({})), works(3, "Bima", 44, &json!({}))];
    show(s, &entries, 2);
    does(s, "t-raka", "Instagram · read last posts");
    does(s, "t-bima", "Sheets · read Stok!A1:F40");
}

/// `--scene crew-group-order-first`: Bima is done first, so his answer is the first.
pub fn one_done(s: &mut State) {
    both_work(s);
    let bima = turn(3, "t-bima", "Bima", &json!({"rev": 10, "text": BEANS, "startedAt": at(0), "finishedAt": at(1)}));
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [bima]}), true);
}

/// `--scene crew-group-order-both`: Raka is done after him and stands under him.
pub fn both_done(s: &mut State) {
    one_done(s);
    let raka = turn(2, "t-raka", "Raka", &json!({"rev": 11, "text": POST, "startedAt": at(0), "finishedAt": at(3)}));
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [raka]}), true);
}

/// More people than the group has in other scenes.
fn with_more(s: &mut State) {
    show(s, &[], 6);
    for group in s.crew.groups.iter_mut().filter(|group| group.id == GROUP) {
        group.members = ["nina", "raka", "mia", "bima", "leo"].map(str::to_owned).into();
    }
}

fn talk(s: &mut State, entries: &[Value]) {
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": entries}), true);
}

/// `--scene crew-group-at-work`: Bima answered. Raka works, Leo and Mia read, and Nina waits.
pub fn some(s: &mut State) {
    with_more(s);
    let bima = turn(2, "t-bima", "Bima", &json!({"text": BEANS, "finishedAt": at(1)}));
    let reads = |seq, name, emoji: Value| works(seq, name, 8, &json!({"mayPass": true, "reaction": emoji}));
    let launch = json!({"place": {"kind": "group", "id": "launch"}});
    let asks = message("Gayo Wine is 20% off on Saturday. What do we still need before Friday?", &json!([]));
    talk(s, &[asks, bima, works(3, "Raka", 130, &json!({})), reads(4, "Leo", json!("👍")), reads(5, "Mia", Value::Null), waits(6, "Nina", &launch)]);
    does(s, "t-raka", "Gmail · search orders");
}

/// `--scene crew-group-at-work-many`: four work and two wait, in one line.
pub fn many(s: &mut State) {
    with_more(s);
    let mut sari = s.crew.members[0].clone();
    (sari.id, sari.name, sari.job) = ("sari".to_owned(), "Sari".to_owned(), "Roasting".to_owned());
    s.crew.members.push(sari);
    let launch = json!({"place": {"kind": "group", "id": "launch"}});
    let asks = message("Let's get Saturday ready. Everybody takes their part, and tell me when yours is done.", &json!([]));
    let work = [works(2, "Raka", 130, &json!({})), works(3, "Bima", 44, &json!({})), works(4, "Mia", 26, &json!({})), works(5, "Leo", 5, &json!({}))];
    let wait = [waits(6, "Nina", &launch), waits(7, "Sari", &json!("host"))];
    talk(s, &[asks].into_iter().chain(work).chain(wait).collect::<Vec<_>>());
    does(s, "t-raka", "Instagram · read last posts");
    does(s, "t-bima", "Sheets · read Stok!A1:F40");
    does(s, "t-mia", "WhatsApp · list label Regulars");
}

/// `--scene crew-group-at-work-open`: the same after a press, with a line for each.
pub fn many_open(s: &mut State) {
    many(s);
    s.crew_ui.rooms.group_mut(GROUP).at_work = Fold::Open;
}

/// `--scene crew-group-at-work-half`: halfway there.
pub fn many_half(s: &mut State) {
    many(s);
    s.crew_ui.rooms.group_mut(GROUP).at_work = Fold::Half;
}

/// `--scene crew-group-at-work-detailed`: open, with the steps of who works.
pub fn detailed(s: &mut State) {
    both_work(s);
    s.crew_ui.rooms.group_mut(GROUP).at_work = Fold::Open;
    s.crew.detailed = true;
    steps(s, "t-raka", &json!([
        {"id": "s1", "title": "Skill · Plan a promo", "kind": "read", "status": "completed", "startedAt": at(0), "finishedAt": at(0) + 900},
        {"id": "s2", "title": "Instagram · read last posts", "kind": "read", "status": "in_progress", "startedAt": at(0)},
    ]));
}

/// `--scene crew-group-at-work-asks`: Raka asks for a yes, Bima was done after that, and Mia works.
pub fn asks(s: &mut State) {
    let bima = turn(3, "t-bima", "Bima", &json!({"text": BEANS, "startedAt": at(0), "finishedAt": at(2)}));
    let ask = "@Raka post the promo. @Bima how much Gayo Wine is left? @Mia write to the regulars.";
    let raka = turn(2, "t-raka", "Raka", &json!({"state": "running", "startedAt": at(0), "finishedAt": null}));
    show(s, &[message(ask, &json!(["raka", "bima", "mia"])), raka, bima, works(4, "Mia", 130, &json!({}))], 2);
    requested(s);
    for request in &mut s.crew_ui.approvals.requests {
        request.created_at = at(1) as u64;
    }
    does(s, "t-mia", "WhatsApp · draft to label Regulars");
}

/// `--scene crew-group-at-work-writes`: Mia writes, and under her Raka works, Leo reads and Nina waits.
pub fn writes(s: &mut State) {
    some(s);
    // On the day of the rest, so that no line for another day stands over her.
    talk(s, &[turn(5, "t-mia", "Mia", &json!({"rev": 10, "state": "running", "mayPass": true, "startedAt": at(2), "finishedAt": null}))]);
    writing(s, &[("t-mia", "46 regulars get it on Friday morning. The words are ready, so")]);
}

/// `--scene crew-group-reactions`: one emoji, two of them on a long message, and one from three people
/// on files without words.
pub fn reactions(s: &mut State) {
    let long = "The new bags are here. They go on the shelf by the door from Thursday on, the old ones move to the back, and whoever closes up on Friday counts both so that Bima has the numbers for Saturday.";
    let shelf = with(with_files(next(3, 9, ""), "m3", 9, &json!([file("shelf", "shelf.png", "image/png", 48_000)])), &json!({"at": at(9), "text": "1 picture", "onlyFiles": true}));
    let entries = [
        message("I'm at the shop from nine tomorrow.", &json!([])),
        read(2, "r1", "Mia", "m1", "👍"),
        next(2, 3, long),
        read(4, "r2", "Raka", "m2", "🎉"),
        read(5, "r3", "Mia", "m2", "👍"),
        read(6, "r4", "Nina", "m2", "👍"),
        turn(7, "t-bima", "Bima", &json!({"requestId": "m2", "mayPass": true, "text": "I'll have the numbers on Friday evening then."})),
        shelf,
        read(10, "r5", "Mia", "m3", "❤️"),
        read(11, "r6", "Nina", "m3", "❤️"),
        read(12, "r7", "Raka", "m3", "❤️"),
        turn(13, "t-bima-2", "Bima", &json!({"requestId": "m3", "mayPass": true, "text": "That looks tidy."})),
    ];
    show(s, &entries, 0);
    picture(s, "shelf", Some(SHELF));
}

fn light(s: &mut State, scene: fn(&mut State)) {
    scene(s);
    s.dark = false;
}

/// `--scene crew-group-at-work-light`.
pub fn some_light(s: &mut State) {
    light(s, some);
}

/// `--scene crew-group-reactions-light`.
pub fn reactions_light(s: &mut State) {
    light(s, reactions);
}

/// `--scene code-crew-group-order-first`.
pub fn one_done_code(s: &mut State) {
    in_group(s, one_done);
}

/// `--scene code-crew-group-at-work`.
pub fn some_code(s: &mut State) {
    in_group(s, some);
}

/// `--scene code-crew-group-at-work-many`.
pub fn many_code(s: &mut State) {
    in_group(s, many);
}

/// `--scene code-crew-group-at-work-open`.
pub fn many_open_code(s: &mut State) {
    in_group(s, many_open);
}

/// `--scene code-crew-group-at-work-asks`.
pub fn asks_code(s: &mut State) {
    in_group(s, asks);
}

/// `--scene code-crew-group-reactions`.
pub fn reactions_code(s: &mut State) {
    in_group(s, reactions);
}

/// `--scene code-crew-group-reactions-light`.
pub fn reactions_code_light(s: &mut State) {
    light(s, reactions_code);
}
