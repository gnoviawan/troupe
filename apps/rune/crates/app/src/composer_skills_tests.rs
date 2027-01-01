//! Skills called with `$`: the setting, what each menu lists, and what a send makes of a name.

use client::ws::Command;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::field::doc_of;
use ui::composer::menu::{self, Skill};
use ui::composer::{Part, Pill};

use super::SETTING;
use crate::State;
use crate::composer::Host;
use crate::tests::{loaded, present, runtime_at, tap};

fn skill(name: &str) -> Skill {
    Skill { name: name.into(), description: String::new(), scope: "project".into(), path: format!("/s/{name}/SKILL.md") }
}

/// A chat with one command and two skills, its skills called with `$`.
fn chat() -> (State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    let host = Host::Chat("chat-1".into());
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, vec![skill("review"), skill("tidy")]);
    s.session.chat.acp.commands.insert("chat-1".into(), vec![json!({ "name": "compact" })]);
    s.set_setting(SETTING, json!(true));
    (s, host)
}

fn typed(s: &mut State, host: &Host, text: &str) {
    s.draft_mut(host).edit.insert(text);
    s.composer_changed(host);
}

fn rows(s: &State, host: &Host) -> Vec<String> {
    s.menu_view(host).map(|v| menu::flat(&v.sections).iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
}

fn prompts(s: &State) -> Vec<Value> {
    let sent = |c: &Command| match c {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload["content"].clone()),
        _ => None,
    };
    s.session.sync.sent.iter().filter_map(sent).collect()
}

const REVIEW: &str = "# Agent Skills\n\nreview: /s/review/SKILL.md\n\n---\n\n(review) the diff";

#[test]
fn off_by_default_skills_are_under_the_slash_and_a_dollar_is_text() {
    let (mut s, host) = chat();
    s.set_setting(SETTING, Value::Null);
    assert!(!s.skills_by_dollar());
    typed(&mut s, &host, "/");
    assert_eq!(rows(&s, &host), ["/review", "/tidy", "/compact"]);
    s.draft_mut(&host).edit.clear();
    typed(&mut s, &host, "$review the diff");
    assert!(s.menu_view(&host).is_none());
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": "$review the diff" }])]);
}

#[test]
fn each_menu_lists_its_own_kind() {
    let (mut s, host) = chat();
    typed(&mut s, &host, "/");
    assert_eq!(rows(&s, &host), ["/compact"]);
    s.draft_mut(&host).edit.clear();
    typed(&mut s, &host, "$");
    assert_eq!(rows(&s, &host), ["$review", "$tidy"]);
}

#[test]
fn a_picked_and_a_typed_skill_send_the_same_prompt() {
    let (mut s, host) = chat();
    typed(&mut s, &host, "$rev");
    let item = menu::flat(&s.menu_view(&host).expect("the menu").sections)[0].clone();
    s.composer_pick(&host, &item, &mut rune::Tx::default());
    typed(&mut s, &host, "the diff");
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": REVIEW }])]);

    let (mut s, host) = chat();
    typed(&mut s, &host, "$review the diff");
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": REVIEW }])]);
}

#[test]
fn a_space_after_a_whole_name_picks_it_and_after_half_of_one_does_not() {
    let (mut s, host) = chat();
    let space = KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };
    typed(&mut s, &host, "$rev");
    assert!(!s.composer_key(&host, &space, &mut rune::Tx::default()));
    typed(&mut s, &host, "iew");
    assert!(s.composer_key(&host, &space, &mut rune::Tx::default()));
    let doc = doc_of(&s.draft(&host).expect("the draft").edit);
    assert_eq!(doc.parts, [Part::Pill(Pill::Skill { name: "review".into(), path: "/s/review/SKILL.md".into() }), Part::Text(" ".into())]);
}

#[test]
fn a_send_waits_for_a_skills_list_that_is_on_its_way() {
    let (mut s, host) = chat();
    let root = s.skills_root(&host);
    s.session.composer.skills_loading.insert(root.clone());
    typed(&mut s, &host, "$");
    assert_eq!(s.menu_view(&host).map(|v| v.empty), Some(menu::SKILLS_LOADING));
    typed(&mut s, &host, "review the diff");
    s.composer_send(&host);
    assert!(prompts(&s).is_empty());
    assert_eq!(s.draft(&host).expect("the draft").edit.text, "$review the diff");
    s.session.composer.skills_loading.remove(&root);
    s.composer_send(&host);
    assert_eq!(prompts(&s).len(), 1);
}

#[test]
fn money_alone_never_waits_or_changes() {
    let (mut s, host) = chat();
    let root = s.skills_root(&host);
    s.session.composer.skills_loading.insert(root);
    typed(&mut s, &host, "It costs $5 and $20k in $PATH");
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": "It costs $5 and $20k in $PATH" }])]);
}

