use serde_json::json;

use super::{Clipboard, Copies, Effect, Entry, Event, Explorer, Inline, Kind, Listing, Nav, Op, Row, Selection, free_name, parent_of, step};

fn file(path: &str) -> Entry {
    Entry { name: path.rsplit('/').next().unwrap().into(), path: path.into(), dir: false, ignored: false }
}

fn dir(path: &str) -> Entry {
    Entry { dir: true, ..file(path) }
}

/// `/p` listed as `src/` and `README.md`.
fn tree() -> Explorer {
    let mut x = Explorer::default();
    assert_eq!(step(&mut x, Event::Root(Some("/p".into()))), [Effect::List("/p".into())]);
    step(&mut x, Event::Listed { dir: "/p".into(), result: Ok(vec![dir("/p/src"), file("/p/README.md")]) });
    x
}

/// `dir` lists again as `entries`; returns what that set off.
fn relisted(x: &mut Explorer, dir: &str, entries: Vec<Entry>) -> Vec<Effect> {
    step(x, Event::Listed { dir: dir.into(), result: Ok(entries) })
}

/// Answers the running queued operation and returns the next one sent, if any.
fn answer(x: &mut Explorer) -> Option<Op> {
    let op = x.running.clone().expect("an operation is running");
    step(x, Event::Done { op, result: Ok(()) }).into_iter().find_map(|e| match e {
        Effect::Run(op) => Some(op),
        _ => None,
    })
}

fn names(x: &Explorer) -> Vec<String> {
    x.rows()
        .iter()
        .map(|r| match r {
            Row::Entry { entry, depth, .. } => format!("{}{}", "  ".repeat(*depth as usize), entry.name),
            Row::Create { depth, .. } => format!("{}<new>", "  ".repeat(*depth as usize)),
        })
        .collect()
}

#[test]
fn a_listing_parses_the_hosts_directory_entries() {
    let value = json!([
        { "name": "src", "path": "/p/src", "type": "directory", "extension": null, "size": 0, "modifiedAt": 1 },
        { "name": "a.rs", "path": "/p/a.rs", "type": "file", "extension": "rs", "size": 3, "modifiedAt": 1, "ignored": true }
    ]);
    let entries = Entry::parse_listing(&value).expect("an array");
    assert_eq!(entries, [dir("/p/src"), Entry { ignored: true, ..file("/p/a.rs") }]);
}

#[test]
fn pressing_a_folder_lists_and_opens_it_and_a_file_opens_in_a_tab() {
    let mut x = tree();
    assert_eq!(step(&mut x, Event::Press("/p/src".into())), [Effect::List("/p/src".into())]);
    assert!(matches!(x.rows()[0], Row::Entry { loading: true, open: true, .. }));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/main.rs")]) });
    assert_eq!(names(&x), ["src", "  main.rs", "README.md"]);
    assert_eq!(step(&mut x, Event::Press("/p/src/main.rs".into())), [Effect::Open("/p/src/main.rs".into())]);
    assert_eq!(step(&mut x, Event::Press("/p/src".into())), []);
    assert_eq!(names(&x), ["src", "README.md"], "a second press closes the folder, keeping its listing");
    assert_eq!(step(&mut x, Event::Press("/p/src".into())), []);
}

#[test]
fn arrows_walk_the_rows_and_left_and_right_close_and_open() {
    let mut x = tree();
    step(&mut x, Event::Nav(Nav::Down));
    assert_eq!(x.selected.as_deref(), Some("/p/src"));
    assert_eq!(step(&mut x, Event::Nav(Nav::Right)), [Effect::List("/p/src".into()), Effect::Reveal("/p/src".into())]);
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/main.rs")]) });
    step(&mut x, Event::Nav(Nav::Right));
    assert_eq!(x.selected.as_deref(), Some("/p/src/main.rs"));
    step(&mut x, Event::Nav(Nav::Left));
    assert_eq!(x.selected.as_deref(), Some("/p/src"), "left on a file goes to its folder");
    step(&mut x, Event::Nav(Nav::Left));
    assert!(!x.open.contains("/p/src"));
    step(&mut x, Event::Nav(Nav::End));
    assert_eq!(x.selected.as_deref(), Some("/p/README.md"));
}

