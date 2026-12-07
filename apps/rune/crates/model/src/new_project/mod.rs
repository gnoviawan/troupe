//! The new project form (`NewProjectModal`): the name a folder suggests, the doubled or
//! duplicate name warning, the built-in templates (`lib/project-templates.ts`) and the
//! creation run (`runScaffoldAndGit`): make the root, init git when asked and still empty,
//! scaffold the template, register the project, then probe `.git`.
//!
//! The folder picker the Browse button opens (`DirectoryPicker`) is [`picker`].

pub mod picker;

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::prefs::EnvVar;

/// A template's env var (`{ key, value, isSecret? }`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateEnv {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_secret: Option<bool>,
}

/// A file a template writes, its `{{projectName}}` filled in at scaffold time.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TemplateFile {
    pub path: String,
    pub content: String,
}

/// `ProjectTemplate`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub default_shell: Option<String>,
    #[serde(default)]
    pub env_vars: Option<Vec<TemplateEnv>>,
    #[serde(default)]
    pub dirs: Option<Vec<String>>,
    #[serde(default)]
    pub files: Option<Vec<TemplateFile>>,
}

impl Template {
    /// The env vars a project made from this template starts with.
    #[must_use]
    pub fn project_env(&self) -> Option<Vec<EnvVar>> {
        self.env_vars.as_ref().map(|vars| {
            vars.iter()
                .map(|v| EnvVar {
                    key: v.key.clone(),
                    value: v.value.clone(),
                    is_secret: v.is_secret,
                })
                .collect()
        })
    }
}

/// `BUILT_IN_TEMPLATES`, in the select's order; the first is the empty project.
#[must_use]
pub fn templates() -> &'static [Template] {
    static TEMPLATES: OnceLock<Vec<Template>> = OnceLock::new();
    TEMPLATES.get_or_init(|| serde_json::from_str(include_str!("templates.json")).expect("bundled templates parse"))
}

/// The template `id` names, else the empty project.
#[must_use]
pub fn template(id: &str) -> &'static Template {
    let all = templates();
    all.iter().find(|t| t.id == id).unwrap_or(&all[0])
}

/// The name a picked folder suggests (`handlePathChange`): its last segment, or nothing for a
/// filesystem root (`/`, `C:\`, `\\server\share`), `.` or `..`.
#[must_use]
pub fn derive_name(path: &str) -> String {
    let trimmed = path.trim();
    let stripped = trimmed.trim_end_matches(['/', '\\']);
    if stripped.is_empty() || is_drive(stripped) || is_unc_share_root(stripped) {
        return String::new();
    }
    let base = stripped.rsplit(['/', '\\']).next().unwrap_or_default();
    if base == "." || base == ".." {
        return String::new();
    }
    base.to_owned()
}

/// `C:`.
fn is_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// `\\server\share` (React's `uncRootRe`: backslashes lead, one separator between).
fn is_unc_share_root(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("\\\\") else { return false };
    let mut parts = rest.split(['/', '\\']);
    matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(b), None) if !a.is_empty() && !b.is_empty())
}

/// The shortest fragment a name repeats exactly twice (`DOUBLED_NAME_RE = /^(.{2,}?)\1$/`).
fn doubled(name: &str) -> Option<&str> {
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    let n = chars.len();
    if n < 4 || n % 2 != 0 {
        return None;
    }
    let half = chars[n / 2].0;
    (name[..half] == name[half..]).then(|| &name[..half])
}

/// The warning under the name field (never a block): a name typed twice, or one a project
/// already has.
#[must_use]
pub fn name_warning<'a>(name: &str, existing: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(unit) = doubled(trimmed) {
        return Some(format!("\"{trimmed}\" looks like the same name typed twice — did you mean \"{unit}\"?"));
    }
    if existing.into_iter().any(|n| n == trimmed) {
        return Some(format!("A project named \"{trimmed}\" already exists."));
    }
    None
}

/// `interpolate`: `{{projectName}}` becomes the name lowercased, anything but `a-z0-9_-` a dash.
#[must_use]
pub fn interpolate(content: &str, project_name: &str) -> String {
    let safe: String = project_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' { c } else { '-' })
        .collect();
    content.replace("{{projectName}}", &safe)
}

/// `scaffoldProject`'s `joinPath`: forward slashes, single separators, a UNC base keeps `//`.
fn join(base: &str, child: &str) -> String {
    let (unc, content) = match base.strip_prefix("//") {
        Some(rest) => (true, rest),
        None => (false, base),
    };
    let mut joined = String::with_capacity(content.len() + child.len() + 1);
    for c in format!("{content}/{child}").chars() {
        if c == '/' && joined.ends_with('/') {
            continue;
        }
        joined.push(c);
    }
    if unc { format!("//{joined}") } else { joined }
}

/// One HTTP call of the creation run.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Get(String),
    Post(&'static str, Value),
}

/// What the run asks the app to do next.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Http(Call),
    /// Register the project (`add_project`), remembering its shell and env vars first.
    Register,
    /// Settled; `git_repo` when `.git` was made or found.
    Done { git_repo: bool },
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Start,
    Root,
    Recheck,
    GitInit,
    Scaffold(usize),
    Register,
    ProbeDir,
    ProbeFile,
    Done,
}

/// What the form submits.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub name: String,
    pub path: String,
    pub color: String,
    pub shell: String,
    pub template: String,
    /// The switch was on, the folder read empty, and that read was for this path.
    pub init_git: bool,
}

