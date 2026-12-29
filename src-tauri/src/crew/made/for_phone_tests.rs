#![allow(clippy::unwrap_used)]
//! What is said of the files that a turn made, and which of them count.

use super::*;
use crate::crew::made::{answers_for_test, looks_for_test};
use crate::crew::{test_member, CrewGroup, MemberId};

const CHAT: &str = "mia-chat";
const IN_GROUP: &str = "mia-in-books";

/// Mia, with a chat of her own and one for the group Books.
struct Crew {
    store: Arc<CrewStore>,
    home: PathBuf,
    dir: tempfile::TempDir,
}

impl Crew {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(CrewStore::open(dir.path()));
        let id = MemberId::parse("mia").unwrap();
        let mut mia = test_member("mia");
        mia.name = "Mia".to_string();
        let view = store.upsert_member(mia, None).unwrap();
        let hire = view.state.member("mia").unwrap().created_at;
        store.set_member_chat(&id, hire, Some(CHAT)).unwrap();
        let home = store.homes().checked_home(&id).unwrap();
        let crew = Self { store, home, dir };
        crew.books(false);
        crew.store.chat_in_group("mia", "books", IN_GROUP);
        crew
    }

    fn books(&self, keeps_to_itself: bool) {
        let group = serde_json::json!({
            "id": "books", "name": "Books", "members": ["mia"],
            "keepsToItself": keeps_to_itself,
        });
        let group: CrewGroup = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }

    /// The turn `turn` of `chat` writes the files `names` and names them.
    fn makes(&self, chat: &str, turn: &str, names: &[String]) {
        for name in names {
            let path = self.home.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("{turn}: {name}")).unwrap();
        }
        answers_for_test(&self.store, "mia", chat, turn, &names.join(", "));
    }

    fn under(&self, turn: &str) -> Under {
        self.store.made.under(&TurnsOf::one(CHAT, turn))
    }
}

fn names(count: usize, name: impl Fn(usize) -> String) -> Vec<String> {
    (1..=count).map(name).collect()
}

#[test]
fn a_sentence_names_each_row_and_the_hidden_one_only_counts() {
    let bean = |n: usize| format!("bean{n}.txt");
    for (names, shown, hidden) in [
        (names(1, bean), "Mia made bean1.txt", "Mia made a file."),
        (
            names(2, bean),
            "Mia made bean1.txt and bean2.txt",
            "Mia made 2 files.",
        ),
        (
            names(7, bean),
            "Mia made bean1.txt, bean2.txt, bean3.txt and 4 more files",
            "Mia made 7 files.",
        ),
        (
            names(11, |n| format!("Invoices/{n}.txt")),
            "Mia made 11 files in Invoices",
            "Mia made 11 files.",
        ),
    ] {
        let crew = Crew::new();
        crew.makes(CHAT, "one", &names);
        let under = crew.under("one");
        assert_eq!(under.sentence("Mia").as_deref(), Some(shown));
        assert_eq!(under.hidden_sentence("Mia").as_deref(), Some(hidden));
        assert_eq!(under.files.len(), names.len(), "each by itself");
    }
    let nothing = Crew::new().under("one");
    assert!(nothing.is_nothing());
    assert_eq!(nothing.sentence("Mia"), None);
    assert_eq!(nothing.hidden_sentence("Mia"), None);
}

#[test]
fn of_a_file_that_two_turns_made_the_later_one_counts() {
    let crew = Crew::new();
    let menu = [String::from("menu.txt")];
    crew.makes(CHAT, "one", &menu);
    let first = crew.under("one").files.pop().unwrap().file;
    crew.makes(CHAT, "second", &menu);
    let both = TurnsOf {
        chat: CHAT.to_string(),
        turns: ["one", "second"].map(str::to_string).to_vec(),
    };
    let files = crew.store.made.under(&both).files;
    assert_eq!(files.len(), 1);
    assert!(files[0].is_as_made && files[0].file != first);
    assert_eq!(files[0].path, crew.home.join("menu.txt"));
}

