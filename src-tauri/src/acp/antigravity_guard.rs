//! Whether `agy acp` runs tools without asking the host, whatever mode its
//! session reports.
//!
//! The Antigravity CLI applies the saved rules in
//! `<gemini dir>/antigravity-cli/settings.json` in every mode: with
//! `toolPermission: "always-proceed"` or `permissions.allow: ["command(*)"]`
//! the session still reports `default` and runs commands unasked. No flag
//! overrides that for one launch. So work that has to ask first does not run
//! while those settings, or `--dangerously-skip-permissions`, let tools act
//! unasked.
//!
//! The rules `/permissions` keeps in its shared and project scopes count too
//! ([`shared`]). No login file is read. Neither the log nor the refusal holds
//! a path or the target of a rule.

use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::antigravity_cli::{gemini_dir_arg, home_dir, is_cli_launch};
use super::config::AgentConfig;

mod shared;

const SKIP_FLAG: &str = "dangerously-skip-permissions";
const CLI_DIR: &str = "antigravity-cli";
const SETTINGS_FILE: &str = "settings.json";
const MAX_SETTINGS_BYTES: u64 = 4 * 1024 * 1024;
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Actions that change something or reach outside. `read_file` is not one.
/// `unsandboxed` runs commands outside the sandbox on business accounts.
const GUARDED: [&str; 7] = [
    "command",
    "unsandboxed",
    "write_file",
    "mcp",
    "read_url",
    "execute_url",
    "download_url",
];

/// Why `agy acp` may act without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The launch has `--dangerously-skip-permissions`.
    SkipFlag,
    /// `toolPermission` lets tools run unasked.
    Policy(&'static str),
    /// A `permissions.allow` rule for this action is in force.
    AllowRule(&'static str),
    Unreadable,
    Malformed,
}

impl Refusal {
    /// For the log.
    fn code(self) -> &'static str {
        match self {
            Self::SkipFlag => "skip-permissions-flag",
            Self::Policy(policy) | Self::AllowRule(policy) => policy,
            Self::Unreadable => "settings-unreadable",
            Self::Malformed => "settings-malformed",
        }
    }

    /// What is wrong, as a clause.
    #[must_use]
    pub fn cause(self) -> String {
        match self {
            Self::SkipFlag => format!(
                "Antigravity is started with --{SKIP_FLAG}, so it runs tools without asking"
            ),
            Self::Policy(policy) => format!(
                "the Antigravity CLI setting toolPermission is \"{policy}\", so Antigravity \
                 runs tools without asking"
            ),
            Self::AllowRule(action) => format!(
                "an allow rule for {action} in the Antigravity permissions lets Antigravity \
                 run tools without asking"
            ),
            Self::Unreadable => "Troupe could not read the Antigravity CLI settings, so it \
                                 cannot tell whether Antigravity asks before it runs tools"
                .to_string(),
            Self::Malformed => "the Antigravity CLI settings (settings.json) are not valid, so \
                                Troupe cannot tell whether Antigravity asks before it runs tools"
                .to_string(),
        }
    }

    /// What the user can change, as a clause.
    #[must_use]
    pub fn remedy(self) -> String {
        match self {
            Self::SkipFlag => format!("remove --{SKIP_FLAG} from the agent's arguments"),
            Self::Policy(_) => {
                "set toolPermission to \"request-review\" in the Antigravity CLI settings"
                    .to_string()
            }
            Self::AllowRule(action) => format!(
                "remove that rule with /permissions in the Antigravity CLI, or add \
                 {action}(*) to its ask rules"
            ),
            Self::Unreadable => "check that the settings file can be read".to_string(),
            Self::Malformed => "correct the settings file".to_string(),
        }
    }

    /// The whole refusal for work that does not start.
    #[must_use]
    pub fn message(self) -> String {
        format!(
            "{}. To fix this, {}, then try again.",
            self.cause(),
            self.remedy()
        )
    }
}

