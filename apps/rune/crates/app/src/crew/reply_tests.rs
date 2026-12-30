use rune::{Mods, Runtime};
use serde_json::{Value, json};
use ui::composer::Attachment;

use super::*;
use crate::crew;
use crate::crew_groups_tests::tells;
use crate::crew_rooms_tests::{rect, rest, room_delta, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 1100.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const GROUP: &str = "shop-team";
const CHAT: &str = "crew-raka";
const SEND: &str = "crew_group_send";
const STRIP: &str = "crew-reply-strip";
const POST: &str = "The post is ready. It goes out on Saturday at 10:00.";
const TYPED: &str = "Keep ten for the counter, then 80 is right.";

type Scene = fn(&mut State);

/// The two places of a talk, each in both workspaces, with a reply that went out.
const REPLIED: [Scene; 4] = [crew::group_replied_scene, crew::code_group_replied_scene, crew::chat_reply_scene, crew::code_chat_reply_scene];
/// The same with one that is written.
const REPLIES: [Scene; 4] = [crew::group_reply_scene, crew::code_group_reply_scene, crew::chat_reply_scene, crew::code_chat_reply_scene];

fn scene(scene: Scene) -> State {
    let mut s = crate::crew_rooms_tests::scene(scene);
    // The field takes words once there is a host.
    s.session.host = Some(crate::host::Host::quiet());
    if s.crew_ui.rooms.group(GROUP).is_some() {
        // The store was asked for a saved draft and has none.
        let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
        (saved.key, saved.stored) = (Some("crew/group-draft/shop-team".into()), Some(String::new()));
    }
    s
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(of), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn host_of(rt: &Runtime<State>) -> Host {
    let in_group = rt.state.crew_ui.rooms.group(GROUP).is_some_and(|room| !room.room.is_empty());
    if in_group { Host::Group(GROUP.into()) } else { Host::Chat(CHAT.into()) }
}

fn field_of(rt: &Runtime<State>) -> String {
    match host_of(rt) {
        Host::Group(group) => rt.state.group_field(&group),
        host => format!("{}-field", host.key()),
    }
}

fn quote_of(rt: &Runtime<State>) -> &'static str {
    if matches!(host_of(rt), Host::Group(_)) { "crew-quote-m2" } else { "crew-quote-turn:u3" }
}

fn letter(s: &State) -> (String, Vec<String>) {
    s.group_letter(&s.shown_group(GROUP).expect("the group"))
}

fn write(s: &mut State, words: &str) {
    s.crew_ui.rooms.group_mut(GROUP).draft.insert(words);
    s.group_draft_changed(GROUP);
}

/// Whether nobody draws the sign that a quote has on its way.
fn has_no_sign(rt: &Runtime<State>) -> bool {
    !rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with("> ")))
}

#[test]
fn a_reply_in_a_group_goes_to_its_author_and_wakes_nobody_else() {
    for of in [crew::group_replied_scene as Scene, crew::code_group_replied_scene] {
        let mut rt = drawn(of, DESKTOP);
        assert!(tells(&rt, "Nina picks who answers"));
        tap(&mut rt, "crew-reply-t-post");
        rt.settle_all();
        assert!(present(&rt, STRIP) && tells(&rt, "Goes to Raka"));
        // The box has the keyboard.
        press(&mut rt, Key::Text("Nine is better.".into()));
        press(&mut rt, Key::Enter);
        let sent = calls(&rt.state, SEND);
        let text = format!("> Raka: {POST}\n\nNine is better.");
        assert_eq!(sent[0].1, json!({"groupId": GROUP, "text": text, "mentions": ["raka"]}));
        assert!(present(&rt, STRIP), "not before the host has it");
        let message = json!({"kind": "message", "id": "m3", "seq": 9, "rev": 9, "at": 1, "text": text, "mentions": ["raka"]});
        update(&mut rt, |s| answer(s, SEND, Ok(json!({"entries": [message]}))));
        assert!(!present(&rt, STRIP) && tells(&rt, "Nina picks who answers"), "the next one answers nothing");
        assert!(tells(&rt, &format!("Raka: {POST}")) && has_no_sign(&rt));
    }
}

