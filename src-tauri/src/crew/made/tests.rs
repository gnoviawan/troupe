#![allow(clippy::unwrap_used)]
//! What stands under an answer, with real files. Their times are set: a turn
//! begins in an hour, so whatever a test writes and leaves alone is old.

use std::fs::{self, File};
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::acp::session::{PROTECTED_DIRS, PROTECTED_FILES};

struct Place {
    dir: tempfile::TempDir,
    home: PathBuf,
    since: u64,
}

impl Place {
    fn new() -> Self {
        // The usual name begins with a dot, which hides all that is in it.
        let dir = tempfile::Builder::new().prefix("crew").tempdir().unwrap();
        let home = dir.path().join("troupe/crew/bima");
        fs::create_dir_all(&home).unwrap();
        let since = crate::crew::store::now_ms() + 3_600_000;
        let home = home.canonicalize().unwrap();
        Self { dir, home, since }
    }

    fn old(&self, name: &str) -> PathBuf {
        let path = self.home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "Gayo 95000").unwrap();
        path
    }

    /// Writes `names`, with commas between them, `after` ms after the turn began.
    fn write(&self, names: &str, after: i64) {
        for name in names.split(", ") {
            let at = Duration::from_millis(self.since.saturating_add_signed(after));
            let file = File::options().write(true).open(self.old(name)).unwrap();
            file.set_modified(UNIX_EPOCH + at).unwrap();
        }
    }

    fn turn<'a>(&'a self, answer: &'a str) -> Turn<'a> {
        Turn {
            home: &self.home,
            home_is_also: &[],
            since: self.since,
            job_since: None,
            now: self.since + 60_000,
            answer,
            proofs: &[],
            tools: &[],
            folders: &[],
            is_alone: true,
            follows_others: false,
        }
    }

    fn under(&self, answer: &str) -> String {
        rows(&self.turn(answer))
    }
}

/// `a.pdf, Photos/ 20, +8`
fn rows(turn: &Turn) -> String {
    let made = made(turn);
    let row = |row: &Row| match row {
        Row::File(Stamped { path, below, .. }) => {
            below.as_ref().unwrap_or(path).display().to_string()
        }
        Row::Folder { below, files } => format!("{}/ {}", below.display(), files.len()),
    };
    let more = (!made.more.is_empty()).then(|| format!("+{}", made.more.len()));
    let rows: Vec<String> = made.rows.iter().map(row).chain(more).collect();
    rows.join(", ").replace('\\', "/")
}

fn many(count: usize, name: impl Fn(usize) -> String) -> String {
    (1..=count).map(name).collect::<Vec<_>>().join(", ")
}

