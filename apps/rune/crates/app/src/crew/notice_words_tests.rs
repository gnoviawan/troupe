//! What the app's own notices say of a teammate, shown and hidden.

use model::crew::{CrewPage, MemberChat};
use model::crew_requests::ApprovalRequest;
use model::notify::Target;
use model::notify::chat::Event as ChatEvent;
use serde_json::{Value, json};

use super::WAIT;
use crate::State;
use crate::crew::works_group_scenes::group_until_hand_offs_scene;
use crate::crew::works_scenes::{CHAT, job, talk, works};

/// The title and the words of each notice.
type Told = Vec<(String, String)>;

fn says(s: &mut State, event: Value) {
    s.acp_step(serde_json::from_value(event).expect("an event"));
    s.flush_chat();
}

/// The person asked Bima something and went to another page, and he works.
fn asked() -> State {
    let mut s = State::default();
    talk(&mut s, false);
    chat(&mut s, CHAT);
    works(&mut s, &[]);
    let content = json!([{ "type": "text", "text": "How is the stock?" }]);
    says(&mut s, json!({ "_onUserPrompt": [{ "sessionId": CHAT, "turnId": "u2", "content": content }, null] }));
    s.push.hide_content = false;
    s.open_crew_page(CrewPage::Schedule);
    s.notify_tick(0.0, true);
    s
}

fn chat(s: &mut State, id: &str) {
    let session = json!({
        "id": id, "agentId": "assistant", "status": "active", "title": "Stock", "activeTurn": false, "openTurnId": null, "projectId": "__unassigned__",
    });
    s.session.chat.acp.sessions.insert(id.into(), serde_json::from_value(session).expect("a session"));
}

/// He says it, or a thought of his does.
fn writes(s: &mut State, id: &str, role: &str, words: &str) {
    let message = json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": words }], "streaming": false, "timestamp": 1 });
    let messages = s.session.chat.acp.messages.entry(CHAT.into()).or_default();
    messages.push(serde_json::from_value(message).expect("a message"));
}

fn ends(s: &mut State, reason: &str) {
    says(s, json!({ "_onPromptComplete": [{ "agentId": "assistant", "sessionId": CHAT, "turnId": "u2", "stopReason": reason }, null] }));
}

/// The turn fails as the computer tells it: the error first, and then the end of the turn.
fn fails(s: &mut State, reason: &str, code: Option<&str>) {
    let error = json!({ "message": "Too many requests", "providerCode": code });
    says(s, json!({ "_onAgentError": { "agentId": "assistant", "sessionId": CHAT, "message": "Too many requests", "providerCode": code } }));
    let end = json!({ "agentId": "assistant", "sessionId": CHAT, "turnId": "u2", "stopReason": reason, "error": error });
    says(s, json!({ "_onPromptComplete": [end, null] }));
}

fn told(s: &State) -> Told {
    s.notify.sent.iter().map(|notice| (notice.title.clone(), notice.body.clone())).collect()
}

fn one(title: &str, body: &str) -> Told {
    vec![(title.to_owned(), body.to_owned())]
}

/// What `then` is told with, on a device that shows the contents and on one that hides them.
fn both(then: impl Fn(&mut State)) -> [Told; 2] {
    [false, true].map(|hides| {
        let mut s = asked();
        s.push.hide_content = hides;
        then(&mut s);
        s.notify_tick(1.0, true);
        told(&s)
    })
}

#[test]
fn an_answer_is_told_by_its_first_words() {
    let answers = both(|s| {
        writes(s, "a2", "agent", "I look at the list first.");
        writes(s, "t2", "thought", "Fourteen kilos.");
        writes(s, "a3", "agent", "## Stock\n\nThere are **80 bags** left.");
        ends(s, "end_turn");
    });
    assert_eq!(answers, [one("Bima", "Stock: There are 80 bags left."), one("Troupe", "Bima answered.")]);

    let secret = both(|s| {
        writes(s, "a2", "agent", "Here it is.\n\nPassword: hunter2");
        ends(s, "end_turn");
    });
    let careful = "There is something like a password in Bima's answer. Read it in Troupe.";
    assert_eq!(secret, [one("Bima", careful), one("Troupe", "Bima answered.")]);
}

