//! The cards that wait on the user, drawn alone: what they show, where the answers stand, and
//! that they hold in a 300 point pane.

use model::acp;
use rune::{Cx, El, ElementInfo, Env, Runtime, col};
use serde_json::{Value, json};
use theme::Tokens;

use super::approvals::{Asker, permission_prompt, question_card};
use super::elicitation::{Form, Hooks, prompt};
use super::{Lenses, Reader, comu_consent, consent, suggestion};

type Draw = Box<dyn Fn(&S, &'static Tokens) -> El>;

struct S {
    acp: acp::State,
    reader: Reader,
    form: Form,
    width: f32,
    draw: Draw,
}

fn lenses() -> Lenses<S> {
    Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |_, _| {},
        stop_subagent: |_, _, _| {},
        open_file: |_, _, _, _| {},
        agent_glyph: |_, t, _, _, _, size| crate::agent_icon::bot(t, size),
        session_glyph: |_, t, _, size| crate::agent_icon::bot(t, size),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    }
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    col().w_full().items_start().child(col().key("pane").w(s.width).child((s.draw)(s, t)))
}

fn show(width: f32, form: Form, draw: impl Fn(&S, &'static Tokens) -> El + 'static) -> Runtime<S> {
    let s = S { acp: acp::State::default(), reader: Reader::default(), form, width, draw: Box::new(draw) };
    let mut rt = Runtime::new(s, view, (width.max(400.0), 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn permission(width: f32, call: Value, options: Value) -> Runtime<S> {
    permission_on(false, width, call, options)
}

fn permission_on(phone: bool, width: f32, call: Value, options: Value) -> Runtime<S> {
    permission_of(None, phone, width, call, options)
}

/// The request of `asker`, a teammate, or of a chat that is nobody's.
fn permission_of(asker: Option<&'static str>, phone: bool, width: f32, call: Value, options: Value) -> Runtime<S> {
    let p = json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": options, "toolCall": call });
    let p = serde_json::from_value(p).expect("a permission request");
    show(width, Form::default(), move |_, t| permission_prompt(t, &p, None, phone, lenses(), asker.map(|name| Asker { name, face: None })))
}

fn question(width: f32, multi: bool) -> Runtime<S> {
    question_on(false, width, multi)
}

fn question_on(phone: bool, width: f32, multi: bool) -> Runtime<S> {
    let q = json!({
        "questionId": "q", "agentId": "a", "sessionId": "s", "question": "Which branch?", "allowFreeText": true, "multiSelect": multi,
        "options": [{ "value": "dev", "label": "dev (Recommended)", "description": "The current checkout" }, { "value": "main", "label": "main" }],
    });
    let q = serde_json::from_value(q).expect("a question");
    show(width, Form::default(), move |s, t| {
        let picks = &s.reader.picks;
        question_card(t, &q, picks.of("q"), picks.other_of("q"), picks.is_minimized("q"), phone, lenses(), None)
    })
}

fn request(width: f32, form: Form, request: Value) -> Runtime<S> {
    request_on(false, width, form, request)
}

fn request_on(phone: bool, width: f32, form: Form, request: Value) -> Runtime<S> {
    let p = serde_json::from_value(request).expect("a request");
    let hooks = Hooks { toast: |_: &mut S, _: &str| {}, request_link: |_: &mut S, _: &str| {}, form: |s: &mut S, _: &str| &mut s.form };
    show(width, form, move |s, t| prompt(t, &p, &s.form, phone, lenses(), hooks, &mut Vec::new(), None))
}

fn batch() -> Value {
    let ask = |name: &str, title: &str, words: &str| {
        json!({ "name": name, "kind": "enum", "title": title, "description": words, "options": [{ "value": "a", "label": "First" }, { "value": "b", "label": "Second" }] })
    };
    json!({
        "requestId": "r", "agentId": "a", "sessionId": "s", "mode": "form", "message": "", "allowOther": true,
        "fields": [ask("one", "Scope", "Which clients?"), ask("two", "Fold", "When does it fold?"), ask("three", "Notes", "Mention it?")],
    })
}

fn all(rt: &Runtime<S>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn at(rt: &Runtime<S>, key: &str) -> ElementInfo {
    all(rt).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn has(rt: &Runtime<S>, key: &str) -> bool {
    all(rt).iter().any(|e| e.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<S>, words: &str) -> bool {
    all(rt).iter().any(|e| e.text.as_deref() == Some(words))
}

fn right(e: &ElementInfo) -> f32 {
    e.rect[0] + e.rect[2]
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.032);
    rt.settle_all();
    rt.frame(0.048);
}

/// Everything the card draws stays inside its pane, and no words lie over other words.
fn holds(rt: &Runtime<S>) {
    let pane = at(rt, "pane");
    for e in all(rt).iter().filter(|e| e.text.is_some() || e.role == "button") {
        assert!(e.rect[0] >= -0.5 && right(e) <= right(&pane) + 0.5, "{:?} {:?} leaves the {} point pane: {:?}", e.key, e.text, pane.rect[2], e.rect);
    }
    // A command taller than its block is clipped by it, so its own box says nothing here.
    let words: Vec<ElementInfo> = all(rt).into_iter().filter(|e| e.text.as_deref().is_some_and(|w| !w.is_empty()) && e.rect[3] <= 200.0).collect();
    for (n, a) in words.iter().enumerate() {
        for b in &words[n + 1..] {
            let over = |i: usize| (a.rect[i] + a.rect[i + 2]).min(b.rect[i] + b.rect[i + 2]) - a.rect[i].max(b.rect[i]);
            assert!(over(0) <= 0.5 || over(1) <= 0.5, "{:?} lies over {:?}: {:?} {:?}", a.text, b.text, a.rect, b.rect);
        }
    }
}

/// [`holds`], with every word at the phone's text size at least. A `Button` sets its own 14/500.
fn holds_on_a_phone(rt: &Runtime<S>) {
    holds(rt);
    let buttons: Vec<String> = all(rt).into_iter().filter(|e| e.role == "button").map(|e| e.path).collect();
    for e in all(rt).iter().filter(|e| e.text.as_deref().is_some_and(|w| !w.is_empty())) {
        let (size, weight) = e.text_style.as_ref().map(|s| (s.size, s.weight)).expect("a text style");
        let on_a_button = (size, weight) == (14.0, 500.0) && buttons.iter().any(|b| e.path.starts_with(b));
        assert!(size >= 15.0 || on_a_button, "{:?} is {size} points on a phone", e.text);
    }
}

fn three_options() -> Value {
    json!([
        { "optionId": "no", "name": "Reject", "kind": "reject_once" },
        { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
        { "optionId": "once", "name": "Allow once", "kind": "allow_once" },
    ])
}

#[test]
fn a_long_permission_command_stays_inside_a_narrow_card() {
    let command = format!("git -C /workspaces/{} status --short --branch", "a-very-long-path-segment/".repeat(36));
    let rt = permission(300.0, json!({ "title": command, "kind": "execute", "rawInput": { "command": command } }), three_options());
    holds(&rt);
    let drawn: Vec<ElementInfo> = all(&rt).into_iter().filter(|e| e.text.as_deref() == Some(command.as_str())).collect();
    assert!(drawn.iter().any(|e| e.rect[3] > 100.0), "the whole command wraps in the card");
    let card = at(&rt, "permission-p");
    for key in ["permission-option-once", "permission-option-always", "permission-option-no"] {
        let b = at(&rt, key);
        assert!(b.rect[1] + b.rect[3] <= card.rect[1] + card.rect[3] && card.rect[3] < 480.0, "{key} stays within reach: {:?} in {:?}", b.rect, card.rect);
    }
}

/// A card with the teammate's face, in Crew, keeps the answers in the order their AI gave.
#[test]
fn the_answers_of_a_teammates_ai_stand_in_its_order_in_crew() {
    let p = json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": three_options(), "toolCall": { "title": "Read the order sheet" } });
    let p = serde_json::from_value(p).expect("a permission request");
    let rt = show(680.0, Form::default(), move |_, t| {
        permission_prompt(t, &p, None, false, lenses(), Some(Asker { name: "Mia", face: Some(col().size(36.0, 36.0)) }))
    });
    let left = ["no", "always", "once"].map(|id| at(&rt, &format!("permission-option-{id}")).rect[0]);
    assert!(left[0] < left[1] && left[1] < left[2], "{left:?}");
    assert!(says(&rt, "Mia asks") && !says(&rt, "Approval needed"));
    holds(&rt);
}

/// A plan to review is the teammate's too, with every answer their AI gave.
#[test]
fn a_teammates_plan_stands_under_their_name_and_face() {
    let options = json!([{ "optionId": "exit-plan-default", "name": "Yes, go on", "kind": "allow_once" }, { "optionId": "reject", "name": "No, keep planning", "kind": "reject_once" }]);
    for (phone, width) in [(false, 680.0), (true, 366.0)] {
        for in_crew in [true, false] {
            let call = json!({ "title": "Approve Plan", "kind": "switch_mode", "rawInput": { "plan": "Ask the roaster for twelve bags." } });
            let p = json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": options, "toolCall": call });
            let p = serde_json::from_value(p).expect("a permission request");
            let face = move || in_crew.then(|| col().key("face").size(36.0, 36.0));
            let rt = show(width, Form::default(), move |_, t| permission_prompt(t, &p, None, phone, lenses(), Some(Asker { name: "Mia", face: face() })));
            assert!(says(&rt, "Mia has a plan") && !says(&rt, "Ready to code?"), "{width}");
            assert_eq!(rt.presented("face").is_some(), in_crew);
            at(&rt, "permission-option-exit-plan-default");
            at(&rt, "permission-option-reject");
            holds(&rt);
        }
    }
}

/// The arguments of a tool are JSON, which only Code shows. A command and what the AI says of its
/// request are in both.
#[test]
fn a_teammates_request_in_crew_shows_words_and_no_arguments() {
    let options = json!([{ "optionId": "once", "name": "Allow once", "kind": "allow_once" }, { "optionId": "no", "name": "Reject", "kind": "reject_once" }]);
    let said = json!([{ "type": "content", "content": { "type": "text", "text": "Orders A1 to F40" } }]);
    let calls = [
        (json!({ "title": "Read the order sheet", "rawInput": { "range": "Orders!A1:F40" } }), None),
        (json!({ "title": "Read the order sheet", "rawInput": { "range": "Orders!A1:F40" }, "content": said }), Some("permission-detail")),
        (json!({ "title": "Count the orders", "rawInput": { "command": "wc -l orders.csv" } }), Some("permission-command")),
    ];
    for (phone, width) in [(false, 680.0), (true, 366.0)] {
        for (call, shown) in &calls {
            for in_crew in [true, false] {
                let p = json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": options, "toolCall": call });
                let p = serde_json::from_value(p).expect("a permission request");
                let face = move || in_crew.then(|| col().key("face").size(36.0, 36.0));
                let rt = show(width, Form::default(), move |_, t| permission_prompt(t, &p, None, phone, lenses(), Some(Asker { name: "Mia", face: face() })));
                assert_eq!(has(&rt, "permission-arguments"), !in_crew && shown.is_none(), "{call}");
                assert!(shown.is_none_or(|key| has(&rt, key)), "{call}");
            }
        }
    }
}

/// A chat that is nobody's asks in the words of an AI, and a teammate in a sentence with their name.
#[test]
fn a_teammates_request_is_a_sentence_and_no_full_stop_stands_alone() {
    let options = || json!([{ "optionId": "no", "name": "Reject", "kind": "reject_once" }, { "optionId": "once", "name": "Allow once", "kind": "allow_once" }]);
    let resumes = |rt: &Runtime<S>| all(rt).iter().any(|e| e.text.as_deref().is_some_and(|w| w.contains("resume the agent")));
    for (phone, width) in [(false, 680.0), (true, 366.0)] {
        let call = json!({ "title": "Read the order sheet of December" });
        let rt = permission_on(phone, width, call.clone(), options());
        assert!(says(&rt, "The agent is waiting for permission to run") && says(&rt, "Read the order sheet of December"));
        assert!(!says(&rt, ".") && resumes(&rt));

        let rt = permission_of(Some("Mia"), phone, width, call, options());
        assert!(says(&rt, "Mia wants to read the order sheet of December."));
        assert!(!says(&rt, "Read the order sheet of December") && !says(&rt, ".") && !resumes(&rt));
        holds(&rt);
        // What is no sentence stands as it came, after the name.
        let rt = permission_of(Some("Mia"), phone, width, json!({ "title": "git status" }), options());
        assert!(says(&rt, "Mia wants to run") && says(&rt, "git status") && !resumes(&rt));
    }
}

#[test]
fn a_long_title_without_a_command_is_readable_in_full() {
    let title = "Edit the settings of every workspace on this computer and restart the ones that are open".to_owned();
    let rt = permission(300.0, json!({ "title": title }), three_options());
    holds(&rt);
    assert!(all(&rt).iter().any(|e| e.text.as_deref() == Some(title.as_str()) && e.rect[3] > 40.0), "the block shows what the chip cuts");
    assert!(!says(&rt, "$"), "a title is not a command");
}

#[test]
fn the_command_block_shows_what_the_title_does_not_say() {
    let call = |title: &str, command: Value| json!({ "title": title, "rawInput": { "command": command } });
    let rt = permission(768.0, call("Run composer tests", json!("bun run test composer")), three_options());
    assert!(says(&rt, "Run composer tests") && says(&rt, "bun run test composer") && says(&rt, "$"));
    let rt = permission(768.0, call("List files", json!(["bash", "-lc", "ls"])), three_options());
    assert!(says(&rt, "bash -lc ls"), "an agent may send the command as words");
    let rt = permission(768.0, call("`cargo test`", json!("cargo test")), three_options());
    assert!(!has(&rt, "permission-command"), "the title is the command already");
    let rt = permission(768.0, json!({ "title": "Write src/tray/mod.rs" }), three_options());
    assert!(!has(&rt, "permission-command"));
}

#[test]
fn yes_starts_the_action_row_and_no_ends_it() {
    let rt = permission(768.0, json!({ "title": "Run" }), three_options());
    let [once, always, no] = ["once", "always", "no"].map(|id| at(&rt, &format!("permission-option-{id}")));
    assert_eq!(always.rect[0], 16.0, "the agent's order holds within the allows");
    assert!(once.rect[0] > right(&always) && once.rect[0] < 400.0);
    assert_eq!(right(&no), 768.0 - 16.0, "the refusal stands at the card's right edge");
    assert_eq!((once.rect[1], once.rect[3]), (no.rect[1], 36.0), "one row of small buttons");
    let rt = permission(768.0, json!({ "title": "Run" }), json!([]));
    assert_eq!(right(&at(&rt, "permission-cancel")), 768.0 - 16.0);
    assert!(says(&rt, "The agent provided no choices. Cancel the request to keep this action blocked."));
}

#[test]
fn a_question_says_its_pick_with_the_number_and_the_radio_role() {
    let mut rt = question(768.0, false);
    assert_eq!(at(&rt, "question-option-0").role, "radio");
    assert!(all(&rt).iter().any(|e| e.role == "radiogroup"));
    let c = &theme::tokens("termul", true).colors;
    let fills = |rt: &Runtime<S>| all(rt).iter().filter(|e| e.fill == c.primary_fill && e.rect[2] == 18.0).count();
    assert_eq!(fills(&rt), 0);
    tap(&mut rt, "question-option-0");
    assert_eq!(fills(&rt), 1, "the picked number fills");
    assert_eq!(at(&rt, "question-option-0").fill, c.foreground.alpha(crate::overlay::menu::MENU_PICKED));
    let checks = |rt: &Runtime<S>| all(rt).iter().filter(|e| e.rect[2] == 16.0 && e.rect[3] == 16.0 && e.radius == 4.0).count();
    assert_eq!(checks(&rt), 0, "a pick-one row draws no mark beside its number");
    let rt = question(768.0, true);
    assert_eq!(at(&rt, "question-option-0").role, "checkbox");
    assert_eq!(checks(&rt), 2, "each row of a question that takes several has its box");
}

#[test]
fn question_cards_hold_in_a_300_point_pane() {
    let rt = question(300.0, false);
    holds(&rt);
    assert_eq!(at(&rt, "question-submit-q").rect[3], 36.0, "Submit is one word on one line");
    let mut rt = question(300.0, true);
    holds(&rt);
    tap(&mut rt, "question-option-0");
    holds(&rt);
    tap(&mut rt, "question-minimize-q");
    assert!(has(&rt, "question-resume-q"));
    holds(&rt);
    let folded = request(300.0, Form { step: 1, minimized: true, ..Form::default() }, batch());
    holds(&folded);
    let asked = all(&folded).into_iter().find(|e| e.text.as_deref() == Some("When does it fold?")).expect("the question");
    assert!(asked.rect[2] >= 84.0, "the folded bar still says which question waits: {:?}", asked.rect);
    holds(&request(300.0, Form { step: 2, skipped: ["one".to_owned()].into(), ..Form::default() }, batch()));
}

#[test]
fn a_batch_shows_a_bar_per_question() {
    let form = Form { step: 1, picks: [("one".to_owned(), vec!["a".to_owned()])].into(), ..Form::default() };
    let rt = request(768.0, form, batch());
    let c = &theme::tokens("termul", true).colors;
    let bars: Vec<ElementInfo> = all(&rt).into_iter().filter(|e| e.rect[3] == 3.0 && e.fill.a > 0.0).collect();
    assert_eq!(bars.iter().map(|e| e.fill).collect::<Vec<_>>(), [c.primary, c.foreground, c.muted], "answered, current, open");
    assert!(says(&rt, "Fold") && says(&rt, "When does it fold?") && says(&rt, "2 / 3"));
    assert!(says(&rt, "↑↓ move · 1–3 pick · esc close"));
}

#[test]
fn a_form_puts_cancel_alone_and_decline_beside_submit() {
    let fields = json!([{ "name": "tags", "kind": "multi-enum", "options": [{ "value": "a", "label": "macOS", "description": "Both chips" }] }]);
    let rt = request(768.0, Form::default(), json!({ "requestId": "r", "agentId": "a", "sessionId": "s", "mode": "form", "message": "Pick", "fields": fields }));
    let [cancel, decline, submit] = ["cancel", "decline", "accept"].map(|a| at(&rt, &format!("elicitation-{a}-r")));
    let word = |w: &str| all(&rt).into_iter().find(|e| e.text.as_deref() == Some(w)).expect("the word").rect[0];
    assert_eq!(word("Cancel"), word("Pick"), "Cancel's word stands on the card's text edge");
    assert!(right(&cancel) < decline.rect[0] && right(&decline) < submit.rect[0]);
    assert_eq!(right(&submit), 768.0 - 16.0);
    assert!(says(&rt, "macOS") && says(&rt, "Both chips"), "an option's meaning has its own line");
}

#[test]
fn consent_and_suggestion_cards_hold_in_a_300_point_pane() {
    let nothing: fn(&mut S, String, String) = |_, _, _| {};
    let ticket = json!({
        "requestId": "c", "action": "local_network", "origin": "http://localhost:5173", "targetUrl": format!("http://localhost:5173/{}", "long/".repeat(30)),
        "appName": "Figma", "appId": "com.figma.Desktop", "toolName": "get_window_state", "options": ["deny", "allow_session", "allow_project"],
    });
    let (web, app) = (ticket.clone(), ticket);
    let rt = show(300.0, Form::default(), move |_, t| consent::card(t, &web, "Claude Code", false, comu_consent::Place::Chat, true, nothing));
    holds(&rt);
    assert_eq!(right(&at(&rt, "browser-consent-deny")), 300.0 - 16.0, "Deny keeps the right edge on its own line");
    holds(&show(300.0, Form::default(), move |_, t| comu_consent::card(t, &app, None, false, comu_consent::Place::Chat, true, nothing)));
    holds(&show(300.0, Form::default(), |_, t| {
        let answers = suggestion::Answers { create: |_: &mut S, _| {}, later: |_, _| {}, dismiss: |_, _| {} };
        suggestion::card(t, "s", "You have asked this on 4 days. Make it a background automation?", false, true, false, answers)
    }));
}

#[test]
fn every_card_keeps_the_phones_text_size_on_a_320_point_phone() {
    // The cards' width on a 320 point phone.
    const PHONE: f32 = 304.0;
    let nothing: fn(&mut S, String, String) = |_, _, _| {};
    let call = json!({ "title": "Run composer tests", "rawInput": { "command": "bun run test composer" } });
    holds_on_a_phone(&permission_on(true, PHONE, call, three_options()));
    holds_on_a_phone(&permission_on(true, PHONE, json!({ "title": "Write src/tray/mod.rs" }), three_options()));

    let mut rt = question_on(true, PHONE, true);
    holds_on_a_phone(&rt);
    tap(&mut rt, "question-option-0");
    holds_on_a_phone(&rt);
    tap(&mut rt, "question-minimize-q");
    holds_on_a_phone(&rt);

    holds_on_a_phone(&request_on(true, PHONE, Form { step: 2, skipped: ["one".to_owned()].into(), ..Form::default() }, batch()));
    holds_on_a_phone(&request_on(true, PHONE, Form { step: 1, minimized: true, ..Form::default() }, batch()));
    let fields = json!([
        { "name": "tags", "kind": "multi-enum", "description": "Where it runs", "options": [{ "value": "a", "label": "macOS", "description": "Both chips" }] },
        { "name": "name", "kind": "string", "required": true },
    ]);
    let form = Form { error: Some(("name".to_owned(), "Name is required".to_owned())), ..Form::default() };
    let rt = request_on(true, PHONE, form, json!({ "requestId": "r", "agentId": "a", "sessionId": "s", "mode": "form", "message": "Pick", "fields": fields }));
    assert!(says(&rt, "Name is required"));
    holds_on_a_phone(&rt);

    let ticket = json!({
        "requestId": "c", "action": "local_network", "origin": "http://localhost:5173", "targetUrl": "http://localhost:5173/",
        "appName": "Figma", "appId": "com.figma.Desktop", "toolName": "get_window_state", "options": ["deny", "allow_session", "allow_project"],
    });
    let (web, app) = (ticket.clone(), ticket);
    holds_on_a_phone(&show(PHONE, Form::default(), move |_, t| consent::card(t, &web, "Claude Code", true, comu_consent::Place::Chat, true, nothing)));
    holds_on_a_phone(&show(PHONE, Form::default(), move |_, t| comu_consent::card(t, &app, None, true, comu_consent::Place::Chat, true, nothing)));
}

#[test]
fn both_consent_cards_head_alike() {
    let nothing: fn(&mut S, String, String) = |_, _, _| {};
    let ticket = json!({
        "requestId": "c", "action": "navigate", "origin": "https://example.com", "targetUrl": "https://example.com/",
        "appName": "Figma", "appId": "com.figma.Desktop", "toolName": "get_window_state", "options": ["deny", "allow_session"],
    });
    let (web, app) = (ticket.clone(), ticket);
    let head = |rt: Runtime<S>| {
        let e = at(&rt, "consent-heading");
        let style = e.text_style.expect("a text style");
        (e.rect[0], style.size, style.weight)
    };
    let web = head(show(768.0, Form::default(), move |_, t| consent::card(t, &web, "Claude Code", false, comu_consent::Place::Chat, true, nothing)));
    let app = head(show(768.0, Form::default(), move |_, t| comu_consent::card(t, &app, None, false, comu_consent::Place::Chat, true, nothing)));
    assert_eq!(web, app);
}

#[test]
fn the_own_answers_field_has_an_edge_that_reads() {
    let c = &theme::tokens("termul", true).colors;
    let rt = question(768.0, false);
    assert!(all(&rt).iter().any(|e| e.border_color == Some(c.field_border) && e.rect[3] == 40.0));
}

#[test]
fn the_phones_own_answer_placeholder_fits_its_row() {
    let words = super::question::other_placeholder(true);
    let need = rune::text::advance(words, crate::type_::TEXT_TOUCH);
    for (rt, field) in [(question_on(true, 320.0, false), "question-other-q"), (request_on(true, 320.0, Form::default(), batch()), "elicitation-other-one")] {
        let input = at(&rt, field);
        assert!(input.rect[2] >= need, "{field}: {} in {}", need, input.rect[2]);
    }
}