/// The files of a turn | its answer | what stands under it.
const TABLE: &str = r#"
Invoice 0412.pdf, notes.txt | It is ready: Invoice 0412.pdf. | Invoice 0412.pdf
send.py, notes.txt | Run `send.py`. | notes.txt, send.py
a.pdf, b.pdf | First b.pdf, then a.pdf | b.pdf, a.pdf
Faktur Pak Budi.pdf, x.csv | Faktur Pak Budi.pdf sudah siap ya. | Faktur Pak Budi.pdf
0412.pdf, x.csv | 发票0412.pdf已完成 | 0412.pdf
Rechnung.pdf, x.csv | Die Rechnung.pdf-Datei ist da | Rechnung.pdf
Invoice (2).pdf, x.csv | [It](Invoice%20(2).pdf "It") is here | Invoice (2).pdf
out/My plan.md, x.csv | [It](My%20plan.md#prices) is here | out/My plan.md
Old a.pdf, a.pdf, a.csv | Old a.pdf is what you wanted | Old a.pdf, +1
new/a.pdf, old/a.pdf, new/b.pdf | It is `old\a.pdf` | old/a.pdf, +1
a.pdf, old/a.pdf | It is a.pdf | a.pdf, +1
Invoices/1.pdf, Invoices/2.pdf, x.csv | They are in Invoices | Invoices/1.pdf, Invoices/2.pdf
a.pdf, b.csv, c.png, d.css | I made what you asked for | a.pdf, b.csv, c.png
a.txt, b.csv, c.png, d.pdf | I made what you asked for | b.csv, c.png, d.pdf, +1
a.txt, b.txt, c.txt, d.pdf | I made what you asked for | d.pdf, +3
a.md, b.txt, c.html, d.md | I made what you asked for | a.md, b.txt, c.html, +1
out/1.js, out/2.json, lock | I made what you asked for |
contract.docx, contract.pdf, notes.txt | It is contract.docx | contract.docx, contract.pdf
logo-v1.png, logo-v2.png, logo-v12.png, x.csv | I like logo-v2.png | logo-v2.png, logo-v1.png, logo-v12.png
logo.png, Logo (2).png, logo-3.png | I like logo.png | logo.png, Logo (2).png, logo-3.png
menu-1.html, menu-2.html, menu-3.html | I like menu-2.html | menu-2.html, menu-1.html, menu-3.html
posts/mon.png, posts/tue.png, posts/wed.png, x.csv | I like posts/mon.png | posts/mon.png, +2
mail-budi.txt, mail-sari.txt, x.csv | Begin with mail-sari.txt | mail-sari.txt, +1
Umsatz.xlsx, umsatz.png, old/umsatz.pdf | Die Tabelle ist Umsatz.xlsx | Umsatz.xlsx, umsatz.png
offer.pdf, offer.html, offer.md | offer.pdf is ready | offer.pdf
index.html, style.css, app.js | index.html, with style.css and app.js | index.html, +2
make.py, offer.pdf, notes.txt | make.py wrote the offer | offer.pdf, +2
make.py, offer.md | make.py wrote the offer | offer.md, make.py
make.py, offer.pdf | make.py wrote offer.pdf | offer.pdf, +1
a.pdf, b.pdf | It looks like https://shop.id/a.pdf | a.pdf, b.pdf
chart.png | ![Prices](chart.png) |
chart.png, a.csv | ![Prices](chart.png) from [a.csv](a.csv) | a.csv
"#;

#[test]
fn an_answer_has_the_rows_a_person_would_look_for() {
    let check = |files: &str, answer: &str, expected: &str| {
        let place = Place::new();
        place.write(files, 1_000);
        assert_eq!(place.under(answer), expected, "{files} | {answer}");
    };
    for line in TABLE.trim().lines() {
        let mut parts = line.split('|').map(str::trim);
        let mut next = || parts.next().unwrap();
        check(next(), next(), next());
    }
    let eight = many(8, |n| format!("{n}.pdf"));
    check(&eight, &eight, "1.pdf, 2.pdf, 3.pdf, +5");
    let invoices = many(11, |n| format!("Invoices/{n}.pdf"));
    check(&invoices, "All eleven are in Invoices", "Invoices/ 11");
    check(&invoices, &invoices, "Invoices/ 11");
    check(&invoices, "1.pdf to 11.pdf are in Invoices", "Invoices/ 11");
    let posts = many(5, |n| format!("ig-{n}.png"));
    check(&posts, "Five pictures", "ig-1.png, ig-2.png, ig-3.png, +2");
    check(&posts, "ig-4.png first", "ig-4.png, ig-1.png, ig-2.png, +2");
    let photos = many(20, |n| format!("Photos/{n}.png"));
    check(&photos, "![](Photos/1.png) ![](Photos/2.png)", "Photos/ 20");
    check(
        &photos,
        "I like 1.png, 4.png, 9.png and 12.png",
        "Photos/ 20",
    );
    check("a.pdf, b.pdf", "```\na.pdf\n```", "a.pdf, b.pdf");
}

#[test]
fn only_what_was_written_since_the_turn_began_counts() {
    let place = Place::new();
    place.old("read.pdf");
    place.write("before.pdf", -2_500);
    place.write("ahead.pdf", 10 * 3_600_000);
    File::create(place.home.join("empty.pdf")).unwrap();
    assert_eq!(place.under("read.pdf before.pdf ahead.pdf empty.pdf"), "");
    // A disk that knows only every second one.
    place.write("a.pdf", -1_500);
    assert_eq!(place.under(""), "a.pdf");
}

/// It may be of a group that keeps to itself, and from here it could go to a
/// phone.
#[test]
fn a_file_from_right_before_the_turn_counts_only_by_name_when_others_worked() {
    let place = Place::new();
    place.write("Books/year.pdf, Books/tax.pdf", -1_500);
    place.write("Books/menu.pdf", 1_000);
    let mut turn = place.turn("They are in Books");
    assert_eq!(rows(&turn), "Books/menu.pdf, Books/tax.pdf, Books/year.pdf");
    turn.follows_others = true;
    assert_eq!(rows(&turn), "Books/menu.pdf");
    turn.answer = "Done.";
    assert_eq!(rows(&turn), "Books/menu.pdf");
    turn.answer = "It is `Books/year.pdf`";
    assert_eq!(rows(&turn), "Books/year.pdf, +1");
}

#[test]
fn a_file_with_an_old_date_that_came_in_the_turn_counts() {
    let place = Place::new();
    place.write("photo.png", -9 * 3_600_000);
    let mut turn = place.turn("");
    (turn.since, turn.now) = (place.since - 3_600_000, place.since);
    let made = made(&turn);
    assert!(matches!(&made.rows[..], [Row::File(file)] if file.how == How::New));
}

#[test]
fn the_last_answer_of_a_job_can_name_what_an_earlier_round_made() {
    let place = Place::new();
    place.write("round two.pdf, other.pdf", -60_000);
    let proofs = ["`other.pdf`".to_string()];
    let mut turn = place.turn("All done, see round two.pdf");
    turn.job_since = Some(place.since - 120_000);
    assert_eq!(rows(&turn), "round two.pdf");
    turn.proofs = &proofs;
    assert_eq!(rows(&turn), "round two.pdf, other.pdf");
    turn.proofs = &[];
    turn.answer = "All done";
    assert_eq!(rows(&turn), "");
}

#[test]
fn of_two_chats_at_once_only_what_is_surely_of_this_one_counts() {
    let place = Place::new();
    place.write("mine.pdf, theirs.pdf", 1_000);
    let tools = [place.home.join("mine.pdf")];
    let mut turn = place.turn("Done.");
    turn.is_alone = false;
    assert_eq!(rows(&turn), "");
    turn.tools = &tools;
    assert_eq!(rows(&turn), "mine.pdf");
}

#[cfg(unix)]
#[test]
fn a_file_elsewhere_counts_when_it_is_named_whole() {
    let place = Place::new();
    let top = place.dir.path().canonicalize().unwrap();
    let path = |name: &str| top.join(name).display().to_string();
    let (desk, ninas) = (path("desk/a.pdf"), path("troupe/crew/nina/a.pdf"));
    let closed = [
        "desk/.keys/a.pdf",
        "troupe/a.pdf",
        "troupe/crew/nina/ROLE.md",
        "troupe/crew/nina/id_rsa",
        "desk/shop.pem",
    ]
    .map(path);
    place.write(&format!("{desk}, {ninas}, {}", closed.join(", ")), 1_000);
    assert_eq!(place.under(&format!("It is at {desk}.")), desk);
    assert_eq!(place.under(&format!("Nina made `{ninas}`")), ninas);
    assert_eq!(place.under(&closed.join("\n")), "");
    let link = |to: &str, name: &str| std::os::unix::fs::symlink(to, place.home.join(name));
    link(&path("desk"), "way").unwrap();
    link(&desk, "link.pdf").unwrap();
    assert_eq!(place.under("`way/a.pdf` and `link.pdf`"), "");
}

#[test]
fn in_a_huge_folder_only_what_is_named_counts() {
    let place = Place::new();
    place.old("all/0");
    for n in 1..5_000 {
        File::create(place.home.join(format!("all/{n}"))).unwrap();
    }
    place.write("Invoice.pdf", 1_000);
    assert_eq!(place.under("Done."), "");
    assert_eq!(place.under("`Invoice.pdf` is ready"), "Invoice.pdf");
}

#[test]
fn what_is_not_the_members_work_is_never_a_row() {
    let place = Place::new();
    let names = PROTECTED_DIRS.map(|dir| format!("{dir}/a.pdf")).join(", ");
    let own = "MEMORY.md, skills/a.md, phone/a.png, groups/g/files/a.pdf";
    let parts = "node_modules/a.pdf, ~$a.docx, a.pdf.part";
    let keys = "id_rsa, keys/shop.pem, Shop.KDBX, credentials.json";
    let names = format!(
        "{names}, {}, {own}, {parts}, {keys}",
        PROTECTED_FILES.join(", ")
    );
    place.write(&names, 1_000);
    assert_eq!(place.under(&names), "");
    let longest = "é".repeat(125) + ".pdf";
    place.write(&longest, 1_000);
    assert_eq!(place.under(&names), longest);
}

#[test]
fn a_file_is_what_its_bytes_say() {
    let zip = b"PK\x03\x04\x14\0";
    let check = |name: &str, head: &[u8], kind, fits| {
        assert_eq!(told(name, head), Told { kind, fits }, "{name:?}");
    };
    check("a.pdf", b"%PDF-1.7", Kind::Pdf, true);
    check("a.xlsx", zip, Kind::Table, true);
    check("a.svg", b"<svg width=\"1\"></svg>", Kind::Drawing, true);
    check("a.png", b"\x89PNG\r\n\x1a\n\0", Kind::Picture, true);
    check("a.heic", b"\0\0\0\x18ftypheic", Kind::Picture, true);
    check("a.mp4", b"\0\0\0\x18ftypisom", Kind::Video, true);
    check("README", b"Hello", Kind::Text, true);
    // Letters of two bytes, and no mark that says so.
    let wide = b"N\0a\0m\0e\0;\0B\0a\0g\0s\0";
    check("orders.csv", wide, Kind::Table, true);
    check("orders.txt", wide, Kind::Text, true);
    check("a.pdf", zip, Kind::Packed, false);
    check("a.png", b"<html>", Kind::Text, false);
    check("a.pdf", b"MZ\x90\0\x03\0", Kind::Program, false);
    check("run", b"#!/bin/sh", Kind::Program, true);
    check("start.fish", b"echo Hello", Kind::Program, true);
    check("clean up.wsh", b"[ScriptFile]", Kind::Program, true);
    // A mark that nobody sees hides the ending.
    check("a.pdf.exe\u{200b}", b"%PDF-1.7", Kind::Program, true);
}
