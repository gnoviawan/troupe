use super::*;

fn known(names: &[&str]) -> Skills {
    let commands: Vec<Value> = names
        .iter()
        .map(|n| json!({ "name": format!("${n}"), "description": "" }))
        .collect();
    Skills::advertise(&mut json!({ "availableCommands": commands }))
}

fn send(skills: &Skills, words: &str) -> String {
    let mut params = json!({ "prompt": [{ "type": "text", "text": words }] });
    skills.send(&mut params, Some(Path::new("/data/codex")));
    params["prompt"][0]["text"].as_str().unwrap().into()
}

fn framed(lines: &[&str], said: &str) -> String {
    let head = format!("{HEADER}{}", lines.join("\n"));
    if said.is_empty() {
        head
    } else {
        format!("{head}{SEPARATOR}{said}")
    }
}

const REVIEW: &str = "review: /home/u/.agents/skills/review/SKILL.md";
const SHIP: &str = "ship: C:\\w\\.agents\\skills\\ship\\SKILL.md";
const CLAUDE: &str = "lint: /home/u/.claude/skills/lint/SKILL.md";

#[test]
fn skills_are_listed_as_skill_commands() {
    let mut update = json!({ "availableCommands": [
        { "name": "plan", "description": "p", "input": null },
        { "name": "$review", "description": "r", "input": null },
        { "name": "$", "description": "odd" },
    ] });
    let skills = Skills::advertise(&mut update);
    assert_eq!(update["availableCommands"][0]["name"], "plan");
    assert_eq!(
        update["availableCommands"][1],
        json!({ "name": "skill:review", "description": "r", "input": null })
    );
    assert_eq!(update["availableCommands"][2]["name"], "$");
    assert_eq!(skills.find("review"), Some("review"));
}

#[test]
fn skill_commands_go_back_as_mentions() {
    let skills = known(&["imagegen", "docs:read"]);
    assert_eq!(send(&skills, "/skill:imagegen a cat"), "$imagegen a cat");
    assert_eq!(send(&skills, "now /Skill:ImageGen."), "now $imagegen.");
    assert_eq!(send(&skills, "(/skill:docs:read)"), "($docs:read)");
    for same in [
        "/skill:unknown x",
        "see a/skill:imagegen",
        "/review now",
        "costs $5",
    ] {
        assert_eq!(send(&skills, same), same);
    }
    assert_eq!(send(&Skills::default(), "/skill:early go"), "$early go");
}

#[test]
fn framed_skills_become_mentions_where_they_stand() {
    let skills = known(&["review", "ship"]);
    assert_eq!(
        send(
            &skills,
            &framed(&[REVIEW, SHIP], "use (review) then (ship)now")
        ),
        "use $review then $ship now"
    );
    assert_eq!(send(&skills, &framed(&[REVIEW, SHIP], "")), "$review $ship");
    assert_eq!(send(&skills, &framed(&[REVIEW], "go")), "$review go");
    assert_eq!(
        send(
            &skills,
            &format!("/review {}", framed(&[SHIP], "(ship) it"))
        ),
        "/review $ship it"
    );
    assert_eq!(
        send(
            &skills,
            &framed(&["review: /data/codex/skills/review/SKILL.md"], "(review)")
        ),
        "$review"
    );
}

#[test]
fn skills_codex_does_not_read_stay_framed() {
    let skills = known(&["review", "lint"]);
    assert_eq!(
        send(&skills, &framed(&[REVIEW, CLAUDE], "(review) (lint)")),
        framed(&[CLAUDE], "$review (lint)")
    );
    for same in [
        framed(&[CLAUDE], "(lint)"),
        framed(&[SHIP], "(ship)"),
        framed(&["not a skill line"], "x"),
    ] {
        assert_eq!(send(&skills, &same), same);
    }
    let early = framed(&[REVIEW], "(review)");
    assert_eq!(send(&Skills::default(), &early), early);
}