#[test]
fn who_is_named_in_the_words_is_asked_as_well_and_a_name_in_the_quote_is_not() {
    let mut s = scene(crew::group_replied_scene);
    let quote = quoted("Raka", "@Nina and @Leo wait for the post.").expect("a quote");
    s.crew_ui.rooms.group_mut(GROUP).reply = Some(ToOne { member: "raka".into(), quote });
    write(&mut s, "@");
    s.pick_group_mention(GROUP, "mia");
    write(&mut s, "send it at nine.");
    let (text, named) = letter(&s);
    assert_eq!(text, "> Raka: @Nina and @Leo wait for the post.\n\n@Mia send it at nine.");
    assert_eq!(named, ["raka", "mia"]);
    // Raka by his name as well is asked once.
    write(&mut s, " @");
    s.pick_group_mention(GROUP, "raka");
    assert_eq!(letter(&s).1, ["raka", "mia"]);
}

#[test]
fn a_reply_to_somebody_who_left_goes_as_any_message_does_and_keeps_its_quote() {
    let mut s = scene(crew::group_reply_scene);
    assert_eq!(letter(&s).1, ["bima"]);
    s.crew.groups.iter_mut().find(|group| group.id == GROUP).expect("the group").members.retain(|id| id != "bima");
    let (text, named) = letter(&s);
    assert!(text.starts_with("> Bima: 14 kg of Gayo Wine") && text.ends_with(TYPED));
    assert!(named.is_empty(), "who leads the group gets it");
}

#[test]
fn a_quote_alone_does_not_go_out() {
    let mut s = scene(crew::group_reply_scene);
    s.crew_ui.rooms.group_mut(GROUP).draft.clear();
    assert!(!s.send_group_message(GROUP) && calls(&s, SEND).is_empty());
    let mut s = scene(crew::code_chat_reply_scene);
    assert!(s.compose_chat_send(CHAT, None).expect("no skills").is_none());
    // Files can answer.
    let picture = Attachment::Image { id: "p1".into(), name: "label.png".into(), mime_type: "image/png".into(), base64: "aGk=".into() };
    s.draft_mut(&Host::Chat(CHAT.into())).attachments.push(picture);
    assert!(s.compose_chat_send(CHAT, None).expect("no skills").is_some());
}

#[test]
fn the_strip_stands_in_the_box_and_its_cross_takes_it_away() {
    for of in REPLIES {
        for size in [DESKTOP, PHONE, SMALL] {
            let mut rt = drawn(of, size);
            let ([x, y, w, h], words, close) = (rect(&rt, STRIP), rect(&rt, "crew-reply-words"), rect(&rt, "crew-reply-leave"));
            assert!(x >= 0.0 && x + w <= size.0 && h <= 44.0, "{size:?}: {x} {w} {h}");
            assert!(words[2] > 60.0 && words[0] + words[2] <= close[0] + 0.5 && close[0] + close[2] <= x + w, "{size:?}: {words:?} {close:?}");
            let field = rect(&rt, &field_of(&rt));
            assert!(y + h <= field[1] + 0.5, "{size:?}: over the words");
            tap(&mut rt, "crew-reply-leave");
            rt.settle_all();
            assert!(!present(&rt, STRIP), "{size:?}");
        }
    }
}

#[test]
fn escape_in_an_empty_box_takes_the_strip_away_and_words_keep_it() {
    for of in REPLIES {
        let mut rt = drawn(of, DESKTOP);
        let (host, field) = (host_of(&rt), field_of(&rt));
        tap(&mut rt, &field);
        if let Host::Group(_) = &host {
            press(&mut rt, Key::Escape);
            assert!(present(&rt, STRIP), "something is written");
            update(&mut rt, |s| s.crew_ui.rooms.group_mut(GROUP).draft.clear());
            // That Escape left the field, as it does everywhere.
            tap(&mut rt, &field);
        }
        press(&mut rt, Key::Escape);
        rt.settle_all();
        assert!(!present(&rt, STRIP), "{host:?}");
    }
}

