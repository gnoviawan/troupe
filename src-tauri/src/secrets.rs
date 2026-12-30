//! Project environment secrets in the OS keychain.
//!
//! The account name is the same one the classic desktop uses
//! (`project:<id>:env:<key>` under `com.termul.manager`), so a secret saved
//! by either client is readable by the other. Callers never pass a raw
//! keychain account: [`account`] builds it from a project id and an env key,
//! and rejects anything that could address a different entry.

use std::sync::Arc;

use crate::secure_storage;

/// Why a keychain read or write did not return a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretError {
    /// The OS keychain is missing, mocked, or did not keep the value.
    Unavailable,
    /// No entry for this account.
    NotFound,
}

/// The keychain the HTTP route and the classic commands share.
pub trait ProjectSecretStore: Send + Sync {
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError>;
    fn get(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

/// The OS keychain. A mock backend, which accepts writes and then forgets
/// them, is reported as unavailable so the caller does not store a
/// placeholder that has nothing behind it.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsKeychain;

impl ProjectSecretStore for OsKeychain {
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        if secure_storage::is_mock(account) {
            return Err(SecretError::Unavailable);
        }
        if !secure_storage::set_password(account, value).success {
            return Err(SecretError::Unavailable);
        }
        match secure_storage::get_password(account) {
            response if response.success && response.data.as_deref() == Some(value) => Ok(()),
            _ => Err(SecretError::Unavailable),
        }
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        if secure_storage::is_mock(account) {
            return Err(SecretError::Unavailable);
        }
        let response = secure_storage::get_password(account);
        if response.success {
            return Ok(response.data);
        }
        match response.code.as_deref() {
            Some("KEY_NOT_FOUND") => Ok(None),
            _ => Err(SecretError::Unavailable),
        }
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        if secure_storage::is_mock(account) {
            return Err(SecretError::Unavailable);
        }
        if secure_storage::delete_password(account).success {
            Ok(())
        } else {
            Err(SecretError::Unavailable)
        }
    }
}

/// The shared OS store. Cheap to clone: it holds no process memory.
#[must_use]
pub fn os_store() -> Arc<dyn ProjectSecretStore> {
    Arc::new(OsKeychain)
}

/// `project:<id>:env:<key>`, or `None` when either part is not a safe name.
#[must_use]
pub fn account(project_id: &str, env_key: &str) -> Option<String> {
    if !valid_project_id(project_id) || !valid_env_key(env_key) {
        return None;
    }
    Some(format!("project:{project_id}:env:{env_key}"))
}

/// A project id this store will address. UUIDs and the short ids tests use.
#[must_use]
pub fn valid_project_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    id.len() <= 128
        && (first.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `ENV_KEY`: `^[A-Za-z_][A-Za-z0-9_]*$`, bounded so a name cannot fill the account.
#[must_use]
pub fn valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    key.len() <= 128
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
