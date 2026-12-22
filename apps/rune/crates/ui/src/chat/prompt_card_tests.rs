//! The cards that wait on the user, drawn alone: what they show, where the answers stand, and
//! that they hold in a 300 point pane.

use model::acp;
use rune::{Cx, El, ElementInfo, Env, Runtime, col};
use serde_json::{Value, json};
use theme::Tokens;

use super::approvals::{permission_prompt, question_card};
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
    let p = json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": options, "toolCall": call });
    let p = serde_json::from_value(p).expect("a permission request");
    show(width, Form::default(), move |_, t| permission_prompt(t, &p, None, false, lenses()))
}

fn question(width: f32, multi: bool) -> Runtime<S> {
    let q = json!({
        "questionId": "q", "agentId": "a", "sessionId": "s", "question": "Which branch?", "allowFreeText": true, "multiSelect": multi,
        "options": [{ "value": "dev", "label": "dev (Recommended)", "description": "The current checkout" }, { "value": "main", "label": "main" }],
    });
    let q = serde_json::from_value(q).expect("a question");
    show(width, Form::default(), move |s, t| {
        let picks = &s.reader.picks;
        question_card(t, &q, picks.of("q"), picks.other_of("q"), picks.is_minimized("q"), false, lenses())
    })
}

fn request(width: f32, form: Form, request: Value) -> Runtime<S> {
    let p = serde_json::from_value(request).expect("a request");
    let hooks = Hooks { toast: |_: &mut S, _: &str| {}, request_link: |_: &mut S, _: &str| {}, form: |s: &mut S, _: &str| &mut s.form };
    show(width, form, move |s, t| prompt(t, &p, &s.form, false, lenses(), hooks, &mut Vec::new()))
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
    let rt = show(300.0, Form::default(), move |_, t| consent::card(t, &web, "Claude Code", false, true, nothing));
    holds(&rt);
    assert_eq!(right(&at(&rt, "browser-consent-deny")), 300.0 - 16.0, "Deny keeps the right edge on its own line");
    holds(&show(300.0, Form::default(), move |_, t| comu_consent::card(t, &app, None, false, comu_consent::Place::Chat, true, nothing)));
    holds(&show(300.0, Form::default(), |_, t| {
        let answers = suggestion::Answers { create: |_: &mut S, _| {}, later: |_, _| {}, dismiss: |_, _| {} };
        suggestion::card(t, "s", "You have asked this on 4 days. Make it a background automation?", false, true, false, answers)
    }));
}