#[test]
fn an_empty_menu_names_the_other_key() {
    let (mut s, host) = chat();
    let says = |s: &mut State, host: &Host, text: &str| {
        s.draft_mut(host).edit.clear();
        typed(s, host, text);
        s.menu_view(host).map(|v| v.empty)
    };
    assert_eq!(says(&mut s, &host, "$zzz"), Some(menu::SKILLS_EMPTY));
    assert_eq!(says(&mut s, &host, "/zzz"), Some(menu::COMMANDS_EMPTY));
    let launcher = Host::Launcher("p-a".into());
    assert_eq!(says(&mut s, &launcher, "/"), Some(menu::COMMANDS_LATER));
}

#[test]
fn the_add_menus_row_opens_the_skills() {
    let (mut s, host) = chat();
    typed(&mut s, &host, "then");
    s.composer_add(&host, "$", &mut rune::Tx::default());
    assert_eq!(s.draft(&host).expect("the draft").edit.text, "then $");
    assert_eq!(rows(&s, &host), ["$review", "$tidy"]);
}

#[test]
fn the_experimental_page_turns_it_on_and_off() {
    let mut rt: Runtime<State> = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("experimental"));
        true
    });
    rt.frame(0.5);
    assert!(present(&rt, "skills-by-dollar-switch"));
    assert!(!rt.state.skills_by_dollar(), "off on a fresh install");
    tap(&mut rt, "skills-by-dollar-switch");
    assert!(rt.state.skills_by_dollar());
    tap(&mut rt, "skills-by-dollar-switch");
    assert!(!rt.state.skills_by_dollar());
}

#[test]
fn keys_typed_in_the_field_call_the_skill_and_leave_money_alone() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    let host = Host::Chat("chat-1".into());
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.update_if(|s, _| {
        let root = s.skills_root(&host);
        s.session.composer.skills.insert(root, vec![skill("review")]);
        s.set_setting(SETTING, json!(true));
        true
    });
    rt.frame(rt.state.now + 0.3);
    tap(&mut rt, &format!("{}-field", host.key()));
    for c in "pay $5 then $review x".chars() {
        rt.key(KeyEvent { key: Key::Text(c.into()), mods: Mods::default() });
        rt.frame(0.02);
    }
    let doc = doc_of(&rt.state.draft(&host).expect("the draft").edit);
    let review = Part::Pill(Pill::Skill { name: "review".into(), path: "/s/review/SKILL.md".into() });
    assert_eq!(doc.parts, [Part::Text("pay $5 then ".into()), review, Part::Text(" x".into())]);
}

#[test]
fn a_launcher_sends_a_typed_skill_too() {
    let (mut s, host) = crate::launch_claim_tests::warmed();
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, vec![skill("review")]);
    s.set_setting(SETTING, json!(true));
    typed(&mut s, &host, "$review the diff");
    s.composer_send(&host);
    s.flush_chat();
    let (_, prompt) = crate::launch_claim_tests::calls(&s, WsRequestType::SendPrompt).pop().expect("the launched chat's prompt");
    assert_eq!(prompt["content"], json!([{ "type": "text", "text": REVIEW }]));
}

#[test]
fn a_skill_only_the_agent_knows_is_its_command_however_it_is_called() {
    let setup = || {
        let (mut s, host) = chat();
        s.session.chat.acp.commands.insert("chat-1".into(), vec![json!({ "name": "skill:polish" })]);
        (s, host)
    };
    let polish = Part::Pill(Pill::Command { name: "skill:polish".into() });
    let space = KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };
    let (mut s, host) = setup();
    typed(&mut s, &host, "$polish");
    assert!(s.composer_key(&host, &space, &mut rune::Tx::default()));
    assert_eq!(doc_of(&s.draft(&host).expect("the draft").edit).parts[0], polish);
    typed(&mut s, &host, "$polish");
    assert!(!s.composer_key(&host, &space, &mut rune::Tx::default()), "a second command: the space is a space");

    let (mut s, host) = setup();
    typed(&mut s, &host, "$polish it");
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": "/skill:polish it" }])]);
}

#[test]
fn a_failed_list_is_asked_for_once_more_and_then_the_message_goes_as_typed() {
    let (mut s, host) = chat();
    let root = s.skills_root(&host);
    s.session.composer.skills.remove(&root);
    s.draft_mut(&host).edit.insert("$review the diff");
    let fail = |s: &mut State| s.skills_listed(root.clone(), Ok(json!("not a list")));
    s.composer_send(&host);
    assert!(prompts(&s).is_empty() && s.session.composer.skills_loading.contains(&root), "asked again");
    s.composer_send(&host);
    assert!(prompts(&s).is_empty(), "still waiting");
    fail(&mut s);
    s.composer_send(&host);
    assert_eq!(prompts(&s), [json!([{ "type": "text", "text": "$review the diff" }])]);
}
