//! Where a chat of the crew shows: with a chat per group in the crew view, and as before without.

use client::ws::{Command, Output};
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::chat::Event as ChatEvent;
use model::notify::Target;
use rune::Runtime;
use serde_json::{json, Value};
use troupe_protocol::ws::WsRequestType;

use super::Way;
use crate::chat_follows_tests::hear;
use crate::chat_restore_tests::{read_of, row};
use crate::crew::rail_marks::member_waiting;
use crate::crew::today::things_waiting;
use crate::crew::work_scenes::{asking, brought, waiting};
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::history_relink_tests::owner_call;
use crate::host::Host;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const CHAT: &str = "shop-raka";
const CARD: &str = "crew-approval-perm-raka";

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    s
}

fn count(rt: &Runtime<State>, key: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .count()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)) && !e.exiting)
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

/// How many things wait in Raka's own chat, as his row says.
fn rakas_own(s: &State) -> usize {
    let raka = s
        .crew
        .members
        .iter()
        .find(|m| m.id == "raka")
        .expect("Raka");
    member_waiting(s, raka)
}

/// The crew view again, as `change` makes it.
fn view(s: &mut State, change: impl FnOnce(&mut Value)) {
    let mut view = json!({"members": s.crew.members, "groups": s.crew.groups});
    change(&mut view);
    s.crew.apply_watch(view).expect("a crew view");
}

fn without(list: &mut Value, id: &str) {
    list.as_array_mut()
        .expect("a list")
        .retain(|row| row["id"] != id);
}

fn shop_deleted(s: &mut State) {
    view(s, |view| without(&mut view["groups"], GROUP));
}

/// Raka's chat for the group, which the host keeps when he leaves.
fn left_behind(view: &mut Value) {
    view["retainedChats"] = json!([
        {"chatId": CHAT, "memberId": "raka", "home": null, "name": "Raka", "place": {"kind": "group", "id": GROUP}},
    ]);
}

fn raka_left(s: &mut State) {
    view(s, |view| {
        without(&mut view["members"], "raka");
        left_behind(view);
    });
}

/// The ledger as it is, with `change` made to its only request.
fn asked_again(s: &mut State, change: impl FnOnce(&mut Value)) {
    let mut list = ledger(s);
    list[0]["turnId"] = json!("crew-t-raka");
    change(&mut list[0]);
    s.apply(requests_frame(list));
}

#[test]
fn a_request_from_a_groups_chat_waits_in_the_group_open_or_closed() {
    let mut s = scene(asking);
    s.crew_rooms_tick();
    assert_eq!(
        (s.group_waiting(GROUP), rakas_own(&s), things_waiting(&s)),
        (1, 0, 1),
        "open"
    );
    s.open_crew_page(CrewPage::Today);
    s.crew_rooms_tick();
    assert_eq!(
        (s.group_waiting(GROUP), rakas_own(&s), things_waiting(&s)),
        (1, 0, 1),
        "closed"
    );
    assert_eq!(s.way_to_chat(CHAT), Some(Way::Group(GROUP.into())));
    assert_eq!(s.way_to_chat("crew-raka"), Some(Way::Member("raka".into())));

    // The same request from the chat that is his own.
    asked_again(&mut s, |r| {
        r["sessionId"] = json!("crew-raka");
        r["turnId"] = json!("turn-7");
    });
    assert_eq!(
        (s.group_waiting(GROUP), rakas_own(&s), things_waiting(&s)),
        (0, 1, 1)
    );
}

#[test]
fn an_older_host_changes_nothing() {
    let mut s = scene(crew::group_approval_scene);
    s.crew_rooms_tick();
    assert_eq!(
        (s.group_waiting(GROUP), rakas_own(&s)),
        (1, 1),
        "the member's one chat is behind both"
    );
    assert_eq!(s.way_to_chat("crew-raka"), Some(Way::Member("raka".into())));
    assert_eq!(s.crew_chat_name("crew-raka"), None);
    assert_eq!(s.way_to_chat(CHAT), None);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(count(&rt, CARD), 1);
}

