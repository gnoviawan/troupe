//! Persistent public tunnel selection. Credentials remain in the operator's file.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const ROUTES_VERSION: u32 = 1;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "mode", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TunnelMode {
    #[default]
    Quick,
    Named {
        tunnel_id: String,
        credentials_file: String,
        hostname: String,
    },
    /// Clients request this mode without a token or hostname; the host
    /// resolves both from the current Troupe Connect config.
    Managed {
        #[serde(default, skip_serializing)]
        tunnel_token: String,
        #[serde(default)]
        hostname: String,
    },
    External {
        url: String,
    },
}

#[path = "tunnel_connect.rs"]
mod connect;
pub use connect::{public_address_blocked, ConnectTunnelChoice, E2EE_ONLY_NO_PUBLIC_ADDRESS};
#[cfg(test)]
pub use connect::ConnectTunnelUnavailable;

impl std::fmt::Debug for TunnelMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Quick => f.write_str("Quick"),
            Self::Named {
                tunnel_id,
                credentials_file,
                hostname,
            } => f
                .debug_struct("Named")
                .field("tunnel_id", tunnel_id)
                .field("credentials_file", credentials_file)
                .field("hostname", hostname)
                .finish(),
            Self::Managed { hostname, .. } => f
                .debug_struct("Managed")
                .field("tunnel_token", &"<redacted>")
                .field("hostname", hostname)
                .finish(),
            Self::External { url } => f.debug_struct("External").field("url", url).finish(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelConfigError {
    Io {
        operation: &'static str,
        path: PathBuf,
        message: String,
    },
    Corrupt {
        path: PathBuf,
        message: String,
    },
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
    },
    Invalid {
        reason: String,
    },
    Unsafe {
        path: PathBuf,
        reason: String,
    },
}