#[test]
fn new_file_from_the_header_goes_into_the_selected_files_folder_and_selects_it() {
    let mut x = tree();
    step(&mut x, Event::Press("/p/src".into()));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/main.rs")]) });
    step(&mut x, Event::Select("/p/src/main.rs".into()));
    step(&mut x, Event::StartCreate { parent: None, kind: Kind::File });
    assert_eq!(names(&x), ["src", "  <new>", "  main.rs", "README.md"]);
    let fx = step(&mut x, Event::Submit("  lib.rs ".into()));
    let op = Op::Create { path: "/p/src/lib.rs".into(), kind: Kind::File };
    assert_eq!(fx, [Effect::Run(op.clone())]);
    let fx = step(&mut x, Event::Done { op, result: Ok(()) });
    assert_eq!(fx, [Effect::List("/p/src".into()), Effect::Reveal("/p/src/lib.rs".into())]);
    assert_eq!((x.inline.clone(), x.selected.as_deref()), (None, Some("/p/src/lib.rs")));
}

#[test]
fn a_name_with_a_separator_is_refused_and_the_field_stays() {
    let mut x = tree();
    step(&mut x, Event::StartCreate { parent: Some("/p".into()), kind: Kind::Folder });
    let fx = step(&mut x, Event::Submit("a/b".into()));
    assert_eq!(fx, [Effect::Toast("Invalid name: file and folder names cannot contain path separators".into())]);
    assert_eq!(x.inline, Some(Inline::Create { parent: "/p".into(), kind: Kind::Folder }));
    assert_eq!(step(&mut x, Event::Submit("   ".into())), []);
    assert_eq!(x.inline, None, "an empty name cancels");
}

#[test]
fn a_rename_lands_follows_open_tabs_and_relists_the_folder() {
    let mut x = tree();
    step(&mut x, Event::StartRename("/p/README.md".into()));
    assert!(matches!(x.rows()[1], Row::Entry { renaming: true, .. }));
    let fx = step(&mut x, Event::Submit("NOTES.md".into()));
    let op = Op::Rename { from: "/p/README.md".into(), to: "/p/NOTES.md".into() };
    assert_eq!(fx, [Effect::Run(op.clone())]);
    let fx = step(&mut x, Event::Done { op, result: Ok(()) });
    assert_eq!(
        fx,
        [Effect::List("/p".into()), Effect::Renamed { from: "/p/README.md".into(), to: "/p/NOTES.md".into() }]
    );
    assert_eq!(x.selected.as_deref(), Some("/p/NOTES.md"));
}

#[test]
fn a_failed_rename_keeps_the_field_and_says_why() {
    let mut x = tree();
    step(&mut x, Event::StartRename("/p/README.md".into()));
    let op = Op::Rename { from: "/p/README.md".into(), to: "/p/src".into() };
    let fx = step(&mut x, Event::Done { op, result: Err("ALREADY_EXISTS: /p/src exists".into()) });
    assert_eq!(fx[0], Effect::Toast("ALREADY_EXISTS: /p/src exists".into()));
    assert!(x.inline.is_some());
}

#[test]
fn delete_asks_first_then_forgets_the_folder_and_closes_its_tabs() {
    let mut x = tree();
    step(&mut x, Event::Press("/p/src".into()));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/main.rs")]) });
    step(&mut x, Event::RequestDelete("/p/src".into()));
    let entry = x.deleting.first().cloned().expect("the confirm opens");
    let title = super::delete_title(&x.deleting);
    assert_eq!((title.as_str(), super::delete_message(&x.deleting).as_str()), ("Delete folder", "Delete \"src\"? This cannot be undone."));
    let fx = step(&mut x, Event::ConfirmDelete);
    assert_eq!(fx, [Effect::Run(Op::Delete { entry: entry.clone() })]);
    assert_eq!(step(&mut x, Event::ConfirmDelete), [], "a second confirm while busy sends nothing");
    let fx = step(&mut x, Event::Done { op: Op::Delete { entry }, result: Ok(()) });
    assert_eq!(fx, [Effect::List("/p".into()), Effect::Deleted { path: "/p/src".into() }]);
    assert_eq!((x.deleting.clone(), x.busy), (vec![], false));
    assert!(!x.listings.contains_key("/p/src") && !x.open.contains("/p/src"));
    assert_eq!(x.listings.get("/p").map(|l| matches!(l, Listing::Ready(_))), Some(true));
}