#[test]
fn what_a_group_keeps_to_itself_is_not_there() {
    let crew = Crew::new();
    let made = &crew.store.made;
    let turns = TurnsOf::one(IN_GROUP, "one");
    let path = crew.home.join("year.txt");
    crew.makes(IN_GROUP, "one", &["year.txt".to_string()]);
    let file = made.under(&turns).files.pop().unwrap().file;
    assert!(!made.keeps(&path));
    assert!(made.place_of(&file).is_some());

    crew.books(true);
    assert!(made.under(&turns).is_nothing());
    assert!(made.keeps(&path));
    assert!(made.place_of(&file).is_none());
}

/// The rows go with the group, and its files stay in her home.
#[test]
fn what_a_deleted_group_kept_to_itself_stays_kept() {
    let crew = Crew::new();
    let [year, menu] = ["year.txt", "menu.txt"].map(|name| crew.home.join(name));
    crew.makes(IN_GROUP, "one", &["menu.txt".to_string()]);
    crew.store.delete_group("books").unwrap();
    assert!(!crew.store.made.keeps(&menu), "it was open");

    crew.books(true);
    let in_new_group = "mia-in-new-books";
    crew.store.chat_in_group("mia", "books", in_new_group);
    crew.makes(in_new_group, "second", &["year.txt".to_string()]);
    crew.store.delete_group("books").unwrap();
    assert!(crew.store.made.keeps(&year));
    let again = CrewStore::open(crew.dir.path());
    assert!(again.made.keeps(&year));
    // Another one has the name now.
    crew.books(false);
    assert!(crew.store.made.keeps(&year));

    std::thread::sleep(std::time::Duration::from_millis(5));
    crew.makes(CHAT, "third", &["year.txt".to_string()]);
    assert!(!crew.store.made.keeps(&year), "she made it for Dina");
}

#[tokio::test]
async fn only_the_file_that_the_answer_made_is_brought() {
    let crew = Crew::new();
    let menu = ["menu.txt".to_string()];
    crew.makes(CHAT, "one", &menu);
    let file = crew.under("one").files.pop().unwrap().file;
    let bytes = crew.store.bring_made(&file, 100).await.unwrap();
    assert_eq!(bytes, b"one: menu.txt");
    let too_big = crew.store.bring_made(&file, 3).await.unwrap_err();
    assert_eq!(too_big.code, MediaErrorCode::FileTooLarge);
    std::fs::write(crew.home.join("menu.txt"), "another one by now").unwrap();
    let changed = crew.store.bring_made(&file, 100).await.unwrap_err();
    assert_eq!(changed.code, MediaErrorCode::CrewFileChanged);
}

#[test]
fn a_push_waits_for_the_look_and_speaks_only_for_a_turn_without_words() {
    let crew = Crew::new();
    for (turn, words) in [("one", ""), ("second", "Here it is.")] {
        let looking = looks_for_test(&crew.store, "mia", CHAT, turn, words);
        assert!(crew.store.made.is_looked_for(&TurnsOf::one(CHAT, turn)));
        let before = crew.store.made_in_push(CHAT, turn);
        crew.makes(CHAT, turn, &["menu.txt".to_string()]);
        drop(looking);
        assert!(!crew.store.made.is_looked_for(&TurnsOf::one(CHAT, turn)));
        let after = crew.store.made_in_push(CHAT, turn);
        if words.is_empty() {
            assert_eq!(before, InPush::NotYet);
            let shown = "Mia made menu.txt".to_string();
            let hidden = "Mia made a file.".to_string();
            assert_eq!(after, InPush::Files { shown, hidden });
        } else {
            assert_eq!([before, after], [InPush::Nothing, InPush::Nothing]);
        }
    }
    let looking = looks_for_test(&crew.store, "mia", CHAT, "third", "");
    drop(looking);
    assert_eq!(crew.store.made_in_push(CHAT, "third"), InPush::Nothing);
}
