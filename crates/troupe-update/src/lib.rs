//! Update logic shared by the classic app (`src-tauri`) and the Rune desktop client
//! (`apps/rune`): the Rune archive manifest (`rune-nightly.json`), its size, sha256 and
//! minisign checks, the unpacker and the versioned install, SemVer 2.0 version comparison, the
//! updater-key minisign verify and the atomic binary swap with rollback. No Tauri, no async
//! runtime; the `fetch` feature adds a blocking ureq download for Rune.

pub mod archive;
#[cfg(feature = "fetch")]
pub mod fetch;
pub mod origin;
pub mod signature;
pub mod swap;
pub mod version;

pub use archive::{
    archive_name, archive_names, install, install_file, installed_versions, is_installed,
    is_version, platform_key, remove_older_versions, rune_exe_name, rune_manifest_url, unpack,
    unpack_file, verify, verify_file, Asset, Channel, Installed, Manifest, INSTALLED_MARKER,
    MAX_ARCHIVE_BYTES,
};
pub use origin::validate_binary_url;
pub use signature::{resolve_public_key, verify_signature};
pub use swap::{atomic_swap, replace_file, restore_previous, rollback, Swapped};
pub use version::{compare_versions, is_newer, normalize_version};

#[cfg(all(test, feature = "fetch"))]
#[path = "fetch_tests.rs"]
mod fetch_tests;

// The model names the Unix exes; Windows archives name `.exe` files.
#[cfg(all(test, not(windows)))]
#[path = "archive_file_props_tests.rs"]
mod archive_file_props_tests;
#[cfg(test)]
#[path = "archive_tests.rs"]
mod archive_tests;
#[cfg(test)]
#[path = "swap_tests.rs"]
mod swap_tests;
#[cfg(test)]
#[path = "signature_props_tests.rs"]
mod signature_props_tests;
#[cfg(test)]
#[path = "version_tests.rs"]
mod version_tests;
