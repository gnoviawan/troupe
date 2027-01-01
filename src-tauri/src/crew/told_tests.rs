#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a session is told of a member's role, notes and place, and what is left
//! out because it was told before. No agent runs here: see
//! `web/prompt_turn_told_tests.rs` for turns.

use super::*;

const OLD: &str = "- Ships on Friday <!-- crew-note:a1 added:1 -->";
const NEW: &str = "- The budget is 5 <!-- crew-note:b2 added:2 -->";

fn agent(name: &str) -> AgentSession {
    AgentSession::Process(AgentId(name.to_string()))
}

fn notes(lines: &[&str]) -> Option<Notes> {
    Some(Notes {
        text: lines.iter().map(|line| format!("{line}\n")).collect(),
        truncated: false,
        left_out: Vec::new(),
        learns: true,
    })
}

/// Long enough that a change of one line is shorter.
fn many(last: &[&str]) -> Vec<String> {
    let note = |n| format!("- Fact {n} of the shop <!-- crew-note:n{n} added:1 -->");
    let mut lines: Vec<String> = (0..20).map(note).collect();
    lines.extend(last.iter().map(|line| (*line).to_string()));
    lines
}

fn raka(role: &str, lines: &[String]) -> Briefing {
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    Briefing {
        member: MemberId::parse("raka").unwrap(),
        role: Some(role.to_string()),
        notes: notes(&lines),
        skills: None,
        place: None,
        folders: None,
        projects: None,
    }
}

/// What a session that was told `before` is told of `now`.
fn then(before: &Briefing, now: &Briefing) -> String {
    let (_, mark) = before.since(None, agent("one"));
    now.since(Some(&mark), agent("one")).0.unwrap_or_default()
}

#[test]
fn a_session_that_holds_everything_is_told_nothing() {
    let mut now = raka("Sells shoes.", &many(&[OLD]));
    now.place = Some("<troupe-place>Shop</troupe-place>".to_string());
    let (first, mark) = now.since(None, agent("one"));
    let first = first.unwrap();
    for part in ["Sells shoes.", OLD, "<troupe-place>Shop"] {
        assert!(first.contains(part), "{first}");
    }
    assert_eq!(now.since(Some(&mark), agent("one")).0, None);
}

#[test]
fn only_what_changed_is_told() {
    let before = raka("Sells shoes.", &many(&[]));
    let role = then(&before, &raka("Sells bags.", &many(&[])));
    assert!(role.contains("Sells bags."), "{role}");
    assert!(role.contains("until you are given a newer one"), "{role}");
    assert!(!role.contains("<troupe-memory>"), "{role}");

    let mut moved = before.clone();
    moved.place = Some("<troupe-place>Shop</troupe-place>".to_string());
    assert_eq!(then(&before, &moved), "<troupe-place>Shop</troupe-place>");
}

#[test]
fn the_skills_are_told_once_and_again_when_they_changed() {
    let with = |skills: Option<&str>| {
        let mut now = raka("", &many(&[]));
        now.skills = skills.map(str::to_string);
        now
    };
    let block = |words: &str| format!("<troupe-skills>\n{words}\n</troupe-skills>");
    let (one, two) = (block("one"), block("two"));
    let (none, one, two) = (
        with(None),
        with(Some(one.as_str())),
        with(Some(two.as_str())),
    );
    assert!(one.whole().contains("<troupe-skills>\none\n"));
    assert_eq!(then(&one, &one), "");
    let changed = then(&one, &two);
    assert!(changed.contains("before no longer counts"), "{changed}");
    assert!(changed.ends_with("two\n</troupe-skills>"), "{changed}");
    assert_eq!(then(&none, &none), "");
    assert!(!none.whole().contains("skills"), "nothing to say");
    let gone = then(&one, &none);
    assert!(gone.contains("You have no skills any more."), "{gone}");
}

#[test]
fn how_work_is_done_is_a_note_only_for_a_member_that_learns_no_skills() {
    let learns = raka("", &many(&[]));
    let mut does_not = learns.clone();
    does_not.notes.as_mut().unwrap().learns = false;
    let is_a_note = |told: &str| told.contains("how the user wants things done");
    assert!(!is_a_note(&learns.whole()));
    assert!(is_a_note(&does_not.whole()));
    assert!(is_a_note(&then(&learns, &does_not)), "the switch was moved");
}

