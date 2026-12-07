use serde_json::json;

use super::picker::{self, Entry, Picker};
use super::*;

#[test]
fn templates_match_react_order_and_contents() {
    let ids: Vec<&str> = templates().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["empty", "node", "rust", "react", "python"]);
    assert_eq!(templates()[0].name, "Empty Project");
    let node = template("node");
    assert_eq!(node.project_env().unwrap().iter().map(|v| v.key.as_str()).collect::<Vec<_>>(), ["PORT", "NODE_ENV"]);
    assert!(node.files.as_ref().unwrap().iter().any(|f| f.path == "package.json" && f.content.contains("{{projectName}}")));
    assert_eq!(template("nope").id, "empty");
}

#[test]
fn a_folder_suggests_its_last_segment() {
    assert_eq!(derive_name("/home/me/app"), "app");
    assert_eq!(derive_name("/home/me/app/"), "app");
    assert_eq!(derive_name("C:\\work\\site\\"), "site");
    assert_eq!(derive_name("  /srv/x  "), "x");
    for root in ["/", "C:\\", "C:", "\\\\server\\share", "", "   ", "/a/..", "."] {
        assert_eq!(derive_name(root), "", "{root:?}");
    }
    assert_eq!(derive_name("\\\\server\\share\\proj"), "proj");
}

#[test]
fn doubled_and_duplicate_names_warn() {
    assert_eq!(
        name_warning("demo-projectdemo-project", ["x"]).unwrap(),
        "\"demo-projectdemo-project\" looks like the same name typed twice — did you mean \"demo-project\"?"
    );
    assert_eq!(name_warning("abab", []).unwrap(), "\"abab\" looks like the same name typed twice — did you mean \"ab\"?");
    assert_eq!(name_warning("aa", []), None);
    assert_eq!(name_warning("aaa", []), None);
    assert_eq!(name_warning(" app ", ["app"]).unwrap(), "A project named \"app\" already exists.");
    assert_eq!(name_warning("", ["app"]), None);
    assert_eq!(name_warning("other", ["app"]), None);
}

#[test]
fn interpolate_makes_a_safe_package_name() {
    assert_eq!(interpolate("name={{projectName}};{{projectName}}", "My App_2.0"), "name=my-app_2-0;my-app_2-0");
}

fn plan(template: &str, init_git: bool) -> Plan {
    Plan {
        name: "My App".into(),
        path: "/srv/my-app".into(),
        color: "blue".into(),
        shell: "bash".into(),
        template: template.into(),
        init_git,
    }
}

#[test]
fn an_empty_project_makes_the_root_then_registers_and_probes_git() {
    let mut run = Creation::new(plan("empty", false));
    assert_eq!(run.start(), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "/srv/my-app" }))));
    assert_eq!(run.answer(Ok(json!(null))), Next::Register);
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Get("/fs/ls?path=%2Fsrv%2Fmy-app%2F.git".into())));
    assert_eq!(run.answer(Err("READ_ERROR".into())), Next::Http(Call::Get("/fs/read?path=%2Fsrv%2Fmy-app%2F.git".into())));
    assert_eq!(run.answer(Ok(json!({ "content": "gitdir: ../.git/worktrees/x" }))), Next::Done { git_repo: true });
    assert_eq!(run.success_message(), "Empty Project template scaffolded successfully!");
}

#[test]
fn git_init_is_rechecked_and_the_template_scaffolds() {
    let mut run = Creation::new(plan("rust", true));
    assert_eq!(run.loading_message(), "Initializing git and scaffolding Rust Project...");
    run.start();
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Get("/fs/ls?path=%2Fsrv%2Fmy-app".into())));
    assert_eq!(run.answer(Ok(json!([]))), Next::Http(Call::Post("/git/init", json!({ "cwd": "/srv/my-app" }))));
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "/srv/my-app" }))));
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "/srv/my-app/src" }))));
    let Next::Http(Call::Post("/fs/write", body)) = run.answer(Ok(json!(null))) else { panic!("a write") };
    assert_eq!(body["path"], "/srv/my-app/Cargo.toml");
    assert!(body["content"].as_str().unwrap().contains("name = \"my-app\""));
    assert!(matches!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/write", _))));
    assert!(matches!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/write", _))));
    assert_eq!(run.answer(Ok(json!(null))), Next::Register);
    assert_eq!(run.answer(Ok(json!(null))), Next::Done { git_repo: true });
    assert_eq!(run.success_message(), "Git repository initialized and Rust Project template scaffolded successfully!");
}

#[test]
fn a_folder_that_filled_skips_git_init() {
    let mut run = Creation::new(plan("empty", true));
    run.start();
    run.answer(Ok(json!(null)));
    assert_eq!(run.answer(Ok(json!([{ "name": "a" }]))), Next::Register);
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Get("/fs/ls?path=%2Fsrv%2Fmy-app%2F.git".into())));
    assert_eq!(run.answer(Ok(json!([]))), Next::Done { git_repo: true });
    assert_eq!(run.success_message(), "Empty Project template scaffolded successfully! (Git initialization failed)");
}