impl std::fmt::Display for TunnelConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io {
                operation,
                path,
                message,
            } => write!(f, "cannot {operation} '{}': {message}", path.display()),
            Self::Corrupt { path, message } => {
                write!(f, "tunnel routes file '{}' is corrupt: {message}", path.display())
            }
            Self::UnsupportedVersion { path, found } => write!(
                f,
                "tunnel routes file '{}' has unsupported version {found}",
                path.display()
            ),
            Self::Invalid { reason } => write!(f, "invalid tunnel configuration: {reason}"),
            Self::Unsafe { path, reason } => {
                write!(f, "tunnel routes file '{}' is unsafe: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for TunnelConfigError {}

type ConfigResult<T> = Result<T, TunnelConfigError>;

impl TunnelMode {
    pub fn public_url(&self) -> Result<Option<String>, String> {
        let value = match self {
            Self::Quick => return Ok(None),
            Self::Named {
                tunnel_id,
                credentials_file,
                hostname,
            } => {
                if tunnel_id.trim().is_empty()
                    || credentials_file.trim().is_empty()
                    || !valid_hostname(hostname)
                {
                    return Err("invalid named tunnel configuration".into());
                }
                format!("https://{hostname}")
            }
            Self::Managed {
                tunnel_token,
                hostname,
            } => {
                if tunnel_token.trim().is_empty() || !valid_hostname(hostname) {
                    return Err("invalid managed tunnel configuration".into());
                }
                format!("https://{hostname}")
            }
            Self::External { url } => url.clone(),
        };
        validate_public_https_url(&value)?;
        Ok(Some(value))
    }

    pub fn load(state: &Path) -> ConfigResult<Self> {
        let path = routes_path(state);
        let Some(file) = open_routes_file(state)? else {
            return Ok(connect_managed_tunnel(state).unwrap_or(Self::Quick));
        };
        validate_open_routes_file(&path, &file)?;
        let bytes = std::io::read_to_string(file).map_err(|error| TunnelConfigError::Io {
            operation: "read",
            path: path.clone(),
            message: error.to_string(),
        })?;
        let saved: Routes =
            serde_json::from_str(&bytes).map_err(|error| TunnelConfigError::Corrupt {
                path: path.clone(),
                message: error.to_string(),
            })?;
        if saved.version != ROUTES_VERSION {
            return Err(TunnelConfigError::UnsupportedVersion {
                path,
                found: saved.version,
            });
        }
        let tunnel = Self::from(saved.tunnel);
        // Managed credentials are Connect-provisioned: a saved selection never
        // outlives an unlink, an E2EE-only switch or a rotated token.
        if matches!(tunnel, Self::Managed { .. }) {
            return Ok(connect_managed_tunnel(state).unwrap_or(Self::Quick));
        }
        tunnel
            .public_url()
            .map_err(|reason| TunnelConfigError::Invalid { reason })?;
        Ok(tunnel)
    }

    pub fn save(&self, state: &Path) -> ConfigResult<()> {
        self.public_url()
            .map_err(|reason| TunnelConfigError::Invalid { reason })?;
        let path = routes_path(state);
        let bytes = serde_json::to_vec(&Routes {
            version: ROUTES_VERSION,
            tunnel: PersistedTunnelMode::from(self),
        })
        .map_err(|error| TunnelConfigError::Corrupt {
            path: path.clone(),
            message: error.to_string(),
        })?;
        write_routes_file(state, &path, &bytes)
    }

    /// Split the stable-tunnel flags out of `troupe-server` argv. The remaining
    /// arguments are handed to the shared server parser unchanged.
    pub fn take_cli_args(args: Vec<String>) -> Result<(Option<Self>, Vec<String>), String> {
        let mut tunnel_name = None;
        let mut tunnel_credentials = None;
        let mut tunnel_hostname = None;
        let mut public_url = None;
        let mut rest = Vec::with_capacity(args.len());
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            if arg == "--tunnel-name" {
                tunnel_name = Some(required_cli_value(&mut iter, "--tunnel-name")?);
            } else if let Some(value) = arg.strip_prefix("--tunnel-name=") {
                tunnel_name = Some(value.to_string());
            } else if arg == "--tunnel-credentials" {
                tunnel_credentials = Some(required_cli_value(&mut iter, "--tunnel-credentials")?);
            } else if let Some(value) = arg.strip_prefix("--tunnel-credentials=") {
                tunnel_credentials = Some(value.to_string());
            } else if arg == "--tunnel-hostname" {
                tunnel_hostname = Some(required_cli_value(&mut iter, "--tunnel-hostname")?);
            } else if let Some(value) = arg.strip_prefix("--tunnel-hostname=") {
                tunnel_hostname = Some(value.to_string());
            } else if arg == "--public-url" {
                public_url = Some(required_cli_value(&mut iter, "--public-url")?);
            } else if let Some(value) = arg.strip_prefix("--public-url=") {
                public_url = Some(value.to_string());
            } else {
                rest.push(arg);
            }
        }

        let named_count = [
            tunnel_name.is_some(),
            tunnel_credentials.is_some(),
            tunnel_hostname.is_some(),
        ]
        .into_iter()
        .filter(|present| *present)
        .count();
        if public_url.is_some() && named_count > 0 {
            return Err("--public-url cannot be combined with --tunnel-name, --tunnel-credentials or --tunnel-hostname".into());
        }
        let mode = if let Some(url) = public_url {
            let mode = Self::External { url };
            mode.public_url()?;
            Some(mode)
        } else if named_count > 0 {
            if named_count != 3 {
                return Err("--tunnel-name, --tunnel-credentials and --tunnel-hostname must be given together".into());
            }
            let mode = Self::Named {
                tunnel_id: tunnel_name.expect("named tunnel id present"),
                credentials_file: tunnel_credentials.expect("named tunnel credentials present"),
                hostname: tunnel_hostname.expect("named tunnel hostname present"),
            };
            mode.public_url()?;
            Some(mode)
        } else {
            None
        };
        Ok((mode, rest))
    }
}

fn routes_path(state: &Path) -> PathBuf {
    state.join("remote/routes.json")
}

fn required_cli_value(
    iter: &mut impl Iterator<Item = String>,
    flag: &'static str,
) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn valid_hostname(hostname: &str) -> bool {
    !hostname.trim().is_empty()
        && hostname
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
}

fn validate_public_https_url(value: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(value).map_err(|_| "invalid public URL".to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("public URL requires HTTPS without userinfo, query or fragment".into());
    }
    Ok(())
}


#[cfg(unix)]
fn open_routes_file(state: &Path) -> ConfigResult<Option<std::fs::File>> {
    use rustix::fs::{openat, Mode, OFlags};
    use rustix::io::Errno;
    use std::os::fd::AsFd as _;

    let path = routes_path(state);
    let Some(dir) = secure_remote_dir(state, false)? else {
        return Ok(None);
    };
    match openat(
        dir.as_fd(),
        "routes.json",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => Ok(Some(std::fs::File::from(fd))),
        Err(Errno::NOENT) => Ok(None),
        Err(Errno::LOOP) => Err(TunnelConfigError::Unsafe {
            path,
            reason: "not a regular file (symlinks are refused)".into(),
        }),
        Err(error) => Err(TunnelConfigError::Io {
            operation: "open",
            path,
            message: error.to_string(),
        }),
    }
}

#[cfg(not(unix))]
fn open_routes_file(state: &Path) -> ConfigResult<Option<std::fs::File>> {
    let path = routes_path(state);
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
            return Err(TunnelConfigError::Unsafe {
                path,
                reason: "not a regular file (symlinks are refused)".into(),
            });
        }
    }
    match open_no_follow(&path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(TunnelConfigError::Io {
            operation: "open",
            path,
            message: error.to_string(),
        }),
    }
}