/// What decides whether one `agy acp` launch asks. The settings are read at
/// each check, so a change counts from the next turn.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CliGuard {
    skips_permissions: bool,
    /// `None` when the home folder is not known.
    folders: Option<Folders>,
}

#[derive(Clone, PartialEq, Eq)]
struct Folders {
    gemini: PathBuf,
    /// The folder of `settings.json`.
    cli: PathBuf,
}

impl std::fmt::Debug for CliGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliGuard")
            .field("skips_permissions", &self.skips_permissions)
            .finish_non_exhaustive()
    }
}

impl CliGuard {
    /// The guard of `config` as the agent process gets it, with the account's
    /// `--gemini-dir`. `None` for any other agent.
    pub(crate) fn of(config: &AgentConfig) -> Option<Self> {
        if !is_cli_launch(config) {
            return None;
        }
        let home = child_home(config);
        Some(Self {
            skips_permissions: skips_permissions(&config.args),
            folders: Folders::of(&config.args, home.as_deref()),
        })
    }

    /// `Err` when this launch may act unasked. `work` names what is refused
    /// in the log.
    pub(crate) fn check(&self, work: &str) -> Result<(), Refusal> {
        let checked = match &self.folders {
            _ if self.skips_permissions => Err(Refusal::SkipFlag),
            Some(folders) => folders.check(),
            None => Err(Refusal::Unreadable),
        };
        if let Err(refusal) = checked {
            log::warn!(
                "[acp-antigravity] {work} refused: Antigravity may act without asking ({})",
                refusal.code()
            );
        }
        checked
    }

    /// [`Self::check`] off the async runtime.
    pub(crate) async fn check_async(self, work: &'static str) -> Result<(), Refusal> {
        tokio::task::spawn_blocking(move || self.check(work))
            .await
            .unwrap_or_else(|_| {
                log::warn!("[acp-antigravity] {work} refused: the settings check failed");
                Err(Refusal::Unreadable)
            })
    }
}

/// The home folder the agent process sees.
fn child_home(config: &AgentConfig) -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    config
        .env
        .iter()
        .find(|(key, _)| key.as_str() == name || (cfg!(windows) && key.eq_ignore_ascii_case(name)))
        .map(|(_, value)| PathBuf::from(value))
        .or_else(home_dir)
        .filter(|home| !home.as_os_str().is_empty())
}

/// `(name, value)` of a flag as Go reads it: `-name`, `--name`, `--name=value`.
fn flag(arg: &str) -> Option<(&str, Option<&str>)> {
    let flag = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-'))?;
    Some(match flag.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (flag, None),
    })
}

/// Whether the launch skips permissions. Only a plain `false` turns it off.
fn skips_permissions(args: &[String]) -> bool {
    args.iter()
        .filter_map(|arg| flag(arg))
        .any(|(name, value)| {
            name.replace('_', "-") == SKIP_FLAG && !matches!(value, Some("false" | "0"))
        })
}

/// The last value of the flag `name`, spelled with `-` or `_`.
fn flag_value(args: &[String], name: &str) -> Option<String> {
    let mut found = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let Some((given, value)) = flag(arg) else {
            continue;
        };
        if given.replace('_', "-") != name {
            continue;
        }
        let value = value.or_else(|| rest.next().map(String::as_str));
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            found = Some(value.to_string());
        }
    }
    found
}

impl Folders {
    /// `<gemini dir>/<app data dir>/<cli dir>`. The CLI puts a relative
    /// `--gemini-dir` under the home folder.
    fn of(args: &[String], home: Option<&Path>) -> Option<Self> {
        let gemini = gemini_dir_arg(args).unwrap_or_else(|| PathBuf::from(".gemini"));
        let gemini = if gemini.is_absolute() {
            gemini
        } else {
            home?.join(gemini)
        };
        let mut cli = gemini.join(
            flag_value(args, "app-data-dir")
                .as_deref()
                .unwrap_or(CLI_DIR),
        );
        if let Some(sub) = flag_value(args, "cli-dir-name") {
            cli.push(sub);
        }
        Some(Self { gemini, cli })
    }

