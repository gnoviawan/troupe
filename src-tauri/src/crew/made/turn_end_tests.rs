#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a screen gets of the files that members make: under which answer, when,
//! and how they fare later.

use std::fs::{self, File};
use std::time::{Instant, UNIX_EPOCH};

use parking_lot::Mutex;
use serde_json::json;
use troupe_protocol::ws::{CrewMade, CrewMadeFile, CrewMadeKind};

use super::*;
use crate::crew::made::TurnsOf;
use crate::crew::store::now_ms;
use crate::crew::test_member;

const HOUR: u64 = 3_600_000;

/// Bima and Raka, each with a chat of its own and one for the group `shop`.
struct Shop {
    dir: tempfile::TempDir,
    store: Arc<CrewStore>,
    /// What a watcher was told.
    told: Arc<Mutex<Vec<CrewMade>>>,
    began: u64,
}

fn shop() -> Shop {
    // The usual name begins with a dot, which hides all that is in it.
    let dir = tempfile::Builder::new().prefix("crew").tempdir().unwrap();
    let shop = Shop::open(dir);
    for id in ["bima", "raka"] {
        shop.store.upsert_member(test_member(id), None).unwrap();
        let member = MemberId::parse(id).unwrap();
        let hire = shop.hire(id).1;
        let store = &shop.store;
        store.set_member_chat(&member, hire, Some(id)).unwrap();
    }
    shop.group(false);
    for id in ["bima", "raka"] {
        shop.store.chat_in_group(id, "shop", &format!("{id}-shop"));
    }
    shop
}

impl Shop {
    fn open(dir: tempfile::TempDir) -> Self {
        let store = Arc::new(CrewStore::open(&dir.path().join("troupe")));
        let told = Arc::new(Mutex::new(Vec::new()));
        let hears = Arc::clone(&told);
        store
            .made
            .on_change(move |delta| hears.lock().push(delta.clone()));
        Self {
            dir,
            store,
            told,
            began: now_ms(),
        }
    }

    fn again(self) -> Self {
        Self::open(self.dir)
    }

    fn group(&self, keeps_to_itself: bool) {
        let group = json!({
            "id": "shop", "name": "Shop", "members": ["bima", "raka"],
            "keepsToItself": keeps_to_itself,
        });
        let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }

    fn hire(&self, member: &str) -> (String, u64) {
        let member = MemberId::parse(member).unwrap();
        self.store.hire_of(&member).unwrap()
    }

    fn path(&self, name: &str) -> PathBuf {
        let homes = self.store.homes();
        let home = homes.removable_home(&MemberId::parse("bima").unwrap());
        home.unwrap().join(name)
    }

    /// Writes `text` into a file of Bima, in the hour `hour` since the start.
    fn write(&self, name: &str, text: &str, hour: u64) {
        write(&self.path(name), text, self.began + hour * HOUR + 1_000);
    }

    /// The turn `turn` in `chat`, which began at `hour` and took a minute.
    fn ended(&self, chat: &str, turn: &str, hour: u64, answer: &str) -> Ended {
        let member = chat.trim_end_matches("-shop");
        let since = self.began + hour * HOUR;
        Ended {
            hire: self.hire(member),
            from: CrewNoteFrom {
                at: since + 60_000,
                turn_id: Some(turn.to_string()),
                ..self.store.origin_in(chat).unwrap()
            },
            since,
            now: since + 60_000,
            answer: answer.to_string(),
            tools: Vec::new(),
            is_alone: true,
            follows_others: false,
        }
    }

    fn look(&self, ended: &Ended) {
        let asked = Asked::of(ended);
        self.look_as(ended, &asked);
    }

    fn look_as(&self, ended: &Ended, asked: &Asked) {
        let looked = Looked::new(CrewMadeLooked {
            chat_id: ended.from.chat_id.clone().unwrap(),
            turn_id: ended.from.turn_id.clone(),
        });
        self.store.look_after(ended, asked, Some(&looked), None);
        self.store.made.say(&looked);
    }

