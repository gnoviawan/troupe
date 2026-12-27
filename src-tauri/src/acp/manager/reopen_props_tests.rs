//! Property test for opening a chat again whose agent moved it to another folder, from
//! 72ab5a2d0 (#2508) (#3012).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use agent_client_protocol::schema::v1::{ListSessionsResponse, ResumeSessionResponse, SessionInfo};
use agent_client_protocol::{Error, ErrorCode};
use proptest::prelude::*;
use serde_json::json;

use super::tests::{init_git_repo, run_git_checked};
use super::*;

const CHAT: &str = "ses_moved";

/// Where a folder is, for the rule of what the host may open instead of the chat's own.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// In the repository of the chat, or a worktree of it.
    Ours,
    /// In another repository, or in none.
    Foreign,
    Quick,
    /// A worktree that was deleted.
    Gone,
    /// Not a path the host takes.
    Unusable,
}

struct Folder {
    path: String,
    kind: Kind,
    /// Two names of one folder have the same number.
    same: usize,
}

struct Folders {
    /// The folders of the chat's repository come first.
    all: Vec<Folder>,
    ours: usize,
    quick_root: PathBuf,
    _base: tempfile::TempDir,
}

/// Made once: git takes most of the time.
fn folders() -> &'static Folders {
    static FOLDERS: OnceLock<Folders> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let temp = tempfile::tempdir().expect("a folder");
        let base = std::fs::canonicalize(temp.path()).expect("its path");
        let base = PathBuf::from(
            crate::path_validation::strip_verbatim_prefix(&base.to_string_lossy()).as_ref(),
        );
        let quick_root = base.join("quick-chats");
        let repo = base.join("repo");
        init_git_repo(&repo);
        let worktree = |at: &Path, branch: &str| {
            std::fs::create_dir_all(at.parent().expect("a parent")).expect("a folder");
            let at = at.to_str().expect("a path");
            run_git_checked(&repo, &["worktree", "add", "-b", branch, at]);
        };
        // Beside the repository, in it, in the quick chats, and one that goes.
        worktree(&base.join("wt é"), "wt");
        worktree(&repo.join(".worktrees").join("inner"), "inner");
        worktree(&quick_root.join("chat-abc"), "quick");
        worktree(&base.join("gone"), "gone");
        std::fs::remove_dir_all(base.join("gone")).expect("it goes");
        for dir in [
            repo.join("sub"),
            base.join("wt é").join("sub"),
            base.join("plain"),
        ] {
            std::fs::create_dir_all(dir).expect("a folder");
        }
        let other = base.join("other");
        init_git_repo(&other);
        init_git_repo(&repo.join("vendor"));

        let name = |path: PathBuf| path.to_string_lossy().into_owned();
        let mut all = Vec::new();
        let mut add = |path: String, kind: Kind, same: usize| all.push(Folder { path, kind, same });
        add(name(repo.clone()), Kind::Ours, 0);
        add(name(repo.join("sub")), Kind::Ours, 1);
        add(name(base.join("wt é")), Kind::Ours, 2);
        add(name(base.join("wt é").join("sub")), Kind::Ours, 3);
        add(name(repo.join(".worktrees").join("inner")), Kind::Ours, 4);
        add(format!("{}/", name(repo.clone())), Kind::Ours, 0);
        add(format!("{}/", name(base.join("wt é"))), Kind::Ours, 2);
        #[cfg(unix)]
        for (link, to, same) in [
            ("link-repo", repo.clone(), 0),
            ("link-wt", base.join("wt é"), 2),
        ] {
            std::os::unix::fs::symlink(to, base.join(link)).expect("a link");
            add(name(base.join(link)), Kind::Ours, same);
        }
        let ours = all.len();
        let mut add = |path: String, kind: Kind| {
            // The last one is a detour to the worktree.
            let same = if path.contains("..") {
                2
            } else {
                100 + all.len()
            };
            all.push(Folder { path, kind, same });
        };
        add(name(other), Kind::Foreign);
        add(name(repo.join("vendor")), Kind::Foreign);
        add(name(base.join("plain")), Kind::Foreign);
        add(name(quick_root.join("chat-abc")), Kind::Quick);
        add(name(base.join("gone")), Kind::Gone);
        add("wt é".to_string(), Kind::Unusable);
        add(name(repo.join("..").join("wt é")), Kind::Unusable);
        Folders {
            all,
            ours,
            quick_root,
            _base: temp,
        }
    })
}

