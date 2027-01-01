//! `$` in the composer: what opens the skills menu, what never does, and the names a draft
//! still holds as text at Send.

use rune::TextEdit;

use super::field::{TriggerKind, doc_of, edit_of, trigger};
use super::typed_skill::{has_words, resolve};
use super::{Doc, Part, Pill};

fn typed(text: &str) -> TextEdit {
    let mut edit = TextEdit::new("").rich();
    edit.insert(text);
    edit
}

fn query(text: &str) -> Option<String> {
    trigger(&typed(text), true).filter(|t| t.kind == TriggerKind::Skill).map(|t| t.query)
}

fn skill(name: &str, path: &str) -> (String, Pill) {
    (name.to_owned(), Pill::Skill { name: name.into(), path: path.into() })
}

fn installed() -> Vec<(String, Pill)> {
    ["review", "3d-scene", "plugin:deploy"].map(|n| skill(n, &format!("/s/{n}/SKILL.md"))).to_vec()
}

/// The draft after Send resolved it, each skill as `<name>`.
fn sent(text: &str) -> String {
    let mut edit = typed(text);
    resolve(&mut edit, &installed());
    let part = |p: &Part| match p {
        Part::Text(text) => text.clone(),
        Part::Pill(Pill::Skill { name, path }) => {
            assert_eq!(path, &format!("/s/{name}/SKILL.md"));
            format!("<{name}>")
        }
        Part::Pill(other) => panic!("{other:?}"),
    };
    doc_of(&edit).parts.iter().map(part).collect()
}

#[test]
fn a_dollar_opens_the_skills_at_a_word_start() {
    for (text, want) in [("$", ""), ("run $rev", "rev"), ("a\n$rev", "rev"), ("$plugin:dep", "plugin:dep"), ("$3d-sc", "3d-sc"), ("$2-step", "2-step"), ("$P", "P")] {
        assert_eq!(query(text).as_deref(), Some(want), "{text:?}");
    }
    let t = trigger(&typed("run $rev"), true).expect("a trigger");
    assert_eq!(t.range, 4..8);
}

#[test]
fn a_dollar_is_text_while_the_setting_is_off() {
    assert_eq!(trigger(&typed("$rev"), false), None);
    assert_eq!(trigger(&typed("/rev"), true).map(|t| t.kind), Some(TriggerKind::Slash), "the slash stays");
}

#[test]
fn money_and_shell_variables_open_nothing() {
    for text in ["$5", "$9.99", "$.50", "$1,000", "$20k", "$40mn", "$3bn", "$5-", "$5-10", "$20/month", "$PATH", "$AWS_REGION", "${HOME}", "$(pwd)", "$$", "a$b", "$rev "] {
        assert_eq!(query(text), None, "{text:?}");
    }
}

#[test]
fn a_dollar_right_after_a_pill_opens() {
    let mut edit = edit_of(&Doc { parts: vec![Part::Pill(Pill::Tool { id: "browser".into() })] });
    edit.insert("$re");
    assert_eq!(trigger(&edit, true).map(|t| t.query), Some("re".into()));
}

#[test]
fn a_whole_name_left_as_text_becomes_the_skill() {
    for (text, want) in [
        ("$review", "<review>"),
        ("please $Review, then $3d-scene.", "please <review>, then <3d-scene>."),
        ("$plugin:deploy\n$review!", "<plugin:deploy>\n<review>!"),
    ] {
        assert_eq!(sent(text), want);
    }
}

#[test]
fn what_names_no_skill_goes_as_typed() {
    for text in [
        "$reviewer",
        "$review/notes",
        "$review$review",
        "US$review",
        "costs $5 or $20k",
        "echo $PATH ${review} $(review)",
        "run `echo $review` first",
        "``a ` $review``",
        "```sh\n$review\n```",
        "~~~\n$review",
    ] {
        assert_eq!(sent(text), text);
    }
    assert_eq!(sent("```\n$review\n```\n$review"), "```\n$review\n```\n<review>", "after the fence it counts again");
    assert_eq!(sent("a ` b $review"), "a ` b <review>", "a lone backtick opens no code");
}

#[test]
fn resolving_is_one_undo_step() {
    let mut edit = typed("$review and $review");
    assert!(has_words(&edit));
    assert_eq!(resolve(&mut edit, &installed()), 2);
    assert!(!has_words(&edit) && edit.pills().count() == 2);
    edit.undo();
    assert_eq!((edit.text.as_str(), edit.pills().count()), ("$review and $review", 0));
}

#[test]
fn the_exact_spelling_wins_over_another_case() {
    let known = [skill("Review", "a"), skill("review", "b")];
    for (text, want) in [("$review", "b"), ("$Review", "a"), ("$rEVIEW", "a")] {
        let mut edit = typed(text);
        resolve(&mut edit, &known);
        assert!(matches!(&doc_of(&edit).parts[..], [Part::Pill(Pill::Skill { path, .. })] if path == want), "{text}");
    }
}

#[test]
fn a_message_takes_one_skill_command() {
    let known = [("tidy".to_owned(), Pill::Command { name: "skill:tidy".into() })];
    let mut edit = typed("$tidy then $tidy");
    assert_eq!(resolve(&mut edit, &known), 1);
    assert_eq!(doc_of(&edit).parts, [Part::Pill(Pill::Command { name: "skill:tidy".into() }), Part::Text(" then $tidy".into())]);
}

#[test]
fn a_dollar_in_code_opens_nothing_while_it_is_typed() {
    for text in ["```sh\n$rev", "```sh\nls\n$rev", "run `echo $rev", "``a ` $rev"] {
        assert_eq!(query(text), None, "{text:?}");
    }
    for text in ["`ls` $rev", "```\nls\n```\n$rev", "a ` b\n$rev"] {
        assert_eq!(query(text).as_deref(), Some("rev"), "{text:?}");
    }
}