    /// Bima answers in its own chat.
    fn answers(&self, turn: &str, hour: u64, answer: &str) {
        self.look(&self.ended("bima", turn, hour, answer));
    }

    fn state(&self) -> CrewMade {
        serde_json::from_value(self.store.made.value()).unwrap()
    }

    /// The rows under the answer of `turn`.
    fn under(&self, turn: &str) -> Vec<CrewMadeFile> {
        let rows = self.state().files.into_iter();
        rows.filter(|row| row.from.turn_id.as_deref() == Some(turn))
            .collect()
    }

    fn only(&self, turn: &str) -> CrewMadeFile {
        let mut rows = self.under(turn);
        assert_eq!(rows.len(), 1, "{rows:?}");
        rows.remove(0)
    }

    fn names(&self, turn: &str) -> Vec<String> {
        self.under(turn).into_iter().map(|row| row.name).collect()
    }

    fn watches(&self) {
        self.store.look_at_made_by(&self.hire("bima"));
    }

    fn admitted(&self, chat: &str) -> AdmittedTurn {
        AdmittedTurn {
            chat: chat.to_string(),
            member: MemberId::parse("bima").unwrap(),
            hire: self.hire("bima").1,
        }
    }

    /// Waits until `is_so` for what a watcher was told.
    async fn until(&self, is_so: impl Fn(&[CrewMade]) -> bool) {
        let began = Instant::now();
        while !is_so(&self.told.lock()) {
            let seen = self.told.lock().len();
            assert!(began.elapsed() < Duration::from_secs(30), "{seen} deltas");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

fn write(path: &Path, text: &str, at: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_millis(at))
        .unwrap();
}

fn looked(all: &[CrewMade]) -> usize {
    all.iter().map(|delta| delta.looked.len()).sum()
}

fn files(all: &[CrewMade]) -> usize {
    all.iter().map(|delta| delta.files.len()).sum()
}

#[test]
fn the_rows_of_a_turn_come_with_its_end_in_one_delta() {
    let shop = shop();
    shop.write("Invoice.pdf", "%PDF-1.7", 0);
    shop.answers("1", 0, "It is in [Invoice.pdf](Invoice.pdf).");
    let told = std::mem::take(&mut *shop.told.lock());
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].looked[0].chat_id, "bima");
    assert_eq!(told[0].looked[0].turn_id.as_deref(), Some("1"));
    let row = &told[0].files[0];
    assert_eq!((&*row.name, row.kind), ("Invoice.pdf", CrewMadeKind::Pdf));
    assert!(row.fits && !row.elsewhere && row.only_in.is_empty());
    assert_eq!(row.state, CrewMadeState::Here);
    assert_eq!(row.mark.len(), 16);
    assert_eq!(row.from.place, shop.store.place_of("bima"));
    assert_eq!(shop.state().files, told[0].files);

    // Nothing was made, and no home folder is there to look at.
    shop.answers("2", 1, "Good morning.");
    fs::remove_dir_all(shop.path("")).unwrap();
    let ended = shop.ended("bima", "3", 2, "Good morning.");
    shop.look(&ended);
    let turns = shop.state().looked.into_iter().map(|turn| turn.turn_id);
    let turns: Vec<String> = turns.flatten().collect();
    assert_eq!(turns, ["1", "2", "3"]);
}

#[tokio::test]
async fn a_turn_that_ended_is_looked_at_and_one_that_never_began_is_not() {
    let shop = shop();
    let never = shop.store.makes(&shop.admitted("bima"), Some("0"), None);
    drop(never);
    let making = shop.store.makes(&shop.admitted("bima"), Some("1"), None);
    write(&shop.path("Prices.csv"), "Gayo,95000", now_ms());
    Making::over(making);
    shop.until(|told| looked(told) == 1 && files(told) == 1)
        .await;
    assert_eq!(shop.names("1"), ["Prices.csv"]);
    assert_eq!(shop.state().looked[0].turn_id.as_deref(), Some("1"));
}

