#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a member is told of the projects that were picked, with real folders,
//! repositories and saved chats. No agent runs here.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::acp::{AgentId, SessionPersistence, SessionRegistration};
use crate::automation::model::AutomationId;
use crate::automation::service::AutomationService;
use crate::automation::test_support::test_install;
use crate::automation::test_support::{no_history, sample_automation, test_engine_with_chats};
use crate::crew::model::MemberId;
use crate::crew::test_member;
use crate::crew::told::AgentSession;
use crate::trackers::git_tracker::GitTracker;
use crate::web::chat_activity::{ActivityEvent, ActivityInputs};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::store::{Precondition, StorePolicy};
use crate::web::ws::ClientIdentity;

const HOUR: u64 = 60 * 60 * 1000;

/// A host with Bima on the crew.
struct Host {
    dir: tempfile::TempDir,
    store: Arc<CrewStore>,
    registry: Arc<ProjectRegistry>,
    saved: Arc<SessionPersistence>,
    relay: Arc<WsRelaySink>,
    layout: Arc<WebStore>,
}

async fn host() -> Host {
    // The usual name begins with a dot, which hides all that is in it.
    let dir = tempfile::Builder::new().prefix("crew").tempdir().unwrap();
    let troupe = dir.path().join("troupe");
    let store = Arc::new(CrewStore::open(&troupe));
    let registry = Arc::new(ProjectRegistry::new());
    let saved = SessionPersistence::open(troupe.join("sessions"))
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, Arc::clone(&saved)));
    let layout = WebStore::open(troupe.join("store.json"), StorePolicy::default());
    let layout = Arc::new(layout.unwrap());
    store.know_projects(
        Arc::clone(&registry),
        Arc::clone(&relay),
        Arc::clone(&layout),
    );
    store.upsert_member(test_member("bima"), None).unwrap();
    let hire = store.state().member("bima").unwrap().created_at;
    let bima = MemberId::parse("bima").unwrap();
    store
        .set_member_chat(&bima, hire, Some("bima-chat"))
        .unwrap();
    Host {
        dir,
        store,
        registry,
        saved,
        relay,
        layout,
    }
}

impl Host {
    /// A project with a folder of its name.
    fn project(&self, id: &str, name: &str) -> PathBuf {
        let path = self.dir.path().join("work").join(name);
        fs::create_dir_all(&path).unwrap();
        self.list(id, name, path.to_str(), false);
        path
    }

    fn list(&self, id: &str, name: &str, path: Option<&str>, is_archived: bool) {
        self.registry.upsert(ProjectSummary {
            id: id.to_string(),
            name: name.to_string(),
            color: "blue".to_string(),
            path: path.map(str::to_string),
            is_archived,
            is_default: false,
        });
    }

    fn pick(&self, ids: &[&str]) -> Result<CrewProjects, ProjectsError> {
        let ids = ids.iter().map(|id| (*id).to_string()).collect();
        self.store.set_projects(ids, true)
    }

    /// A chat of the project `id` that the user began with `first`.
    async fn chat(&self, project: &str, id: &str, first: &str, at: u64) {
        self.chat_in(project, id, first, at, &self.dir.path().join("work"))
            .await;
    }

    async fn chat_in(&self, project: &str, id: &str, first: &str, at: u64, cwd: &Path) {
        let registration = SessionRegistration {
            session_id: id.to_string(),
            stable_agent_namespace: Some("config:codex-acp".to_string()),
            project_id: Some(project.to_string()),
            cwd: cwd.to_path_buf(),
            ..Default::default()
        };
        self.saved.register_session(registration).await.unwrap();
        let prompt = json!({ "sessionId": id, "content": [{ "type": "text", "text": first }] });
        self.write(id, 1, "user_prompt", prompt, at).await;
    }

