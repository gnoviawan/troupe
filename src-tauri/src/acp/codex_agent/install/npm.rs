//! The npm run behind a managed codex-acp install.

use std::path::Path;
use std::process::Stdio;

/// Installs one npm package into a prefix. Tests inject a fake.
#[async_trait::async_trait]
pub(crate) trait PackageInstaller: Send + Sync {
    /// Install `spec` under `prefix`. The caller bounds the time and drops
    /// the future when it runs out, which must stop the install.
    async fn install(&self, prefix: &Path, spec: &str, path: &str) -> Result<(), String>;
}

pub(super) struct SystemNpm;

#[async_trait::async_trait]
impl PackageInstaller for SystemNpm {
    async fn install(&self, prefix: &Path, spec: &str, path: &str) -> Result<(), String> {
        let npm = crate::acp::config::resolve_runtime_executable("npm", path)
            .ok_or_else(|| "npm is not on PATH".to_string())?;
        let npm = npm
            .to_str()
            .ok_or_else(|| "the npm path is not valid Unicode".to_string())?;
        let npm = crate::pty::manager::resolve_spawn_program(npm)
            .map_err(|_| "could not resolve npm".to_string())?;
        let mut command = std::process::Command::new(&npm.program);
        crate::process_util::background_command_hygiene(&mut command);
        crate::acp::codex_agent::credentials::strip_command(&mut command);
        command
            .args(&npm.prepend_args)
            .args([
                "install",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
                "--save-exact",
                // The Codex binary is an optional dependency.
                "--include=optional",
                "--prefix",
            ])
            .arg(prefix)
            .arg(spec)
            .current_dir(prefix)
            .env("PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut command = tokio::process::Command::from(command);
        command.kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|error| format!("could not start npm ({:?})", error.kind()))?;
        let mut tree = TreeKill::new(&child);
        let status = child
            .wait()
            .await
            .map_err(|error| format!("npm failed ({:?})", error.kind()))?;
        tree.disarm();
        if status.success() {
            Ok(())
        } else {
            Err(format!("npm exited with {status}"))
        }
    }
}

/// Kills npm and its children when the install is abandoned.
struct TreeKill {
    #[cfg(unix)]
    group: Option<u32>,
    #[cfg(windows)]
    _job: Option<crate::process_util::KillOnCloseJob>,
}

impl TreeKill {
    fn new(child: &tokio::process::Child) -> Self {
        Self {
            #[cfg(unix)]
            group: child.id(),
            #[cfg(windows)]
            _job: child.raw_handle().and_then(|handle| {
                crate::process_util::KillOnCloseJob::new_assigned(handle, "codex-install", false)
            }),
        }
    }

    fn disarm(&mut self) {
        #[cfg(unix)]
        {
            self.group = None;
        }
    }
}

impl Drop for TreeKill {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(group) = self.group {
            // SAFETY: `killpg` has no memory-safety preconditions. The child
            // leads this group and has not been reaped.
            unsafe { libc::killpg(group as libc::pid_t, libc::SIGKILL) };
        }
    }
}
