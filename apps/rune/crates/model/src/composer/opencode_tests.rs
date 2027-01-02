use super::*;

fn list(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| json!({ "name": n, "description": format!("about {n}") })).collect()
}

fn skill(name: &str, path: &str) -> (String, String, String) {
    (name.into(), String::new(), path.into())
}

#[test]
fn skills_match_by_folder_and_commands_stay() {
    let installed = [
        skill("other-name", "/w/.agents/skills/folder-id/SKILL.md"),
        skill("review", "/w/.agents/skills/review/SKILL.md"),
        skill("plug", "/u/.claude/plugins/p/skills/report/SKILL.md"),
    ];
    let menus = menus(&list(&["review", "compact", "folder-id", "report", "odd:id"]), &installed);
    let names: Vec<&str> = menus.commands.iter().map(name).collect();
    assert_eq!(names, ["review", "compact", "odd:id"]);
    let skills: Vec<(&str, &str)> = menus.skills.iter().map(|s| (s.name.as_str(), s.path.as_str())).collect();
    assert_eq!(
        skills,
        [
            ("other-name", "/w/.agents/skills/folder-id/SKILL.md"),
            ("plug", "/u/.claude/plugins/p/skills/report/SKILL.md"),
            ("report", "opencode-skill:report"),
        ]
    );
    assert_eq!(skill_id(r"C:\u\.claude\skills\win\SKILL.md").as_deref(), Some("win"));
}

#[test]
fn only_commands_need_their_own_turn() {
    let l = list(&["review", "compact", "report"]);
    assert!(runs_command(&l, " /review main"));
    assert!(runs_command(&[], "/compact"));
    assert!(runs_command(&l, "# Agent Skills\n\na: /a\n\n---\n\n/review (a)"));
    assert!(!runs_command(&l, "/report now"));
    assert!(!runs_command(&l, "hello /review"));
}

#[test]
fn a_command_moves_to_the_start() {
    let cmd = Part::Pill(Pill::Command { name: "review".into() });
    let text = |t: &str| Part::Text(t.into());
    let mut doc = Doc { parts: vec![text("please "), cmd.clone(), text(" now")] };
    assert!(command_first(&mut doc));
    assert_eq!(doc.parts, [cmd.clone(), text(" please now")]);
    assert!(!command_first(&mut doc));
    let mut doc = Doc { parts: vec![text("main "), cmd.clone(), text(" ")] };
    assert!(command_first(&mut doc));
    assert_eq!(doc.parts, [cmd, text(" main")]);
}

#[test]
fn the_cache_keeps_lists_per_agent_and_folder() {
    let mut cache = Cache::default();
    assert!(cache.keep("oc", "/a", &list(&["init", "compact"])));
    assert!(!cache.keep("oc", "/a", &list(&["init", "compact"])));
    assert!(cache.keep("oc", "/b", &list(&["review", "compact"])));
    assert!(!cache.keep("oc", "/c", &list(&["init"])));
    let cache = Cache::parse(Some(&cache.stored()));
    assert_eq!(cache.get("oc", "/a"), Some(list(&["init", "compact"])));
    assert_eq!(cache.get("oc", "/z"), Some(list(&["review", "compact"])));
    assert_eq!(cache.get("other", "/a"), None);
    assert_eq!(Cache::parse(Some("junk")), Cache::default());
}
