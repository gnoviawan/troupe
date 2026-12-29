//! A web page and a csv in the viewer.

use super::*;

const ALONE: &str = "/html-preview/alone";
const TABLE: &str = "Customer;Bags;Note\nPak Budi;14;=1+2\nKedai Senja;128;\n";

fn made(name: &str) -> Handed {
    Handed::of(&row("9a"), name)
}

/// A web page that Mia made, open, and what the computer said to the question for its address.
fn web_page(size: (f32, f32), answer: Result<Value, HttpError>) -> Runtime<State> {
    let mut rt = runtime_with(about(), size);
    update(&mut rt, |s| s.view_file(made("Shop.html")));
    assert_eq!((fetched(&rt, ALONE), fetched(&rt, &row("9a").key())), (1, 0), "no word of it is read to be shown");
    answers(&mut rt, Ask::Page, answer);
    rt
}

fn at(path: &str) -> Result<Value, HttpError> {
    Ok(json!({"path": path}))
}

/// The csv of a group with `words` in it.
fn table(size: (f32, f32), words: &str) -> Runtime<State> {
    let mut rt = runtime_with(group("orders.csv"), size);
    rt.settle_all();
    tap(&mut rt, "crew-file-f1");
    reads(&mut rt, &group_files::key("shop-team", "f1"), Ok(words.as_bytes().to_vec()));
    rt
}

/// Where these very words stand.
fn place(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("{words} is not there")).rect
}

#[test]
fn a_web_page_opens_in_the_browser_under_its_own_address() {
    for size in [DESKTOP, PHONE] {
        let mut rt = web_page(size, at("/preview/alone/0a/"));
        assert!(says(&rt, "fonts and pictures from there stay away"), "{size:?}");
        assert!(rt.take_url_requests().is_empty(), "nothing opens by itself");
        tap(&mut rt, "crew-viewer-browser");
        assert_eq!(rt.take_url_requests(), ["http://127.0.0.1:9/preview/alone/0a/".to_owned()], "{size:?}");

        // It is asked for anew before the old one ends, and nobody sees that.
        tick(&mut rt, 1_000.0);
        assert_eq!(fetched(&rt, ALONE), 2);
        assert!(present(&rt, "crew-viewer-browser"));
        answers(&mut rt, Ask::Page, at("/preview/alone/0b/"));
        tap(&mut rt, "crew-viewer-browser");
        assert_eq!(rt.take_url_requests(), ["http://127.0.0.1:9/preview/alone/0b/".to_owned()], "{size:?}");
    }
}

#[test]
fn an_older_computer_shows_a_web_page_as_its_words() {
    let mut rt = web_page(PHONE, Err(HttpError::Network("HTTP 405".into())));
    reads(&mut rt, &row("9a").key(), Ok(b"<h1>Kopi Arunika</h1>".to_vec()));
    assert!(says(&rt, "<h1>Kopi Arunika</h1>") && !present(&rt, "crew-viewer-browser"));
}

#[test]
fn only_a_page_that_a_teammate_made_goes_to_the_browser() {
    let mut rt = runtime_with(group("shop.html"), PHONE);
    rt.settle_all();
    tap(&mut rt, "crew-file-f1");
    reads(&mut rt, &group_files::key("shop-team", "f1"), Ok(b"<h1>Kopi Arunika</h1>".to_vec()));
    assert!(says(&rt, "<h1>Kopi Arunika</h1>") && fetched(&rt, ALONE) == 0);
}

#[test]
fn a_web_page_that_can_t_open_says_why_and_can_still_be_kept() {
    let rt = web_page(PHONE, Err(refused("FILE_TOO_LARGE", "")));
    assert!(says(&rt, "This file is too long to show here.") && present(&rt, "crew-viewer-save"));

    let mut rt = runtime_with(about(), PHONE);
    update(&mut rt, |s| s.view_file(Handed { size: Some(11 * 1024 * 1024), ..made("Shop.html") }));
    assert!(says(&rt, "This file is too long to show here.") && fetched(&rt, ALONE) == 0);

    // A computer whose own address has a form that a browser can't hold the page to gives none.
    let rt = web_page(PHONE, Err(refused("UNSUPPORTED_MEDIA", "")));
    assert!(says(&rt, "This web page can't open from here.") && present(&rt, "crew-viewer-save"));

    // A browser can't sign in at the relay as the app does.
    let mut far = about();
    far.session.server = "https://connect.usetroupe.dev/v1/relay/B".into();
    let mut rt = runtime_with(far, PHONE);
    update(&mut rt, |s| s.view_file(made("Shop.html")));
    assert!(says(&rt, "This web page can't open from here.") && present(&rt, "crew-viewer-save") && fetched(&rt, ALONE) == 0);
}

