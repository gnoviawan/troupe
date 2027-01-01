#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What proves a part of a job, and what does not.

use std::fs;

use super::*;

/// The home folder of a member, `home` in a folder with other files.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("home")).unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join("home").join(name)
    }

    fn write(&self, name: &str) {
        fs::write(self.path(name), "Gayo 95000").unwrap();
    }

    fn judge_since(&self, proof: &str, since: u64) -> Judged {
        let home = self.path("");
        let home = home.canonicalize().unwrap();
        let look = Look {
            home: &home,
            home_is_also: &[self.path(""), PathBuf::from("~/crew/ana")],
            since,
            is_opened: |address: &str| address.starts_with("opened.example"),
        };
        look.judge(proof)
    }

    fn judge(&self, proof: &str) -> Judged {
        self.judge_since(proof, 0)
    }
}

#[test]
fn a_file_in_the_home_folder_is_a_proof_however_it_is_written() {
    let home = Home::new();
    home.write("prices.csv");
    home.write("Price list.csv");
    let whole = home.path("prices.csv");
    for proof in [
        "prices.csv",
        "`./prices.csv`",
        "[the list](prices.csv)",
        "prices.csv:12",
        "Price list.csv",
        "~/crew/ana/prices.csv",
        whole.to_str().unwrap(),
        &format!("file://{}", whole.display()),
    ] {
        assert_eq!(home.judge(proof), Judged::Seen, "{proof}");
    }
}

#[test]
fn a_file_that_is_not_there_or_empty_is_a_hard_no() {
    let home = Home::new();
    fs::write(home.path("empty.csv"), "").unwrap();
    let whole = home.path("no such list.csv");
    for proof in [
        "none.csv",
        "lists/none.csv",
        "empty.csv",
        whole.to_str().unwrap(),
    ] {
        assert_eq!(home.judge(proof), Judged::NotThere, "{proof}");
    }
    assert_eq!(Judged::NotThere.found(), CrewWorkFound::Missing);
}

#[test]
fn a_file_from_before_the_job_is_not_checked() {
    let home = Home::new();
    home.write("prices.csv");
    let in_an_hour = crate::crew::store::now_ms() + 3_600_000;
    assert_eq!(
        home.judge_since("prices.csv", in_an_hour),
        Judged::Unchecked
    );
}

/// A part must not be able to ask whether the user has a certain file.
#[test]
fn of_a_file_outside_the_home_folder_the_host_says_nothing() {
    let home = Home::new();
    let private = home.dir.path().join("private.csv");
    fs::write(&private, "mine").unwrap();
    let missing = home.dir.path().join("missing.csv");
    for proof in [
        "../private.csv",
        "../missing.csv",
        "~/private.csv",
        private.to_str().unwrap(),
        missing.to_str().unwrap(),
        "/etc/passwd",
    ] {
        assert_eq!(home.judge(proof), Judged::Unchecked, "{proof}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_on_the_disk_is_not_followed() {
    let home = Home::new();
    let private = home.dir.path().join("private");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("list.csv"), "mine").unwrap();
    std::os::unix::fs::symlink(&private, home.path("way")).unwrap();
    std::os::unix::fs::symlink(private.join("list.csv"), home.path("list.csv")).unwrap();
    for proof in ["list.csv", "way/list.csv", "way/missing.csv"] {
        assert_eq!(home.judge(proof), Judged::Unchecked, "{proof}");
    }
}

#[test]
fn links_are_a_proof_when_a_tool_opened_all_of_them() {
    let home = Home::new();
    let judge = |proof| home.judge(proof);
    assert_eq!(judge("https://opened.example/prices"), Judged::Seen);
    for proof in [
        "https://made-up.example",
        "https://opened.example and https://made-up.example",
    ] {
        assert_eq!(judge(proof), Judged::NotOpened, "{proof}");
    }
    assert_eq!(Judged::NotOpened.found(), CrewWorkFound::Unchecked);
}

/// Words that nobody can check are shown as the member's word, not as proven,
/// and not as wrong either.
#[test]
fn words_prove_nothing_and_are_no_missing_file() {
    let home = Home::new();
    for proof in [
        "",
        "It is in my reply.",
        "in the table, row 3",
        "gayo.com",
        "Rp 95.000",
        "v1.2",
        "done",
        ".",
        "/",
        "~",
    ] {
        assert_eq!(home.judge(proof), Judged::Unchecked, "{proof}");
    }
}