/// A look that hangs with a disk, or behind another one that does.
#[tokio::test]
async fn a_look_that_takes_too_long_ends_the_turn_all_the_same() {
    let shop = shop();
    let making = shop.store.makes(&shop.admitted("bima"), Some("1"), None);
    write(&shop.path("Prices.csv"), "Gayo,95000", now_ms());
    let gate = shop.store.made.gate(&shop.hire("bima"));
    let (goes_on, waits) = std::sync::mpsc::channel::<()>();
    let hangs = std::thread::spawn(move || {
        let _gate = gate.lock();
        let _ = waits.recv();
    });
    while shop
        .store
        .made
        .gate(&shop.hire("bima"))
        .try_lock()
        .is_some()
    {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    Making::over(making);
    shop.until(|told| looked(told) == 1).await;
    assert_eq!(files(&shop.told.lock()), 0);
    goes_on.send(()).unwrap();
    shop.until(|told| files(told) == 1).await;
    assert_eq!(looked(&shop.told.lock()), 1);
    hangs.join().unwrap();
}

#[tokio::test]
async fn a_turn_that_was_cut_off_is_looked_at_by_the_next_host() {
    let shop = shop();
    let from = CrewNoteFrom {
        turn_id: Some("1".into()),
        ..shop.store.origin_in("bima").unwrap()
    };
    let works = &shop.store.made.works;
    works.begin(&shop.hire("bima"), "bima", from, true).unwrap();
    write(&shop.path("Prices.csv"), "Gayo,95000", now_ms());
    shop.store.made.save_at_work();
    let shop = shop.again();
    let acp = Arc::new(AcpManager::new(vec![]));
    look_after_a_cut(&acp, &shop.store, &Handle::current());
    shop.until(|told| looked(told) == 1 && files(told) == 1)
        .await;
    assert_eq!(shop.names("1"), ["Prices.csv"]);
    while !shop.store.made.cut().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The next one has the rows, and nothing to look at.
    shop.store.made.save_at_work();
    let shop = shop.again();
    assert!(shop.store.made.cut().is_empty());
    assert_eq!(shop.names("1"), ["Prices.csv"]);
}

#[test]
fn a_file_stands_under_the_round_that_made_it() {
    let shop = shop();
    let job = || Asked {
        job_since: Some(shop.began),
        ..Asked::default()
    };
    shop.write("May.pdf", "%PDF-1.7 May", 0);
    shop.look_as(&shop.ended("bima", "1", 0, "`May.pdf` is ready."), &job());
    shop.write("June.pdf", "%PDF-1.7 June", 1);
    let both = "`May.pdf` and `June.pdf` are ready.";
    shop.look_as(&shop.ended("bima", "2", 1, both), &job());
    assert_eq!(shop.names("1"), ["May.pdf"]);
    assert_eq!(shop.names("2"), ["June.pdf"]);
    // Made again just the same, it is what the answer made.
    shop.write("June.pdf", "%PDF-1.7 June", 2);
    shop.look_as(&shop.ended("bima", "3", 2, "`June.pdf`"), &job());
    assert_eq!(shop.names("3"), ["June.pdf"]);
    assert_eq!(shop.only("2").state, CrewMadeState::Here);
}

/// The helper's work has no turn, so nobody waits to hear that it was looked at.
#[test]
fn what_a_helper_makes_later_stands_under_the_turn_before_it() {
    let store = crate::crew::installed_for_test();
    let id = "made-helper";
    store.upsert_member(test_member(id), None).unwrap();
    let member = MemberId::parse(id).unwrap();
    let hire = store.hire_of(&member).unwrap().1;
    store.set_member_chat(&member, hire, Some(id)).unwrap();
    let tell = |type_: &'static str, payload| {
        let sid = Some(id.to_string());
        hears(
            id,
            &AcpEvent {
                sid,
                type_,
                payload,
            },
            || Some("7".into()),
        );
    };
    tell(events::EVENT_AGENT_WORKING, json!({ "working": true }));
    let home = store.homes().removable_home(&member).unwrap();
    write(&home.join("Report.md"), "All is well.", now_ms());
    let says = json!({ "role": "agent", "content": { "text": "See `Report.md`" } });
    tell(events::EVENT_MESSAGE_CHUNK, says);
    tell(events::EVENT_AGENT_WORKING, json!({ "working": false }));
    let made: CrewMade = serde_json::from_value(store.made.value()).unwrap();
    let mut rows = made.files.iter().filter(|row| row.member_id == id);
    let row = rows.next().unwrap();
    assert_eq!((&*row.name, rows.next()), ("Report.md", None));
    assert_eq!(row.from.turn_id.as_deref(), Some("7"));
    assert!(made.looked.iter().all(|turn| turn.chat_id != id));
}