#[test]
fn a_failed_turn_says_so_and_only_a_teammates_does() {
    let failed = [one("Bima", "Something went wrong while Bima was working."), one("Troupe", "Bima couldn't answer.")];
    assert_eq!(both(|s| ends(s, "error")), failed);
    for (reason, code) in [("error", None), ("timeout", None), ("crashed", None), ("error", Some("provider_request_rejected"))] {
        assert_eq!(both(|s| fails(s, reason, code)), failed, "{reason} {code:?}");
    }
    for code in ["provider_quota_exceeded", "provider_session_limit"] {
        let limit = both(|s| fails(s, "error", Some(code)));
        assert_eq!(limit, [one("Bima", "The AI's limit is reached."), one("Troupe", "Bima couldn't answer.")]);
    }
    for (times, often) in [(json!(5), "5 times"), (json!(null), "again and again")] {
        let circles = both(|s| {
            let error = json!({ "message": "It stopped", "providerCode": "went_in_circles", "times": times });
            let end = json!({ "agentId": "assistant", "sessionId": CHAT, "turnId": "u2", "stopReason": "error", "error": error });
            says(s, json!({ "_onPromptComplete": [end, null] }));
        });
        let shown = format!("Bima stopped. The same step gave the same answer {often}.");
        assert_eq!(circles, [one("Bima", &shown), one("Troupe", "Bima couldn't answer.")]);
    }
    assert_eq!(both(|s| ends(s, "cancelled")), [Told::new(), Told::new()], "the person stopped it");

    // The person looks at his chat, and leaves it later.
    let mut s = asked();
    s.open_crew_member("bima");
    s.crew.member_chat = MemberChat::Open { member_id: "bima".into(), chat_id: CHAT.into() };
    s.notify_tick(0.5, true);
    fails(&mut s, "error", None);
    s.notify_tick(1.0, true);
    s.open_crew_page(CrewPage::Schedule);
    s.notify_tick(2.0, true);
    assert!(told(&s).is_empty(), "it was seen");

    // Once, and the next answer is told by its words again.
    let mut s = asked();
    fails(&mut s, "error", None);
    s.notify_tick(1.0, true);
    s.notify_tick(2.0, true);
    assert_eq!(told(&s).len(), 1);
    let content = json!([{ "type": "text", "text": "And now?" }]);
    says(&mut s, json!({ "_onUserPrompt": [{ "sessionId": CHAT, "turnId": "u3", "content": content }, null] }));
    s.notify_tick(3.0, true);
    writes(&mut s, "a3", "agent", "There are 80 bags left.");
    says(&mut s, json!({ "_onPromptComplete": [{ "agentId": "assistant", "sessionId": CHAT, "turnId": "u3", "stopReason": "end_turn" }, null] }));
    s.notify_tick(4.0, true);
    let last = told(&s).pop();
    assert_eq!((told(&s).len(), last), (2, one("Bima", "There are 80 bags left.").pop()));

    // Any other chat is as it was.
    let mut s = asked();
    chat(&mut s, "code");
    s.notify_tick(0.5, true);
    for (seq, reason) in [(1, "error"), (2, "end_turn")] {
        s.session.chat.acp.turn_end_notices.insert("code".into(), json!({ "seq": seq, "stopReason": reason }));
        s.notify_tick(f64::from(seq), true);
    }
    assert_eq!(told(&s), one("Troupe", "Stock — finished"));
}

#[test]
fn an_answer_without_words_waits_for_its_files() {
    let file = json!({
        "id": "f", "rev": 1, "memberId": "bima", "from": { "by": "member", "at": 1, "chatId": CHAT, "turnId": "u2" },
        "name": "Stock.xlsx", "kind": "table", "fits": true, "edited": false, "size": 1000, "path": "/home/dina/Stock.xlsx",
        "elsewhere": false, "state": "here", "mark": "m1",
    });
    let looked = |files: Value| json!({ "files": files, "looked": [{ "chatId": CHAT, "turnId": "u2" }] });
    let ended = |hides: bool| {
        let mut s = asked();
        s.push.hide_content = hides;
        s.crew_made_watched(&json!({ "files": [], "looked": [] }), false);
        ends(&mut s, "end_turn");
        assert_eq!(s.notify_tick(1.0, true).1, Some(1.0 + WAIT), "the app looks again by itself");
        assert!(told(&s).is_empty(), "the computer looks for what he made");
        s
    };
    for (files, shown, hidden) in [
        (json!([file]), "Bima made Stock.xlsx", "Bima made a file."),
        (json!([]), "Is done, but wrote no answer.", "Bima is done."),
    ] {
        for (hides, words) in [(false, one("Bima", shown)), (true, one("Troupe", hidden))] {
            let mut s = ended(hides);
            s.crew_made_watched(&looked(files.clone()), true);
            s.notify_tick(1.2, true);
            s.notify_tick(9.0, true);
            assert_eq!(told(&s), words, "once");
        }
    }

    let mut s = ended(false);
    s.notify_tick(1.0 + WAIT, true);
    assert_eq!(told(&s), one("Bima", "Bima is done."), "the computer said nothing of files");

    let mut s = ended(false);
    s.open_crew_member("bima");
    s.crew.member_chat = MemberChat::Open { member_id: "bima".into(), chat_id: CHAT.into() };
    s.notify_tick(9.0, true);
    assert!(told(&s).is_empty(), "the person looked at his chat meanwhile");
}

