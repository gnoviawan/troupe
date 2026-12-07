use std::path::Path;

use serde_json::Value;
use sha1::{Digest, Sha1};

use super::*;

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn vectors() -> Value {
    let path = repo_root().join("tools/parity/vectors/out/git-graph/layout.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("the vectors parse")
}

fn input(case: &Value) -> Vec<(String, Vec<String>)> {
    case["commits"]
        .as_array()
        .expect("commits")
        .iter()
        .map(|pair| {
            let hash = pair[0].as_str().expect("a hash").to_owned();
            let parents = pair[1].as_array().expect("parents").iter().map(|p| p.as_str().expect("a parent").to_owned()).collect();
            (hash, parents)
        })
        .collect()
}

fn layout_of(commits: &[(String, Vec<String>)]) -> GraphLayout {
    let pairs: Vec<(&str, &[String])> = commits.iter().map(|(h, p)| (h.as_str(), p.as_slice())).collect();
    compute_layout(&pairs)
}

#[test]
fn every_recorded_layout_matches_react() {
    let vectors = vectors();
    let cases = vectors["cases"].as_array().expect("cases");
    assert!(cases.len() >= 40);
    for case in cases {
        let got = serde_json::to_value(layout_of(&input(case))).expect("a layout");
        assert_eq!(got, case["layout"], "case {}", case["name"]);
    }
}

#[test]
fn the_vectors_were_recorded_from_the_current_typescript() {
    let vectors = vectors();
    let source = vectors["source"].as_str().expect("a source");
    let text = std::fs::read_to_string(repo_root().join(source)).expect("the source").replace("\r\n", "\n");
    let sha1: String = Sha1::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(sha1, vectors["sha1"], "{source} changed: rerun bun tools/parity/vectors/record-git-graph.ts");
}

#[test]
fn a_merge_fans_out_and_converges() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    let commits = vec![
        ("M".to_owned(), s(&["P1", "P2"])),
        ("P1".to_owned(), s(&["Base"])),
        ("P2".to_owned(), s(&["Base"])),
        ("Base".to_owned(), Vec::new()),
    ];
    let layout = layout_of(&commits);
    assert_eq!(layout.lane_count, 2);
    assert_eq!(layout.rows.iter().map(|r| r.lane).collect::<Vec<_>>(), [0, 0, 1, 0]);
    let segs = segments(&layout, &DESKTOP_GEOMETRY);
    // M to P1 straight down lane 0; M to P2 bends into lane 1 and takes its color.
    assert!(segs[0].straight());
    assert_eq!((segs[1].from, segs[1].to, segs[1].color_lane), ([12.0, 18.0], [28.0, 90.0], 1));
    // P2 bends back into Base's lane, in lane 0's color.
    assert_eq!((segs[3].to, segs[3].color_lane), ([12.0, 126.0], 0));
}

#[test]
fn an_edge_to_a_parent_outside_the_window_runs_to_the_bottom() {
    let commits = vec![("Tip".to_owned(), vec!["Older".to_owned()]), ("Other".to_owned(), Vec::new())];
    let layout = layout_of(&commits);
    let segs = segments(&layout, &MOBILE_GEOMETRY);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].to, [8.0, MOBILE_GEOMETRY.column_height(&layout)]);
    assert_eq!(DESKTOP_GEOMETRY.column_width(0), 40.0);
    assert_eq!(DESKTOP_GEOMETRY.column_width(3), 72.0);
}