#[test]
fn a_new_root_resets_the_tree_and_a_late_listing_of_the_old_one_is_dropped() {
    let mut x = tree();
    step(&mut x, Event::Root(Some("/q".into())));
    step(&mut x, Event::Listed { dir: "/p".into(), result: Ok(vec![file("/p/x")]) });
    assert!(!x.listings.contains_key("/p"));
    assert_eq!(x.listings.get("/q"), Some(&Listing::Loading));
}

#[test]
fn parent_of_keeps_the_root_slash() {
    assert_eq!((parent_of("/p/a"), parent_of("/a"), parent_of("C:\\p\\a")), ("/p", "/", "C:\\p"));
}

#[test]
fn duplicate_copies_beside_the_entry_with_copy_before_the_extension_around_a_fresh_listing() {
    let mut x = tree();
    assert_eq!(step(&mut x, Event::Duplicate("/p/README.md".into())), [Effect::List("/p".into())], "the folder lists first");
    let fx = relisted(&mut x, "/p", vec![dir("/p/src"), file("/p/README.md"), file("/p/README copy.md")]);
    let op = Op::Copy { from: "/p/README.md".into(), to: "/p/README copy 2.md".into(), dir: false };
    assert_eq!(fx, [Effect::Run(op.clone())], "a copy made since the cached listing is not replaced");
    assert_eq!(step(&mut x, Event::Done { op, result: Ok(()) }), [Effect::List("/p".into())]);
    step(&mut x, Event::Duplicate("/p/src".into()));
    let fx = relisted(&mut x, "/p", vec![dir("/p/src"), file("/p/README.md")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/src".into(), to: "/p/src copy".into(), dir: true })]);
    let fx = step(&mut x, Event::Done { op: Op::Copy { from: "/p/src".into(), to: "/p/src copy".into(), dir: true }, result: Ok(()) });
    assert!(fx.contains(&Effect::Notice("Created src copy as an empty folder: a folder\u{2019}s contents are not copied".into())), "{fx:?}");
}

#[test]
fn browsing_a_folder_lists_it_once_without_opening_it() {
    let mut x = tree();
    assert_eq!(step(&mut x, Event::Browse("/p/src".into())), [Effect::List("/p/src".into())]);
    assert_eq!(step(&mut x, Event::Browse("/p/src".into())), []);
    assert!(!x.open.contains("/p/src"));
}

/// `/p` with `src/` open holding `main.rs` and `lib.rs`, then `README.md`.
fn open_tree() -> Explorer {
    let mut x = tree();
    step(&mut x, Event::Press("/p/src".into()));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/main.rs"), file("/p/src/lib.rs")]) });
    x
}

fn selection(x: &Explorer) -> Vec<&str> {
    x.selection.iter().map(String::as_str).collect()
}

#[test]
fn ctrl_click_toggles_and_shift_click_selects_the_visible_range() {
    let mut x = open_tree();
    step(&mut x, Event::Press("/p/src/main.rs".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    assert_eq!(selection(&x), ["/p/README.md", "/p/src/main.rs"]);
    assert_eq!(x.selection_of("/p/README.md"), Selection::Primary, "the last clicked row is the keycap");
    assert_eq!(x.selection_of("/p/src/main.rs"), Selection::Multi);
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    assert_eq!(selection(&x), ["/p/src/main.rs"]);
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::SelectRange("/p/src/lib.rs".into()));
    assert_eq!(selection(&x), ["/p/src", "/p/src/lib.rs", "/p/src/main.rs"]);
    assert_eq!(x.selected.as_deref(), Some("/p/src/lib.rs"));
    step(&mut x, Event::SelectAll);
    assert_eq!(x.selection.len(), 4);
    step(&mut x, Event::MenuOn("/p/README.md".into()));
    assert_eq!(x.selection.len(), 4, "a right click inside the selection keeps it");
    step(&mut x, Event::ClearSelection);
    step(&mut x, Event::MenuOn("/p/README.md".into()));
    assert_eq!(selection(&x), ["/p/README.md"]);
}

#[test]
fn copy_then_paste_into_a_folder_names_around_what_is_there_one_at_a_time() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src/main.rs".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    step(&mut x, Event::Copy);
    assert_eq!(x.clipboard, Some(Clipboard { cut: false, paths: vec!["/p/README.md".into(), "/p/src/main.rs".into()] }));
    assert_eq!(step(&mut x, Event::Paste(Some("/p/src".into()))), [Effect::List("/p/src".into())], "the folder lists again first");
    let fx = relisted(&mut x, "/p/src", vec![file("/p/src/main.rs"), file("/p/src/lib.rs"), file("/p/src/main (copy).rs")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/README.md".into(), to: "/p/src/README.md".into(), dir: false })]);
    assert_eq!(answer(&mut x), Some(Op::Copy { from: "/p/src/main.rs".into(), to: "/p/src/main (copy 2).rs".into(), dir: false }));
    assert_eq!(answer(&mut x), None);
    assert!(x.clipboard.is_some(), "a copy clipboard pastes again");
}

#[test]
fn a_case_insensitive_server_counts_a_name_differing_in_case_as_taken() {
    let mut x = open_tree();
    x.fold_case = true;
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::Copy);
    step(&mut x, Event::Paste(Some("/p/src".into())));
    let fx = relisted(&mut x, "/p/src", vec![file("/p/src/readme.md")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/README.md".into(), to: "/p/src/README (copy).md".into(), dir: false })]);
    step(&mut x, Event::Root(Some("/q".into())));
    assert!(x.fold_case, "the server's case rule outlives a project switch");
}

#[test]
fn cut_then_paste_waits_for_an_unlisted_folder_then_moves_and_empties_the_clipboard() {
    let mut x = tree();
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::Cut);
    assert_eq!(step(&mut x, Event::Paste(Some("/p/src".into()))), [Effect::List("/p/src".into())]);
    assert_eq!(x.clipboard, None);
    let fx = relisted(&mut x, "/p/src", vec![file("/p/src/README.md")]);
    let op = Op::Rename { from: "/p/README.md".into(), to: "/p/src/README (copy).md".into() };
    assert_eq!(fx, [Effect::Run(op.clone())]);
    let fx = step(&mut x, Event::Done { op, result: Ok(()) });
    assert!(fx.contains(&Effect::List("/p/src".into())) && fx.contains(&Effect::List("/p".into())), "both folders list again: {fx:?}");
    assert_eq!(selection(&x), ["/p/src/README (copy).md"]);
}

#[test]
fn a_cut_item_inside_another_cut_folder_moves_with_it_and_moves_run_in_turn() {
    let mut x = open_tree();
    step(&mut x, Event::Listed { dir: "/p".into(), result: Ok(vec![dir("/p/src"), dir("/p/dst"), file("/p/README.md")]) });
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::ToggleSelect("/p/src/main.rs".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    step(&mut x, Event::Cut);
    step(&mut x, Event::Paste(Some("/p/dst".into())));
    let fx = relisted(&mut x, "/p/dst", vec![]);
    assert_eq!(fx, [Effect::Run(Op::Rename { from: "/p/README.md".into(), to: "/p/dst/README.md".into() })], "one move at a time");
    assert_eq!(answer(&mut x), Some(Op::Rename { from: "/p/src".into(), to: "/p/dst/src".into() }));
    assert_eq!(answer(&mut x), None, "main.rs went with src");
}

#[test]
fn the_clipboard_follows_a_rename_and_drops_a_deleted_path() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src/main.rs".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    step(&mut x, Event::Copy);
    step(&mut x, Event::Done { op: Op::Rename { from: "/p/src".into(), to: "/p/lib".into() }, result: Ok(()) });
    assert_eq!(x.clipboard.as_ref().map(|c| c.paths.clone()), Some(vec!["/p/README.md".into(), "/p/lib/main.rs".into()]));
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::RequestDeleteSelection(None));
    step(&mut x, Event::ConfirmDelete);
    step(&mut x, Event::Done { op: Op::Delete { entry: file("/p/README.md") }, result: Ok(()) });
    assert_eq!(x.clipboard.as_ref().map(|c| c.paths.clone()), Some(vec!["/p/lib/main.rs".into()]));
}

#[test]
fn a_delete_answer_after_a_project_switch_leaves_the_new_tree_alone() {
    let mut x = tree();
    step(&mut x, Event::RequestDelete("/p/README.md".into()));
    step(&mut x, Event::ConfirmDelete);
    step(&mut x, Event::Root(Some("/q".into())));
    let fx = step(&mut x, Event::Done { op: Op::Delete { entry: file("/p/README.md") }, result: Err("busy".into()) });
    assert_eq!(fx, []);
    assert!(x.deleting.is_empty() && !x.busy, "no confirm opens on the new project");
    let fx = step(&mut x, Event::Done { op: Op::Delete { entry: file("/p/README.md") }, result: Ok(()) });
    assert_eq!(fx, [Effect::Deleted { path: "/p/README.md".into() }], "its tabs still close");
}

#[test]
fn cut_into_its_own_folder_or_into_itself_moves_nothing() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::Cut);
    step(&mut x, Event::Paste(Some("/p/src".into())));
    let fx = relisted(&mut x, "/p/src", vec![file("/p/src/main.rs")]);
    assert_eq!(fx, [Effect::Toast("Cannot move src into itself".into())]);
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::Cut);
    step(&mut x, Event::Paste(Some("/p".into())));
    assert_eq!(relisted(&mut x, "/p", vec![dir("/p/src"), file("/p/README.md")]), []);
}

