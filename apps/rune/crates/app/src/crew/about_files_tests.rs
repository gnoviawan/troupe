use super::{Opens, capital, opens};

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