#[test]
fn a_second_reply_takes_the_place_of_the_first() {
    let mut rt = drawn(crew::group_reply_scene, DESKTOP);
    tap(&mut rt, "crew-reply-t-post");
    rt.settle_all();
    let quote = rt.state.reply_in(&host_of(&rt)).expect("a reply");
    assert_eq!((quote.name.as_str(), quote.words.as_str()), ("Raka", POST));
    assert_eq!(rt.state.crew_ui.rooms.group(GROUP).expect("the room").draft.text, TYPED, "what is written stays");
}

#[test]
fn nothing_moves_by_more_than_the_strip_and_the_last_message_stays_in_view() {
    for (of, press, last) in [
        (crew::group_replied_scene as Scene, "crew-reply-t-bags", "crew-group-turn-t-bags"),
        (crew::code_group_replied_scene, "crew-reply-t-bags", "crew-group-turn-t-bags"),
        (crew::chat_reply_scene, "crew-reply-a3", "crew-message-a3"),
    ] {
        for size in [DESKTOP, PHONE, SMALL] {
            let mut rt = drawn(of, size);
            let host = host_of(&rt);
            update(&mut rt, |s| s.answers_nothing(&host));
            rest(&mut rt);
            let (row, field) = (rect(&rt, last), rect(&rt, &field_of(&rt)));
            tap(&mut rt, press);
            rest(&mut rt);
            let (now, strip) = (rect(&rt, last), rect(&rt, STRIP));
            assert!(row[1] - now[1] <= strip[3] + 0.5 && row[1] - now[1] >= -0.5, "{size:?}: {row:?} {now:?} {strip:?}");
            assert!(now[1] + now[3] <= strip[1] + 0.5, "{size:?}: over the box");
            assert!((field[1] - rect(&rt, &field_of(&rt))[1]).abs() <= strip[3] + 0.5, "{size:?}: the words");
        }
    }
}

#[test]
fn the_message_has_the_quote_over_the_words_in_both_workspaces() {
    for of in REPLIED {
        for size in [DESKTOP, PHONE, SMALL] {
            let rt = drawn(of, size);
            let quote = quote_of(&rt);
            let (said, typed) = if quote == "crew-quote-m2" { ("Bima: 14 kg of Gayo Wine are roasted.", TYPED) } else { ("Raka: The one with the Gayo Wine bags", "Good. Post it at ten.") };
            assert!(tells(&rt, said) && tells(&rt, typed) && has_no_sign(&rt), "{size:?}");
            let [x, y, w, h] = rect(&rt, quote);
            let all = rt.elements();
            let words = all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(typed)).expect("the words").rect;
            // A finger's room goes over the words by half a row.
            assert!(x >= 0.0 && x + w <= size.0 && y < words[1] && y + h <= words[1] + 12.0, "{size:?}: {y} {h} {words:?}");
            if size != DESKTOP {
                assert!(h >= 44.0, "{size:?}: {h}");
            }
        }
    }
}

/// The message that is answered is a long one, and the reply quotes how it begins.
fn answers_a_long_one(s: &mut State) {
    let long = "The bags are on the shelf by the window, and the labels are in the second drawer. ".repeat(6);
    if let Some(room) = s.crew_ui.rooms.group(GROUP) {
        let at = |id: &str| room.room.message(id).map(|message| message.at).expect("the reply");
        let text = quoted("Bima", &long).expect("a quote").over(TYPED);
        let said = json!({"memberId": "bima", "memberName": "Bima", "state": "done", "text": long, "createdAt": at("m2") - 60_000, "startedAt": at("m2") - 60_000, "finishedAt": at("m2") - 30_000});
        let mut said = crate::crew_rooms_tests::turn("t-stock", 3, &said);
        said["rev"] = json!(40);
        let reply = json!({"kind": "message", "id": "m2", "seq": 5, "rev": 41, "groupId": GROUP, "at": at("m2"), "text": text, "mentions": ["bima"]});
        s.apply(room_delta(&json!([said, reply])));
    }
    if let Some(messages) = s.session.chat.acp.messages.get_mut(CHAT) {
        let reply = quoted("Raka", &long).expect("a quote").over("Good. Post it at ten.");
        for (id, role, words) in [("a1", "agent", &long), ("turn:u3", "user", &reply)] {
            let Some(message) = messages.iter_mut().find(|message| message.id == id) else { return };
            let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": message.timestamp});
            *message = serde_json::from_value(row).expect("a message");
        }
    }
}