#[test]
fn paste_without_a_folder_targets_the_selection_then_the_root() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::Copy);
    step(&mut x, Event::Select("/p/src/main.rs".into()));
    assert_eq!(step(&mut x, Event::Paste(None)), [Effect::List("/p/src".into())]);
    let fx = relisted(&mut x, "/p/src", vec![file("/p/src/main.rs")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/README.md".into(), to: "/p/src/README.md".into(), dir: false })]);
    answer(&mut x);
    step(&mut x, Event::ClearSelection);
    assert_eq!(step(&mut x, Event::Paste(None)), [Effect::List("/p".into())]);
    let fx = relisted(&mut x, "/p", vec![dir("/p/src"), file("/p/README.md")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/README.md".into(), to: "/p/README (copy).md".into(), dir: false })]);
}

#[test]
fn duplicate_selection_names_each_copy_with_copy_in_brackets() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    assert_eq!(step(&mut x, Event::DuplicateSelection), [Effect::List("/p".into())]);
    let fx = relisted(&mut x, "/p", vec![dir("/p/src"), file("/p/README.md")]);
    assert_eq!(fx, [Effect::Run(Op::Copy { from: "/p/README.md".into(), to: "/p/README (copy).md".into(), dir: false })]);
    assert_eq!(answer(&mut x), Some(Op::Copy { from: "/p/src".into(), to: "/p/src (copy)".into(), dir: true }));
}

#[test]
fn free_name_counts_past_taken_copies() {
    let taken = ["a.txt", "a (copy).txt", "a (copy 2).txt", "b copy"].map(String::from).into_iter().collect();
    assert_eq!(free_name("a.txt", &taken, Copies::Keep, false), "a (copy 3).txt");
    assert_eq!(free_name("b", &taken, Copies::Keep, false), "b");
    assert_eq!(free_name("b", &taken, Copies::Phone, false), "b copy 2");
    assert_eq!(free_name(".env", &taken, Copies::Bracket, false), ".env (copy)");
    assert_eq!(free_name("A.TXT", &taken, Copies::Keep, false), "A.TXT");
    assert_eq!(free_name("A.TXT", &taken, Copies::Keep, true), "A (copy 3).TXT", "case folds on Windows and macOS");
}

#[test]
fn delete_of_the_selection_skips_nested_entries_and_keeps_the_failures_open() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src".into()));
    step(&mut x, Event::ToggleSelect("/p/src/main.rs".into()));
    step(&mut x, Event::ToggleSelect("/p/README.md".into()));
    step(&mut x, Event::RequestDeleteSelection(Some("/p/README.md".into())));
    let names: Vec<&str> = x.deleting.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["README.md", "src"], "main.rs goes with its folder");
    assert_eq!(super::delete_title(&x.deleting), "Delete 2 items");
    assert_eq!(super::delete_message(&x.deleting), "Delete \"README.md\", \"src\"? This cannot be undone.");
    let fx = step(&mut x, Event::ConfirmDelete);
    assert_eq!(fx.len(), 2);
    let (readme, src) = (x.deleting[0].clone(), x.deleting[1].clone());
    let fx = step(&mut x, Event::Done { op: Op::Delete { entry: readme }, result: Ok(()) });
    assert!(fx.contains(&Effect::Deleted { path: "/p/README.md".into() }));
    assert!(x.busy, "one answer is still out");
    let fx = step(&mut x, Event::Done { op: Op::Delete { entry: src.clone() }, result: Err("busy".into()) });
    assert!(fx.contains(&Effect::Toast("Failed to delete /p/src: busy".into())), "{fx:?}");
    assert_eq!((x.deleting.clone(), x.busy), (vec![src], false));
    assert!(x.selection.is_empty());
}