/// The creation run (`runScaffoldAndGit`), one call at a time. Feed each answer to
/// [`Creation::answer`]; a refusal of a step that must succeed fails the run.
#[derive(Clone, Debug, PartialEq)]
pub struct Creation {
    pub plan: Plan,
    stage: Stage,
    steps: Vec<(String, Call)>,
    /// `gitInitSucceeded`: this run's own `git init` worked.
    inited: bool,
    /// A `.git` folder or `gitdir:` file was found afterwards.
    found: bool,
}

/// An answer: the reply's `data`, or the refusal's message.
pub type Answer = Result<Value, String>;

impl Creation {
    #[must_use]
    pub fn new(plan: Plan) -> Creation {
        let t = template(&plan.template);
        let base = plan.path.replace('\\', "/").trim_end_matches('/').to_owned();
        let mut steps = Vec::new();
        if t.id != "empty" {
            steps.push((
                "SCAFFOLD_BASE".to_owned(),
                Call::Post("/fs/mkdir", json!({ "path": base })),
            ));
            for dir in t.dirs.iter().flatten() {
                steps.push((format!("Failed to create directory {dir}"), Call::Post("/fs/mkdir", json!({ "path": join(&base, dir) }))));
            }
            for file in t.files.iter().flatten() {
                let content = interpolate(&file.content, &plan.name);
                steps.push((
                    format!("Failed to create file {}", file.path),
                    Call::Post("/fs/write", json!({ "path": join(&base, &file.path), "content": content })),
                ));
            }
        }
        Creation { plan, stage: Stage::Start, steps, inited: false, found: false }
    }

    #[must_use]
    pub fn template(&self) -> &'static Template {
        template(&self.plan.template)
    }

    /// The first call.
    pub fn start(&mut self) -> Next {
        self.stage = Stage::Root;
        Next::Http(Call::Post("/fs/mkdir", json!({ "path": self.plan.path })))
    }

    fn after_git(&mut self) -> Next {
        self.scaffold(0)
    }

    fn scaffold(&mut self, i: usize) -> Next {
        match self.steps.get(i) {
            Some((_, call)) => {
                self.stage = Stage::Scaffold(i);
                Next::Http(call.clone())
            }
            None => {
                self.stage = Stage::Register;
                Next::Register
            }
        }
    }

    /// The answer to the last call (or `Ok(Value::Null)` once the project is registered).
    pub fn answer(&mut self, answer: Answer) -> Next {
        match self.stage {
            Stage::Start | Stage::Done => Next::Failed("The run is not waiting for an answer".into()),
            Stage::Root => match answer {
                Err(e) => self.fail(if e.is_empty() { "Failed to create root directory".into() } else { e }),
                Ok(_) if self.plan.init_git => {
                    self.stage = Stage::Recheck;
                    Next::Http(Call::Get(format!("/fs/ls?path={}", encode(&self.plan.path))))
                }
                Ok(_) => self.after_git(),
            },
            // Re-confirmed just before init: the folder may have filled since the form read it.
            Stage::Recheck => match answer {
                Ok(v) if v.as_array().is_none_or(Vec::is_empty) => {
                    self.stage = Stage::GitInit;
                    Next::Http(Call::Post("/git/init", json!({ "cwd": self.plan.path })))
                }
                _ => self.after_git(),
            },
            Stage::GitInit => {
                self.inited = answer.is_ok();
                self.after_git()
            }
            Stage::Scaffold(i) => match answer {
                Ok(_) => self.scaffold(i + 1),
                Err(e) => {
                    let what = &self.steps[i].0;
                    let message = if what == "SCAFFOLD_BASE" { format!("Failed to create base directory: {e}") } else { format!("{what}: {e}") };
                    self.fail(message)
                }
            },
            Stage::Register => match answer {
                Err(e) => self.fail(e),
                Ok(_) if self.inited => self.done(),
                Ok(_) => {
                    self.stage = Stage::ProbeDir;
                    Next::Http(Call::Get(format!("/fs/ls?path={}", encode(&format!("{}/.git", self.plan.path)))))
                }
            },
            Stage::ProbeDir => match answer {
                Ok(_) => {
                    self.found = true;
                    self.done()
                }
                Err(_) => {
                    self.stage = Stage::ProbeFile;
                    Next::Http(Call::Get(format!("/fs/read?path={}", encode(&format!("{}/.git", self.plan.path)))))
                }
            },
            Stage::ProbeFile => {
                self.found = answer.is_ok_and(|v| v.get("content").and_then(Value::as_str).is_some_and(|c| c.starts_with("gitdir:")));
                self.done()
            }
        }
    }

    fn done(&mut self) -> Next {
        self.stage = Stage::Done;
        Next::Done { git_repo: self.inited || self.found }
    }

    fn fail(&mut self, message: String) -> Next {
        self.stage = Stage::Done;
        Next::Failed(message)
    }

    /// The toast while the run works.
    #[must_use]
    pub fn loading_message(&self) -> String {
        let name = &self.template().name;
        if self.plan.init_git { format!("Initializing git and scaffolding {name}...") } else { format!("Scaffolding {name}...") }
    }

    /// The toast once it is done.
    #[must_use]
    pub fn success_message(&self) -> String {
        let name = &self.template().name;
        if !self.plan.init_git {
            return format!("{name} template scaffolded successfully!");
        }
        if self.git_inited() {
            format!("Git repository initialized and {name} template scaffolded successfully!")
        } else {
            format!("{name} template scaffolded successfully! (Git initialization failed)")
        }
    }

    /// `gitInitSucceeded`.
    #[must_use]
    pub fn git_inited(&self) -> bool {
        self.inited
    }
}

/// `encodeURIComponent` for a query value.
#[must_use]
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;