/// How the agent refuses a folder.
#[derive(Clone, Debug)]
enum Refusal {
    /// It says that the chat isn't of this folder; with the folder it is of, or a blank one.
    Moved { in_data: bool, hint: Option<String> },
    /// It says only where the chat is, in one of these words.
    Hint(&'static str),
    /// Something else is wrong.
    Other(ErrorCode, &'static str, bool),
}

/// The agent's chats, page by page.
#[derive(Clone, Debug)]
struct Listing {
    supported: bool,
    pages: usize,
    /// The page the chat is on, if any.
    chat: Option<usize>,
    /// From this page the next one is an earlier one again.
    back: Option<(usize, usize)>,
    fails: Option<usize>,
    /// The folder comes with spaces around it.
    padded: bool,
}

#[derive(Clone, Debug)]
struct Case {
    start: usize,
    /// Where the chat really is.
    home: usize,
    /// Where the agent says it is; mostly the same.
    said: usize,
    refusal: Refusal,
    listing: Listing,
    extra: Vec<usize>,
}

fn folder() -> impl Strategy<Value = usize> {
    let any =
        |count: fn() -> usize| any::<prop::sample::Index>().prop_map(move |at| at.index(count()));
    prop_oneof![any(|| folders().all.len()), any(|| folders().ours)]
}

fn refusal() -> impl Strategy<Value = Refusal> {
    let blank = prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some("  ".to_string()))
    ];
    prop_oneof![
        3 => (any::<bool>(), blank).prop_map(|(in_data, hint)| Refusal::Moved { in_data, hint }),
        3 => any::<bool>().prop_map(|in_data| Refusal::Moved { in_data, hint: Some("said".into()) }),
        2 => prop::sample::select(vec!["Invalid params", "directory mismatch", "wrong cwd", "chat is in a Worktree"])
            .prop_map(Refusal::Hint),
        1 => (
            prop::sample::select(vec![
                (ErrorCode::InternalError, "session does not belong to cwd"),
                (ErrorCode::ResourceNotFound, "no such session in this directory"),
                (ErrorCode::InvalidParams, "unsupported transport"),
            ]),
            any::<bool>(),
        ).prop_map(|((code, text), hint)| Refusal::Other(code, text, hint)),
    ]
}

fn listing() -> impl Strategy<Value = Listing> {
    let pages = prop_oneof![3 => 1usize..5, 1 => 10usize..14];
    let sometimes = || prop::option::weighted(0.15, any::<prop::sample::Index>());
    (
        prop::bool::weighted(0.85),
        pages,
        prop::option::weighted(0.85, any::<prop::sample::Index>()),
        sometimes(),
        sometimes(),
        any::<bool>(),
    )
        .prop_map(|(supported, pages, chat, back, fails, padded)| Listing {
            supported,
            pages,
            // In a long list near the last page the host asks for.
            chat: chat.map(|at| {
                if pages < 10 {
                    at.index(pages)
                } else {
                    8 + at.index(pages - 8)
                }
            }),
            back: back.filter(|_| pages > 1).map(|at| {
                let from = 1 + at.index(pages - 1);
                (from, 1 + at.index(from))
            }),
            fails: fails.map(|at| at.index(pages)),
            padded,
        })
}

fn case() -> impl Strategy<Value = Case> {
    let start = any::<prop::sample::Index>().prop_map(|at| at.index(folders().ours));
    let lie = prop::option::weighted(0.15, folder());
    (
        start,
        folder(),
        lie,
        refusal(),
        listing(),
        prop::collection::vec(folder(), 0..4),
    )
        .prop_map(|(start, home, lie, refusal, listing, extra)| Case {
            start,
            home,
            said: lie.unwrap_or(home),
            refusal,
            listing,
            extra,
        })
}

impl Case {
    fn error(&self) -> Error {
        let said = &folders().all[self.said].path;
        let invalid = i32::from(ErrorCode::InvalidParams);
        match &self.refusal {
            Refusal::Moved { in_data, hint } => {
                let text = "Session does not belong to cwd";
                let error = Error::new(invalid, if *in_data { "Invalid params" } else { text });
                let hint = hint
                    .as_ref()
                    .map(|hint| if hint == "said" { said } else { hint });
                match (in_data, hint) {
                    (true, Some(hint)) => error.data(json!({ "message": text, "directory": hint })),
                    (true, None) => error.data(json!(text)),
                    (false, Some(hint)) => error.data(json!({ "directory": hint })),
                    (false, None) => error,
                }
            }
            Refusal::Hint(text) => Error::new(invalid, *text).data(json!({ "directory": said })),
            Refusal::Other(code, text, hint) => {
                let error = Error::new(i32::from(*code), *text);
                if *hint {
                    error.data(json!({ "directory": said }))
                } else {
                    error
                }
            }
        }
    }

    /// The pages the host may ask for, and whether the chat is on one of them.
    fn listed(&self) -> (usize, bool) {
        let list = &self.listing;
        for page in 0..list.pages.min(10) {
            if list.fails == Some(page) {
                return (page + 1, false);
            }
            if list.chat == Some(page) {
                return (page + 1, true);
            }
            if list.back.is_some_and(|(from, _)| from == page) {
                return (page + 1, false);
            }
        }
        (list.pages.min(10), false)
    }

    /// Whether the host learns where the agent says the chat is, and the pages it asks for.
    fn learns(&self) -> (bool, usize) {
        match &self.refusal {
            Refusal::Hint(_) => (true, 0),
            Refusal::Moved {
                hint: Some(hint), ..
            } if hint == "said" => (true, 0),
            Refusal::Moved { .. } if self.listing.supported => {
                let (pages, found) = self.listed();
                (found, pages)
            }
            Refusal::Moved { .. } | Refusal::Other(..) => (false, 0),
        }
    }

