use super::{Effect, Event, Explorer, Listing, step};

fn rooted(root: &str) -> Explorer {
    let mut x = Explorer::default();
    step(&mut x, Event::Root(Some(root.into())));
    x
}

#[test]
fn saved_folders_under_the_root_open_and_list() {
    let mut x = rooted("/p");
    let saved = ["/p", "/p/src", "/p/src/ui", "/elsewhere", "/pp/x"].map(String::from);
    let fx = x.restore_open(&saved);
    assert_eq!(fx, [Effect::List("/p/src".into()), Effect::List("/p/src/ui".into())]);
    assert_eq!(x.open_dirs(), ["/p/src", "/p/src/ui"]);
    assert_eq!(x.listings.get("/p/src"), Some(&Listing::Loading));
}

#[test]
fn nothing_opens_without_a_root() {
    let mut x = Explorer::default();
    assert_eq!(x.restore_open(&["/p/src".to_owned()]), Vec::<Effect>::new());
    assert_eq!(x.open_dirs(), Vec::<String>::new());
}

#[test]
fn a_backslash_root_takes_its_saved_folders_in_its_spelling() {
    let mut x = rooted(r"C:\w\p");
    let fx = x.restore_open(&["C:/w/p/src".to_owned()]);
    assert_eq!(fx, [Effect::List(r"C:\w\p\src".into())]);
    assert_eq!(x.open_dirs(), ["C:/w/p/src"], "the record keeps `/`");
}
