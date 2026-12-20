//! Self-heal candidates for an `npx` cache entry whose package executable is
//! missing (issue: Windows `'codex-acp' is not recognized as an internal or
//! external command`, POSIX `sh: codex-acp: command not found`).
//!
//! npx runs the package bin through its script shell (`cmd` on Windows, `sh`
//! on POSIX). When the cached `<cache>/_npx/<hash>/node_modules/.bin/<bin>`
//! shim is gone, that shell prints the "not found" line and the stderr names
//! no `_npx` path, so the path-based scan in `npx_selfheal` finds nothing.
//! This module derives the entry from the launch args instead, the way
//! libnpmexec does: the first 16 hex characters of the sha512 of the package
//! specs, sorted and joined with `\n` (npm 10 through 12).
//!
//! A candidate also needs the missing bin to be one the launched package
//! declares, so an unrelated tool the agent runs never counts.
//!
//! Nothing here deletes. A candidate is only a location; `npx_selfheal`
//! validates it and confirms on disk that the shim really is missing before
//! removing the entry.

use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha512};

use super::npx_selfheal::{NpxCandidate, NpxCorruptionReason};
use crate::acp::config::AgentConfig;

/// Length of the hex entry name libnpmexec uses under `_npx`.
const NPX_HASH_LEN: usize = 16;

/// The package executable a shell reported as missing, from either the
/// Windows `cmd` wording or a POSIX `sh` / `dash` line.
pub(super) fn missing_bin_name(diagnostic: &str) -> Option<String> {
    for line in diagnostic.lines() {
        let line = line.trim();
        if let Some(bin) = cmd_not_recognized(line).or_else(|| sh_not_found(line)) {
            return Some(bin.to_string());
        }
    }
    None
}

/// `'<bin>' is not recognized as an internal or external command,`
fn cmd_not_recognized(line: &str) -> Option<&str> {
    const TAIL: &str = "' is not recognized as an internal or external command";
    let lower = line.to_ascii_lowercase();
    let end = lower.find(TAIL)?;
    let start = line[..end].rfind('\'')? + 1;
    valid_bin(&line[start..end])
}

/// `sh: <bin>: command not found` (bash 3.2, macOS), `sh: line 1: <bin>:
/// command not found` (bash 4+ as `sh`), `sh: 1: <bin>: not found` (dash),
/// and the same with a `/bin/sh:` or `bash:` shell name.
/// The shell prefix may sit mid-line, as in `Process exited with exit status:
/// 127: sh: <bin>: command not found`.
fn sh_not_found(line: &str) -> Option<&str> {
    line.match_indices(": ").find_map(|(at, _)| {
        let token = line[..at].rsplit(char::is_whitespace).next()?;
        let shell = token.rsplit('/').next().unwrap_or(token);
        if !matches!(shell, "sh" | "bash" | "dash") {
            return None;
        }
        sh_not_found_after_shell(&line[at + 2..])
    })
}

/// `[line ]N: <bin>: [command ]not found`, or the same without the number.
fn sh_not_found_after_shell(rest: &str) -> Option<&str> {
    let rest = match rest.split_once(": ") {
        Some((at, after)) if is_line_number(at) => after,
        _ => rest,
    };
    let (bin, tail) = rest.split_once(':')?;
    let tail = tail.trim();
    if tail != "command not found" && tail != "not found" {
        return None;
    }
    valid_bin(bin.trim())
}

/// `1` (dash) or `line 1` (bash).
fn is_line_number(text: &str) -> bool {
    let digits = match text.strip_prefix("line") {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => text,
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// A bin name npm would link: one path segment, no shell metacharacters.
fn valid_bin(bin: &str) -> Option<&str> {
    let ok = !bin.is_empty()
        && bin != "."
        && bin != ".."
        && bin.len() <= 214
        && bin
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '+'));
    ok.then_some(bin)
}

/// npm/npx options known to take the next argument as their value when
/// written without `=`.
const VALUE_OPTIONS: [&str; 12] = [
    "--registry",
    "--cache",
    "--userconfig",
    "--globalconfig",
    "--prefix",
    "--loglevel",
    "--workspace",
    "-w",
    "--node-options",
    "--script-shell",
    "--shell",
    "--location",
];

/// npx/npm flags known to take no value. Any other option written without
/// `=` may take the next argument (npm reads `--fetch-retries 5` that way),
/// so it makes the package unreadable and inference is declined.
const BOOLEAN_FLAGS: [&str; 12] = [
    "-y",
    "--yes",
    "--no",
    "-q",
    "--quiet",
    "-s",
    "--silent",
    "-d",
    "--offline",
    "--prefer-offline",
    "--prefer-online",
    "--ignore-scripts",
];

