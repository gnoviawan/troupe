use std::collections::BTreeMap;

use super::*;

fn member(id: &str, name: &str) -> CrewMemberView {
    CrewMemberView { id: id.into(), name: name.into(), job: String::new(), paused: false, chat_id: None, rest: BTreeMap::new() }
}

fn crew() -> Vec<CrewMemberView> {
    vec![member("raka", "Raka"), member("mia", "Mia"), member("mia-chen", "Mia Chen")]
}

#[test]
fn the_longest_whole_name_wins() {
    let crew = crew();
    let members: Vec<&CrewMemberView> = crew.iter().collect();
    let ids = |text: &str| find(text, &members).into_iter().map(|(_, m)| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids("@Mia Chen and @Mia, ask @raka."), ["mia-chen", "mia", "raka"]);
    assert!(ids("mail@raka @Rakastra @nobody @").is_empty());
}

#[test]
fn a_bubble_shows_names_without_the_sign() {
    let crew = crew();
    let members: Vec<&CrewMemberView> = crew.iter().collect();
    let (text, chips) = shown("Hé @raka, post it with @Mia", &members);
    assert_eq!(text, "Hé Raka, post it with Mia");
    let names: Vec<&str> = chips.iter().map(|(range, _)| &text[range.clone()]).collect();
    assert_eq!(names, ["Raka", "Mia"]);
}

#[test]
fn a_message_sends_its_names_as_text_and_ids() {
    let crew = crew();
    let group: Vec<&CrewMemberView> = crew.iter().collect();
    let text = "Raka post it. Raka again, and @mia too ";
    let picked = [(0..4, "raka".to_owned()), (14..18, "raka".to_owned())];
    let (sent, ids) = message(text, &picked, &group);
    assert_eq!(sent, "@Raka post it. @Raka again, and @mia too");
    assert_eq!(ids, ["raka", "mia"]);
    // Someone outside the group is only text.
    assert_eq!(message("@Raka hi", &[], &[]), ("@Raka hi".to_owned(), Vec::new()));
}

#[test]
fn markdown_links_names_but_not_in_code_or_links() {
    let crew = crew();
    let members: Vec<&CrewMemberView> = crew.iter().collect();
    let link = |text: &str| linked(text, &members);
    assert_eq!(link("Cap at 80. @Raka use 80."), "Cap at 80. [Raka](troupe-member:raka) use 80.");
    assert_eq!(link("(@Mia) done"), "([Mia](troupe-member:mia)) done");
    for same in ["`@Raka`", "```\n@Raka\n```\n", "[ask @Raka](https://a.dev)", "[a](mailto:x/@Raka)", "    @Raka\n", "no names"] {
        assert_eq!(link(same), same);
    }
    let after = link("```\n@Raka\n```\n@Raka");
    assert!(after.ends_with("```\n[Raka](troupe-member:raka)"), "{after}");
}
