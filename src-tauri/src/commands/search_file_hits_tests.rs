use super::search::SearchFileHit;
use super::search_dirs::root_prefix_for;
use super::search_file_hits::*;
use super::search_rank::CANDIDATE_POOL;
use std::io::Cursor;

fn paths(hits: &[SearchFileHit]) -> Vec<&str> {
    hits.iter().map(|h| h.path.as_str()).collect()
}

#[test]
fn file_hits_are_root_relative() {
    let prefix = root_prefix_for("/proj");
    let input = "/proj/src/a.ts\n/proj/a.ts\n";
    let walk = collect_file_hits(Cursor::new(input), &prefix, "a", false);
    assert_eq!(paths(&walk.hits), vec!["a.ts", "src/a.ts"]);
    assert_eq!(walk.skipped_lines, 0);
}

#[test]
fn windows_verbatim_hits_are_root_relative_with_forward_slashes() {
    let prefix = root_prefix_for(r"\\?\C:\work\proj");
    let input = "\\\\?\\C:\\work\\proj\\src\\a.ts\n";
    let walk = collect_file_hits(Cursor::new(input), &prefix, "a", false);
    assert_eq!(paths(&walk.hits), vec!["src/a.ts"]);
}

#[test]
fn a_project_under_a_dir_named_like_an_ignored_dir_is_not_ignored() {
    let prefix = root_prefix_for("/home/me/build/proj");
    let input = "/home/me/build/proj/src/a.ts\n/home/me/build/proj/node_modules/x/a.ts\n";
    let walk = collect_file_hits(Cursor::new(input), &prefix, "a", true);
    assert_eq!(paths(&walk.hits), vec!["src/a.ts", "node_modules/x/a.ts"]);
    assert!(!walk.hits[0].ignored);
    assert!(walk.hits[1].ignored);
}

#[test]
fn lines_outside_the_root_are_skipped_and_counted() {
    let prefix = root_prefix_for("/proj");
    let input = "/proj/a.ts\n/elsewhere/b.ts\n/project-two/c.ts\n";
    let walk = collect_file_hits(Cursor::new(input), &prefix, "ts", false);
    assert_eq!(paths(&walk.hits), vec!["a.ts"]);
    assert_eq!(walk.skipped_lines, 2);
}

#[test]
fn the_best_name_ranks_first_whatever_order_rg_walked() {
    let prefix = root_prefix_for("/proj");
    let input = "/proj/lib/museum-chat.ts\n/proj/chat-use.ts\n/proj/src/use-chat.ts\n";
    let walk = collect_file_hits(Cursor::new(input), &prefix, "usechat", false);
    assert_eq!(
        paths(&walk.hits),
        vec!["src/use-chat.ts", "lib/museum-chat.ts"]
    );
    assert!(!walk.truncated);
}

#[test]
fn more_matches_than_the_cap_keep_the_best_and_report_truncation() {
    let prefix = root_prefix_for("/proj");
    let mut input: String = (0..MAX_FILE_HITS)
        .map(|i| format!("/proj/deep/xxfxixlxe{i}.ts\n"))
        .collect();
    input.push_str("/proj/deep/file.ts\n");
    let walk = collect_file_hits(Cursor::new(input), &prefix, "file", false);
    assert_eq!(walk.hits.len(), MAX_FILE_HITS);
    assert_eq!(walk.hits[0].path, "deep/file.ts");
    assert!(walk.truncated);
    assert!(!walk.stopped_early);
}

#[test]
fn the_walk_stops_at_the_candidate_pool() {
    let prefix = root_prefix_for("/proj");
    let input: String = (0..=CANDIDATE_POOL)
        .map(|i| format!("/proj/a{i}.ts\n"))
        .collect();
    let walk = collect_file_hits(Cursor::new(input), &prefix, "a", false);
    assert!(walk.stopped_early);
    assert!(walk.truncated);
    assert_eq!(walk.hits.len(), MAX_FILE_HITS);

    let input: String = (0..CANDIDATE_POOL)
        .map(|i| format!("/proj/a{i}.ts\n"))
        .collect();
    let walk = collect_file_hits(Cursor::new(input), &prefix, "zzz", false);
    assert!(!walk.stopped_early);
    assert!(!walk.truncated);
}