#[test]
fn a_changed_file_says_who_changed_it_when_an_answer_did() {
    let shop = shop();
    shop.write("Invoice.pdf", "%PDF-1.7 one", 0);
    shop.answers("1", 0, "`Invoice.pdf`");
    let first = shop.only("1");
    shop.told.lock().clear();
    shop.write("Invoice.pdf", "%PDF-1.7 number two", 1);
    shop.answers("2", 1, "I corrected `Invoice.pdf`.");
    let (old, new) = (shop.only("1"), shop.only("2"));
    assert_eq!(old.state, CrewMadeState::Changed);
    assert_eq!(old.changed_by.as_deref(), Some("bima"));
    assert!(old.rev > first.rev);
    assert_eq!((&old.mark, old.size), (&new.mark, new.size));
    assert!(new.edited && new.state == CrewMadeState::Here);
    let under = shop.store.made.under(&TurnsOf::one("bima", "2"));
    let said = under.sentence("Bima");
    assert_eq!(said.as_deref(), Some("Bima changed Invoice.pdf"));
    let both = TurnsOf {
        turns: ["1", "2"].map(str::to_string).to_vec(),
        ..TurnsOf::one("bima", "")
    };
    let said = shop.store.made.under(&both).sentence("Bima");
    assert_eq!(said.as_deref(), Some("Bima made Invoice.pdf"));
    let told = std::mem::take(&mut *shop.told.lock());
    assert_eq!(told.len(), 1, "both in one delta");
    assert_eq!(told[0].files.len(), 2);

    // By hand: nobody knows who.
    shop.write("Invoice.pdf", "%PDF-1.7 by hand", 2);
    shop.watches();
    for turn in ["1", "2"] {
        let row = shop.only(turn);
        assert_eq!(row.state, CrewMadeState::Changed);
        assert_eq!(row.changed_by, None);
    }
    shop.write("Invoice.pdf", "%PDF-1.7 one", 3);
    shop.watches();
    let row = shop.only("1");
    assert_eq!(
        (row.state, row.mark),
        (CrewMadeState::Here, first.mark),
        "it is again what the answer made"
    );
    // Nothing is new, so nobody is told.
    shop.told.lock().clear();
    shop.watches();
    assert!(shop.told.lock().is_empty());
}

#[test]
fn a_file_that_was_renamed_is_found_again_and_one_that_was_deleted_is_gone() {
    let shop = shop();
    shop.write("Prices.csv", "Gayo,95000", 0);
    shop.answers("1", 0, "`Prices.csv`");
    fs::remove_file(shop.path("Prices.csv")).unwrap();
    shop.write("old/Prices 2026.csv", "Gayo,95000", 1);
    shop.answers("2", 1, "I put it away.");
    let row = shop.only("1");
    assert_eq!(row.name, "Prices 2026.csv");
    assert_eq!(row.was_name.as_deref(), Some("Prices.csv"));
    assert_eq!(row.state, CrewMadeState::Here);
    let path = shop.path("old/Prices 2026.csv");
    assert_eq!(row.path.as_deref(), path.to_str());

    fs::remove_file(path).unwrap();
    shop.watches();
    assert_eq!(shop.only("1").state, CrewMadeState::Gone);
}