/// Package specs npx installs for these launch args, in libnpmexec's terms:
/// every `--package` / `-p` value, or else the first positional argument.
/// Empty when the set cannot be read with certainty: `--call` / `-c` runs a
/// shell line instead of a package bin, and local specs are hashed by npm
/// after it resolves them, so a set containing one is never reduced.
pub(super) fn npx_package_specs(args: &[String]) -> Vec<String> {
    let mut packages = Vec::new();
    let mut first_positional = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            first_positional = iter.next().cloned();
            break;
        }
        if arg == "-p" || arg == "--package" {
            if let Some(value) = iter.next() {
                packages.push(value.clone());
            }
            continue;
        }
        if let Some(value) = arg.strip_prefix("--package=") {
            packages.push(value.to_string());
            continue;
        }
        if arg == "-c" || arg == "--call" || arg.starts_with("--call=") {
            return Vec::new();
        }
        if VALUE_OPTIONS.contains(&arg.as_str()) {
            iter.next();
            continue;
        }
        if arg.starts_with('-') {
            let known_flag = BOOLEAN_FLAGS.contains(&arg.as_str())
                || arg.starts_with("--no-")
                || (arg.starts_with("--") && arg.contains('='));
            if !known_flag {
                return Vec::new();
            }
            continue;
        }
        first_positional = Some(arg.clone());
        break;
    }
    if packages.is_empty() {
        packages.extend(first_positional);
    }
    if packages.iter().any(|spec| looks_like_local_spec(spec)) {
        return Vec::new();
    }
    packages
}

fn looks_like_local_spec(spec: &str) -> bool {
    spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with('~')
        || spec.starts_with("file:")
        || spec.contains('\\')
        || spec.as_bytes().get(1) == Some(&b':')
}

