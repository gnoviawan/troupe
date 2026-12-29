#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Where the key is kept: with a keychain, without one, and with one that comes
//! and goes.

use std::collections::HashMap;

use parking_lot::Mutex;

use super::super::test_server::KEY;
use super::super::{Kind, PersonId};
use super::*;

/// A keychain that can be taken away.
#[derive(Default)]
struct Chain {
    kept: Mutex<HashMap<String, String>>,
    is_gone: Mutex<bool>,
}

impl Chain {
    fn kept(&self) -> Result<parking_lot::MutexGuard<'_, HashMap<String, String>>, SecretError> {
        if *self.is_gone.lock() {
            return Err(SecretError::Unavailable);
        }
        Ok(self.kept.lock())
    }
}

impl ProjectSecretStore for Chain {
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        self.kept()?.insert(account.to_string(), value.to_string());
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.kept()?.get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.kept()?.remove(account);
        Ok(())
    }
}

fn contact(id: &str) -> Contact {
    Contact {
        id: PersonId(id.to_string()),
        name: "Kopi crew".into(),
        username: "kopi_crew_bot".into(),
    }
}

fn key(text: &str) -> Key {
    Kind::Telegram.find_key(text).unwrap()
}

fn other_key() -> Key {
    key(&KEY.replace("xxx", "yyy"))
}

fn place(is_gone: bool) -> (KeyPlace, Arc<Chain>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let chain = Arc::new(Chain::default());
    *chain.is_gone.lock() = is_gone;
    (KeyPlace::new(dir.path(), chain.clone()), chain, dir)
}

#[test]
fn a_keychain_has_the_key_and_no_file_does() {
    let (place, _chain, dir) = place(false);
    assert_eq!(place.read(&contact("1")), Ok(None));
    place.save(&contact("1"), &key(KEY), None).unwrap();
    assert_eq!(place.read(&contact("1")), Ok(Some(key(KEY))));
    // Another host on this computer has a contact of its own.
    assert_eq!(place.read(&contact("2")), Ok(None));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    place.forget(&contact("1")).unwrap();
    assert_eq!(place.read(&contact("1")), Ok(None));
}

#[test]
fn without_a_keychain_the_key_is_in_a_private_file() {
    let (place, _chain, dir) = place(true);
    place.save(&contact("1"), &key(KEY), None).unwrap();
    assert_eq!(place.read(&contact("1")), Ok(Some(key(KEY))));
    let file = dir.path().join(FILE_NAME);
    assert!(host_secrets::exposed(&file));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    place.forget(&contact("1")).unwrap();
    assert!(!file.exists());
}

/// Whichever of the two places had an older key, the newest one counts.
#[test]
fn the_newest_key_counts_wherever_the_older_one_is() {
    let (place, chain, dir) = place(false);
    place.save(&contact("1"), &key(KEY), None).unwrap();
    *chain.is_gone.lock() = true;
    place.save(&contact("1"), &other_key(), None).unwrap();
    *chain.is_gone.lock() = false;
    assert_eq!(place.read(&contact("1")), Ok(Some(other_key())));

    place.save(&contact("1"), &key(KEY), None).unwrap();
    assert_eq!(place.read(&contact("1")), Ok(Some(key(KEY))));
    assert!(!dir.path().join(FILE_NAME).exists());
}

#[test]
fn a_new_contact_leaves_no_key_of_the_one_before() {
    let (place, _chain, _dir) = place(false);
    place.save(&contact("1"), &key(KEY), None).unwrap();
    let before = contact("1");
    place
        .save(&contact("2"), &other_key(), Some(&before))
        .unwrap();
    assert_eq!(place.read(&before), Ok(None));
    assert_eq!(place.read(&contact("2")), Ok(Some(other_key())));
}

/// "There is none" would have the person paste a key that is still there.
#[test]
fn a_keychain_that_does_not_answer_is_not_an_empty_one() {
    let (place, chain, _dir) = place(false);
    place.save(&contact("1"), &key(KEY), None).unwrap();
    *chain.is_gone.lock() = true;
    assert_eq!(place.read(&contact("1")), Err(KeyError::Keychain));
    assert_eq!(place.forget(&contact("1")), Err(KeyError::Keychain));
}

#[test]
fn a_key_does_not_show_itself() {
    assert_eq!(format!("{:?}", key(KEY)), "Key");
}
