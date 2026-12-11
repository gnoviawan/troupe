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

/// Another project on the same folder shows its own saved folders, not the last one's.
#[test]
fn restoring_replaces_the_folders_already_open() {
    let mut x = rooted("/p");
    x.restore_open(&["/p/a".to_owned()]);
    x.restore_open(&["/p/b".to_owned()]);
    assert_eq!(x.open_dirs(), ["/p/b"]);
    x.restore_open(&[]);
    assert_eq!(x.open_dirs(), Vec::<String>::new());
}

#[test]
fn a_project_at_the_filesystem_root_opens_its_folders() {
    let mut x = rooted("/");
    let fx = x.restore_open(&["/tmp".to_owned(), "/".to_owned()]);
    assert_eq!(fx, [Effect::List("/tmp".into())]);
    let mut x = rooted(r"C:\");
    assert_eq!(x.restore_open(&["C:/src".to_owned()]), [Effect::List(r"C:\src".into())]);
}