#[test]
fn a_long_quote_takes_three_lines_and_still_leads_to_its_message() {
    for of in REPLIED {
        for size in [DESKTOP, PHONE, SMALL] {
            let mut rt = drawn(of, size);
            update(&mut rt, answers_a_long_one);
            let quote = quote_of(&rt);
            let height = |rt: &Runtime<State>| rect(rt, quote)[3];
            // Three lines of 22 to 24. With the room of a finger one line has 44.
            let (least, most) = if size == DESKTOP { (66.0, 72.0) } else { (88.0, 92.0) };
            let all = height(&rt);
            assert!(all > least - 0.5 && all < most + 0.5, "{quote} {size:?}: {all}");
            update(&mut rt, |s| s.now += 1.0);
            assert_eq!(height(&rt), all, "{quote} {size:?}: it keeps its height");
            let label = rt.elements().iter().find(|e| e.key.as_deref() == Some(quote)).and_then(|e| e.label.clone());
            assert!(label.is_some_and(|label| label.starts_with("Show what ") && label.ends_with('…')), "{quote} {size:?}");
            tap(&mut rt, quote);
            assert_eq!(rt.state.marked_message(), Some(if quote == "crew-quote-m2" { "t-stock" } else { "a1" }));
        }
    }
}

/// Twelve more answers, then one more message that answers the same.
fn far_down(s: &mut State) {
    let long = "The bags are on the shelf by the window, and the labels are in the second drawer. ".repeat(4);
    if let Some(room) = s.crew_ui.rooms.group(GROUP) {
        let (text, at) = room.room.message("m2").map(|message| (message.text.clone(), message.at)).expect("the reply");
        let mut rows: Vec<Value> = (7..19)
            .map(|n| {
                let when = at + n * 60_000;
                crate::crew_rooms_tests::turn(&format!("t{n}"), n, &json!({"state": "done", "text": long, "createdAt": when, "startedAt": when, "finishedAt": when}))
            })
            .collect();
        rows.push(json!({"kind": "message", "id": "last", "seq": 20, "rev": 20, "groupId": GROUP, "at": at + 20 * 60_000, "text": text, "mentions": ["bima"]}));
        s.apply(room_delta(&json!(rows)));
    }
    if let Some(messages) = s.session.chat.acp.messages.get_mut(CHAT) {
        let Some(replied) = messages.iter().find(|message| message.id == "turn:u3").cloned() else { return };
        let mut again = json!(replied);
        for n in 0..12 {
            for (id, role, words) in [(format!("turn:b{n}"), "user", "And then?"), (format!("b{n}"), "agent", long.as_str())] {
                let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": again["timestamp"]});
                messages.push(serde_json::from_value(row).expect("a message"));
            }
        }
        again["id"] = json!("turn:last");
        messages.push(serde_json::from_value(again).expect("a message"));
    }
}

#[test]
fn a_press_on_the_quote_goes_to_the_message_and_marks_it_for_a_moment() {
    for of in REPLIED {
        let mut rt = drawn(of, PHONE);
        update_in_place(&mut rt, far_down);
        let in_group = matches!(host_of(&rt), Host::Group(_));
        let talk = if in_group { model::crew_rooms::scope(GROUP) } else { CHAT.to_owned() };
        rt.update_if(|_, tx| {
            tx.scroll_to_bottom_instant(ui::chat::scroll_key(&talk));
            true
        });
        rest(&mut rt);
        let quote = if in_group { "crew-quote-last" } else { "crew-quote-turn:last" };
        let (id, row) = if in_group { ("t-stock", "crew-group-turn-t-stock") } else { ("a1", "crew-message-a1") };
        // Code draws only the rows on screen.
        let in_view = |rt: &Runtime<State>| {
            let row = rt.elements().iter().find(|e| !e.exiting && matches!(e.key.as_deref(), Some(key) if key == row || key == ui::chat::message_key(id))).map(|e| e.rect);
            row.is_some_and(|[_, y, _, h]| y + h > 60.0 && y < PHONE.1 - 120.0)
        };
        let rows = |rt: &Runtime<State>| -> Vec<String> { rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|key| key == quote || key == row || key.ends_with(id) || key == "crew-group-transcript")).map(|e| format!("{:?} {:?}", e.key, e.rect)).collect() };
        assert!(!in_view(&rt) && present(&rt, quote), "{id} is far up: {:?}", rows(&rt));
        tap(&mut rt, quote);
        rest(&mut rt);
        assert!(in_view(&rt), "{id} is here: {:?}", rows(&rt));
        assert_eq!(rt.state.marked_message(), Some(id));
        let ink = rt.state.tokens().colors.foreground.alpha(ui::chat::FLASH);
        let marks = |rt: &Runtime<State>| rt.elements().iter().filter(|e| !e.exiting && e.fill == ink).count();
        assert_eq!(marks(&rt), 1, "{id}");
        update_in_place(&mut rt, |s| s.now += MARKED);
        assert_eq!((rt.state.marked_message(), marks(&rt)), (None, 0));
    }
}