    fn page(&self, cursor: Option<&str>) -> Result<ListSessionsResponse, Error> {
        let list = &self.listing;
        let page: usize = cursor.map_or(0, |cursor| cursor.parse().expect("a page of the agent"));
        if list.fails == Some(page) {
            return Err(Error::internal_error());
        }
        let mut chats = vec![SessionInfo::new(format!("other-{page}"), "/elsewhere")];
        if list.chat == Some(page) {
            let said = &folders().all[self.said].path;
            let said = if list.padded {
                format!(" {said} ")
            } else {
                said.clone()
            };
            chats.push(SessionInfo::new(CHAT, said));
        }
        let next = match list.back {
            Some((from, to)) if from == page => Some(to),
            _ => Some(page + 1).filter(|next| *next < list.pages),
        };
        let response = ListSessionsResponse::new(chats);
        Ok(match next {
            Some(next) => response.next_cursor(next.to_string()),
            None => response,
        })
    }
}

struct Run {
    result: Result<SessionReopenOutcome, String>,
    /// The folders the agent was asked to open the chat in, with the extra ones.
    asked: Vec<(String, Vec<PathBuf>)>,
    pages: usize,
    root: Option<PathBuf>,
}

fn reopen(case: &Case) -> Run {
    let all = &folders().all;
    let extra: Vec<PathBuf> = case
        .extra
        .iter()
        .map(|at| PathBuf::from(&all[*at].path))
        .collect();
    let state = Mutex::new(DriverState::new());
    let (mut asked, mut pages) = (Vec::new(), 0);
    let request = ReopenRequest {
        op: "session/resume",
        session_id: CHAT,
        cwd: &all[case.start].path,
        additional_directories: &extra,
        supports_session_list: case.listing.supported,
    };
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(run_session_reopen_with(
            request,
            &state,
            |cwd, extra| {
                let there = all
                    .iter()
                    .any(|dir| dir.path == cwd && dir.same == all[case.home].same);
                asked.push((cwd, extra));
                let answer = if there {
                    Ok(ResumeSessionResponse::new())
                } else {
                    Err(case.error())
                };
                async move { answer }
            },
            |cursor| {
                pages += 1;
                let page = case.page(cursor.as_deref());
                async move { page }
            },
        ));
    let root = state.lock().session_root(CHAT);
    Run {
        result,
        asked,
        pages,
        root,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// The chat opens where the agent has it when that is a folder of the chat's own repository,
    /// and the host keeps that folder. Otherwise nothing is opened, and the user reads why. The
    /// agent is never asked for a folder of another repository, nor more than twice.
    #[test]
    fn a_moved_chat_opens_where_the_agent_has_it(case in case()) {
        let _quick = crate::acp::quick_chat::set_quick_chat_root_for_test(&folders().quick_root);
        let all = &folders().all;
        let (start, home, said) = (&all[case.start], &all[case.home], &all[case.said]);
        let run = reopen(&case);
        let extra: Vec<PathBuf> = case.extra.iter().map(|at| PathBuf::from(&all[*at].path)).collect();
        prop_assert_eq!(&run.asked[0], &(start.path.clone(), extra.clone()));

        if start.same == home.same {
            prop_assert_eq!(run.result.expect("it opens").recovered_cwd, None);
            prop_assert_eq!((run.asked.len(), run.pages), (1, 0));
            prop_assert_eq!(run.root, Some(PathBuf::from(&start.path)));
            return Ok(());
        }
        let refused = Err(acp_err_wire_string(case.error()));
        let (learns, pages) = case.learns();
        prop_assert_eq!(run.pages, pages, "pages asked for");
        if learns && said.kind == Kind::Ours && said.same != start.same {
            prop_assert_eq!(run.asked.len(), 2);
            let (cwd, dirs) = &run.asked[1];
            prop_assert_eq!(cwd, &said.path);
            let left: Vec<PathBuf> = case.extra.iter().filter(|at| all[**at].same != said.same)
                .map(|at| PathBuf::from(&all[*at].path)).collect();
            prop_assert_eq!(dirs, &left, "the extra folders");
            if said.same == home.same {
                prop_assert_eq!(run.result.expect("it opens").recovered_cwd, Some(said.path.clone()));
                prop_assert_eq!(run.root, Some(PathBuf::from(&said.path)));
            } else {
                prop_assert_eq!(run.result, refused);
                prop_assert_eq!(run.root, None);
            }
            return Ok(());
        }
        prop_assert_eq!(run.asked.len(), 1);
        prop_assert_eq!(run.root, None);
        if learns && said.kind == Kind::Gone {
            let error = run.result.expect_err("it can't open");
            prop_assert!(error.contains("no longer exists") && error.contains(&said.path), "{}", error);
        } else {
            prop_assert_eq!(run.result, refused);
        }
    }
}