#[test]
fn a_request_waits_for_the_list_and_says_what_a_yes_allows() {
    let request = |findings: Value| {
        json!({ "requests": [{
            "requestId": "perm", "agentId": "assistant", "sessionId": CHAT, "memberId": "bima", "createdAt": 1, "toolCallId": "call", "kind": "other",
            "title": "Send the reply to Pak Budi", "toolName": "mcp__gmail__send_reply", "mcpServer": "gmail", "options": [], "preview": "",
            "findings": findings, "state": "pending", "answer": null,
        }] })
    };
    let waits = |hides: bool, id: &str| {
        let mut s = asked();
        s.push.hide_content = hides;
        s.crew_ui.approvals.apply(&json!({ "requests": [] })).expect("a list");
        let permission = json!({ "requestId": id, "agentId": "assistant", "sessionId": CHAT, "options": [], "toolCall": { "title": "Send the reply to Pak Budi" } });
        s.session.chat.acp.pending_permissions.insert(id.into(), serde_json::from_value(permission).expect("a permission"));
        s.notify_tick(1.0, true);
        assert!(told(&s).is_empty(), "the list may say what to look at");
        s
    };
    let new = json!([{ "kind": "new", "about": "to", "says": "New here: ani@shop.example.com." }]);
    for (findings, shown) in [
        (json!([]), "Bima wants to send the reply to Pak Budi"),
        (new, "Bima wants to send something. Check who gets it."),
    ] {
        for (hides, words) in [(false, one("Bima", shown)), (true, one("Troupe", "Bima needs you."))] {
            let mut s = waits(hides, "perm");
            s.crew_ui.approvals.apply(&request(findings.clone())).expect("a list");
            s.notify_tick(1.2, true);
            s.notify_tick(9.0, true);
            assert_eq!(told(&s), words, "once");
        }
    }

    let mut s = waits(false, "perm");
    s.notify_tick(1.0 + WAIT, true);
    assert_eq!(told(&s), one("Bima", "Bima needs you."), "it is not on the list");

    let mut s = waits(false, "perm");
    s.session.chat.acp.pending_permissions.clear();
    s.notify_tick(9.0, true);
    assert!(told(&s).is_empty(), "somebody answered it meanwhile");
}

#[test]
fn a_question_is_told_by_its_first_words() {
    let question = both(|s| {
        let question = json!({ "questionId": "q", "agentId": "assistant", "sessionId": CHAT, "question": "Which **size**?", "options": [] });
        s.session.chat.acp.pending_questions.insert("q".into(), serde_json::from_value(question).expect("a question"));
    });
    assert_eq!(question, [one("Bima", "Which size?"), one("Troupe", "Bima needs you.")]);
}

#[test]
fn a_job_has_its_name_and_a_device_that_hides_it_has_not() {
    let done = json!({ "rev": 40, "state": "ended", "why": "done" });
    let asks = json!({ "rev": 40, "state": "halted", "why": "asks", "said": "Which size?" });
    let goal = "“Five suppliers for Gayo beans”";
    for (fields, shown, hidden) in [
        (done, format!("Finished {goal}"), "Bima finished a job."),
        (asks, format!("Has a question about {goal}: Which size?"), "Bima needs you."),
    ] {
        let notices = [false, true].map(|hides| {
            let mut s = asked();
            s.push.hide_content = hides;
            works(&mut s, &[job(&json!({ "state": "working" }))]);
            s.crew_works_watched(&json!({ "works": [job(&fields)] }), true);
            told(&s)
        });
        assert_eq!(notices, [one("Bima", &shown), one("Troupe", hidden)]);
    }
}

#[test]
fn a_device_that_hides_the_contents_names_no_group() {
    let mut s = State::default();
    group_until_hand_offs_scene(&mut s);
    s.open_crew_page(CrewPage::Schedule);
    let done = crate::crew::works_group_scenes::of_group(&json!({ "rev": 40, "state": "ended", "why": "done" }));
    s.crew_works_watched(&json!({ "works": [done] }), true);
    assert_eq!(told(&s), one("Troupe", "Bima finished a job."));
    assert!(matches!(s.notify.sent[0].target, Some(Target::Chat(_))), "a click still opens it");
}