/// Two teammates can say the same, as "Done." is said often.
#[test]
fn a_quote_leads_to_the_words_of_its_author_when_somebody_else_said_the_same_after() {
    let mut s = scene(crew::group_replied_scene);
    let room = &s.crew_ui.rooms.group(GROUP).expect("the room").room;
    let said = room.turns().find(|turn| turn.id == "t-stock").and_then(model::crew_rooms::Turn::said).expect("what Bima said").to_owned();
    let replies = [("last", "Bima", "t-stock"), ("renamed", "Bimo", "t-raka")].map(|(id, name, to)| (id, quoted(name, &said).expect("a quote"), to));
    let mut rows = vec![crate::crew_rooms_tests::turn("t-raka", 30, &json!({"state": "done", "text": said, "finishedAt": 2}))];
    for (seq, (id, reply, _)) in (31..).zip(&replies) {
        rows.push(json!({"kind": "message", "id": id, "seq": seq, "rev": seq, "groupId": GROUP, "at": seq, "text": reply.over(TYPED), "mentions": []}));
    }
    s.apply(room_delta(&json!(rows)));
    for (id, reply, to) in &replies {
        assert_eq!(s.answered_by(&model::crew_rooms::scope(GROUP), id, reply).as_deref(), Some(*to), "{id}");
    }
}

#[test]
fn a_quote_of_a_message_that_is_not_here_leads_nowhere() {
    let label = |rt: &Runtime<State>, key: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.clone());
    let rt = drawn(crew::chat_reply_scene, DESKTOP);
    assert!(label(&rt, "crew-quote-turn:u3").is_some_and(|label| label.starts_with("Show what Raka said")));
    for of in [crew::chat_reply_scene as Scene, crew::code_chat_reply_scene] {
        let mut s = scene(of);
        s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").retain(|message| message.id != "a1");
        let mut rt = runtime_with(s, DESKTOP);
        assert!(tells(&rt, "Raka: The one with the Gayo Wine bags"));
        assert_eq!(label(&rt, "crew-quote-turn:u3"), None);
        tap(&mut rt, "crew-quote-turn:u3");
        assert_eq!(rt.state.marked_message(), None);
    }
}

#[test]
fn reply_stands_beside_copy() {
    let mut rt = drawn(crew::code_chat_reply_scene, PHONE);
    rest(&mut rt);
    let all = rt.elements();
    let named = |label: &str| -> Vec<_> { all.iter().filter(|e| !e.exiting && e.label.as_deref() == Some(label)).map(|e| e.rect).collect() };
    let [x, y, w, h] = rect(&rt, "crew-reply-a3");
    assert!(w >= 44.0 && h >= 44.0, "{w} {h}");
    assert!(named("Copy").iter().any(|copy| (copy[0] + copy[2] - x).abs() < 0.5 && (copy[1] - y).abs() < 0.5), "{x} {y}");
    assert!(named("More actions").iter().any(|more| more[0] >= x + w - 0.5 && (more[1] - y).abs() < 0.5));
}