fn connect_managed_tunnel(state: &Path) -> Option<TunnelMode> {
    let cfg = crate::web::auth::connect_grant::ConnectConfigFile::load(state)
        .ok()
        .flatten()?;
    if !cfg.linked || cfg.e2ee_only {
        return None;
    }
    let tunnel_token = cfg
        .managed_tunnel_token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())?;
    let hostname = cfg
        .managed_hostname
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())?;
    let mode = TunnelMode::Managed {
        tunnel_token,
        hostname,
    };
    mode.public_url().ok()??;
    Some(mode)
}

#[cfg(unix)]
fn write_routes_file(state: &Path, path: &Path, bytes: &[u8]) -> ConfigResult<()> {
    let dir = secure_remote_dir(state, true)?.expect("remote directory created");
    replace_private_in_dir(&dir, "routes.json", bytes).map_err(|error| TunnelConfigError::Io {
        operation: "write",
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

#[cfg(not(unix))]
fn write_routes_file(state: &Path, path: &Path, bytes: &[u8]) -> ConfigResult<()> {
    use std::io::Write as _;

    std::fs::create_dir_all(state).map_err(|error| TunnelConfigError::Io {
        operation: "create",
        path: state.to_path_buf(),
        message: error.to_string(),
    })?;
    let remote_dir = crate::web::auth::persistence::remote(state).map_err(|err| match err {
        crate::web::auth::persistence::Error::UnsafePath => TunnelConfigError::Unsafe {
            path: state.join("remote"),
            reason: "remote config directory must be a real directory, not a symlink or reparse point".into(),
        },
        crate::web::auth::persistence::Error::Io(error) => TunnelConfigError::Io {
            operation: "create",
            path: state.join("remote"),
            message: error.to_string(),
        },
        other => TunnelConfigError::Io {
            operation: "create",
            path: state.join("remote"),
            message: format!("{other:?}"),
        },
    })?;
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(TunnelConfigError::Unsafe {
                path: path.to_path_buf(),
                reason: "not a regular file (symlinks are refused)".into(),
            });
        }
    }
    let tmp = remote_dir.join(format!(
        ".routes.json.tmp-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = crate::web::auth::persistence::create(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_result.map_err(|error| TunnelConfigError::Io {
        operation: "write",
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

#[cfg(unix)]
fn secure_remote_dir(state: &Path, create: bool) -> ConfigResult<Option<std::fs::File>> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};

    let remote = state.join("remote");
    if create {
        std::fs::create_dir_all(state).map_err(|error| TunnelConfigError::Io {
            operation: "create",
            path: state.to_path_buf(),
            message: error.to_string(),
        })?;
        match std::fs::DirBuilder::new().mode(0o700).create(&remote) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(TunnelConfigError::Io {
                    operation: "create",
                    path: remote,
                    message: error.to_string(),
                })
            }
        }
    }
    match std::fs::symlink_metadata(&remote) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                return Err(TunnelConfigError::Unsafe {
                    path: remote,
                    reason: "remote config directory must be a real directory, not a symlink".into(),
                });
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !create => return Ok(None),
        Err(error) => {
            return Err(TunnelConfigError::Io {
                operation: "stat",
                path: remote,
                message: error.to_string(),
            })
        }
    }
    let dir = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&remote)
        .map_err(|error| TunnelConfigError::Io {
            operation: "open",
            path: remote.clone(),
            message: error.to_string(),
        })?;
    let metadata = dir.metadata().map_err(|error| TunnelConfigError::Io {
        operation: "stat",
        path: remote.clone(),
        message: error.to_string(),
    })?;
    if !metadata.file_type().is_dir() {
        return Err(TunnelConfigError::Unsafe {
            path: remote,
            reason: "remote config path is not a directory".into(),
        });
    }
    let euid = unsafe { libc::geteuid() };
    if metadata.uid() != euid {
        return Err(TunnelConfigError::Unsafe {
            path: remote,
            reason: format!("owner uid {} does not match current uid {euid}", metadata.uid()),
        });
    }
    let mode = metadata.mode() & 0o777;
    if mode & 0o022 != 0 {
        return Err(TunnelConfigError::Unsafe {
            path: remote,
            reason: format!("mode {mode:04o} is group- or world-writable"),
        });
    }
    Ok(Some(dir))
}

