use std::collections::BTreeMap;

use super::*;

const DAY: f64 = 86_400_000.0;
const TODAY: f64 = 20.0 * DAY;
const DAYS: Days = Days { today: TODAY, yesterday: TODAY - DAY };

#[test]
fn a_local_chat_shows_its_branch_and_local() {
    let iso = Isolation::new(None, None, Some("dev"), true);
    assert_eq!(iso.detail().as_deref(), Some("dev · Local"));
    assert_eq!(project_subtitle(Some("alpha"), &iso, None), ("alpha · dev".to_owned(), "alpha · dev, switch project".to_owned()));
}

#[test]
fn a_git_project_with_no_branch_is_on_a_detached_head() {
    let iso = Isolation::new(None, None, None, true);
    assert!(iso.is_detached_head);
    assert_eq!(iso.detail().as_deref(), Some("Detached HEAD · Local"));
    assert_eq!(project_subtitle(Some("alpha"), &iso, None).0, "alpha · Detached HEAD");
}

#[test]
fn a_non_git_project_shows_no_detail_and_never_a_made_up_main() {
    let iso = Isolation::new(None, None, None, false);
    assert_eq!(iso.detail(), None);
    assert_eq!(project_subtitle(Some("notes"), &iso, None).0, "notes");
}

#[test]
fn a_worktree_chat_never_borrows_the_project_branch() {
    let iso = Isolation::new(Some("/w/alpha/.wt/fix-x"), None, Some("dev"), true);
    assert_eq!(iso.detail().as_deref(), Some("Worktree"));
    assert!(!iso.is_detached_head);
    let iso = Isolation::new(Some("/w/alpha/.wt/fix-x"), Some("chat/fix-x"), Some("dev"), true);
    assert_eq!(iso.detail().as_deref(), Some("chat/fix-x · Worktree"));
    assert_eq!(
        project_subtitle(Some("alpha"), &iso, Some("/w/alpha/.wt/fix-x")),
        ("alpha · fix-x".to_owned(), "alpha · fix-x, branch chat/fix-x, switch project".to_owned())
    );
    assert_eq!(project_subtitle(Some("alpha"), &iso, None).0, "alpha · chat/fix-x");
}

#[test]
fn no_project_reads_no_project() {
    let iso = Isolation::default();
    assert_eq!(project_subtitle(None, &iso, None), ("No project".to_owned(), "No project, switch project".to_owned()));
}

#[test]
fn attention_counts_the_active_projects_other_chats() {
    let needs: BTreeMap<String, String> =
        [("c1", "p-a"), ("c2", "p-a"), ("c3", "p-b")].into_iter().map(|(a, b)| (a.to_owned(), b.to_owned())).collect();
    assert_eq!(attention_count(&needs, Some("p-a"), None), 2);
    assert_eq!(attention_count(&needs, Some("p-a"), Some("c1")), 1, "the chat on screen is not counted");
    assert_eq!(attention_count(&needs, Some("p-a"), Some("c3")), 2);
    assert_eq!(attention_count(&needs, None, None), 0);
}

#[test]
fn the_pill_and_menu_names_follow_react() {
    assert_eq!(attention_pill_label(1), "1 other chat needs you");
    assert_eq!(attention_pill_label(3), "3 other chats need you");
    assert_eq!(attention_pill_text(9), "9");
    assert_eq!(attention_pill_text(12), "9+");
    assert_eq!(menu_label(2, false), "Open menu");
    assert_eq!(menu_label(0, true), "Open menu");
    assert_eq!(menu_label(1, true), "Open menu, 1 chat needs you");
    assert_eq!(menu_label(4, true), "Open menu, 4 chats need you");
}

#[test]
fn recents_group_active_then_by_creation_day() {
    let items = [
        ("old", TODAY - 5.0 * DAY),
        ("y", TODAY - 1000.0),
        ("t1", TODAY + 10.0),
        ("open", TODAY - 9.0 * DAY),
        ("t2", TODAY + 20.0),
    ];
    let groups = group_recents(&items, |id| *id == "open", DAYS);
    let names: Vec<(&str, Vec<&str>)> = groups.iter().map(|(g, ids)| (g.label(), ids.clone())).collect();
    assert_eq!(
        names,
        [("Active", vec!["open"]), ("Today", vec!["t2", "t1"]), ("Yesterday", vec!["y"]), ("Earlier", vec!["old"])]
    );
}

#[test]
fn empty_groups_are_left_out() {
    let groups = group_recents(&[("a", TODAY + 1.0)], |_| false, DAYS);
    assert_eq!(groups, [(Group::Today, vec!["a"])]);
}

#[test]
fn the_created_time_reads_clock_yesterday_or_date() {
    assert_eq!(created_label(TODAY + 1.0, DAYS, "4:30 PM", "Jan 2"), "4:30 PM");
    assert_eq!(created_label(TODAY - 1.0, DAYS, "11:59 PM", "Jan 1"), "Yesterday 11:59 PM");
    assert_eq!(created_label(TODAY - 3.0 * DAY, DAYS, "1:00 AM", "Dec 29"), "Dec 29");
    assert_eq!(created_label(0.0, DAYS, "x", "y"), "");
}

#[test]
fn the_chats_tab_names_how_many_chats_need_you() {
    assert_eq!(chats_tab_label(0), "Chats");
    assert_eq!(chats_tab_label(1), "Chats, 1 needs you");
    assert_eq!(chats_tab_label(12), "Chats, 12 need you");
}

#[test]
fn recents_say_no_chats_before_no_matches() {
    assert_eq!(recents_empty(0, 0), Some(NO_CHATS));
    assert_eq!(recents_empty(3, 0), Some(NO_MATCHES));
    assert_eq!(recents_empty(3, 1), None);
}