#[test]
fn a_job_of_a_group_that_keeps_to_itself_is_told_without_its_name() {
    for (keeps, words) in [(false, "Finished “Five suppliers for Gayo beans”"), (true, "Bima finished a job.")] {
        let mut s = State::default();
        group_until_hand_offs_scene(&mut s);
        let group = s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("the group");
        group.rest.insert("keepsToItself".into(), json!(keeps));
        s.push.hide_content = false;
        s.open_crew_page(CrewPage::Schedule);
        let done = crate::crew::works_group_scenes::of_group(&json!({ "rev": 40, "state": "ended", "why": "done" }));
        s.crew_works_watched(&json!({ "works": [done] }), true);
        assert_eq!(told(&s), one("Bima in Shop team", words));
    }

    // Nobody knows any more how a group was that is gone.
    let mut s = State::default();
    group_until_hand_offs_scene(&mut s);
    s.crew.groups.clear();
    s.push.hide_content = false;
    s.open_crew_page(CrewPage::Schedule);
    let done = crate::crew::works_group_scenes::of_group(&json!({ "rev": 40, "state": "ended", "why": "done" }));
    s.crew_works_watched(&json!({ "works": [done] }), true);
    assert_eq!(told(&s), one("Bima", "Bima finished a job."));
}

/// Bima works in a chat for Shop team, which keeps to itself or not. None: the group is deleted.
fn in_shop_team(keeps: Option<bool>, hides: bool) -> State {
    let mut s = State::default();
    group_until_hand_offs_scene(&mut s);
    let mut view = json!({ "members": s.crew.members, "groups": s.crew.groups });
    let members = view["members"].as_array_mut().expect("the crew");
    let bima = members.iter_mut().find(|member| member["id"] == "bima").expect("Bima");
    bima["chats"] = json!([{ "chatId": "shop-bima", "place": { "kind": "group", "id": "shop-team" }, "ended": false }]);
    let groups = view["groups"].as_array_mut().expect("the groups");
    match keeps {
        Some(keeps) => groups.iter_mut().find(|group| group["id"] == "shop-team").expect("the group")["keepsToItself"] = json!(keeps),
        None => groups.clear(),
    }
    s.crew.apply_watch(view).expect("a crew view");
    s.push.hide_content = hides;
    s.open_crew_page(CrewPage::Schedule);
    s
}

#[test]
fn what_a_group_that_keeps_to_itself_asks_is_told_without_its_words() {
    let request = |look_first: bool| {
        let findings = if look_first { json!([{ "kind": "new", "about": "to", "says": "New here: ani@shop.example.com." }]) } else { json!([]) };
        let request = json!({
            "requestId": "perm", "agentId": "assistant", "sessionId": "shop-bima", "memberId": "bima", "createdAt": 1, "toolCallId": "call",
            "kind": "other", "title": "Send the reply to Pak Budi", "toolName": "mcp__gmail__send_reply", "mcpServer": "gmail", "options": [],
            "preview": "", "findings": findings, "state": "pending", "answer": null,
        });
        serde_json::from_value::<ApprovalRequest>(request).expect("a request")
    };
    let question = |s: &mut State| {
        let question = json!({ "questionId": "q", "agentId": "assistant", "sessionId": "shop-bima", "question": "Which **size**?", "options": [] });
        s.session.chat.acp.pending_questions.insert("q".into(), serde_json::from_value(question).expect("a question"));
        let asked = ChatEvent::HasQuestion { session_id: "shop-bima".into(), question_id: "q".into() };
        s.crew_notice(&asked).expect("a notice").body
    };
    for (keeps, sends, checks, asks) in [
        (Some(false), "Bima wants to send the reply to Pak Budi", "Bima wants to send something. Check who gets it.", "Which size?"),
        (Some(true), "Bima needs you.", "Bima needs you.", "Bima needs you."),
        (None, "Bima needs you.", "Bima needs you.", "Bima needs you."),
    ] {
        for hides in [false, true] {
            let mut s = in_shop_team(keeps, hides);
            let told = |s: &State, look_first: bool| s.crew_request_notice("Bima", &request(look_first)).expect("a notice").body;
            let said = [told(&s, false), told(&s, true), question(&mut s)];
            let words = if hides { ["Bima needs you."; 3] } else { [sends, checks, asks] };
            assert_eq!(said, words, "{keeps:?} {hides}");
        }
    }
}

#[test]
fn the_chat_of_a_private_group_that_asks_first_waits_for_the_list_and_tells_nothing() {
    let mut s = in_shop_team(Some(true), false);
    chat(&mut s, "shop-bima");
    s.notify_tick(0.0, true);
    let permission = json!({ "requestId": "perm", "agentId": "assistant", "sessionId": "shop-bima", "options": [], "toolCall": { "title": "Send the reply to Pak Budi" } });
    s.session.chat.acp.pending_permissions.insert("perm".into(), serde_json::from_value(permission).expect("a permission"));
    s.notify_tick(1.0, true);
    s.notify_tick(1.0 + WAIT, true);
    assert_eq!(told(&s), one("Bima in Shop team", "Bima needs you."));
}