#[test]
fn a_request_is_drawn_once_wherever_the_group_is() {
    // Its turn is on the page, then the page does not have it.
    let mut rt = runtime_with(scene(asking), DESKTOP);
    assert_eq!(count(&rt, CARD), 1);
    assert!(!present(&rt, "crew-group-stray-perm-raka"));
    update(&mut rt, |s| {
        asked_again(s, |r| r["turnId"] = json!("crew-t-old"))
    });
    assert!(present(&rt, "crew-group-stray-perm-raka"));
    assert_eq!(count(&rt, CARD), 1);
    update(&mut rt, |s| asked_again(s, |r| r["turnId"] = Value::Null));
    assert_eq!(count(&rt, CARD), 1, "one from no turn at all");
    assert_eq!(rt.state.group_waiting(GROUP), 1);

    // He left the crew, and his chat goes on asking.
    update(&mut rt, raka_left);
    assert_eq!(count(&rt, CARD), 1, "in the group");
    assert_eq!(rt.state.group_waiting(GROUP), 1);
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    assert!(present(&rt, CARD), "and on Today");

    // The group is deleted too: the host names its chats no more, also not among those it keeps.
    // The request came from a teammate, so it waits on Today until the host has ended the chat.
    update(&mut rt, |s| {
        view(s, |view| without(&mut view["groups"], GROUP))
    });
    assert_eq!(rt.state.crew.seat(CHAT), None, "in no list");
    assert_eq!(rt.state.way_to_chat(CHAT), None, "no page to read it on");
    assert!(present(&rt, CARD), "Today still has it, with its answers");
    assert!(
        says(&rt, "Your crew wants to post"),
        "nobody is left to name"
    );
    assert_eq!(things_waiting(&rt.state), 1);
    update(&mut rt, |s| {
        asked_again(s, |r| {
            r["state"] = json!("expired");
            r["resolvedAt"] = r["createdAt"].clone();
        })
    });
    assert_eq!(things_waiting(&rt.state), 0, "it ends with its chat");
}

/// Raka's turn ended, then his sub-agent reported and he asks from a new entry.
#[test]
fn a_request_after_a_turn_shows_at_the_new_entry_and_a_notice_leads_there() {
    let mut s = scene(asking);
    let room = s.crew_ui.rooms.group_mut(GROUP);
    let asked = room.room.turn("t-raka").expect("his turn").clone();
    let entry = |id: &str, seq: i64, state: &str, follows: Option<&str>| {
        json!({
            "kind": "turn", "id": id, "seq": seq, "rev": 900 + seq, "groupId": GROUP,
            "requestId": asked.request_id, "memberId": "raka", "memberName": "Raka",
            "cause": "message", "state": state, "text": "My helper looks.", "follows": follows,
            "chatId": CHAT, "chatTurnId": format!("crew-{id}"), "createdAt": asked.created_at,
            "startedAt": asked.started_at, "finishedAt": null,
        })
    };
    let entries = [
        entry("t-raka", asked.seq, "done", None),
        entry("t-late", asked.seq + 50, "running", Some("t-raka")),
    ];
    room.room
        .changed(&json!({"groupId": GROUP, "entries": entries}));
    asked_again(&mut s, |r| r["entryId"] = json!("t-late"));
    let requests_at = |s: &State, id: &str| {
        let room = s.crew_ui.rooms.group(GROUP).expect("the room");
        let turn = room.room.turn(id).expect("the entry");
        s.turn_requests(turn).count()
    };
    assert_eq!(
        (requests_at(&s, "t-raka"), requests_at(&s, "t-late")),
        (0, 1)
    );
    let mut rt = runtime_with(s, DESKTOP);
    assert_eq!(count(&rt, CARD), 1);
    assert!(!present(&rt, "crew-group-stray-perm-raka"));

    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    update(&mut rt, |s| {
        s.notification_clicked(&Target::Chat(CHAT.into()).encode());
    });
    let page = CrewPage::Group { id: GROUP.into() };
    assert_eq!(rt.state.crew.crew_page, page);
    assert!(present(&rt, "crew-group-turn-t-late") && present(&rt, CARD));
}

#[test]
fn the_chat_of_a_deleted_group_opens_by_itself_with_its_card() {
    let mut s = scene(asking);
    s.open_crew_page(CrewPage::Today);
    shop_deleted(&mut s);
    assert_eq!(things_waiting(&s), 1);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, CARD));
    update(&mut rt, |s| assert!(s.open_chat_in_place(CHAT)));
    assert_eq!(
        rt.state.crew.crew_page,
        CrewPage::Chat {
            session_id: CHAT.into()
        }
    );
    assert!(present(&rt, CARD) && !present(&rt, "composer-dock-shop-raka"));
    assert!(says(&rt, "Raka's work in a deleted group"));
}

#[test]
fn code_draws_a_groups_request_in_its_tab_and_counts_it_once() {
    let mut rt = runtime_with(scene(crew::code_work_scene), DESKTOP);
    assert_eq!(count(&rt, CARD), 1, "over the conversation");
    tap_settled(&mut rt, "crew-work-back");
    assert!(!rt.state.in_crew());
    assert_eq!(count(&rt, CARD), 1, "in the conversation");
    assert_eq!(
        (rt.state.group_waiting(GROUP), rakas_own(&rt.state)),
        (1, 0)
    );
    update(&mut rt, |s| {
        shop_deleted(s);
        assert!(s.open_chat_in_place(CHAT));
    });
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert_eq!(count(&rt, CARD), 1, "by itself");
}

