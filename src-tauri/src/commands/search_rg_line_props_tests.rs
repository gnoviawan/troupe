//! Property test for turning `rg --files` output into root-relative file-name hits (#3012,
//! P1.3ai), from ff6da6fa4 (#1241): desktop hits were absolute, so the composer built
//! `/proj//proj/src/a.ts`, and `path_is_ignored` saw the root's own segments, so a project under
//! a folder named like an ignored dir had every hit dimmed. Each rg line is now stripped of the
//! search root before anything else sees it.
//!
//! Roots are generated as Unix paths or Windows paths (with or without the `\\?\` verbatim
//! prefix, and with or without a trailing separator), whose segments may themselves look ignored
//! (`node_modules`, `.cache`, `dist`). Relative paths are one to four segments, some ignored-
//! looking. rg echoes the root it is given, so a line is the root, its separator, and the
//! relative path. The oracle:
//! - the line reads back as exactly the relative path, with `/` separators;
//! - the ignore verdict depends on the relative path only, never on the root;
//! - a sibling directory that shares the root's name as a prefix never reads back, and
//!   neither does the root itself, with or without its separator.

use proptest::prelude::*;
use proptest::sample::select;

use super::search::path_is_ignored;
use super::search_dirs::{relativize_rg_line, root_prefix_for};

const ROOT_SEGMENTS: [&str; 7] = [
    "home",
    "me",
    "proj",
    "node_modules",
    ".cache",
    "dist",
    "app",
];
const REL_SEGMENTS: [&str; 9] = [
    "src",
    "a.ts",
    "lib",
    "node_modules",
    ".git",
    "index.rs",
    "Thumbs.db",
    "build",
    "docs",
];
/// Relative segments that make a path ignored anywhere in it.
const IGNORED_DIRS: [&str; 3] = ["node_modules", ".git", "build"];
/// A basename that makes a path ignored only as its last segment.
const IGNORED_FILE: &str = "Thumbs.db";

#[derive(Clone, Debug)]
struct Root {
    /// The root as the search is given it.
    given: String,
    /// The root as rg echoes it at the start of each line.
    echoed: String,
    /// The separator rg puts between path segments.
    sep: &'static str,
}

fn root() -> impl Strategy<Value = Root> {
    let segments = proptest::collection::vec(select(&ROOT_SEGMENTS[..]), 1..4);
    let unix = (segments.clone(), any::<bool>()).prop_map(|(segments, trailing)| {
        let path = format!("/{}", segments.join("/"));
        Root {
            given: if trailing {
                format!("{path}/")
            } else {
                path.clone()
            },
            echoed: path,
            sep: "/",
        }
    });
    let windows = (segments, any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(segments, given_verbatim, echoed_verbatim, trailing)| {
            let path = format!(r"C:\{}", segments.join(r"\"));
            let verbatim = |on: bool| {
                if on {
                    format!(r"\\?\{path}")
                } else {
                    path.clone()
                }
            };
            let given = verbatim(given_verbatim);
            Root {
                given: if trailing {
                    format!(r"{given}\")
                } else {
                    given
                },
                echoed: verbatim(echoed_verbatim),
                sep: r"\",
            }
        },
    );
    prop_oneof![unix, windows]
}

fn relative() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(select(&REL_SEGMENTS[..]), 1..5)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn an_rg_line_reads_back_as_its_root_relative_path(root in root(), rel in relative()) {
        let prefix = root_prefix_for(&root.given);
        let line = format!("{}{}{}", root.echoed, root.sep, rel.join(root.sep));
        let want = rel.join("/");

        let got = relativize_rg_line(&line, &prefix);
        prop_assert_eq!(got.as_deref(), Some(want.as_str()), "{:?} under {:?}", line, root.given);

        // The verdict comes from the relative path alone: an ignored-looking root never taints it.
        let ignored = IGNORED_DIRS.iter().any(|seg| rel.contains(seg))
            || rel.last() == Some(&IGNORED_FILE);
        prop_assert_eq!(path_is_ignored(&want), ignored, "{:?}", want);

        let sibling = format!("{}x{}{}", root.echoed, root.sep, rel.join(root.sep));
        prop_assert_eq!(relativize_rg_line(&sibling, &prefix), None, "sibling {:?}", sibling);
        prop_assert_eq!(relativize_rg_line(&root.echoed, &prefix), None, "the root itself");
        let root_dir = format!("{}{}", root.echoed, root.sep);
        let got = relativize_rg_line(&root_dir, &prefix);
        prop_assert_eq!(got, None, "the root with its separator");
    }
}