#[test]
fn a_web_page_that_changed_or_went_does_not_open_as_it_was() {
    let mut rt = web_page(PHONE, at("/preview/alone/0a/"));
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(Handed::of(&row("9b"), "Shop.html"))));
    tap(&mut rt, "crew-viewer-browser");
    assert!(rt.take_url_requests().is_empty() && says(&rt, "This file has changed since you opened it."));
    tap(&mut rt, "crew-viewer-show-new");
    answers(&mut rt, Ask::Page, at("/preview/alone/0b/"));
    tap(&mut rt, "crew-viewer-browser");
    assert_eq!(rt.take_url_requests(), ["http://127.0.0.1:9/preview/alone/0b/".to_owned()]);

    update(&mut rt, |s| s.viewed_file_changed(&row("9b"), None));
    assert!(says(&rt, "This file is not there.") && !present(&rt, "crew-viewer-browser"));
}

#[test]
fn a_csv_is_a_table_with_its_numbers_to_the_right() {
    for size in [DESKTOP, PHONE] {
        let rt = table(size, TABLE);
        let end = |words: &str| place(&rt, words)[0] + place(&rt, words)[2];
        assert!((end("Bags") - end("14")).abs() < 1.0 && (end("14") - end("128")).abs() < 1.0, "{size:?}");
        assert!((place(&rt, "Customer")[0] - place(&rt, "Kedai Senja")[0]).abs() < 1.0, "{size:?}");
        assert!(says(&rt, "=1+2"), "nothing is worked out");
        assert!(!says(&rt, "Save a copy to see all"));
    }
}

/// Half a date or half a sum says nothing.
#[test]
fn a_date_and_a_sum_are_whole() {
    let lines = [["2026-11-11", "1.111.000", "before 10:00"], ["2026-04-08", "4.840.000", "iiiiiiiiiiii"], ["2026-04-09", "-", "WWMMWWMM"]];
    let words: String = lines.iter().map(|line| line.join(";") + "\n").collect();
    for size in [DESKTOP, PHONE] {
        let rt = table(size, &format!("Date;Total (Rp);Note\n{words}"));
        for words in lines.iter().flatten().chain(&["Date", "Total (Rp)", "Note"]) {
            let all = rt.elements();
            let found = all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(*words)).unwrap_or_else(|| panic!("{words} is not there"));
            assert!(!found.text_cut, "{words} at {size:?}: {:?}", found.rect);
        }
    }
}

#[test]
fn a_long_csv_keeps_its_head_and_says_how_long_it_is() {
    let lines: String = (1..4120).map(|n| format!("Kopi {n};{n}\n")).collect();
    for size in [DESKTOP, PHONE] {
        let mut rt = table(size, &format!("Customer;Bags\n{lines}"));
        assert!(says(&rt, "Save a copy to see all 4,120 lines."), "{size:?}");
        let head = place(&rt, "Customer");
        for _ in 0..20 {
            rt.wheel(size.0 / 2.0, size.1 / 2.0, -600.0);
            rest(&mut rt);
        }
        assert!(says(&rt, "Kopi 199") && !says(&rt, "Kopi 200"), "{size:?}");
        assert_eq!(place(&rt, "Customer"), head, "{size:?}");
    }
}

#[test]
fn a_csv_in_letters_nobody_can_be_sure_of_is_text_and_its_copy_is_the_file() {
    let mut rt = runtime_with(about(), PHONE);
    let key = row("9a").key();
    update(&mut rt, |s| s.view_file(made("orders.csv")));
    reads(&mut rt, &key, Ok(b"Name;Bags\nCaf\xe9;4\n".to_vec()));
    assert!(says(&rt, "Caf\u{fffd};4") && says(&rt, "Some letters can't be read here."));
    tap(&mut rt, "crew-viewer-save");
    assert_eq!(fetched(&rt, &key), 2, "what is on screen is not what is in the file");
}

#[test]
fn a_text_in_other_letters_opens_and_says_which_of_them_are_lost() {
    let wide = |mark: &[u8]| [mark, &"Grüße an Pak Budi".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()].concat();
    let table = [(wide(&[0xff, 0xfe]), "Grüße an Pak Budi", false), (wide(&[]), "Grüße an Pak Budi", false), (b"Gr\xfc\xdfe an Pak Budi".to_vec(), "e an Pak Budi", true)];
    for name in ["Notes.txt", "Notes.md", "Shop.html"] {
        for (n, (bytes, words, is_lost)) in table.iter().enumerate() {
            let mut rt = runtime_with(group(name), PHONE);
            rt.settle_all();
            tap(&mut rt, "crew-file-f1");
            reads(&mut rt, &group_files::key("shop-team", "f1"), Ok(bytes.clone()));
            assert!(says(&rt, words), "text {n}");
            assert_eq!(present(&rt, "crew-viewer-lost"), *is_lost, "text {n}");
        }
    }
}