    async fn write(&self, chat: &str, seq: u64, kind: &str, payload: serde_json::Value, at: u64) {
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: chat.to_string(),
            seq,
            type_: kind.to_string(),
            recorded_at: at,
            payload,
        };
        self.saved.enqueue_event(record).unwrap();
        self.saved.flush_session(chat).await.unwrap();
    }

    fn goes(&self, chat: &str, seq: u64, event: ActivityEvent, needs_you: bool) {
        let inputs = || ActivityInputs {
            needs_you,
            ..ActivityInputs::default()
        };
        self.relay.chat_activity().observe(chat, seq, event, inputs);
    }

    fn works(&self, chat: &str, seq: u64) {
        self.goes(
            chat,
            seq,
            ActivityEvent::TurnOpened { agent_id: None },
            false,
        );
    }

    fn archive(&self, chat: &str, at_rev: serde_json::Value) -> serde_json::Value {
        let layout = json!({ "_version": 1, "data": {
            "version": 1, "chats": { chat: { "archivedAt": 5 }, "other": { "pinKey": "a0" } }
        } });
        self.lay_out(layout, at_rev)
    }

    fn lay_out(&self, layout: serde_json::Value, before: serde_json::Value) -> serde_json::Value {
        let who = ClientIdentity {
            device_id: "screen".to_string(),
            client_instance_id: "tab".to_string(),
        };
        let only_if = Precondition {
            expected: Some(before),
            command_id: Some(uuid::Uuid::new_v4().to_string()),
            ..Precondition::default()
        };
        let key = "shared/cas/sidebar/layout";
        let wrote = self
            .layout
            .write(key, layout.clone(), only_if, &who, now_ms());
        wrote.unwrap();
        layout
    }

    /// What Bima's session is told of the projects with its next turn, after a
    /// look that had all the time it takes. The session keeps it. Nothing when
    /// the turn says nothing of them.
    async fn told(&self) -> String {
        let ids = self.store.ids_known_to("bima");
        let long = Duration::from_secs(30);
        self.store.see_projects(&ids, look::AGAIN, long).await;
        self.told_at_once().await
    }

    async fn told_at_once(&self) -> String {
        let session = AgentSession::Process(AgentId("one".to_string()));
        let admitted = self
            .store
            .admit_turn_at("bima-chat", TurnOrigin::User, now_ms());
        let admitted = admitted.unwrap().unwrap();
        let telling = self.store.tell(admitted, session, false, None).await;
        let telling = telling.unwrap();
        let text = telling.text.clone().unwrap_or_default();
        telling.told();
        let at = text.find("<troupe-projects>");
        at.map_or_else(String::new, |at| text[at..].to_string())
    }

    /// Forgets when it looked last, as after a while.
    fn time_passes(&self) {
        self.store.projects.looks.lock().forget_when();
    }

    async fn asks(&self, project: Option<&str>) -> Result<String, AskError> {
        let project = project.map(str::to_string);
        self.store.look_at_projects("bima-chat", project).await
    }
}

fn git(cwd: &Path, args: &[&str]) {
    let output = GitTracker::run_git_command(cwd.to_str().unwrap(), args).expect("git runs");
    assert!(output.status.success(), "git {args:?}");
}

fn repo(at: &Path, branch: &str) {
    git(at, &["init", "-q"]);
    for (key, value) in [
        ("user.email", "t@example.com"),
        ("user.name", "Test"),
        ("commit.gpgsign", "false"),
    ] {
        git(at, &["config", key, value]);
    }
    git(at, &["checkout", "-q", "-b", branch]);
    fs::write(at.join("AGENTS.md"), "Be kind.\n").unwrap();
    git(at, &["add", "."]);
    git(at, &["commit", "-qm", "Opens the shop"]);
}

fn count(text: &str, part: &str) -> usize {
    text.matches(part).count()
}