#[test]
fn a_new_note_is_told_alone_and_as_an_addition() {
    let told = then(&raka("", &many(&[OLD])), &raka("", &many(&[OLD, NEW])));
    assert_eq!(
        told,
        format!(
            "<troupe-memory>\nYour notes in MEMORY.md changed since you were last told of them. \
             With this change you have them as they are now.\nAdded:\n{NEW}\n\
             To save a note, append one line there as: {SAVE_A_NOTE}. Never store secrets. \
             {CHANGE_A_NOTE}\n\
             </troupe-memory>"
        )
    );
}

#[test]
fn a_note_that_is_gone_is_named() {
    let told = then(&raka("", &many(&[OLD])), &raka("", &many(&[NEW])));
    assert!(
        told.contains("Removed, so these no longer count:\n- crew-note:a1\n"),
        "{told}"
    );
    assert!(told.contains(&format!("Added:\n{NEW}\n")), "{told}");
    assert!(!told.contains("Ships on Friday"), "{told}");
    assert!(!told.contains("Fact 3"), "{told}");
}

/// Not all the notes, however many there are.
#[test]
fn a_note_with_other_words_is_told_alone() {
    let edited = OLD.replace("Friday", "Monday");
    let before = raka("", &many(&[OLD, NEW]));
    let told = then(&before, &raka("", &many(&[&edited, NEW])));
    assert!(
        told.contains(&format!(
            "of them. With this change you have them as they are now.\nChanged:\n{edited}\nTo save"
        )),
        "{told}"
    );
    assert!(!told.contains("Fact 3") && !told.contains(NEW), "{told}");

    // With one that is gone and one that is new.
    let mut now = many(&[&edited, NEW]);
    now.remove(2);
    let told = then(&raka("", &many(&[OLD])), &raka("", &now));
    let lists = format!("Added:\n{NEW}\nChanged:\n{edited}\nRemoved, so");
    assert!(told.contains(&lists), "{told}");

    // It is kept from this chat by now, so its new words are not told.
    let mut kept = raka("", &many(&[]));
    kept.notes.as_mut().unwrap().left_out = vec![edited.clone()];
    let told = then(&raka("", &many(&[OLD])), &kept);
    assert!(
        told.contains("no longer count:\n- crew-note:a1\n"),
        "{told}"
    );
    assert!(!told.contains("Monday"), "{told}");
}

/// A change nobody could follow from two lists, or one that is no shorter.
#[test]
fn every_other_change_tells_all_notes() {
    let all = many(&[OLD]);
    let before = raka("", &all);
    let is_whole = |now: &Briefing| {
        let told = then(&before, now);
        told.contains("your notes as they are now") && told.contains("Fact 19")
    };
    let edited = OLD.replace("Friday", "Monday");
    let twice = raka("", &many(&[&edited, OLD]));
    assert!(is_whole(&twice), "one id for two lines");
    let mut in_between = all.clone();
    in_between.insert(3, NEW.to_string());
    assert!(is_whole(&raka("", &in_between)));
    let mut cut = before.clone();
    cut.notes.as_mut().unwrap().truncated = true;
    assert!(is_whole(&cut));

    let by_hand = raka("", &many(&["Written by hand"]));
    let told = then(&by_hand, &raka("", &many(&[])));
    assert!(told.contains("Fact 19"), "a line without an id: {told}");
    let more = (0..100).map(|n| format!("- Fact {n} <!-- crew-note:n{n} added:1 -->"));
    let more: Vec<String> = more.chain([OLD.to_string()]).collect();
    let told = then(&raka("", &more), &raka("", &[OLD.to_string()]));
    assert!(told.contains("your notes as they are now"), "{told}");
    assert!(told.contains(OLD), "longer as a change: {told}");
}

/// The group of a note keeps to itself since, or the other way round.
#[test]
fn a_note_that_is_left_out_by_now_is_not_named() {
    let before = raka("", &many(&[OLD]));
    let mut after = raka("", &many(&[]));
    after.notes.as_mut().unwrap().left_out = vec![OLD.to_string()];
    let told = then(&before, &after);
    assert!(told.contains(LEFT_OUT), "{told}");
    assert!(!told.contains("a1") && !told.contains("Friday"), "{told}");
    assert_eq!(then(&after, &after), "", "once is enough");
    assert!(after.whole().contains(LEFT_OUT));
    assert!(before.whole().contains("read ROLE.md and MEMORY.md again"));
    assert!(
        after.whole().contains("read ROLE.md again") && !after.whole().contains("MEMORY.md again"),
        "nothing sends it to the lines that are left out"
    );
    assert!(!after.whole().contains("Friday"));

    let mut more = after.clone();
    more.notes.as_mut().unwrap().left_out.push(NEW.to_string());
    assert_eq!(then(&after, &more), "", "nor that there is one more");
    assert_eq!(
        then(&after, &raka("", &many(&[]))),
        "",
        "nor that it is gone"
    );
    assert!(then(&after, &before).contains(&format!("Added:\n{OLD}\n")));
}