#[test]
fn only_an_answer_of_a_teammate_can_be_replied_to() {
    let rt = drawn(crew::group_replied_scene, DESKTOP);
    assert!(present(&rt, "crew-reply-t-stock") && !present(&rt, "crew-reply-m1") && !present(&rt, "crew-reply-m2"));
    let rt = drawn(crew::chat_reply_scene, DESKTOP);
    assert!(present(&rt, "crew-reply-a1") && !present(&rt, "crew-reply-turn:u1"));
    // An ordinary chat of Code and work that is only to read have none, and nothing is asked there.
    let mut s = scene(crew::group_replied_scene);
    s.crew.groups.iter_mut().for_each(|group| group.archived = true);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-reply-t-stock"));
}

#[test]
fn a_phone_has_it_under_the_last_answer_and_in_the_sheet_of_every_other() {
    for (of, last, other) in [(crew::group_replied_scene as Scene, "t-bags", "t-post"), (crew::chat_reply_scene, "a3", "a1")] {
        let mut rt = drawn(of, PHONE);
        let host = host_of(&rt);
        let [_, _, w, h] = rect(&rt, &format!("crew-reply-{last}"));
        assert!(w >= 44.0 && h >= 44.0, "{w} {h}");
        assert!(!present(&rt, &format!("crew-reply-{other}")));
        let talk = if let Host::Group(group) = &host { model::crew_rooms::scope(group) } else { CHAT.to_owned() };
        update(&mut rt, |s| {
            s.answers_nothing(&host);
            s.open_message_sheet(ui::chat::MessageSheet {
                session: talk,
                message_id: other.into(),
                reply: true,
                text: "The words.".into(),
                excerpt: ui::markdown::Rendered::default(),
                edit: None,
                retry: false,
            });
        });
        assert!(tells(&rt, "Reply to Raka"));
        let title = |words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words));
        assert!(title("Message") && !title("Reply"), "the title is no second Reply");
        tap_settled(&mut rt, "message-sheet-reply");
        assert!(present(&rt, STRIP) && !present(&rt, "message-sheet-reply"));
    }
}

#[test]
fn a_reply_in_a_chat_goes_out_with_its_quote_and_the_strip_goes() {
    let mut s = scene(crew::code_chat_reply_scene);
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).edit.insert("Tag the bakery too.");
    let send = s.compose_chat_send(CHAT, None).expect("no skills").expect("a message");
    let words = "> Raka: It goes out on Saturday at 10:00, with the market tagged in it.\n\nTag the bakery too.";
    assert!(matches!(send, ui::composer::Send::Text { text } if text == words));
    s.composer_send(&host);
    assert!(s.reply_in(&host).is_none() && s.draft(&host).is_some_and(|draft| draft.edit.text.is_empty()));
}

#[test]
fn copy_takes_the_words_of_the_person() {
    for (of, key, words) in [
        (crew::group_replied_scene as Scene, "crew-copy-m2", TYPED),
        (crew::code_group_replied_scene, "crew-copy-m2", TYPED),
        (crew::chat_reply_scene, "crew-copy-turn:u3", "Good. Post it at ten."),
        (crew::code_chat_reply_scene, "copy:message:crew-raka:turn:u3-action", "Good. Post it at ten."),
    ] {
        let clipboard = rune::clipboard::memory();
        let mut rt = drawn(of, DESKTOP);
        rt.use_clipboard(&clipboard);
        tap(&mut rt, key);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(words));
    }
}

/// The last message of the group answers Bima, and nobody has read it.
fn waits_as_a_reply(s: &mut State) {
    crew::group_take_back_scene(s);
    let text = Reply::to("Bima", "I'd cap the promo at 80.").expect("a quote").over("@Bima then order 20 kg.");
    let row = json!({"kind": "message", "id": "m9", "seq": 40, "rev": 60, "groupId": GROUP, "at": 2, "text": text, "mentions": ["bima"]});
    s.apply(room_delta(&json!([row])));
}

fn take_back(rt: &mut Runtime<State>) {
    tap(rt, "crew-group-stop-all");
    update(rt, |s| answer(s, "crew_message_take_back", Ok(json!({"takenBack": true, "readBy": []}))));
}