#[tokio::test]
async fn a_member_knows_the_picked_projects_and_never_hears_of_another() {
    let host = host().await;
    let shop = host.project("p-shop", "Shop");
    repo(&shop, "spring-sale");
    fs::write(shop.join("new.txt"), "x").unwrap();
    host.project("p-diary", "Secret diary");
    host.chat("p-shop", "chat-cart", "Fix the cart", now_ms())
        .await;
    host.works("chat-cart", 1);
    host.chat("p-diary", "chat-diary", "Dear diary", now_ms())
        .await;
    assert_eq!(host.told().await, "", "nobody picked one");

    host.pick(&["p-shop"]).unwrap();
    let told = host.told().await;
    for part in [
        "- \"Shop\" at \"",
        "on branch \"spring-sale\", 1 file changed. Read AGENTS.md there first.",
        "\"Fix the cart\", codex-acp, works now, id chat-cart",
    ] {
        assert!(told.contains(part), "{part} in {told}");
    }
    assert_eq!(host.told().await, "", "told once");
    let answers = [
        host.asks(None).await.unwrap(),
        host.asks(Some("shop")).await.unwrap(),
        host.asks(Some("Secret diary"))
            .await
            .unwrap_err()
            .to_string(),
        host.asks(Some("p-diary")).await.unwrap_err().to_string(),
    ];
    for text in answers.iter().chain([&told]) {
        assert!(!text.to_lowercase().contains("diary\""), "{text}");
        assert!(!text.contains("chat-diary"), "{text}");
    }
    let unknown = host
        .asks(Some("No such one"))
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(answers[2], unknown, "it does not say that there is one");
    assert_eq!(unknown.matches("\"Shop\"").count(), 1);

    host.pick(&[]).unwrap();
    assert!(host.told().await.contains("no longer count"));
    assert_eq!(host.told().await, "");
}

#[tokio::test]
async fn the_list_is_the_crews_and_changes_as_a_whole() {
    let host = host().await;
    for at in 0..13 {
        host.list(&format!("p{at}"), &format!("Project {at}"), None, false);
    }
    let view = || crate::crew::view_value(&host.store.view());
    assert_eq!(view().get("projects"), None);
    assert_eq!(view()["takesProjects"], true);
    let picked = host.pick(&["p2", "p1", "p2", ""]).unwrap();
    assert_eq!(picked.projects, ["p2", "p1"]);
    assert_eq!(view()["projects"], json!(["p2", "p1"]));
    let reopened = CrewStore::open(&host.dir.path().join("troupe"));
    assert_eq!(reopened.state().projects, ["p2", "p1"]);

    let all: Vec<String> = (0..13).map(|at| format!("p{at}")).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let refused = host.pick(&all).unwrap_err();
    assert_eq!(refused.code(), "CREW_PROJECTS_LIMIT");
    assert_eq!(
        refused.to_string(),
        "The crew can know 12 projects. Take one away first."
    );
    let refused = host.pick(&["p2", "never-was"]).unwrap_err();
    assert_eq!(refused.code(), "CREW_PROJECT_UNKNOWN");
    assert_eq!(host.store.state().projects, ["p2", "p1"]);

    // One that left Troupe does not hold up the others.
    host.registry.remove("p2");
    assert_eq!(host.pick(&["p2", "p3"]).unwrap().projects, ["p2", "p3"]);
    assert_eq!(host.pick(&["p3"]).unwrap().projects, ["p3"]);
    assert_eq!(
        host.pick(&["p2"]).unwrap_err().code(),
        "CREW_PROJECT_UNKNOWN"
    );
}

/// Its folder opens with the session of everybody, so it is asked for as a
/// folder is.
#[tokio::test]
async fn a_device_that_may_not_approve_adds_no_project_but_takes_one_away() {
    let host = host().await;
    let (shop, blog) = (
        host.project("p-shop", "Shop"),
        host.project("p-blog", "Blog"),
    );
    let set = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_string()).collect();
        host.store.set_projects(ids, false)
    };
    assert_eq!(set(&["p-shop"]).unwrap_err().code(), "APPROVE_NOT_ALLOWED");
    host.pick(&["p-shop", "p-blog"]).unwrap();
    assert_eq!(
        set(&["p-blog", "p-shop"]).unwrap().projects,
        ["p-blog", "p-shop"]
    );

    // A project of the crew is no widening of one member, another one is.
    let mut bima = host.store.state().member("bima").unwrap().clone();
    bima.works_in = vec!["p-shop".to_string()];
    let save = |member: &CrewMember| {
        host.store
            .upsert_member_keeping_approvals(member.clone(), None)
    };
    save(&bima).unwrap();
    bima.works_in.push("p-other".to_string());
    assert_eq!(save(&bima).unwrap_err(), CrewError::ApproveNotAllowed);

    let bima = host.store.state().member("bima").unwrap().clone();
    assert_eq!(host.store.state().projects_of(&bima), ["p-blog", "p-shop"]);
    let registry = Some(Arc::clone(&host.registry));
    let folders = host.store.folders_of_projects(registry, &bima).await;
    let real = |path: &Path| path.canonicalize().unwrap().to_str().unwrap().to_string();
    if cfg!(unix) {
        assert_eq!(folders, [real(&blog), real(&shop)]);
    }
    assert_eq!(folders.len(), 2);

    assert_eq!(set(&["p-shop"]).unwrap().projects, ["p-shop"]);
    assert_eq!(set(&[]).unwrap().projects, [""; 0]);
}