#[test]
fn delete_on_a_row_outside_the_selection_takes_only_that_row_and_many_list_a_count() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/src/main.rs".into()));
    step(&mut x, Event::RequestDeleteSelection(Some("/p/README.md".into())));
    assert_eq!(x.deleting.len(), 1);
    step(&mut x, Event::CancelDelete);
    assert!(x.deleting.is_empty());
    let many = [file("/p/a"), file("/p/b"), file("/p/c"), file("/p/d")];
    assert_eq!(super::delete_message(&many), "Delete 4 items? This cannot be undone.");
}

#[test]
fn a_watch_refresh_relists_the_root_and_open_folders_only() {
    let mut x = tree();
    let fx = step(&mut x, Event::Press("/p/src".into()));
    assert!(fx.contains(&Effect::List("/p/src".into())));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/a.rs")]) });
    let fx = step(&mut x, Event::RefreshDirs(vec!["/p".into(), "/p/src".into(), "/p/other".into()]));
    let lists: Vec<&str> = fx.iter().filter_map(|e| match e { Effect::List(d) => Some(d.as_str()), _ => None }).collect();
    assert_eq!(lists, ["/p", "/p/src"]);
}

#[test]
fn the_rename_key_renames_only_a_single_selection() {
    let mut x = open_tree();
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::ToggleSelect("/p/src".into()));
    step(&mut x, Event::RenameSelection);
    assert!(x.inline.is_none());
    step(&mut x, Event::Select("/p/README.md".into()));
    step(&mut x, Event::RenameSelection);
    assert!(matches!(&x.inline, Some(Inline::Rename { entry }) if entry.path == "/p/README.md"));
}