#[test]
fn a_failed_step_fails_the_run_before_registering() {
    let mut run = Creation::new(plan("node", false));
    run.start();
    assert_eq!(run.answer(Err("denied".into())), Next::Failed("denied".into()));
    let mut run = Creation::new(plan("node", false));
    run.start();
    run.answer(Ok(json!(null)));
    run.answer(Ok(json!(null)));
    assert_eq!(run.answer(Err("EACCES".into())), Next::Failed("Failed to create directory src: EACCES".into()));
    let mut run = Creation::new(plan("node", false));
    run.start();
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "/srv/my-app" }))));
    assert_eq!(run.answer(Err("x".into())), Next::Failed("Failed to create base directory: x".into()));
}

#[test]
fn a_windows_root_is_scaffolded_with_forward_slashes() {
    let mut p = plan("python", false);
    p.path = "C:\\work\\app\\".into();
    let mut run = Creation::new(p);
    run.start();
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "C:/work/app" }))));
    assert_eq!(run.answer(Ok(json!(null))), Next::Http(Call::Post("/fs/mkdir", json!({ "path": "C:/work/app/src" }))));
}

#[test]
fn parent_path_matches_react() {
    let cases = [
        ("C:\\Users\\foo", Some("C:/Users")),
        ("C:\\Users", Some("C:/")),
        ("C:\\", None),
        ("/home/foo", Some("/home")),
        ("/foo", Some("/")),
        ("/", None),
        ("", None),
        ("\\\\server\\share\\foo", Some("//server/share")),
        ("\\\\server\\share", None),
    ];
    for (input, want) in cases {
        assert_eq!(picker::parent_path(input).as_deref(), want, "{input:?}");
    }
    assert!(picker::is_unc("\\\\s\\x"));
    assert_eq!(picker::child_path("/a", "b"), "/a/b");
    assert_eq!(picker::child_path("C:\\", "b"), "C:\\b");
    assert_eq!(picker::child_path("", "b"), "b");
}

#[test]
fn the_initial_path_follows_the_host_os() {
    assert_eq!(picker::initial_path(Some("windows"), false), "C:\\");
    assert_eq!(picker::initial_path(Some("linux"), true), "/");
    assert_eq!(picker::initial_path(Some("freebsd"), true), "/");
    assert_eq!(picker::initial_path(None, true), "C:\\");
    assert_eq!(picker::initial_path(None, false), "/");
    assert_eq!(picker::host_os(&json!({ "host": { "os": "macos" } })), Some("macos"));
    assert_eq!(picker::host_os(&json!({})), None);
}

#[test]
fn a_listing_keeps_folders_and_drops_stale_answers() {
    let mut p = Picker::default();
    let first = p.load("/");
    let second = p.load("/home");
    assert!(!p.listed(first, "/", Ok(json!([]))));
    let entries = json!([
        { "name": "me", "path": "/home/me", "type": "directory" },
        { "name": "f.txt", "path": "/home/f.txt", "type": "file" },
        { "name": "node_modules", "path": "/home/node_modules", "type": "directory", "ignored": true },
    ]);
    assert!(p.listed(second, "/home", Ok(entries)));
    assert!(!p.loading);
    assert_eq!(p.entries.len(), 2);
    assert!(p.entries[1].ignored());
    assert_eq!(p.current, "/home");
    assert_eq!(p.up().as_deref(), Some("/"));
    let e = Entry { name: "x".into(), path: String::new(), kind: "directory".into(), ignored: None };
    assert_eq!(p.into_entry(&e), "/home/x");
    let s = p.load("/nope");
    p.listed(s, "/nope", Err("no such file".into()));
    assert_eq!(p.error.as_deref(), Some("no such file"));
    assert_eq!(p.current, "/nope");
    assert!(p.entries.is_empty());
    let s = p.load("/empty");
    p.listed(s, "/empty", Err(String::new()));
    assert_eq!(p.error.as_deref(), Some("Unable to list this directory"));
}