#[tokio::test]
async fn each_thing_that_can_be_wrong_with_a_project_has_its_words() {
    let host = host().await;
    let home = crate::acp::quick_chat::home_dir().unwrap();
    let gone = host.dir.path().join("work/Gone");
    host.list("p-none", "None", None, false);
    host.list("p-gone", "Gone", gone.to_str(), false);
    host.list("p-home", "Home", home.to_str(), false);
    host.list(
        "p-troupe",
        "Inside",
        host.dir.path().join("troupe").to_str(),
        false,
    );
    let old = host.project("p-old", "Old");
    host.list("p-old", "Old", old.to_str(), true);
    host.list("p-away", "Away", None, false);
    host.chat("p-old", "chat-old", "An old one", now_ms()).await;
    host.pick(&["p-none", "p-gone", "p-home", "p-troupe", "p-old", "p-away"])
        .unwrap();
    host.registry.remove("p-away");

    let told = host.told().await;
    for line in [
        "- \"None\": It has no folder.\n",
        "- \"Gone\": Its folder is not there right now.\n",
        "- \"Home\": It is the user's whole home folder, so it is not opened for you.\n",
        "- \"Inside\": Its folder is closed to you.\n",
        "- \"Old\": The user archived it.\n",
        "1 project that the user picked is not in Troupe any more.\n",
    ] {
        assert!(told.contains(line), "{line} in {told}");
    }
    assert!(
        !told.contains("chat-old") && !told.contains("Away"),
        "{told}"
    );

    // It came back.
    fs::create_dir_all(&gone).unwrap();
    host.time_passes();
    let told = host.told().await;
    assert!(told.contains("- \"Gone\" at \""), "{told}");
}

#[tokio::test]
async fn only_the_chats_of_the_user_are_told() {
    let host = host().await;
    host.project("p-shop", "Shop");
    host.pick(&["p-shop"]).unwrap();
    let now = now_ms();
    host.chat("p-shop", "lately", "Ended lately", now - 47 * HOUR)
        .await;
    host.chat("p-shop", "long-ago", "Ended long ago", now - 49 * HOUR)
        .await;
    host.chat("p-shop", "archived", "The archived one", now)
        .await;
    host.chat("p-shop", "deleted", "The deleted one", now).await;
    host.chat("p-shop", "own", "Troupe asks itself", now).await;
    host.saved.note_temporary_session("own");
    host.saved.delete_session("deleted").await.unwrap();
    let crews = host.store.homes().root().join("bima");
    host.chat_in("p-shop", "in-crew", "A crew chat", now, &crews)
        .await;
    host.chat("p-shop", "bima-chat", "What Bima was asked", now)
        .await;
    let layout = host.archive("archived", serde_json::Value::Null);

    for text in [host.told().await, host.asks(Some("p-shop")).await.unwrap()] {
        assert!(text.contains("\"Ended lately\""), "{text}");
        for other in [
            "long ago",
            "archived",
            "deleted",
            "itself",
            "crew chat",
            "asked\"",
        ] {
            assert!(!text.contains(other), "{other} in {text}");
        }
    }
    // One goes on with another AI, under a new id: it is one chat, and the old
    // part of it is no chat that ended.
    host.chat("p-shop", "goes-on", "Ended lately", now).await;
    host.saved
        .note_continued_from("goes-on", "lately")
        .await
        .unwrap();
    let told = host.told().await;
    assert!(
        told.contains("id goes-on") && !told.contains("id lately"),
        "{told}"
    );

    // What a newer Troupe keeps there nobody here can read: then no chat is
    // told, for it may be an archived one.
    host.lay_out(json!({ "_version": 1, "data": { "version": 2 } }), layout);
    let all = host.asks(None).await.unwrap();
    assert!(!all.contains("goes-on"), "{all}");
    assert!(
        all.contains("cannot say right now which chats are there"),
        "{all}"
    );
}