#[test]
fn a_saved_folder_whose_listing_fails_does_not_stay_open() {
    let mut x = tree();
    x.restore_open(&["/p/src".to_owned(), "/p/gone".to_owned()]);
    assert!(x.open.contains("/p/gone") && x.open.contains("/p/src"));
    step(&mut x, Event::Listed { dir: "/p/gone".into(), result: Err("this folder is gone".into()) });
    assert!(!x.open.contains("/p/gone"), "React adds a folder only once its listing succeeds");
    assert!(x.open.contains("/p/src"), "a folder that listed stays open");
}

#[test]
fn a_refresh_that_fails_keeps_the_folder_open_on_what_it_listed() {
    let mut x = tree();
    step(&mut x, Event::Press("/p/src".into()));
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Ok(vec![file("/p/src/a.rs")]) });
    let fx = step(&mut x, Event::RefreshDirs(vec!["/p".into(), "/p/src".into()]));
    assert!(fx.contains(&Effect::List("/p/src".into())), "the refresh lists it again");
    step(&mut x, Event::Listed { dir: "/p/src".into(), result: Err("the read timed out".into()) });
    assert!(x.open.contains("/p/src"), "a refresh that fails keeps the folder open, as React's refreshDirectory does");
    assert!(
        matches!(x.listings.get("/p/src"), Some(Listing::Ready(entries)) if entries.len() == 1),
        "and keeps the entries it already had"
    );
    // The root is refreshed too, and a failed refresh leaves its listing alone as well.
    step(&mut x, Event::Listed { dir: "/p".into(), result: Err("the read timed out".into()) });
    assert!(matches!(x.listings.get("/p"), Some(Listing::Ready(entries)) if entries.len() == 2));
}