fn room(rt: &Runtime<State>) -> (&str, Option<&ToOne>) {
    let room = rt.state.crew_ui.rooms.group(GROUP).expect("the room");
    (&room.draft.text, room.reply.as_ref())
}

#[test]
fn a_reply_that_is_taken_back_is_a_strip_and_words_again() {
    let mut rt = drawn(waits_as_a_reply, DESKTOP);
    take_back(&mut rt);
    let (words, to) = room(&rt);
    assert_eq!(words, "Bima then order 20 kg.", "the name is a pill");
    assert_eq!(to.map(|to| (to.member.as_str(), to.quote.words.as_str())), Some(("bima", "I'd cap the promo at 80.")));
    assert!(present(&rt, STRIP) && has_no_sign(&rt));

    // While something else answers somebody, the words are offered without the sign, and come under it.
    let mut rt = drawn(waits_as_a_reply, DESKTOP);
    let quote = quoted("Raka", "The draft is ready.").expect("a quote");
    update(&mut rt, |s| s.crew_ui.rooms.group_mut(GROUP).reply = Some(ToOne { member: "raka".into(), quote }));
    take_back(&mut rt);
    assert!(tells(&rt, "@Bima then order 20 kg.") && has_no_sign(&rt));
    tap(&mut rt, "crew-group-back-add");
    let (words, to) = room(&rt);
    assert_eq!((words, to.map(|to| to.member.as_str())), ("Bima then order 20 kg.", Some("raka")));
}

/// The quote writes a name with another ": " in it without that sign.
#[test]
fn the_author_of_a_reply_that_is_taken_back_is_known_by_any_name() {
    let mut s = scene(crew::group_reply_scene);
    let bima = s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima");
    bima.name = "Stock: Bima".into();
    let sent = Reply::to("Stock: Bima", "I'd cap the promo at 80.").expect("a quote").over("Then order 20 kg.");
    let (to, words) = s.split_group_reply(GROUP, &sent);
    assert_eq!((to.map(|to| to.member).as_deref(), words), (Some("bima"), "Then order 20 kg."));
}

#[test]
fn a_reply_that_is_refused_is_a_strip_and_words_again() {
    let mut s = scene(crew::code_chat_reply_scene);
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).edit.insert("Tag the bakery too.");
    let reply = s.reply_in(&host).cloned();
    assert!(reply.is_some());
    s.session.chat.acp.sessions.remove(CHAT);
    s.composer_send(&host);
    assert!(!s.toasts.visible().is_empty(), "it was sent and refused");
    let draft = s.draft(&host).expect("a draft");
    assert_eq!((draft.edit.text.as_str(), &draft.reply), ("Tag the bakery too.", &reply));
}

#[test]
fn a_reply_that_is_edited_or_waited_is_a_strip_and_words_again() {
    let whole = Reply::to("Raka", POST).expect("a quote").over("Nine is better.");
    let host = Host::Chat(CHAT.into());
    let came_back = |rt: &Runtime<State>, part: &str| {
        let draft = rt.state.draft(&host).expect("a draft");
        assert_eq!((draft.edit.text.as_str(), draft.reply.as_ref().map(|reply| reply.words.as_str())), ("Nine is better.", Some(POST)));
        assert!(present(rt, STRIP), "{part}");
        assert!(has_no_sign(rt), "the sign");
    };
    let mut rt = drawn(crew::code_chat_reply_scene, DESKTOP);
    rt.update_if(|s, tx| {
        s.seed_composer(CHAT, &whole, tx);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    came_back(&rt, "edited");

    let mut rt = drawn(crew::code_chat_reply_scene, DESKTOP);
    let waits: Value = json!({"id": "q1", "blocks": [{"type": "text", "text": whole}]});
    update(&mut rt, |s| {
        s.answers_nothing(&host);
        s.session.chat.acp.prompt_queues.insert(CHAT.into(), vec![waits]);
    });
    assert_eq!(rt.state.queue_rows(&host)[0].summary, "Nine is better.");
    rt.update_if(|s, tx| {
        s.composer_queue(&host, ui::composer::view::QueueAct::Edit("q1".into()), tx);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    came_back(&rt, "waited");
}