/// libnpmexec's `_npx` entry name for a single-package launch, which is how
/// every built-in agent starts. npm sorts several specs with
/// `localeCompare(b, 'en')`, which byte order does not reproduce, so a
/// multi-package launch gets no name rather than a wrong one.
pub(super) fn npx_entry_hash(packages: &[String]) -> Option<String> {
    let [spec] = packages else {
        return None;
    };
    let digest = Sha512::digest(spec.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(hex[..NPX_HASH_LEN].to_string())
}

/// This launch's `_npx/<hash>` location in the cache npm uses for it, when
/// the diagnostic names a missing package executable. The location counts
/// whether or not the entry exists, so a spawn that fails while another
/// spawn's repair is under way finds that repair and retries. Bin ownership
/// and the missing shim are checked under the gate, just before removal.
pub(super) fn candidates(
    config: &AgentConfig,
    diagnostic: &str,
    npx_roots: &[PathBuf],
) -> Vec<NpxCandidate> {
    let Some(bin) = missing_bin_name(diagnostic) else {
        return Vec::new();
    };
    let packages = npx_package_specs(&config.args);
    let Some(hash) = npx_entry_hash(&packages) else {
        return Vec::new();
    };
    // The agent process inherits the host's working directory (it is spawned
    // without `current_dir`), so that is where npm looks for a project npmrc.
    let cwd = std::env::current_dir().ok();
    let Some(root) = effective_npx_root(config, npx_roots, cwd.as_deref()) else {
        return Vec::new();
    };
    vec![NpxCandidate {
        entry_dir: root.join(hash),
        reason: NpxCorruptionReason::MissingBin,
        missing_bin: Some(bin),
    }]
}

/// The one `_npx` directory npm uses for this launch, so a pathless repair
/// never picks an entry by existence in a cache npm is not reading: the
/// agent's `npm_config_cache`, else Troupe's own, else the OS default
/// (`$HOME/.npm`, or `%LocalAppData%\npm-cache` on Windows). An environment
/// value outranks any `.npmrc`, as in npm. The default is used only when no
/// project, user or global `.npmrc` sets `cache`. A `--cache`,
/// `--userconfig`, `--globalconfig` or `--prefix` argument, such an
/// `.npmrc`, or a root outside `npx_roots` declines.
pub(super) fn effective_npx_root(
    config: &AgentConfig,
    npx_roots: &[PathBuf],
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    // These pick the cache, or the npmrc files that may set it, on the
    // command line; this does not resolve them, so it infers nothing.
    const CONFIG_OPTIONS: [&str; 4] = ["--cache", "--userconfig", "--globalconfig", "--prefix"];
    if config.args.iter().any(|arg| {
        CONFIG_OPTIONS.iter().any(|option| {
            arg == option
                || arg
                    .strip_prefix(option)
                    .is_some_and(|rest| rest.starts_with('='))
        })
    }) {
        return None;
    }
    let from_config = config
        .env
        .iter()
        .find(|(key, value)| {
            key.eq_ignore_ascii_case("npm_config_cache") && !value.trim().is_empty()
        })
        .map(|(_, value)| PathBuf::from(value.trim()));
    let from_process = || {
        ["npm_config_cache", "NPM_CONFIG_CACHE"]
            .iter()
            .find_map(|var| std::env::var_os(var).filter(|value| !value.is_empty()))
            .map(PathBuf::from)
    };
    let from_default = || {
        if npmrc_files(config, cwd)
            .iter()
            .any(|file| npmrc_sets_cache(file))
        {
            log::info!("[acp] npx self-heal: an .npmrc sets the npm cache; not inferring an entry");
            return None;
        }
        default_npm_cache(config)
    };
    let cache = npm_reported_cache(config, cwd)
        .or(from_config)
        .or_else(from_process)
        .or_else(from_default)?;
    let root = std::fs::canonicalize(cache.join("_npx")).ok()?;
    npx_roots.contains(&root).then_some(root)
}

/// The `npmrc` files npm reads for this launch: the project one at the local
/// prefix found from `cwd`, the ones `npm_config_userconfig` /
/// `npm_config_globalconfig` name, else the user's `~/.npmrc` and the usual
/// global locations.
fn npmrc_files(config: &AgentConfig, cwd: Option<&Path>) -> Vec<PathBuf> {
    let env_value = |name: &str| {
        config
            .env
            .iter()
            .find(|(key, value)| key.eq_ignore_ascii_case(name) && !value.trim().is_empty())
            .map(|(_, value)| PathBuf::from(value.trim()))
            .or_else(|| {
                [name.to_string(), name.to_ascii_uppercase()]
                    .iter()
                    .find_map(|var| std::env::var_os(var).filter(|v| !v.is_empty()))
                    .map(PathBuf::from)
            })
    };
    let home_var = if cfg!(target_os = "windows") {
        "USERPROFILE"
    } else {
        "HOME"
    };
    let mut files: Vec<PathBuf> = cwd
        .map(|cwd| local_prefix(cwd).join(".npmrc"))
        .into_iter()
        .collect();
    match env_value("npm_config_userconfig") {
        Some(file) => files.push(file),
        None => files.extend(env_value(home_var).map(|home| home.join(".npmrc"))),
    }
    match env_value("npm_config_globalconfig") {
        Some(file) => files.push(file),
        None if cfg!(target_os = "windows") => {
            files.extend(env_value("APPDATA").map(|dir| dir.join("npm").join("etc").join("npmrc")));
        }
        None => files.extend(
            [
                "/etc/npmrc",
                "/usr/local/etc/npmrc",
                "/opt/homebrew/etc/npmrc",
            ]
            .iter()
            .map(PathBuf::from),
        ),
    }
    files
}

/// npm's local prefix: the nearest directory at or above `cwd` holding a
/// `package.json` or `node_modules`, else `cwd` itself.
pub(super) fn local_prefix(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|dir| dir.join("package.json").exists() || dir.join("node_modules").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// True when an ini-style `npmrc` assigns `cache`.
pub(super) fn npmrc_sets_cache(file: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return false;
    };
    text.lines().any(|line| {
        let line = line.trim();
        !line.starts_with(';')
            && !line.starts_with('#')
            && line
                .split_once('=')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("cache"))
    })
}

