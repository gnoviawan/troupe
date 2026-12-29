use super::{LAST_WORD, Shown, Trouble, beginning, keeps, opens_in_own_app, shown};
use crate::chat_media::MAX_INLINE_RESOURCE_TEXT;

#[test]
fn the_ending_says_what_a_file_is_shown_as() {
    assert_eq!(shown("Invoice 0412.PDF"), Shown::Pdf);
    assert_eq!(shown("/home/bima/menu.jpeg"), Shown::Picture);
    assert_eq!(shown("prices.md"), Shown::Markdown);
    assert_eq!((shown("stock.CSV"), shown("stock.tsv")), (Shown::Table, Shown::Table));
    assert_eq!((shown("shop.html"), shown("shop.htm")), (Shown::Page, Shown::Page));
    for words in ["notes", "table.xyz", ".hidden", "csv"] {
        assert_eq!(shown(words), Shown::Text, "{words}");
    }
    for other in ["offer.docx", "clip.mp4", "logo.svg", "photos.zip", "kitchen.heic", "menu.avif"] {
        assert_eq!(shown(other), Shown::OtherApp, "{other}");
    }
}

#[test]
fn a_program_is_a_program_whatever_stands_before_or_after_its_ending() {
    for name in ["invoice.pdf.exe", "Setup.MSI", "invoice.pdf.exe. .", "go.sh", "report.py", "page.js", "start.fish"] {
        assert_eq!(shown(name), Shown::Program, "{name}");
        assert!(!opens_in_own_app(name), "{name}");
    }
}

#[test]
fn only_what_is_looked_at_opens_in_the_computers_own_app() {
    for name in ["a.pdf", "a.png", "a.docx", "a.csv", "a.txt", "a.epub", "a.aac", "a.tgz"] {
        assert!(opens_in_own_app(name), "{name}");
    }
    // Each of these can run something.
    for name in ["a.html", "a.svg", "a.py", "a.js", "a.xlsm", "a.xyz", "a"] {
        assert!(!opens_in_own_app(name), "{name}");
    }
    assert_eq!(shown("a.xlsm"), Shown::OtherApp);
}

#[test]
fn a_long_name_keeps_its_last_word_and_its_ending() {
    let end = |name: &str, most: usize| name.chars().skip(name.chars().count() - keeps(name, most)).collect::<String>();
    for (name, stays) in [
        ("Label Gayo Wine front.png", "front.png"),
        ("Prices for cafes in Bandung and Jakarta December 2026.xlsx", "2026.xlsx"),
        ("Promo Gayo Wine Saturday.png", "Saturday.png"),
        ("label-front.png", "front.png"),
        ("stock_of_december.csv", "december.csv"),
        ("invoice.0412.pdf", "0412.pdf"),
        ("Notes for the shop", "shop"),
        ("kopiarunika.example/weekend.png", "weekend.png"),
        ("kopiarunika.example/pictures/of the weekend.png", "weekend.png"),
        // Too long a word, and a name that is one word.
        ("Speisekarte für die schöne Außenterrasse.pdf", "asse.pdf"),
        ("Speisekarte.pdf", "arte.pdf"),
        ("a.b", "a.b"),
        ("", ""),
    ] {
        assert_eq!(end(name, LAST_WORD), stays, "{name}");
    }
    assert_eq!(end("Promo Gayo Wine Saturday.png", 9), "rday.png", "where there is less room");
    // It does not begin with a space, which would be a hole there.
    assert_eq!(end("Invoices of all cafes 123.pdf", 4), "123.pdf");
}

#[test]
fn a_long_text_shows_its_beginning_up_to_a_whole_line() {
    assert_eq!(beginning("Two lines\nof words"), ("Two lines\nof words", true));
    let line = "Ünf Säcke Kaffee\n";
    let long = line.repeat(MAX_INLINE_RESOURCE_TEXT / line.len() + 10);
    let (cut, all) = beginning(&long);
    assert!(!all);
    assert!(cut.len() <= MAX_INLINE_RESOURCE_TEXT);
    assert!(cut.ends_with("Kaffee"));
    // One line without an end is cut between two letters.
    let one_line = "ü".repeat(MAX_INLINE_RESOURCE_TEXT);
    let (cut, all) = beginning(&one_line);
    assert!(!all && cut.len() > MAX_INLINE_RESOURCE_TEXT - 4);
}

#[test]
fn what_the_computer_answers_becomes_words_a_person_knows() {
    let said = |code, message| Trouble::of(code, message).words(Some("Bima"));
    assert_eq!(said("FILE_TOO_LARGE", "x"), "This file is too big to bring here. It is in Bima's folder on your computer.");
    assert_eq!(said("READ_ERROR", "No such file or directory (os error 2)"), "This file is not in Bima's folder.");
    assert_eq!(said("BINARY_FILE", ""), "Troupe can't show this kind of file. It is in Bima's folder on your computer.");
    assert_eq!(Trouble::of("READ_ERROR", "Permission denied"), Trouble::Unread);
    assert_eq!(Trouble::of("NETWORK_ERROR", ""), Trouble::Offline);
    assert_eq!(Trouble::Missing.words(None), "This file is not there.");
}

#[test]
fn a_file_that_is_only_called_pdf_is_told_from_one_that_is() {
    assert_eq!(Trouble::of_pdf(b"%PDF-1.7 ..."), None);
    assert_eq!(Trouble::of_pdf(b"\xef\xbb\xbf%PDF-1.4"), None);
    assert_eq!(Trouble::of_pdf(b"MZ\x90\x00"), Some(Trouble::NotPdf));
    assert_eq!(Trouble::of_pdf(b""), Some(Trouble::NotPdf));
}

#[test]
fn what_the_host_saw_in_a_file_counts_more_than_its_name() {
    assert_eq!(Shown::told("picture", "file"), Shown::Picture);
    assert_eq!(Shown::told("picture", "Kitchen.HEIC"), Shown::OtherApp, "nothing here draws it");
    assert_eq!(Shown::told("program", "Invoice.pdf"), Shown::Program);
    assert_eq!(Shown::told("other", "Invoice.pdf"), Shown::OtherApp, "it is only called PDF");
    assert_eq!(Shown::told("table", "orders.csv"), Shown::Table);
    assert_eq!(Shown::told("page", "shop.html"), Shown::Page);
    assert_eq!(Shown::told("text", "shop.html"), Shown::Text, "it is only called a page");
    assert_eq!(Shown::told("table", "orders.xlsx"), Shown::OtherApp);
    assert_eq!(Shown::told("a word of a newer host", "notes.md"), Shown::Markdown);
}