#[test]
fn a_file_on_a_disk_that_was_taken_out_is_away_until_it_is_back() {
    let shop = shop();
    let disk = shop.dir.path().canonicalize().unwrap().join("disk");
    let report = disk.join("Report.txt");
    write(&report, "All is well.", shop.began);
    let answer = format!("It is in `{}`.", report.display());
    shop.answers("1", 0, &answer);
    assert!(shop.only("1").elsewhere);
    let drawer = shop.dir.path().join("drawer");
    fs::rename(&disk, &drawer).unwrap();
    shop.watches();
    assert_eq!(shop.only("1").state, CrewMadeState::Away);
    fs::rename(&drawer, &disk).unwrap();
    shop.watches();
    assert_eq!(shop.only("1").state, CrewMadeState::Here);
}

/// Such a disk can hang: whoever looks there has the one gate, and the files in
/// the home folder have the other.
#[test]
fn a_look_elsewhere_and_one_at_home_do_not_wait_for_each_other() {
    let shop = shop();
    let hire = shop.hire("bima");
    let disk = shop.dir.path().canonicalize().unwrap().join("disk");
    let report = disk.join("Report.txt");
    write(&report, "All is well.", shop.began);
    let answer = format!("It is in `{}`.", report.display());
    shop.answers("1", 0, &answer);

    write(&report, "Nothing is.", shop.began + HOUR);
    let hangs = shop.store.made.gate_elsewhere(&hire);
    let hangs = hangs.lock();
    shop.write("Prices.csv", "Gayo,95000", 1);
    shop.answers("2", 1, "`Prices.csv`");
    assert_eq!(shop.names("2"), ["Prices.csv"]);
    assert_eq!(shop.only("1").state, CrewMadeState::Here, "nobody knows");
    drop(hangs);
    shop.answers("3", 2, "Good morning.");
    assert_eq!(shop.only("1").state, CrewMadeState::Changed);

    write(&report, "All is well.", shop.began);
    let looks = shop.store.made.gate(&hire);
    let looks = looks.lock();
    shop.watches();
    assert_eq!(shop.only("1").state, CrewMadeState::Here);
    drop(looks);
}

#[test]
fn many_files_in_one_folder_are_one_row() {
    let shop = shop();
    for n in 1..=5 {
        shop.write(&format!("Invoices/{n}.pdf"), "%PDF-1.7", 0);
    }
    shop.answers("1", 0, "They are in Invoices/.");
    let row = shop.only("1");
    assert_eq!((&*row.name, row.kind), ("Invoices", CrewMadeKind::Folder));
    assert_eq!((row.count, row.size), (Some(5), 40));
    fs::remove_dir_all(shop.path("Invoices")).unwrap();
    shop.watches();
    assert_eq!(shop.only("1").state, CrewMadeState::Gone);
}

#[test]
fn what_got_no_row_of_its_own_is_counted_in_one() {
    let shop = shop();
    let names = ["a.pdf", "b.pdf", "sub/c.pdf", "sub/d.pdf", "e.pdf"];
    for name in names {
        shop.write(name, name, 0);
    }
    let answer = names.map(|name| format!("`{name}`")).join(", ");
    shop.answers("1", 0, &answer);
    let rows = shop.under("1");
    assert_eq!(rows.len(), 4);
    let last = &rows[3];
    assert_eq!((last.kind, last.count), (CrewMadeKind::List, Some(2)));
    assert_eq!((&*last.name, &last.path), ("", &None));
}