#[tokio::test]
async fn it_is_told_again_for_a_chat_or_a_branch_but_not_for_a_file() {
    let host = host().await;
    let shop = host.project("p-shop", "Shop");
    repo(&shop, "main");
    host.pick(&["p-shop"]).unwrap();
    assert!(host.told().await.contains("nothing changed"));

    fs::write(shop.join("a.txt"), "x").unwrap();
    host.time_passes();
    assert_eq!(host.told().await, "", "a file is no news");

    host.chat("p-shop", "cart", "Fix the cart", now_ms()).await;
    host.works("cart", 1);
    let told = host.told().await;
    assert!(
        told.contains("works now") && told.contains("1 file changed"),
        "{told}"
    );
    assert_eq!(host.told().await, "");
    let asks = ActivityEvent::Prompt { agent_id: None };
    host.goes("cart", 2, asks, true);
    assert!(host.told().await.contains("waits for the user"));
    host.goes("cart", 3, ActivityEvent::TurnEnded, false);
    assert!(host.told().await.contains(", ended "));
    assert_eq!(host.told().await, "");

    git(&shop, &["checkout", "-q", "-b", "sale"]);
    host.time_passes();
    assert!(host.told().await.contains("on branch \"sale\""));
    host.list(
        "p-shop",
        "Shop",
        host.dir.path().join("work").to_str(),
        false,
    );
    let told = host.told().await;
    assert!(told.contains("- \"Shop\" at \""), "it moved: {told}");
}

/// What somebody typed by mistake into a chat is not for everybody.
#[tokio::test]
async fn what_looks_like_a_password_is_left_out_and_said_so() {
    let host = host().await;
    let shop = host.project("p-shop", "Shop");
    repo(&shop, "main");
    fs::write(shop.join("password=hunter22abc.txt"), "x").unwrap();
    git(&shop, &["add", "."]);
    git(&shop, &["commit", "-qm", "password: hunter22abc"]);
    fs::write(shop.join("password=hunter22abc.txt"), "y").unwrap();
    host.pick(&["p-shop"]).unwrap();
    host.chat("p-shop", "leaks", "password: hunter22abc", now_ms())
        .await;
    let answer = json!({ "role": "agent", "content": { "type": "text", "text": "It is password: hunter22abc" } });
    host.write("leaks", 2, "message_chunk", answer, now_ms())
        .await;
    let told = host.told().await;
    let asked = host.asks(Some("Shop")).await.unwrap();
    for text in [&told, &asked] {
        assert!(
            text.contains("(title left out: it may hold a password or a key)"),
            "{text}"
        );
        assert!(!text.contains("hunter22"), "{text}");
    }
    for what in ["answer", "subject", "path"] {
        let says = format!("({what} left out: it may hold a password or a key)");
        assert_eq!(count(&asked, &says), 1, "{what} in {asked}");
    }
}