#[test]
fn a_role_that_was_emptied_no_longer_counts() {
    let told = then(&raka("Sells shoes.", &many(&[])), &raka(" \n", &many(&[])));
    assert!(told.contains("no longer counts"), "{told}");
    assert!(!told.contains("You are this Troupe crew member"), "{told}");
    assert_eq!(then(&raka("", &[]), &raka("\n", &[])), "");
}

/// A file that cannot be read says nothing about what is in it.
#[test]
fn what_could_not_be_read_is_told_when_it_can_be() {
    let whole = raka("Sells shoes.", &many(&[]));
    let mut unread = whole.clone();
    unread.role = None;
    unread.notes = None;
    let (text, mark) = unread.since(None, agent("one"));
    let text = text.unwrap();
    assert!(text.contains("could not be read"), "{text}");
    assert!(!text.contains("<troupe-role"), "{text}");
    let told = whole.since(Some(&mark), agent("one")).0.unwrap();
    assert!(told.contains("Sells shoes.") && told.contains("Fact 19"));

    let (text, mark) = unread.since(Some(&whole.since(None, agent("one")).1), agent("one"));
    assert_eq!(text, None);
    let told = whole.since(Some(&mark), agent("one")).0.unwrap();
    assert!(told.contains("Sells shoes.") && told.contains("Fact 19"));
}

#[test]
fn another_agent_or_account_is_told_everything() {
    let installed = |agent: &str, account: &str| AgentSession::Installed {
        agent: agent.to_string(),
        claude: ClaudeLaunchAuth::Account(account.to_string()),
        codex: CodexLaunchAuth::Unmanaged,
        antigravity: AntigravityLaunchAuth::Unmanaged,
    };
    let now = raka("Sells shoes.", &many(&[]));
    let (whole, mark) = now.since(None, installed("claude", "work"));
    let told = |session| now.since(Some(&mark), session).0;
    assert_eq!(told(installed("claude", "work")), None);
    for other in [
        installed("claude", "home"),
        installed("codex", "work"),
        agent("one"),
    ] {
        assert_eq!(told(other), whole);
    }
}

#[test]
fn the_twentieth_turn_tells_everything_again() {
    let now = raka("Sells shoes.", &many(&[]));
    let mut mark = None;
    let mut told_all = Vec::new();
    for turn in 1..=40 {
        let (text, next) = now.since(mark.as_ref(), agent("one"));
        if text.is_some_and(|text| text.contains("Sells shoes.") && text.contains("Fact 19")) {
            told_all.push(turn);
        }
        mark = Some(next);
    }
    assert_eq!(told_all, [1, 20, 39]);
}

/// Whether the mark of `chat` is there for the next turn, which this is.
fn holds(told: &Told, chat: &str) -> (bool, u64) {
    told.begin(chat, |mark| mark.is_some())
}

#[test]
fn a_mark_counts_only_after_its_own_turn_ended_well() {
    let told = Told::default();
    let mark = raka("Sells shoes.", &[]).since(None, agent("one")).1;
    let (_, cut_off) = holds(&told, "chat");
    let (is_told, second) = holds(&told, "chat");
    assert!(!is_told, "the first turn did not end");
    told.end("chat", cut_off, mark.clone());
    let (is_told, third) = holds(&told, "chat");
    assert!(!is_told, "that was the end of an older turn");
    told.end("chat", second, mark.clone());
    told.end("chat", third, mark.clone());
    assert!(!holds(&told, "other").0);
    let (is_told, fourth) = holds(&told, "chat");
    assert!(is_told);

    told.forget("chat");
    told.end("chat", fourth, mark);
    assert!(!holds(&told, "chat").0, "compacted while the turn ran");
}

#[test]
fn a_context_that_falls_by_half_was_compacted() {
    let told = Told::default();
    let mark = raka("Sells shoes.", &[]).since(None, agent("one")).1;
    let turn = |uses: &[u64]| {
        let (is_told, number) = holds(&told, "chat");
        for used in uses {
            told.uses("chat", *used);
        }
        told.end("chat", number, mark.clone());
        is_told
    };
    assert!(!turn(&[10_000, 80_000]));
    assert!(turn(&[85_000, 60_000, 90_000]));
    assert!(turn(&[95_000]));
    told.uses("chat", 30_000);
    assert!(!turn(&[32_000]), "compacted between two turns");
    assert!(turn(&[40_000, 15_000]));
    assert!(!turn(&[16_000]), "compacted in the turn before");
    assert!(turn(&[]));
}