#[test]
fn the_rows_of_a_member_who_was_let_go_stay_also_when_it_is_hired_again() {
    let shop = shop();
    shop.write("Invoice.pdf", "%PDF-1.7", 0);
    // The folder moves while the turn ends.
    let ended = shop.ended("bima", "1", 0, "`Invoice.pdf`");
    let hire = shop.hire("bima");
    let before = shop.path("Invoice.pdf");
    shop.look(&ended);
    shop.told.lock().clear();
    shop.store.let_go("bima").unwrap();
    let row = shop.only("1");
    let path = PathBuf::from(row.path.unwrap());
    assert!(
        path != before && path.is_file(),
        "it is told where it is now"
    );
    assert_eq!(files(&shop.told.lock()), 1);
    shop.store.look_at_made_by(&hire);
    assert_eq!(shop.only("1").state, CrewMadeState::Here);

    let late = Ended {
        from: CrewNoteFrom {
            turn_id: Some("2".into()),
            ..ended.from.clone()
        },
        ..ended
    };
    fs::write(path.with_file_name("Late.csv"), "Gayo,95000").unwrap();
    shop.look(&Ended {
        answer: "`Late.csv`".into(),
        ..late
    });
    assert_eq!(shop.names("2"), ["Late.csv"]);

    // The one who is hired anew, under the next id, has other files, also when
    // they are called so.
    let old = shop.only("1").path;
    let id = MemberId::parse("bima-2").unwrap();
    shop.store
        .upsert_member(test_member("bima-2"), None)
        .unwrap();
    let new = shop.hire("bima-2");
    shop.store
        .set_member_chat(&id, new.1, Some("bima-2"))
        .unwrap();
    let its = shop.store.homes().removable_home(&id).unwrap();
    let its = its.join("Invoice.pdf");
    write(&its, "%PDF-1.7", shop.began + 1_000);
    shop.look(&shop.ended("bima-2", "3", 0, "`Invoice.pdf`"));
    assert_eq!(shop.only("3").path.as_deref(), its.to_str());
    fs::remove_file(&its).unwrap();
    shop.store.look_at_made_by(&new);
    shop.store.look_at_made_by(&hire);
    assert_eq!(shop.only("3").state, CrewMadeState::Gone);
    let row = shop.only("1");
    assert_eq!((row.state, row.path), (CrewMadeState::Here, old));

    // Nobody knows of this one.
    let (homes, crew) = (shop.store.homes(), shop.store.state());
    let other = ("bima".to_string(), hire.1 + 1_000 * HOUR);
    assert!(!home_of(homes, &crew, &other).exists());
    let shop = shop.again();
    assert_eq!(shop.under("1").len(), 1);
}

#[test]
fn what_is_made_for_a_group_that_keeps_to_itself_is_shown_only_there() {
    let shop = shop();
    shop.group(true);
    shop.write("Flyer.pdf", "%PDF-1.7", 0);
    shop.look(&shop.ended("bima-shop", "1", 0, "`Flyer.pdf`"));
    assert_eq!(shop.only("1").only_in, ["shop"]);
    shop.told.lock().clear();
    shop.group(false);
    assert_eq!(shop.told.lock()[0].files[0].only_in, [""; 0]);
    shop.group(true);
    assert_eq!(shop.only("1").only_in, ["shop"]);

    let id = shop.only("1").id;
    shop.told.lock().clear();
    let late = shop.ended("bima-shop", "2", 1, "`Flyer.pdf`");
    shop.store.delete_group("shop").unwrap();
    assert_eq!(shop.told.lock()[0].removed, [id]);
    shop.write("Flyer.pdf", "%PDF-1.7 two", 1);
    shop.look(&late);
    assert!(shop.state().files.is_empty(), "nor what ends after that");
    assert!(shop.path("Flyer.pdf").is_file());
}

#[test]
fn a_file_that_two_name_in_one_group_turn_stands_under_the_first() {
    let shop = shop();
    shop.write("Flyer.pdf", "%PDF-1.7", 0);
    let asked = || Asked {
        group: Some("shop".into()),
        request: Some("message".into()),
        ..Asked::default()
    };
    shop.look_as(&shop.ended("bima-shop", "1", 0, "`Flyer.pdf`"), &asked());
    let answer = format!("Bima made `{}`.", shop.path("Flyer.pdf").display());
    let second = shop.ended("raka-shop", "2", 0, &answer);
    shop.look_as(&second, &asked());
    assert_eq!(shop.names("1"), ["Flyer.pdf"]);
    assert!(shop.under("2").is_empty());
    // Raka changed it, so it is Raka's too.
    shop.write("Flyer.pdf", "%PDF-1.7 with the price", 0);
    shop.look_as(&shop.ended("raka-shop", "3", 0, &answer), &asked());
    assert_eq!(shop.names("3"), ["Flyer.pdf"]);
    assert_eq!(shop.only("1").changed_by.as_deref(), Some("raka"));
}

