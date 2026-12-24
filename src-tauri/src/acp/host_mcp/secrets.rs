//! Host-only credential storage and command execution. Never log values or commands.
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct RequestInput {
    pub name: String,
    pub description: String,
}
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ExecInput {
    pub command: String,
    pub secrets: Vec<String>,
    pub cwd: Option<String>,
    pub timeout_secs: Option<u64>,
}
pub fn validate_name(name: &str) -> Result<(), String> {
    // A leading digit would make `$NAME` expand as a positional parameter.
    if name.is_empty()
        || name.len() > 64
        || name.as_bytes()[0].is_ascii_digit()
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(
            "secret name must be 1-64 letters, digits, or underscores and not start with a digit"
                .into(),
        );
    }
    Ok(())
}
pub trait SecretVault: Send + Sync {
    fn read(&self, account: &str) -> Result<Option<String>, String>;
    fn write(&self, account: &str, value: &str) -> Result<(), String>;
}
pub struct Keychain;
impl SecretVault for Keychain {
    fn read(&self, account: &str) -> Result<Option<String>, String> {
        crate::acp::credentials::read_secret(account, "invalid stored credential")
    }
    fn write(&self, account: &str, value: &str) -> Result<(), String> {
        crate::acp::credentials::write_secret(
            account,
            value,
            "OS keychain write failed",
            "OS keychain verification failed",
        )
    }
}
// Serializes index updates across sessions. The index contains names only, in the keychain.
static STORE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn account(scope: &str, name: &str) -> String {
    format!("agent-secret:{scope}:{name}")
}
pub fn list(vault: &dyn SecretVault, scope: &str) -> Result<BTreeSet<String>, String> {
    match vault.read(&format!("agent-secret-index:{scope}"))? {
        None => Ok(BTreeSet::new()),
        Some(index) => serde_json::from_str(&index).map_err(|_| "invalid credential index".into()),
    }
}
/// Runs keychain work on a blocking thread: the OS may hold a read until the user
/// answers a prompt, and the host MCP runtime has a single thread.
pub async fn off_runtime<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "credential task failed")?
}
pub fn store(
    vault: &dyn SecretVault,
    scope: &str,
    name: &str,
    value: &str,
) -> Result<String, String> {
    validate_name(name)?;
    if value.chars().count() < 4 || value.contains('\0') {
        return Err("credential requires at least 4 characters and no NUL".into());
    }
    let _lock = STORE_LOCK.lock();
    let mut names = list(vault, scope)?;
    vault.write(&account(scope, name), value)?;
    names.insert(name.into());
    vault.write(
        &format!("agent-secret-index:{scope}"),
        &serde_json::to_string(&names).map_err(|_| "credential index failed")?,
    )?;
    log::info!("[agent-secrets] stored credential");
    Ok(format!("stored {name}"))
}
fn lower_percent(value: &str) -> String {
    let mut result = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        result.push(c);
        if c == '%' {
            for c in chars.by_ref().take(2) {
                result.push(c.to_ascii_lowercase());
            }
        }
    }
    result
}
pub fn mask(output: &str, secrets: &[(String, String)]) -> String {
    let mut patterns = Vec::new();
    for (name, value) in secrets {
        let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
        let url: String = value
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let full_url: String = value.bytes().map(|b| format!("%{b:02X}")).collect();
        for encoded in [
            value.clone(),
            base64::engine::general_purpose::STANDARD.encode(value),
            base64::engine::general_purpose::URL_SAFE.encode(value),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(value),
            base64::engine::general_purpose::STANDARD_NO_PAD.encode(value),
            hex.clone(),
            hex.to_uppercase(),
            url.clone(),
            lower_percent(&url),
            url.replace("%20", "+"),
            full_url.clone(),
            full_url.to_lowercase(),
        ] {
            if !encoded.is_empty() {
                patterns.push((encoded, format!("[secret:{name}]")));
            }
        }
    }
    patterns.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    // Match the original text so replacement labels cannot be masked again.
    let mut result = String::new();
    let mut rest = output;
    while !rest.is_empty() {
        if let Some((pattern, label)) = patterns.iter().find(|(p, _)| rest.starts_with(p)) {
            result.push_str(label);
            rest = &rest[pattern.len()..];
        } else {
            let c = rest.chars().next().unwrap();
            result.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    result
}
// Kill the whole shell group on cancellation, timeout, and completion, including
// background children that inherited credentials. No secret-bearing temp files.
#[cfg(unix)]
struct ProcessGroup(u32);
#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        // SAFETY: a negative pid targets the group created for this child.
        unsafe {
            libc::kill(-(self.0 as i32), libc::SIGKILL);
        }
    }
}
async fn capture(mut pipe: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>, String> {
    let mut kept = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let n = pipe
            .read(&mut chunk)
            .await
            .map_err(|_| "secret_exec output read failed")?;
        if n == 0 {
            break;
        }
        let n = n.min(1_000_000usize.saturating_sub(kept.len()));
        kept.extend_from_slice(&chunk[..n]);
    }
    Ok(kept)
}
pub async fn exec(
    vault: Arc<dyn SecretVault>,
    scope: &str,
    cwd: &str,
    input: ExecInput,
) -> Result<serde_json::Value, String> {
    let timeout = input.timeout_secs.unwrap_or(120);
    if timeout == 0 || timeout > 600 {
        return Err("timeout_secs must be 1-600".into());
    }
    let (scope, names) = (scope.to_owned(), input.secrets);
    let values = off_runtime(move || {
        let mut values = Vec::new();
        for name in names {
            validate_name(&name)?;
            let value = vault
                .read(&account(&scope, &name))?
                .ok_or_else(|| format!("secret_missing:{name}"))?;
            values.push((name, value));
        }
        Ok(values)
    })
    .await?;
    log::info!(
        "[agent-secrets] exec started ({} credentials)",
        values.len()
    );
    let mut command = tokio::process::Command::new("sh");
    command
        .arg("-c")
        .arg(&input.command)
        .current_dir(input.cwd.as_deref().unwrap_or(cwd))
        .envs(values.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|_| "secret_exec spawn failed")?;
    #[cfg(unix)]
    let group = ProcessGroup(child.id().ok_or("secret_exec process unavailable")?);
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let work = async move {
        let finished = async {
            let status = child.wait().await;
            // Background children hold the output pipes open. Kill them now so the
            // captures end with the shell; what it already wrote stays readable.
            #[cfg(unix)]
            drop(group);
            status
        };
        tokio::join!(finished, capture(stdout), capture(stderr))
    };
    let (status, out, err) = tokio::time::timeout(std::time::Duration::from_secs(timeout), work)
        .await
        .map_err(|_| "secret_exec timed out")?;
    let status = status.map_err(|_| "secret_exec wait failed")?;
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&out?),
        String::from_utf8_lossy(&err?)
    );
    let output: String = mask(&output, &values).chars().take(30_000).collect();
    log::info!("[agent-secrets] exec finished (code {:?})", status.code());
    Ok(serde_json::json!({"exit_code": status.code(), "output": output}))
}