#[tokio::test]
async fn the_tool_tells_all_about_one_project() {
    let host = host().await;
    let engine = test_engine_with_chats(None);
    let mut digest = sample_automation();
    digest.project_id = "p-shop".to_string();
    digest.enabled = true;
    digest.approved_revision = Some(digest.revision);
    engine.store.create(&digest, 1_000).unwrap();
    let mut off = sample_automation();
    off.id = AutomationId::from("auto-off".to_string());
    off.name = "Switched off".to_string();
    off.project_id = "p-shop".to_string();
    engine.store.create(&off, 1_000).unwrap();
    let service = AutomationService::new(Arc::clone(&engine.engine), no_history());
    let _installed = test_install::install(Arc::new(service));

    let shop = host.project("p-shop", "Shop");
    repo(&shop, "main");
    for at in 0..35 {
        fs::write(shop.join(format!("file-{at:02}.txt")), "x").unwrap();
    }
    host.pick(&["p-shop"]).unwrap();
    host.chat("p-shop", "cart", "Fix the cart", now_ms()).await;
    let answer = json!({ "role": "agent", "content": { "type": "text", "text": "The cart works.\n\nGo and try." } });
    host.write("cart", 2, "message_chunk", answer, now_ms())
        .await;

    let all = host.asks(None).await.unwrap();
    assert!(
        all.contains("- \"Shop\" at \"") && !all.contains("The cart works"),
        "{all}"
    );
    let one = host.asks(Some(" SHOP ")).await.unwrap();
    assert_eq!(one, host.asks(Some("p-shop")).await.unwrap());
    for part in [
        "\"Fix the cart\", codex-acp, ended ",
        "Last answer: \"The cart works. Go and try.\"",
        ": \"Opens the shop\"",
        "- \"file-00.txt\"",
        "- and 5 more",
        "- \"Morning digest\", ",
    ] {
        assert!(one.contains(part), "{part} in {one}");
    }
    assert!(
        !one.contains("Switched off") && !one.contains("file-30"),
        "{one}"
    );
}

#[tokio::test]
async fn who_may_ask_and_about_what_is_checked_first() {
    let host = host().await;
    let stranger = host
        .store
        .look_at_projects("a-chat", None)
        .await
        .unwrap_err();
    assert_eq!(stranger.code(), "not_a_member_chat");
    let none = host.asks(None).await.unwrap_err();
    assert_eq!(none.code(), "not_found");
    assert_eq!(
        none.to_string(),
        "The user picked no projects for you to know."
    );

    for (id, name) in [("p-one", "Shop"), ("p-two", "shop")] {
        host.list(id, name, None, false);
    }
    host.pick(&["p-one", "p-two"]).unwrap();
    assert_eq!(host.asks(Some("Shop")).await.unwrap_err().code(), "several");
    let all = host.asks(None).await.unwrap();
    assert!(all.contains("- \"Shop\" (id p-one)") && all.contains("- \"shop\" (id p-two)"));
    assert!(host.asks(Some("p-two")).await.unwrap().contains("\"shop\""));

    // A project of its own is known to it and to nobody else.
    host.list("p-own", "Own", None, false);
    let mut raka = test_member("raka");
    raka.works_in = vec!["p-own".to_string()];
    host.store.upsert_member(raka, None).unwrap();
    assert_eq!(host.store.ids_known_to("raka"), ["p-one", "p-two", "p-own"]);
    assert!(!host.asks(None).await.unwrap().contains("Own"));
}

/// A filter of the repository sleeps, so git does not answer. The turn goes on
/// with what was known, and the look that is done late counts for the next one.
#[cfg(unix)]
#[tokio::test]
async fn a_slow_git_holds_no_turn_back() {
    let host = host().await;
    let shop = host.project("p-shop", "Shop");
    fs::write(shop.join(".gitattributes"), "*.md filter=slow\n").unwrap();
    repo(&shop, "main");
    git(&shop, &["config", "filter.slow.clean", "sleep 3; cat"]);
    fs::write(shop.join("AGENTS.md"), "Be quiet\n").unwrap();
    host.pick(&["p-shop"]).unwrap();
    let began = std::time::Instant::now();
    let told = host.told_at_once().await;
    assert!(began.elapsed() < Duration::from_millis(2_500));
    let unseen = "- \"Shop\": Troupe has not seen its folder yet.";
    assert!(told.contains(unseen), "{told}");

    // Nobody looks again while it runs.
    let looks = &host.store.projects.looks;
    while looks.lock().folder("p-shop", shop.to_str()).is_none() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let told = host.told_at_once().await;
    assert!(told.contains("on branch \"main\""), "{told}");
    assert!(!told.contains("As of"), "{told}");

    looks.lock().seen_ago(2 * 60 * 1000);
    host.chat("p-shop", "cart", "Fix the cart", now_ms()).await;
    let told = host.told_at_once().await;
    assert!(
        told.contains("on branch \"main\"") && told.contains(" As of "),
        "{told}"
    );
}
