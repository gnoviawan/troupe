use std::{fs, io::{self, Write}, path::{Path, PathBuf}};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Debug)]
pub enum Error { Io(io::Error), Corrupt, UnknownVersion, UnsafePath, Crypto, MissingDevice }
impl From<io::Error> for Error { fn from(e: io::Error) -> Self { Self::Io(e) } }
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
thread_local! {
    static FAIL_NEXT_DIRECTORY_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn fail_next_directory_sync() {
    FAIL_NEXT_DIRECTORY_SYNC.with(|fail| fail.set(true));
}

fn validate_dir(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(Error::UnsafePath);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(Error::UnsafePath);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid has no memory-safety preconditions.
        let euid = unsafe { libc::geteuid() };
        if metadata.uid() != euid || metadata.permissions().mode() & 0o022 != 0 {
            return Err(Error::UnsafePath);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn create_remote_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder.create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_remote_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

#[cfg(unix)]
fn sync_parent_after_create(parent: &Path, created: bool) -> Result<()> {
    if created {
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_after_create(_parent: &Path, _created: bool) -> Result<()> {
    Ok(())
}

pub(crate) fn remote(dir: &Path) -> Result<PathBuf> {
    #[cfg(unix)]
    validate_dir(dir)?;
    let path = dir.join("remote");
    let created = match fs::symlink_metadata(&path) {
        Ok(_) => { validate_dir(&path)?; false },
        Err(e) if e.kind() == io::ErrorKind::NotFound => match create_remote_dir(&path) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e.into()),
        },
        Err(e) => return Err(e.into()),
    };
    sync_parent_after_create(dir, created)?;
    validate_dir(&path)?;
    Ok(path)
}

/// The validated remote-state directory, without creating it. Read-only
/// consumers use this so listing an absent registry performs no write at all.
pub(crate) fn remote_existing(dir: &Path) -> Result<PathBuf> {
    #[cfg(unix)]
    validate_dir(dir)?;
    let path = dir.join("remote");
    validate_dir(&path)?;
    Ok(path)
}
pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = super::open_token_file(path)?;
    super::validate_token_file(path, &file).map_err(|_| Error::UnsafePath)?;
    let value: serde_json::Value = serde_json::from_reader(file).map_err(|_| Error::Corrupt)?;
    if value.get("version").and_then(|v| v.as_u64()) != Some(1) { return Err(Error::UnknownVersion); }
    serde_json::from_value(value).map_err(|_| Error::Corrupt)
}
pub(crate) fn create(path: &Path) -> io::Result<fs::File> {
    #[cfg(windows)] { super::create_owner_only_file(path) }
    #[cfg(not(windows))] {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        options.open(path)
    }
}
pub(crate) fn write<T: Serialize>(path: &Path, value: &T, first: bool) -> Result<()> {
    if let Ok(m) = fs::symlink_metadata(path) { if !m.is_file() || m.file_type().is_symlink() { return Err(Error::UnsafePath); } }
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = create(&temp)?;
        let bytes = serde_json::to_vec(value).map_err(|_| Error::Corrupt)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if first { fs::hard_link(&temp, path)?; } else { fs::rename(&temp, path)?; }
        #[cfg(unix)] {
            #[cfg(test)]
            if FAIL_NEXT_DIRECTORY_SYNC.with(|fail| fail.replace(false)) {
                Err(Error::Io(io::Error::other("injected directory sync failure")))?;
            }
            fs::File::open(path.parent().ok_or(Error::UnsafePath)?)?.sync_all()?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    if result.is_err() { log::warn!("Remote state persistence failed"); }
    result
}

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod tests;

pub(crate) fn open_private(path: &Path) -> Result<fs::File> {
    let file = super::open_token_file(path).map_err(|_| Error::UnsafePath)?;
    super::validate_token_file(path, &file).map_err(|_| Error::UnsafePath)?;
    Ok(file)
}
