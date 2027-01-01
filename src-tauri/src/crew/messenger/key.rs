//! The key of a messenger's contact, and the one place where it is kept: the
//! keychain of this computer, or a file that only its user reads where there is
//! none. Whoever has the key can write as the contact and read what is written
//! to it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fmt, fs, io};

use super::Contact;
use crate::acp::atomic_file;
use crate::secrets::{ProjectSecretStore, SecretError};
use crate::web::host_secrets;

const FILE_NAME: &str = "crew-messenger-key";

/// Has no `Display`, and a `Debug` that says nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// For a courier that has seen that `text` looks like a key of its own.
    pub(super) fn new(text: &str) -> Self {
        Self(text.to_string())
    }

    /// The key itself, for the courier that puts it into a request.
    pub(super) fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key")
    }
}

/// The key could not be kept, read or taken away. Holds only the kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// The keychain is there and does not answer.
    Keychain,
    File(io::ErrorKind),
}

impl From<io::Error> for KeyError {
    fn from(error: io::Error) -> Self {
        Self::File(error.kind())
    }
}

/// Where the key is. The keychain may ask the user something and block, so call
/// this where blocking is allowed.
pub struct KeyPlace {
    keychain: Arc<dyn ProjectSecretStore>,
    file: PathBuf,
}

impl KeyPlace {
    /// `keychain` is [`crate::secrets::os_store`]. The file routes never serve
    /// the file from here on.
    #[must_use]
    pub fn new(data_dir: &Path, keychain: Arc<dyn ProjectSecretStore>) -> Self {
        let file = data_dir.join(FILE_NAME);
        host_secrets::protect(&file);
        Self { keychain, file }
    }

    /// Keeps `key`, in place of an older one of `contact` and of the one of
    /// `before`, the contact there was until now. In the file only when there is
    /// no keychain, or one that forgets.
    pub fn save(
        &self,
        contact: &Contact,
        key: &Key,
        before: Option<&Contact>,
    ) -> Result<(), KeyError> {
        if self.keychain.set(&account(contact), key.secret()).is_ok() {
            if let Some(before) = before.filter(|before| before.id != contact.id) {
                if self.keychain.delete(&account(before)) == Err(SecretError::Unavailable) {
                    log::warn!("[crew-messenger] the key of the contact before is still kept");
                }
            }
            // The file is read first.
            return self.remove_file();
        }
        atomic_file::replace_private(&self.file, key.secret().as_bytes())?;
        log::info!("[crew-messenger] no keychain here: the key is in a private file");
        Ok(())
    }

    /// The key of `contact`, or `None` when none is kept.
    pub fn read(&self, contact: &Contact) -> Result<Option<Key>, KeyError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => return Ok(Some(Key(text))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        match self.keychain.get(&account(contact)) {
            Ok(key) => Ok(key.map(Key)),
            Err(SecretError::NotFound) => Ok(None),
            Err(SecretError::Unavailable) => Err(KeyError::Keychain),
        }
    }

    /// Takes the key away. One that is not there is no failure. Where the
    /// keychain does not answer, the key may still be in it: only making a new
    /// one in the messenger ends it for sure then.
    pub fn forget(&self, contact: &Contact) -> Result<(), KeyError> {
        let had_file = self.file.exists();
        self.remove_file()?;
        match self.keychain.delete(&account(contact)) {
            Ok(()) | Err(SecretError::NotFound) => Ok(()),
            // It was in the file because there is no keychain.
            Err(SecretError::Unavailable) if had_file => Ok(()),
            Err(SecretError::Unavailable) => Err(KeyError::Keychain),
        }
    }

    fn remove_file(&self) -> Result<(), KeyError> {
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// Two hosts on one computer share its keychain, each with a contact of its
/// own, so the contact is part of the name.
fn account(contact: &Contact) -> String {
    format!("crew-messenger:telegram:{}", contact.id.0)
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