#[cfg(unix)]
fn replace_private_in_dir(dir: &std::fs::File, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    use rustix::fs::{fsync, openat, renameat, unlinkat, AtFlags, Mode, OFlags};
    use std::io::Write as _;
    use std::os::fd::AsFd as _;

    let tmp = format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    );
    let write_result = (|| -> std::io::Result<()> {
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut file = std::fs::File::from(openat(
            dir.as_fd(),
            tmp.as_str(),
            flags,
            Mode::from_raw_mode(0o600),
        )?);
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        renameat(dir.as_fd(), tmp.as_str(), dir.as_fd(), name)?;
        fsync(dir.as_fd())?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = unlinkat(dir.as_fd(), tmp.as_str(), AtFlags::empty());
    }
    write_result
}

#[cfg(windows)]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(not(any(unix, windows)))]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

fn validate_open_routes_file(path: &Path, file: &std::fs::File) -> ConfigResult<()> {
    let metadata = file
        .metadata()
        .map_err(|error| TunnelConfigError::Io {
            operation: "stat",
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    if !metadata.file_type().is_file() {
        return Err(TunnelConfigError::Unsafe {
            path: path.to_path_buf(),
            reason: "not a regular file (symlinks are refused)".into(),
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let euid = unsafe { libc::geteuid() };
        if metadata.uid() != euid {
            return Err(TunnelConfigError::Unsafe {
                path: path.to_path_buf(),
                reason: format!("owner uid {} does not match current uid {euid}", metadata.uid()),
            });
        }
        let mode = metadata.mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(TunnelConfigError::Unsafe {
                path: path.to_path_buf(),
                reason: format!("mode {mode:04o} grants group or other access"),
            });
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case", rename_all_fields = "camelCase")]
enum PersistedTunnelMode {
    Quick,
    Named {
        tunnel_id: String,
        credentials_file: String,
        hostname: String,
    },
    Managed {
        tunnel_token: String,
        hostname: String,
    },
    External {
        url: String,
    },
}

impl From<&TunnelMode> for PersistedTunnelMode {
    fn from(mode: &TunnelMode) -> Self {
        match mode {
            TunnelMode::Quick => Self::Quick,
            TunnelMode::Named {
                tunnel_id,
                credentials_file,
                hostname,
            } => Self::Named {
                tunnel_id: tunnel_id.clone(),
                credentials_file: credentials_file.clone(),
                hostname: hostname.clone(),
            },
            TunnelMode::Managed {
                tunnel_token,
                hostname,
            } => Self::Managed {
                tunnel_token: tunnel_token.clone(),
                hostname: hostname.clone(),
            },
            TunnelMode::External { url } => Self::External { url: url.clone() },
        }
    }
}

impl From<PersistedTunnelMode> for TunnelMode {
    fn from(mode: PersistedTunnelMode) -> Self {
        match mode {
            PersistedTunnelMode::Quick => Self::Quick,
            PersistedTunnelMode::Named {
                tunnel_id,
                credentials_file,
                hostname,
            } => Self::Named {
                tunnel_id,
                credentials_file,
                hostname,
            },
            PersistedTunnelMode::Managed {
                tunnel_token,
                hostname,
            } => Self::Managed {
                tunnel_token,
                hostname,
            },
            PersistedTunnelMode::External { url } => Self::External { url },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Routes {
    version: u32,
    tunnel: PersistedTunnelMode,
}

#[cfg(test)]
#[path = "tunnel_config_tests.rs"]
mod tests;
