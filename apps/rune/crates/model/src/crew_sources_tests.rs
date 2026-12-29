use super::*;

fn all() -> [Source; 4] {
    [
        Source::Group { group: "shop-team".into(), file: "4f0c".into() },
        Source::Made { id: "m1".into(), mark: "sha256/9a".into(), item: None },
        Source::Made { id: "m1".into(), mark: "9a".into(), item: Some(3) },
        Source::Asked { request: "req/7".into(), file: "f1".into() },
    ]
}

#[test]
fn a_key_names_its_file_and_the_picture_store_reads_it() {
    for source in all() {
        let key = source.key();
        assert_eq!(Source::of_key(&key), Some(source), "{key}");
        assert_eq!(ImageSource::from_key(&key), Some(ImageSource::File(key.clone())));
    }
    for other in ["/data/crew/mia/a.png", "crew-made:", "crew-made:m1", "crew-made:m1/-", "crew-made:m1/x/9a", "crew-asked:/f1", "crew-asked:r1/"] {
        assert_eq!(Source::of_key(other), None, "{other}");
    }
}

#[test]
fn each_is_asked_for_by_its_ids() {
    let routes = all().map(|source| source.route(|value| value.replace('/', "%2F")));
    assert_eq!(
        routes,
        [
            "group-file?group=shop-team&file=4f0c",
            "made-file?id=m1&mark=sha256%2F9a",
            "made-file?id=m1&item=3&mark=9a",
            "request-file?request=req%2F7&file=f1",
        ]
    );
}

#[test]
fn a_made_file_stays_the_same_one_when_it_changes() {
    let made = |id: &str, mark: &str| Source::Made { id: id.into(), mark: mark.into(), item: None };
    assert!(made("m1", "9a").is_same_file(&made("m1", "9b")));
    assert!(!made("m1", "9a").is_same_file(&made("m2", "9a")));
    assert_ne!(made("m1", "9a").key(), made("m1", "9b").key(), "its new bytes are read anew");
}
