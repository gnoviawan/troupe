#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use super::*;

/// The home of a teammate in a crew with the groups Shop and Books. Books keeps
/// to itself.
struct Home {
    crew: CrewState,
    home: PathBuf,
    _dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(dir.path()).unwrap().join("mia");
        std::fs::create_dir(&home).unwrap();
        let group = |id: &str, name: &str, keeps: bool| {
            let group = json!({ "id": id, "name": name, "members": [], "keepsToItself": keeps });
            serde_json::from_value(group).unwrap()
        };
        let crew = CrewState {
            groups: vec![group("shop", "Shop", false), group("books", "Books", true)],
            ..CrewState::default()
        };
        assert!(crew.group("books").unwrap().keeps_to_itself);
        Self {
            crew,
            home,
            _dir: dir,
        }
    }

    fn has(&self, name: &str, words: &str) -> PathBuf {
        let path = self.home.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, words).unwrap();
        path
    }

    fn find(&self, address: &str) -> Found {
        find(&self.home, address, &self.crew)
    }

    fn read(&self, path: &Path, most: u64) -> Result<Vec<u8>, Stays> {
        read(&self.home, path, &self.crew, most)
    }
}

#[test]
fn a_file_is_found_however_it_is_linked() {
    let home = Home::new();
    let menu = home.has("files/new menu.md", "Gayo");
    let whole = menu.to_str().unwrap().to_string();
    let as_address = format!("file://{}", whole.replace(' ', "%20"));
    for address in [
        "files/new menu.md",
        "files/new%20menu.md",
        "./files/new menu.md:12",
        "files/new%20menu.md#L3",
        whole.as_str(),
        as_address.as_str(),
    ] {
        assert_eq!(home.find(address), Found::HasIt(menu.clone()), "{address}");
    }
    assert_eq!(home.find("files"), Found::Nothing);
    assert_eq!(home.find("files/old menu.md"), Found::Nothing);
}

#[test]
fn what_is_not_only_hers_stays() {
    let home = Home::new();
    let group = home.has("groups/shop/list.md", "Gayo");
    assert_eq!(home.find("groups/shop/list.md"), Found::HasIt(group));
    for name in [
        "groups/books/year.md",
        "groups/gone/year.md",
        MEMORY_FILE,
        ".config/a.md",
        ".notes.md",
        "../books.md",
        "files/id_rsa",
        "shop.PEM",
    ] {
        home.has(name, "Rp 1");
        assert!(matches!(home.find(name), Found::StaysHere(_)), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_as_good_as_the_place_it_leads_to() {
    let home = Home::new();
    let outside = home.has("../books.md", "Rp 1").canonicalize().unwrap();
    std::os::unix::fs::symlink(&outside, home.home.join("year.md")).unwrap();
    assert_eq!(home.find("year.md"), Found::StaysHere(outside.clone()));

    // It became one after the answer was written down.
    let menu = home.has("menu.md", "Gayo");
    assert_eq!(home.read(&menu, 10).unwrap(), b"Gayo");
    std::fs::remove_file(&menu).unwrap();
    std::os::unix::fs::symlink(&outside, &menu).unwrap();
    assert_eq!(home.read(&menu, 10), Err(Stays::NotAllowed));
}

#[test]
fn a_file_is_looked_at_again_when_it_goes() {
    let mut home = Home::new();
    let list = home.has("groups/shop/list.md", "Gayo");
    assert_eq!(home.read(&list, 4).unwrap(), b"Gayo");
    assert_eq!(home.read(&list, 3), Err(Stays::TooBig));
    let keys = home.has("keys.md", "The wifi password: kopi-susu-7");
    assert_eq!(home.read(&keys, 100), Err(Stays::Secret));
    let menu = home.has("menu.pdf", "%PDF-1.7 Gayo");
    assert!(home.read(&menu, 100).is_ok());
    home.has("menu.pdf", "MZ\0");
    assert_eq!(home.read(&menu, 100), Err(Stays::NotAllowed));
    home.crew.groups[0].keeps_to_itself = true;
    assert_eq!(home.read(&list, 4), Err(Stays::NotAllowed));
    std::fs::remove_file(&list).unwrap();
    assert_eq!(home.read(&list, 4), Err(Stays::NotAllowed));
}