    fn check(&self) -> Result<(), Refusal> {
        let mut rules = match read_file(&self.cli.join(SETTINGS_FILE))? {
            Some(bytes) => match read_settings(&bytes)? {
                Some(rules) => rules,
                None => return Ok(()),
            },
            None => Rules::default(),
        };
        shared::add_rules(&self.gemini, &self.cli, &mut rules)?;
        rules.check()
    }
}

/// The content of a file; `None` when there is none.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, Refusal> {
    let unreadable = |error: std::io::Error| {
        log::warn!(
            "[acp-antigravity] the CLI settings could not be read: {:?}",
            error.kind()
        );
        Refusal::Unreadable
    };
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        // Opening a pipe would block.
        Ok(_) => return Err(Refusal::Unreadable),
        // A link that leads nowhere is no missing file.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                _ => Err(Refusal::Unreadable),
            };
        }
        Err(error) => return Err(unreadable(error)),
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes))
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(Refusal::Unreadable);
    }
    Ok(Some(bytes))
}

/// Permission rules `action(target)`. Deny wins over ask, and ask over allow.
#[derive(Default)]
struct Rules {
    allow: Vec<String>,
    /// The ask and deny rules.
    over: Vec<String>,
}

impl Rules {
    fn check(&self) -> Result<(), Refusal> {
        for action in self.allow.iter().filter_map(|rule| guarded_action(rule)) {
            // What lets work through has to be spelled exactly: the CLI
            // ignores `Command(*)` and `command( * )`.
            let everything = format!("{action}(*)");
            if !self.over.contains(&everything) {
                return Err(Refusal::AllowRule(action));
            }
        }
        Ok(())
    }
}

/// A member that is set. Go reads `null` as unset.
fn member<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn rule_list(permissions: &Map<String, Value>, key: &str) -> Result<Vec<String>, Refusal> {
    let Some(list) = member(permissions, key) else {
        return Ok(Vec::new());
    };
    list.as_array()
        .ok_or(Refusal::Malformed)?
        .iter()
        .map(|rule| rule.as_str().map(str::to_string).ok_or(Refusal::Malformed))
        .collect()
}

/// The rules of `settings.json`; `None` under `strict`, which asks even where
/// an allow rule matches.
fn read_settings(bytes: &[u8]) -> Result<Option<Rules>, Refusal> {
    let bytes = bytes.strip_prefix(BOM).unwrap_or(bytes);
    let settings = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(settings)) => settings,
        Ok(Value::Null) => return Ok(Some(Rules::default())),
        _ => return Err(Refusal::Malformed),
    };
    let policy = match member(&settings, "toolPermission") {
        Some(policy) => policy.as_str().ok_or(Refusal::Malformed)?,
        None => "",
    };
    let rules = match member(&settings, "permissions") {
        Some(permissions) => {
            let permissions = permissions.as_object().ok_or(Refusal::Malformed)?;
            let mut over = rule_list(permissions, "ask")?;
            over.extend(rule_list(permissions, "deny")?);
            Rules {
                allow: rule_list(permissions, "allow")?,
                over,
            }
        }
        None => Rules::default(),
    };
    match policy
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "always-proceed" => Err(Refusal::Policy("always-proceed")),
        "proceed-in-sandbox" => Err(Refusal::Policy("proceed-in-sandbox")),
        _ if policy == "strict" => Ok(None),
        _ => Ok(Some(rules)),
    }
}

/// The guarded action an allow rule `action(target)` is for.
fn guarded_action(rule: &str) -> Option<&'static str> {
    let action = rule.split('(').next().unwrap_or(rule).trim();
    GUARDED
        .into_iter()
        .find(|guarded| guarded.eq_ignore_ascii_case(action))
}

#[cfg(test)]
#[path = "antigravity_guard_tests.rs"]
pub(crate) mod tests;