#[tokio::test]
async fn a_file_that_one_row_finds_gone_is_gone_in_every_row() {
    use crate::crew::made::{hand_out, Wanted};
    let shop = shop();
    let answer = "Here is [the flyer](Flyer.pdf).";
    shop.write("Flyer.pdf", "%PDF-1.7", 0);
    shop.write("Menu.pdf", "%PDF-1.7 menu", 0);
    shop.answers(
        "1",
        0,
        "Here are [the flyer](Flyer.pdf) and [the menu](Menu.pdf).",
    );
    shop.write("Flyer.pdf", "%PDF-1.7 with the price", 1);
    shop.answers("2", 1, answer);
    fs::remove_file(shop.path("Flyer.pdf")).unwrap();

    let row = shop.only("2");
    let wanted = Wanted {
        id: row.id,
        item: None,
        mark: Some(row.mark),
        offset: 0,
        length: 100,
    };
    assert!(hand_out(&shop.store, wanted).await.is_err());
    assert_eq!(shop.only("2").state, CrewMadeState::Gone);
    let states = shop.under("1").into_iter().map(|row| (row.name, row.state));
    let gone = ("Flyer.pdf".to_string(), CrewMadeState::Gone);
    let here = ("Menu.pdf".to_string(), CrewMadeState::Here);
    assert_eq!(states.collect::<Vec<_>>(), [gone, here]);
}

/// Other programs write there too, so nothing is looked for: what counts is what
/// the answer names.
#[tokio::test]
async fn a_file_in_a_folder_of_the_user_has_a_row_when_the_answer_names_it() {
    use crate::crew::made::{hand_out, Handed, Wanted};
    let shop = shop();
    let folder = shop.dir.path().join("Invoices");
    let file = |name: &str, hour: u64| {
        let path = folder.join(name);
        write(&path, "Gayo", shop.began + hour * HOUR + 1_000);
        path
    };
    file("March.csv", 0);
    file("Other.csv", 0);
    let asked = |path: &Path| troupe_protocol::ws::CrewFolderAddPayload {
        member_id: "bima".to_string(),
        path: path.to_str().unwrap().to_string(),
        instead_of: None,
    };
    let added = shop.store.add_folder(asked(&folder)).await.unwrap();
    shop.answers("1", 0, "The totals are in [the list](March.csv).");
    let row = shop.only("1");
    assert_eq!((&*row.name, row.elsewhere), ("March.csv", true));
    let wanted = Wanted {
        id: row.id,
        item: None,
        mark: Some(row.mark),
        offset: 0,
        length: 100,
    };
    let Ok(Handed::Bytes(window)) = hand_out(&shop.store, wanted).await else {
        panic!("the file opens");
    };
    assert_eq!(window.bytes, b"Gayo");

    // In plain words only what a tool wrote.
    let mut ended = shop.ended("bima", "2", 1, "I wrote May.csv and June.csv.");
    ended.tools = vec![file("May.csv", 1)];
    file("June.csv", 1);
    shop.look(&ended);
    assert_eq!(shop.names("2"), ["May.csv"]);
    let mut silent = shop.ended("bima", "3", 2, "Done.");
    silent.tools = vec![file("July.csv", 2)];
    shop.look(&silent);
    assert!(shop.under("3").is_empty(), "nothing was named");

    let taken = troupe_protocol::ws::CrewFolderRemovePayload {
        member_id: "bima".to_string(),
        folder_id: added.folder_id.unwrap(),
        undone: false,
    };
    shop.store.remove_folder(&taken).unwrap();
    file("March.csv", 3);
    shop.answers("4", 3, "The totals are in [the list](March.csv).");
    assert!(
        shop.under("4").is_empty(),
        "it is no folder of Bima any more"
    );
}