#[test]
fn a_question_no_turn_shows_stands_last_in_the_group() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(waiting);
        s.crew_rooms_tick();
        assert_eq!(
            (s.group_waiting(GROUP), rakas_own(&s), things_waiting(&s)),
            (1, 0, 1)
        );
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "Raka needs your answer"));
        tap(&mut rt, "crew-group-open-stray-shop-raka");
        rt.settle_all();
        assert_eq!(rt.state.work_on_screen(), Some(CHAT));
        assert!(present(&rt, "crew-work"));
    }
}

#[test]
fn a_members_work_is_read_and_answered_and_leads_back_to_its_turn() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::work_waiting_scene), size);
        assert!(
            says(&rt, "Raka's work in Shop team") && says(&rt, "I have the photo and Bima's cap.")
        );
        assert!(present(&rt, "work-dock-shop-raka"));
        assert!(
            !present(&rt, "composer-dock-shop-raka") && !present(&rt, "crew-group-field"),
            "no message box"
        );
        assert_eq!(count(&rt, CARD), 1);
        tap(&mut rt, "crew-approval-send-perm-raka");
        assert!(
            rt.state.crew_ui.approval.busy.contains("perm-raka"),
            "the answer goes to the host"
        );
        tap_settled(&mut rt, "crew-work-back");
        assert!(!present(&rt, "crew-work") && present(&rt, "crew-group-turn-t-raka"));
        assert_eq!(rt.state.work_chat(), None);
    }
}

/// How many agents the app starts to open this chat, which has none on the host.
fn agents_to_open(chat: &str) -> usize {
    let mut s = scene(asking);
    s.session.host = Some(Host::quiet());
    let held = &mut s.session.chat;
    held.loaded.remove(chat);
    held.acp.sessions.remove(chat);
    held.acp.messages.remove(chat);
    let config = json!({"id": "claude", "name": "Claude", "command": "claude"});
    held.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    s.restore_chat(chat);
    let call = read_of(&s, chat).expect("its history is read");
    let history = json!({
        "metadata": {"id": chat, "crew": true, "agentId": "gone", "agentConfigId": "claude", "cwd": "/work",
            "lastSeq": 2, "logEpoch": "e1", "turnActive": false},
        "messages": [row("m1", "user", 1), row("m2", "agent", 2)],
    });
    hear(&mut s, Output::Reply { call, result: Ok(Some(history)) });
    let call = owner_call(&s).expect("the host is asked who has it");
    hear(&mut s, Output::Reply { call, result: Ok(Some(json!([]))) });
    assert_eq!(s.session.chat.acp.messages[chat].len(), 2, "it can be read");
    let started = |c: &&Command| matches!(c, Command::Call { kind: WsRequestType::SpawnAgent, .. });
    s.session.sync.sent.iter().filter(started).count()
}

#[test]
fn a_chat_that_is_only_to_read_opens_without_an_agent() {
    assert_eq!(agents_to_open(CHAT), 0, "Raka's work in the group");
    assert_eq!(agents_to_open("crew-raka"), 1, "his own chat, where the person writes");
}

/// The chat's own prompt, which offers the AI's own "Always allow".
fn own_prompt(rt: &Runtime<State>) -> bool {
    present(rt, "permission-dock-shop-raka") || says(rt, "Always allow")
}

#[test]
fn a_request_in_a_members_work_has_the_crews_card_also_when_the_chat_brought_it() {
    let places: [fn(&mut State); 2] = [crew::work_asked_scene, |s| {
        crew::code_work_scene(s);
        brought(s);
    }];
    for (place, size) in places
        .into_iter()
        .flat_map(|place| [(place, DESKTOP), (place, PHONE)])
    {
        let mut rt = runtime_with(scene(place), size);
        assert_eq!(count(&rt, CARD), 1);
        assert!(!own_prompt(&rt));
        let prompts = &rt.state.session.chat.acp.pending_permissions;
        let prompt = prompts.get("perm-raka").expect("the request").clone();
        tap(&mut rt, "crew-approval-send-perm-raka");
        assert!(rt.state.crew_answer_out("perm-raka"));
        assert_eq!(count(&rt, CARD), 1, "until the host has the answer");

        // The list says so, and the chat hears of it a moment later.
        update(&mut rt, |s| {
            let prompts = &mut s.session.chat.acp.pending_permissions;
            prompts.insert("perm-raka".into(), prompt);
            asked_again(s, |r| {
                r["state"] = json!("answered");
                r["answer"] = json!({"optionId": "allow", "at": 1});
            });
        });
        assert_eq!(count(&rt, CARD), 0);
        assert!(!own_prompt(&rt), "it asks nothing a second time");
    }
}

