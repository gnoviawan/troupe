use super::EditorImages;

const FILE: &str = "/root/game/docs/workflow.md";

fn store() -> std::rc::Rc<EditorImages> {
    let store = EditorImages::new(std::sync::Arc::new(|| {}));
    store.set_root(Some("/root/game".into()));
    store
}

#[test]
fn a_local_image_is_read_once_per_path_and_then_shows() {
    let store = store();
    assert!(store.get(FILE, "assets/guide.png").is_none());
    assert!(store.get(FILE, "./assets/guide.png").is_none());
    assert_eq!(store.take_wanted(), vec!["/root/game/docs/assets/guide.png".to_owned()]);
    // While it reads, asking again starts no second read.
    assert!(store.get(FILE, "assets/guide.png").is_none());
    assert!(store.take_wanted().is_empty());
    assert!(store.loaded("/root/game/docs/assets/guide.png", Some(vec![0x89, b'P', b'N', b'G'])));
    assert!(store.get(FILE, "assets/guide.png").is_some(), "the read bytes became a picture");
}

#[test]
fn a_refused_read_stays_broken_without_asking_again() {
    let store = store();
    store.get(FILE, "missing.png");
    store.take_wanted();
    assert!(store.loaded("/root/game/docs/missing.png", None));
    assert!(store.get(FILE, "missing.png").is_none());
    assert!(store.take_wanted().is_empty());
}

#[test]
fn reads_it_did_not_start_are_not_its_own() {
    let store = store();
    assert!(!store.loaded("/root/game/docs/shot.png", Some(Vec::new())));
}

#[test]
fn images_outside_the_project_and_web_images_are_never_read() {
    let store = store();
    assert!(store.get(FILE, "../../etc/x.png").is_none());
    assert!(store.get(FILE, "/etc/passwd").is_none());
    assert!(store.get(FILE, "https://img.example/a.png").is_none());
    assert!(store.take_wanted().is_empty());
    store.set_root(None);
    assert!(store.get(FILE, "assets/a.png").is_none());
    assert!(store.take_wanted().is_empty());
}

#[test]
fn a_data_image_decodes_in_process() {
    let store = store();
    assert!(store.get(FILE, "data:image/png;base64,iVBORw0KGgo=").is_some());
    assert!(store.take_wanted().is_empty());
}

#[test]
fn a_saved_or_changed_file_and_every_refused_read_are_read_again() {
    let store = store();
    store.get(FILE, "a.png");
    store.get(FILE, "b.png");
    store.get(FILE, "img/c.png");
    store.get(FILE, "gone.png");
    store.take_wanted();
    assert!(store.loaded("/root/game/docs/a.png", Some(vec![1])));
    assert!(store.loaded("/root/game/docs/b.png", Some(vec![2])));
    assert!(store.loaded("/root/game/docs/img/c.png", Some(vec![3])));
    assert!(store.loaded("/root/game/docs/gone.png", None));

    store.forget("/root/game/docs/a.png");
    store.get(FILE, "a.png");
    store.get(FILE, "b.png");
    store.get(FILE, "gone.png");
    assert_eq!(
        store.take_wanted(),
        vec!["/root/game/docs/a.png".to_owned(), "/root/game/docs/gone.png".to_owned()],
        "the changed file and the refused read go again; b.png stays cached"
    );
    // A folder renamed or deleted drops what sat under it.
    store.forget("/root/game/docs/img");
    store.get(FILE, "img/c.png");
    assert_eq!(store.take_wanted(), vec!["/root/game/docs/img/c.png".to_owned()]);
}

#[test]
fn a_read_that_was_on_its_way_when_the_file_changed_is_dropped_and_read_again() {
    let store = store();
    store.get(FILE, "a.png");
    assert_eq!(store.take_wanted(), vec!["/root/game/docs/a.png".to_owned()]);
    store.forget("/root/game/docs/a.png");
    assert!(store.loaded("/root/game/docs/a.png", Some(vec![1])), "still this store's read");
    assert!(store.get(FILE, "a.png").is_none(), "the old bytes were not kept");
    assert_eq!(store.take_wanted(), vec!["/root/game/docs/a.png".to_owned()]);
    assert!(store.loaded("/root/game/docs/a.png", Some(vec![2])));
    assert!(store.get(FILE, "a.png").is_some());
}

#[test]
fn two_svg_previews_stay_alive_together() {
    let store = store();
    let a = r#"<svg width="10" height="10"></svg>"#;
    let b = r#"<svg width="20" height="20"></svg>"#;
    store.raster_svg(a);
    store.raster_svg(b);
    assert_eq!(store.svg_held(), 2);
    store.raster_svg(a);
    assert_eq!(store.svg_held(), 2, "asking for the first drawing again does not drop the second");
}

#[test]
fn forgetting_a_path_with_backslashes_matches_the_canonical_keys() {
    let store = store();
    store.get(FILE, "img/c.png");
    store.take_wanted();
    assert!(store.loaded("/root/game/docs/img/c.png", Some(vec![3])));
    store.forget("\\root\\game\\docs\\img");
    store.get(FILE, "img/c.png");
    assert_eq!(store.take_wanted(), vec!["/root/game/docs/img/c.png".to_owned()]);
}
