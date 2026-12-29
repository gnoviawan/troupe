use super::{Opens, capital, opens, opens_in_crew};

#[test]
fn in_crew_a_file_opens_over_the_page_and_a_program_does_not_open() {
    for name in ["Reply templates.md", "orders.csv", "Invoice.PDF", "shop.png", "notes", "page.html"] {
        assert_eq!((opens_in_crew(name, false, true), opens_in_crew(name, false, false)), (Opens::Here, Opens::Here), "{name}");
    }
    assert_eq!(opens_in_crew("Price list.xlsx", false, true), Opens::Outside);
    assert_eq!(opens_in_crew("Price list.xlsx", false, false), Opens::Not("Troupe can't show this kind of file"));
    // Its bytes can be had, so the viewer keeps a copy.
    assert_eq!(opens_in_crew("shop.mp4", false, false), Opens::Here);
    // The computer's own app for it is a browser, which could run what is in it.
    assert_eq!(opens_in_crew("logo.svg", false, true), Opens::Here);
    for here in [true, false] {
        assert!(matches!(opens_in_crew("invoice.pdf.exe", false, here), Opens::Not(_)));
    }
    assert_eq!(opens_in_crew("Photos", true, true), Opens::Shown);
}

#[test]
fn a_file_opens_where_it_can_be_shown() {
    for name in ["Reply templates.md", "orders.csv", "Invoice.PDF", "shop.png", "notes", "v1.2 plan.txt"] {
        assert_eq!((opens(name, false, true), opens(name, false, false)), (Opens::InCode, Opens::InCode), "{name}");
    }
    for name in ["Price list.xlsx", "Letter.DOCX", "photos.zip", "call.m4a"] {
        assert_eq!(opens(name, false, true), Opens::Outside, "{name}");
        assert_eq!(opens(name, false, false), Opens::Not("Troupe can't show this kind of file"), "{name}");
    }
    assert_eq!(opens("Photos", true, true), Opens::Shown);
    assert_eq!(opens("Photos.zip", true, false), Opens::Not("opens only in the app on your computer"));
}

#[test]
fn a_line_starts_with_a_capital() {
    assert_eq!(capital("changed today"), "Changed today");
    assert_eq!(capital(""), "");
}