/// An older host has no list of requests, so the chat's own prompt is all there is.
#[test]
fn a_members_work_without_the_crews_list_asks_by_the_chats_prompt_and_says_whose_always_it_is() {
    let mut s = scene(crew::work_asked_scene);
    s.crew_ui.approvals.requests.clear();
    let rt = runtime_with(s, DESKTOP);
    assert!(own_prompt(&rt) && count(&rt, CARD) == 0);
    assert!(says(&rt, "is kept by Raka's AI, not by Troupe"));
}

#[test]
fn back_finds_the_turn_a_hand_off_is_in() {
    // Raka's turn ended without a word, so it is a line in the card of who asked him.
    let s = scene(waiting);
    assert_eq!(s.shown_turn(GROUP, "t-raka").as_deref(), Some("t-nina"));
    assert_eq!(s.shown_turn(GROUP, "t-gone"), None);
    // One that waits for the user stands by itself.
    let s = scene(asking);
    assert_eq!(s.shown_turn(GROUP, "t-raka").as_deref(), Some("t-raka"));
    // One that works is only named in the line of who is at work, so the card with its line is the way back.
    let mut s = scene(asking);
    s.crew_ui.approvals.requests.clear();
    assert_eq!(s.shown_turn(GROUP, "t-raka").as_deref(), Some("t-nina"));
}

#[test]
fn another_page_closes_the_work_over_a_group() {
    let mut s = scene(crew::work_scene);
    assert_eq!(s.crew_viewed_chat().as_deref(), Some(CHAT));
    s.open_crew_page(CrewPage::Today);
    assert_eq!((s.work_chat(), s.crew_viewed_chat()), (None, None));
    s.open_group_here(GROUP);
    assert_eq!(s.work_chat(), None, "the group opens at its conversation");
}

#[test]
fn a_chat_in_no_list_has_a_name() {
    let mut s = scene(asking);
    let title = |s: &State| crate::chat_view::tab_title(s, &crate::crew::today::chat_tab(CHAT));
    assert_eq!(title(&s).as_deref(), Some("Raka's work in Shop team"));
    raka_left(&mut s);
    assert_eq!(
        title(&s).as_deref(),
        Some("Raka's work in Shop team"),
        "also after he left"
    );
    assert_eq!(s.crew_chat_name(CHAT).as_deref(), Some("Raka in Shop team"));
}

/// The notices of the group's chat after its request came, with `page` on screen.
fn told(page: CrewPage) -> State {
    let mut s = scene(asking);
    s.push.hide_content = false;
    s.open_crew_page(page);
    asked_again(&mut s, |_| {});
    asked_again(&mut s, |r| r["requestId"] = json!("perm-new"));
    s
}

#[test]
fn a_notice_names_the_group_and_its_click_opens_it() {
    let mut s = told(CrewPage::Schedule);
    let sent: Vec<_> = s.notify.sent.iter().map(|n| (n.title.as_str(), n.body.as_str())).collect();
    assert_eq!(sent, [("Raka in Shop team", "Raka wants to post the weekend promo on Instagram")]);
    s.notification_clicked(&Target::Chat(CHAT.into()).encode());
    assert_eq!(s.crew.crew_page, CrewPage::Group { id: GROUP.into() });
    // His own chat still opens at him.
    s.notification_clicked(&Target::Chat("crew-raka".into()).encode());
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "raka".into() });
    // A group that is gone leaves the chat itself.
    shop_deleted(&mut s);
    s.notification_clicked(&Target::Chat(CHAT.into()).encode());
    assert_eq!(
        s.crew.crew_page,
        CrewPage::Chat {
            session_id: CHAT.into()
        }
    );

    let s = told(CrewPage::Group { id: GROUP.into() });
    assert!(s.notify.sent.is_empty(), "the user looks at the group");
}

#[test]
fn the_end_of_a_group_turn_does_not_ping() {
    let mut s = scene(asking);
    let ended = |chat: &str| ChatEvent::TurnFinished {
        session_id: chat.into(),
        deferred: false,
    };
    let asks = ChatEvent::HasQuestion {
        session_id: CHAT.into(),
        question_id: "q".into(),
    };
    assert!(s.crew_keeps_quiet(&ended(CHAT)));
    assert!(!s.crew_keeps_quiet(&ended("crew-raka")));
    assert!(s.crew_keeps_quiet(&asks), "it is on screen");
    s.open_crew_page(CrewPage::Schedule);
    assert!(!s.crew_keeps_quiet(&asks));
}