fn default_npm_cache(config: &AgentConfig) -> Option<PathBuf> {
    let var = if cfg!(target_os = "windows") {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    let base = config
        .env
        .iter()
        .find(|(key, value)| key.eq_ignore_ascii_case(var) && !value.trim().is_empty())
        .map(|(_, value)| PathBuf::from(value.trim()))
        .or_else(|| {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })?;
    Some(if cfg!(target_os = "windows") {
        base.join("npm-cache")
    } else {
        base.join(".npm")
    })
}

/// True when `bin` is one the launched package installs, so its missing
/// shim is this entry's damage and not a tool the agent ran itself. A
/// package whose own `package.json` is gone from the entry is damaged
/// whatever the bin, so it counts too. Specs whose name cannot be read
/// (aliases, git, URLs) never count.
pub(super) fn launch_owns_bin(entry_dir: &Path, packages: &[String], bin: &str) -> bool {
    packages
        .iter()
        .filter_map(|spec| package_name(spec))
        .any(|name| {
            let manifest = entry_dir
                .join("node_modules")
                .join(name)
                .join("package.json");
            match std::fs::read_to_string(&manifest) {
                Ok(text) => declared_bins(&text, name)
                    .iter()
                    .any(|declared| declared == bin),
                Err(error) => error.kind() == ErrorKind::NotFound,
            }
        })
}

/// The registry package name of an npx spec: `@scope/name@1.2.3` gives
/// `@scope/name`, `name@^1` gives `name`.
fn package_name(spec: &str) -> Option<&str> {
    if spec.contains(':') || spec.contains('#') {
        return None;
    }
    let name = match spec.strip_prefix('@') {
        Some(rest) => {
            let slash = rest.find('/')?;
            let end = rest[slash..]
                .find('@')
                .map_or(spec.len(), |at| slash + at + 1);
            &spec[..end]
        }
        None => spec.split('@').next()?,
    };
    let bare = name.rsplit('/').next()?;
    (!bare.is_empty() && !name.contains("..")).then_some(name)
}

/// Bin names a `package.json` declares: the keys of a `bin` object, or the
/// unscoped package name for a `bin` string (npm's rule).
fn declared_bins(package_json: &str, name: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(package_json) else {
        return Vec::new();
    };
    match value.get("bin") {
        Some(serde_json::Value::String(_)) => {
            vec![name.rsplit('/').next().unwrap_or(name).to_string()]
        }
        Some(serde_json::Value::Object(map)) => map.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// True when the entry's shim for `bin` is absent (or a dangling link), so
/// the shell's "not found" really came from this cache entry.
pub(super) fn is_bin_shim_missing(entry_dir: &Path, bin: &str) -> bool {
    let bin_dir = entry_dir.join("node_modules").join(".bin");
    let shim = if cfg!(target_os = "windows") {
        bin_dir.join(format!("{bin}.cmd"))
    } else {
        bin_dir.join(bin)
    };
    matches!(std::fs::metadata(shim), Err(error) if error.kind() == ErrorKind::NotFound)
}

const NPM_CONFIG_TIMEOUT: Duration = Duration::from_secs(15);

#[cfg(test)]
thread_local! {
    /// What `npm config get cache` reports in tests; no npm is run.
    pub(super) static NPM_CACHE_FOR_TEST: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The cache npm itself reports for this launch's environment (`npm config
/// get cache`), which honours every `.npmrc` (project, user, global and the
/// one bundled with npm). Without it a cache moved off the OS default is
/// never found and a damaged entry there is never repaired (#2935). A repair
/// asks several times, so one answer is reused briefly.
pub(super) fn npm_reported_cache(config: &AgentConfig, cwd: Option<&Path>) -> Option<PathBuf> {
    #[cfg(test)]
    {
        let _ = (config, cwd);
        NPM_CACHE_FOR_TEST.with(|cell| cell.borrow().clone())
    }
    #[cfg(not(test))]
    {
        use std::sync::Mutex;
        use std::time::Instant;
        const REUSE_FOR: Duration = Duration::from_secs(60);
        type Answer = (
            Instant,
            Option<PathBuf>,
            Vec<(String, String)>,
            Option<PathBuf>,
        );
        static LAST: Mutex<Option<Answer>> = Mutex::new(None);
        let mut key: Vec<(String, String)> = config
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        key.sort();
        let mut last = LAST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = cwd.map(Path::to_path_buf);
        if let Some((at, at_dir, env, cache)) = last.as_ref() {
            if *at_dir == dir && *env == key && at.elapsed() < REUSE_FOR {
                return cache.clone();
            }
        }
        let cache = query_npm_cache(config, cwd);
        match &cache {
            Some(path) => log::info!(
                "[acp] npx self-heal: npm reports its cache at {}",
                path.display()
            ),
            None => log::info!("[acp] npx self-heal: could not read the npm cache from npm"),
        }
        *last = Some((Instant::now(), dir, key, cache.clone()));
        cache
    }
}

/// Run `npm config get cache` the way the agent is launched: same env, PATH
/// and working directory (npm reads the project `.npmrc` from there), with
/// the Windows `.cmd` shim resolved.
#[cfg_attr(test, allow(dead_code))]
fn query_npm_cache(config: &AgentConfig, cwd: Option<&Path>) -> Option<PathBuf> {
    use agent_client_protocol::schema::v1::McpServer;
    let probe = AgentConfig {
        config_id: None,
        name: "npm".to_string(),
        command: "npm".to_string(),
        args: vec!["config".to_string(), "get".to_string(), "cache".to_string()],
        env: config.env.clone(),
        allow_terminal: false,
    };
    let McpServer::Stdio(stdio) = probe.to_mcp_server(None) else {
        return None;
    };
    let mut command = Command::new(&stdio.command);
    crate::process_util::background_command_hygiene(&mut command);
    command
        .args(&stdio.args)
        .envs(stdio.env.iter().map(|var| (&var.name, &var.value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let Ok(text) = rx.recv_timeout(NPM_CONFIG_TIMEOUT) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    if !child.wait().is_ok_and(|status| status.success()) {
        return None;
    }
    let path = PathBuf::from(text.trim());
    path.is_absolute().then_some(path)
}

#[cfg(test)]
#[path = "npx_missing_bin_tests.rs"]
mod tests;
