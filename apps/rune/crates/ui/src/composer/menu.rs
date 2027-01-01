//! What the slash and mention menus list (`slash-menu-model.ts` `buildSlashSections`,
//! `mention-menu-model.ts` `buildMentionSections`): sections of rows filtered by the query.
//! The slash menu lists the agent's skills and commands (while `$` calls the skills, each has a
//! menu of its own); the mention menu's root lists the two
//! categories, its Conversations panel the project's other chats, and its Explorer panel one
//! folder of the project (`/fs/ls`).

use std::collections::{BTreeMap, BTreeSet};

use model::persistence::terminal_layout::{STORE_VALUE_MAX_BYTES, stored_value_bytes};
use model::selector as sel;
use serde::Deserialize;
use serde_json::{Value, json};
use troupe_fuzzy::command_score;

/// A skill from the host's `/skills` route (`AgentSkillSummary`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub scope: String,
    pub path: String,
}

/// A thread note the mention menu offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRef {
    pub id: String,
    pub title: String,
    pub kind: String,
}

/// A chat the mention menu offers (`ConversationMatch`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRef {
    pub title: String,
    pub session_id: String,
    pub agent: Option<String>,
    /// `formatRelativeTimeFromMs` of the chat's last activity.
    pub age: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Skill(Skill),
    Command {
        name: String,
        description: Option<String>,
        hint: Option<String>,
    },
    Conversations,
    Notes,
    Explorer,
    /// The Canvas category: the open canvas's selection and page layers.
    Canvas,
    /// A layer, or the selection, on the open canvas.
    CanvasLayer(CanvasPick),
    Chat(ChatRef),
    Note(NoteRef),
    /// A folder to drill into.
    Dir(Entry),
    File(Entry),
    /// The Explorer folder itself, as a folder pill.
    UseFolder(Entry),
    /// A session config option's value (`SlashConfigItem`): picking it sets the option.
    Config {
        config_id: String,
        value_id: String,
        selected: bool,
    },
    /// A legacy session mode (`SlashModeItem`), listed when the agent has no config options.
    Mode { mode_id: String, selected: bool },
}

impl Row {
    /// A config or mode row the agent runs on now (`item.selected`).
    pub fn selected(&self) -> bool {
        matches!(self, Row::Config { selected: true, .. } | Row::Mode { selected: true, .. })
    }
}

/// A canvas row's pill: its label and node ids; `selection` for the Selection row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasPick {
    pub label: String,
    pub ids: Vec<String>,
    pub selection: bool,
}

/// What the Canvas panel lists (`CanvasListing`), read when the panel opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasListing {
    Loading,
    Ready(CanvasPage),
    Error,
}

/// The current page: its name, the selection (with its detail line) and its top-level layers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanvasPage {
    pub page_name: Option<String>,
    pub selection: Option<(CanvasPick, String)>,
    pub layers: Vec<(CanvasPick, String)>,
}

pub const CANVAS_ERROR: &str = "Couldn't read the canvas";
pub const CANVAS_EMPTY: &str = "Nothing on this canvas page yet.";
pub const CANVAS_NO_MATCH: &str = "No layers match. Try another name.";

/// A file or folder of the project (`MentionMatch`); a folder's `abs_path` ends in `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub rel_path: String,
    pub abs_path: String,
    pub dir: bool,
    pub ignored: bool,
}

impl Entry {
    /// The folder an Explorer panel lists, for a folder entry.
    pub fn folder(&self) -> String {
        self.abs_path.trim_end_matches('/').to_owned()
    }

    /// The file pill's text: a file's name, a folder's relative path with a `/`.
    pub fn display(&self) -> String {
        if self.dir { format!("{}/", self.rel_path) } else { self.name.clone() }
    }
}

/// One folder's `/fs/ls` read (`DirListing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing {
    Loading,
    Ready(Vec<Entry>),
    Error,
}

pub const LISTING_LOADING: &str = "Loading…";
pub const LISTING_ERROR: &str = "Couldn't list this folder";
pub const LISTING_EMPTY: &str = "This folder is empty";
const MAX_LISTING_ENTRIES: usize = 200;
/// A project file-name search lists at most this many files (`MAX_RESULTS`).
const MAX_SEARCH_FILES: usize = 100;
/// Folders are capped independently so files never crowd them out (`MAX_FOLDER_RESULTS`).
const MAX_SEARCH_FOLDERS: usize = 20;
/// Stored recents keep the newest twenty picks (`MENTION_RECENTS_CAP`).
const MAX_RECENTS: usize = 20;

pub(super) const FILES: &str = "Files";
pub(super) const FOLDERS: &str = "Folders";

pub const SLASH_EMPTY: &str = "No commands match. Try another name.";
/// The `/` and `$` menus with nothing to list, while `$` calls the skills: each names the other.
pub const COMMANDS_EMPTY: &str = "No commands match. Type $ for skills.";
pub const COMMANDS_LATER: &str = "Commands are listed once the chat starts. Type $ for skills.";
pub const SKILLS_LOADING: &str = "Loading skills…";
pub const SKILLS_NONE: &str = "No skills found. Type / for commands.";
pub const SKILLS_EMPTY: &str = "No skills match. Type / for commands.";

pub const MENTION_SEARCHING: &str = "Searching files and folders…";
pub const MENTION_EMPTY: &str = "No files or folders match. Try another name.";

/// `relativeDir`: `dir` under `root` with a trailing `/`, or empty for the root.
pub fn relative_dir(root: &str, dir: &str) -> String {
    match dir.strip_prefix(root).and_then(|rest| rest.strip_prefix('/')) {
        Some(rest) if dir != root => format!("{rest}/"),
        _ => String::new(),
    }
}

/// `normalizeRoot`: forward slashes, without the one trailing slash React strips.
pub fn normalize_root(root: &str) -> String {
    let root = root.replace('\\', "/");
    root.strip_suffix('/').map_or(root.clone(), str::to_owned)
}

fn path_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn abs_path(root: &str, rel_path: &str, dir: bool) -> String {
    let path = format!("{root}/{rel_path}");
    if dir { format!("{path}/") } else { path }
}

/// `listingPath`: the logical empty root means `/`, and a normalized Windows drive root
/// (`C:`) means `C:/`.
pub fn listing_path(dir: &str) -> String {
    if dir.is_empty() {
        "/".to_owned()
    } else if dir.len() == 2 && dir.ends_with(':') && dir.as_bytes()[0].is_ascii_alphabetic() {
        format!("{dir}/")
    } else {
        dir.to_owned()
    }
}

/// `toMentionMatch` over a `GET /search/file-names` answer, capped and deduplicated as the
/// composer's stream accumulator does (`capMatches`): 100 files, then 20 folders.
pub fn file_name_entries(root: &str, value: &Value) -> Option<Vec<Entry>> {
    let root = normalize_root(root);
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for hit in value.get("files")?.as_array()? {
        let rel_path = hit.get("path")?.as_str()?.to_owned();
        let dir = hit.get("kind").and_then(Value::as_str) == Some("dir");
        let entry = Entry {
            name: path_name(&rel_path).to_owned(),
            abs_path: abs_path(&root, &rel_path, dir),
            rel_path,
            dir,
            ignored: hit.get("ignored").and_then(Value::as_bool).unwrap_or(false),
        };
        if !seen.insert(entry.abs_path.clone()) {
            continue;
        }
        if entry.dir {
            if dirs.len() < MAX_SEARCH_FOLDERS {
                dirs.push(entry);
            }
        } else if files.len() < MAX_SEARCH_FILES {
            files.push(entry);
        }
    }
    files.extend(dirs);
    Some(files)
}

/// `fromStoredRecent` over a stored recents array. The cwd is only joined back onto the
/// stored relative path; it is not itself persisted.
pub fn parse_recent_entries(value: &Value, cwd: &str) -> Option<Vec<Entry>> {
    let root = normalize_root(cwd);
    value
        .as_array()?
        .iter()
        .map(|stored| {
            let rel_path = stored.get("relPath")?.as_str()?.to_owned();
            let dir = stored.get("kind").and_then(Value::as_str) == Some("dir");
            Some(Entry {
                name: stored.get("name")?.as_str()?.to_owned(),
                abs_path: abs_path(&root, &rel_path, dir),
                rel_path,
                dir,
                ignored: stored.get("ignored").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

/// `toStoredRecent` over the recents list: files omit `kind`, folders carry `"dir"`. Past the
/// host's value cap the oldest recents go (`trimListToCap(..., 'head')`).
pub fn recents_value(entries: &[Entry]) -> Value {
    recents_value_capped(entries, STORE_VALUE_MAX_BYTES)
}

fn recents_value_capped(entries: &[Entry], cap: usize) -> Value {
    let mut stored: Vec<Value> = entries
        .iter()
        .map(|e| {
            let mut stored = json!({ "relPath": e.rel_path, "name": e.name, "ignored": e.ignored });
            if e.dir {
                stored["kind"] = Value::from("dir");
            }
            stored
        })
        .collect();
    while !stored.is_empty() && stored_value_bytes(&Value::Array(stored.clone())) > cap {
        stored.pop();
    }
    Value::Array(stored)
}

#[cfg(test)]
pub(crate) fn recents_value_with_cap(entries: &[Entry], cap: usize) -> Value {
    recents_value_capped(entries, cap)
}

/// `pushRecent`: newest first, deduplicated by relative path and kind, capped at twenty.
pub fn push_recent(entries: &[Entry], entry: &Entry) -> Vec<Entry> {
    std::iter::once(entry.clone())
        .chain(entries.iter().filter(|e| e.rel_path != entry.rel_path || e.dir != entry.dir).cloned())
        .take(MAX_RECENTS)
        .collect()
}

/// `toListingMatch` over an `/fs/ls` answer. Paths come from `dir`, not the entry's `path`,
/// which the host may canonicalize.
pub fn listing_entries(value: &Value, dir: &str, root: &str) -> Option<Vec<Entry>> {
    let rel = relative_dir(root, dir);
    value
        .as_array()?
        .iter()
        .map(|e| {
            let name = e.get("name")?.as_str()?.to_owned();
            let is_dir = e.get("type").and_then(Value::as_str) == Some("directory");
            Some(Entry {
                rel_path: format!("{rel}{name}"),
                abs_path: if is_dir { format!("{dir}/{name}/") } else { format!("{dir}/{name}") },
                ignored: e.get("ignored").and_then(Value::as_bool).unwrap_or(false),
                dir: is_dir,
                name,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub description: Option<String>,
    pub row: Row,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub heading: Option<String>,
    /// A line under the heading: loading, empty, or a failed read.
    pub notice: Option<String>,
    pub items: Vec<Item>,
    /// The best item's score, for [`rank_sections`]; 0 where sections keep a fixed order.
    pub rank: f64,
}

impl Section {
    /// Whether it is a line of words alone.
    pub(super) fn is_note(&self) -> bool {
        self.heading.is_none() && self.items.is_empty() && self.notice.is_some()
    }

    fn of(heading: Option<String>, items: Vec<Item>) -> Section {
        Section { heading, notice: None, items, rank: 0.0 }
    }
}

/// The mention menu's panel (`MentionPanel`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Root,
    Conversations,
    Notes,
    /// One folder of the project, by absolute path without a trailing `/`.
    Explorer(String),
    /// The open canvas's selection and page layers.
    Canvas,
}

/// `scoreFields`: how a slash or mention row ranks against the trimmed filter. `None` drops the
/// row. A fuzzy hit on a name scores above 0 (cmdk's command-score, as in the palette); a detail
/// substring scores 0, below every name hit. An empty filter keeps every row at 0, in list order.
fn match_score(filter: &str, names: &[&str], details: &[&str]) -> Option<f64> {
    if filter.is_empty() {
        return Some(0.0);
    }
    let name = names.iter().map(|n| command_score(n, filter, &[])).fold(0.0, f64::max);
    if name > 0.0 {
        return Some(name);
    }
    let lower = filter.to_lowercase();
    details.iter().any(|d| d.to_lowercase().contains(&lower)).then_some(0.0)
}

/// The rows that match, best first, ties in list order (`rankByFields`).
fn rank_by<'a, T>(rows: &'a [T], score: impl Fn(&T) -> Option<f64>) -> Vec<(f64, &'a T)> {
    let mut scored: Vec<(f64, &'a T)> = rows.iter().filter_map(|row| Some((score(row)?, row))).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored
}

/// A section of scored rows, best first and otherwise in list order; `None` when no row
/// matched.
fn ranked_section(heading: &str, mut scored: Vec<(f64, Item)>) -> Option<Section> {
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rank = scored.first()?.0;
    let items = scored.into_iter().map(|(_, item)| item).collect();
    Some(Section { heading: Some(heading.to_owned()), notice: None, items, rank })
}

/// Orders a menu's sections by their best row, keeping list order on ties (cmdk's group sort).
/// Without it the slash menu's Skills section, always first, would put a weak fuzzy skill hit
/// above an exact command and take the highlight; the mention root's chats would do the same to
/// an exact file name.
pub fn rank_sections(sections: &mut [Section]) {
    sections.sort_by(|a, b| b.rank.total_cmp(&a.rank));
}

/// `buildSlashSections`' skills and commands: skills, then the agent's commands that do not
/// name an installed skill. [`option_sections`] adds the config and mode rows after them, and
/// [`rank_sections`] orders the lot once a filter scores them.
pub fn slash_sections(commands: &[Value], skills: &[Skill], filter: &str) -> Vec<Section> {
    let filter = super::js_trim(filter);
    let commands = command_items(commands, filter, '/', |name| !names_installed(skills, name));
    [ranked_section("Skills", skill_items(skills, filter, '/')), ranked_section("Commands", commands)].into_iter().flatten().collect()
}

/// The `/` menu's commands while `$` calls the skills: none that is a skill, installed or not.
pub fn command_sections(commands: &[Value], skills: &[Skill], filter: &str) -> Vec<Section> {
    let items = command_items(commands, super::js_trim(filter), '/', |name| promoted(name).is_none() && !names_installed(skills, name));
    ranked_section("Commands", items).into_iter().collect()
}

/// The `$` menu: the installed skills, then those only the agent knows, which it lists as
/// `skill:` commands. A pick of one of these is that command.
pub fn skill_sections(commands: &[Value], skills: &[Skill], filter: &str) -> Vec<Section> {
    let filter = super::js_trim(filter);
    let mut items = skill_items(skills, filter, '$');
    items.extend(command_items(commands, filter, '$', |name| promoted(name).is_some() && !names_installed(skills, name)));
    ranked_section("Skills", items).into_iter().collect()
}

/// The skills only the agent knows: each one's name and the `skill:` command that is it.
pub fn skill_commands(commands: &[Value], skills: &[Skill]) -> Vec<(String, String)> {
    let names = commands.iter().filter_map(|c| c.get("name")?.as_str());
    names.filter(|name| !names_installed(skills, name)).filter_map(|name| Some((promoted(name)?.to_owned(), name.to_owned()))).collect()
}

/// The skill a `skill:` command names, as it is spelled.
fn promoted(name: &str) -> Option<&str> {
    let name = super::js_trim(name);
    let head = name.get(..SKILL_COMMAND.len()).filter(|head| head.eq_ignore_ascii_case(SKILL_COMMAND))?;
    Some(super::js_trim(&name[head.len()..])).filter(|skill| !skill.is_empty())
}

const SKILL_COMMAND: &str = "skill:";

/// Whether the command `name` is one of `skills`, by its own name or its `skill:` one.
fn names_installed(skills: &[Skill], name: &str) -> bool {
    let bare = super::js_trim(name).to_lowercase();
    let skill = promoted(&bare);
    skills.iter().map(|s| super::js_trim(&s.name).to_lowercase()).any(|n| !n.is_empty() && (n == bare || skill == Some(n.as_str())))
}

fn skill_items(skills: &[Skill], filter: &str, mark: char) -> Vec<(f64, Item)> {
    skills
        .iter()
        .filter_map(|s| {
            let score = match_score(filter, &[&s.name], &[&s.description])?;
            Some((
                score,
                Item {
                    label: format!("{mark}{}", s.name),
                    description: (!s.description.is_empty()).then(|| s.description.clone()),
                    row: Row::Skill(s.clone()),
                },
            ))
        })
        .collect()
}

/// The agent's commands that `keep` takes. Under `$` a `skill:` command goes by its skill's name.
fn command_items(commands: &[Value], filter: &str, mark: char, keep: impl Fn(&str) -> bool) -> Vec<(f64, Item)> {
    commands
        .iter()
        .filter_map(|c| {
            let name = c.get("name")?.as_str()?.to_owned();
            if !keep(&name) {
                return None;
            }
            let shown = if mark == '$' { promoted(&name).unwrap_or(&name) } else { &name };
            let description = c.get("description").and_then(Value::as_str).map(str::to_owned);
            let hint = c
                .pointer("/input/hint")
                .and_then(Value::as_str)
                .map(|h| super::js_trim(h).to_owned())
                .filter(|h| !h.is_empty());
            let score = match_score(filter, &[shown], &[description.as_deref().unwrap_or("")])?;
            Some((
                score,
                Item {
                    label: format!("{mark}{shown}"),
                    description: description.clone(),
                    row: Row::Command { name, description, hint },
                },
            ))
        })
        .collect()
}

/// `KNOWN_CATEGORY_HEADINGS`, else the option's own name.
fn heading_for(option: &Value) -> String {
    match option.get("category").and_then(Value::as_str) {
        Some(sel::MODE_CATEGORY) => "Mode".to_owned(),
        Some(sel::MODEL_CATEGORY) => "Model".to_owned(),
        Some(sel::THOUGHT_LEVEL_CATEGORY) => "Thinking Level".to_owned(),
        _ => option.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
    }
}

/// `buildSlashSections`' config and mode rows: each config option as its own section (Model,
/// Thinking Level, ...), in the agent's order; with no config options, the legacy modes as one
/// Mode section. `live` holds each option's current value (a pending pick over the advertised
/// one), which marks the selected row.
pub fn option_sections(options: &[Value], live: &BTreeMap<String, String>, modes: Option<&Value>, filter: &str) -> Vec<Section> {
    let filter = super::js_trim(filter);
    let options = sel::drop_duplicate_singleton_config_options(options);
    let mut sections = Vec::new();
    if !options.is_empty() {
        for option in &options {
            let Some(id) = option.get("id").and_then(Value::as_str) else { continue };
            let name = option.get("name").and_then(Value::as_str).unwrap_or_default();
            let current = live.get(id).cloned().or_else(|| sel::stored_config_value(option));
            let items: Vec<(f64, Item)> = sel::flatten_config_option_values(option)
                .into_iter()
                .filter_map(|v| {
                    let score = match_score(filter, &[&v.name, name], &[v.description.as_deref().unwrap_or("")])?;
                    Some((
                        score,
                        Item {
                            label: v.name,
                            description: v.description,
                            row: Row::Config {
                                config_id: id.to_owned(),
                                selected: current.as_deref() == Some(v.value.as_str()),
                                value_id: v.value,
                            },
                        },
                    ))
                })
                .collect();
            sections.extend(ranked_section(&heading_for(option), items));
        }
        return sections;
    }
    let Some(modes) = modes else { return sections };
    let current = modes.get("currentModeId").and_then(Value::as_str);
    let items: Vec<(f64, Item)> = modes
        .get("availableModes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let mode_id = m.get("id").and_then(Value::as_str)?.to_owned();
            let label = m.get("name").and_then(Value::as_str).unwrap_or(&mode_id).to_owned();
            let description = m.get("description").and_then(Value::as_str).map(str::to_owned);
            let score = match_score(filter, &[&label], &[description.as_deref().unwrap_or("")])?;
            Some((
                score,
                Item {
                    label,
                    description,
                    row: Row::Mode { selected: current == Some(mode_id.as_str()), mode_id },
                },
            ))
        })
        .collect();
    sections.extend(ranked_section("Mode", items));
    sections
}

/// The folder name `basename` shows for a project path.
fn folder_name(root: &str) -> &str {
    root.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(root)
}

const MAX_ROOT_CHATS: usize = 5;

fn chat_item(c: &ChatRef) -> Item {
    Item {
        label: c.title.clone(),
        description: None,
        row: Row::Chat(c.clone()),
    }
}

/// A chat by its title, or by its agent's name below every title hit.
fn chat_score(chat: &ChatRef, filter: &str) -> Option<f64> {
    match_score(filter, &[&chat.title], &[chat.agent.as_deref().unwrap_or_default()])
}

fn note_item(note: &NoteRef) -> Item {
    Item {
        label: note.title.clone(),
        description: (!note.kind.is_empty()).then(|| note.kind.clone()),
        row: Row::Note(note.clone()),
    }
}

/// A note by its title, or by its kind below every title hit.
fn note_score(note: &NoteRef, filter: &str) -> Option<f64> {
    match_score(filter, &[&note.title], &[&note.kind])
}

/// A host-ranked file or folder hit, scored on what the host scored (its name, or its relative
/// path when the query spans folders), only to rank its section against the chats and notes.
fn entry_score(entry: &Entry, filter: &str) -> f64 {
    let target = if filter.contains(['/', '\\']) { &entry.rel_path } else { &entry.name };
    command_score(target, filter, &[])
}

/// File and folder search hits (`searchSections`): files first, then folders, each with its
/// project-relative path as the description, in the host's order. Each section's rank is its
/// best [`entry_score`].
fn search_sections(matches: &[Entry], filter: &str) -> Vec<Section> {
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in matches {
        if !seen.insert(entry.abs_path.clone()) {
            continue;
        }
        let item = (entry_score(entry, filter), entry_item(entry, Some(entry.rel_path.clone())));
        if entry.dir {
            if folders.len() < MAX_SEARCH_FOLDERS {
                folders.push(item);
            }
        } else {
            files.push(item);
        }
    }
    [(FILES, files), (FOLDERS, folders)]
        .into_iter()
        .filter(|(_, scored)| !scored.is_empty())
        .map(|(heading, scored)| Section {
            heading: Some(heading.to_owned()),
            notice: None,
            rank: scored.iter().map(|(score, _)| *score).fold(0.0, f64::max),
            items: scored.into_iter().map(|(_, item)| item).collect(),
        })
        .collect()
}

/// `buildMentionSections`. A query on the root or Explorer searches the whole project's file
/// names; the Conversations and Notes panels keep filtering their own rows. `root` is the
/// normalized project folder, `None` with no project; a project at `/` is `Some("")`. `canvas`
/// is set while the project's canvas is open (the root lists a Canvas category), with the
/// Canvas panel's listing once it was read.
#[allow(clippy::too_many_arguments)]
pub fn mention_sections(
    panel: &Panel,
    root: Option<&str>,
    chats: &[ChatRef],
    notes: &[NoteRef],
    filter: &str,
    listing: Option<&Listing>,
    matches: &[Entry],
    recents: &[Entry],
    canvas: Option<Option<&CanvasListing>>,
) -> Vec<Section> {
    let filter = super::js_trim(filter);
    let searching = !filter.is_empty();
    let has_root = root.is_some();
    let root = root.unwrap_or_default();
    match panel {
        // The canvas closed while its panel is open: no read can finish, so say it failed.
        Panel::Canvas if canvas.is_none() => vec![Section { heading: None, notice: Some(CANVAS_ERROR.to_owned()), items: Vec::new(), rank: 0.0 }],
        Panel::Canvas => canvas_sections(canvas.flatten(), filter),
        Panel::Conversations => {
            let items: Vec<Item> = rank_by(chats, |c| chat_score(c, filter)).into_iter().map(|(_, c)| chat_item(c)).collect();
            if items.is_empty() { vec![] } else { vec![Section::of(None, items)] }
        }
        Panel::Notes => {
            let items: Vec<Item> = rank_by(notes, |n| note_score(n, filter)).into_iter().map(|(_, n)| note_item(n)).collect();
            if items.is_empty() { vec![] } else { vec![Section::of(None, items)] }
        }
        // Each list keeps its best rows (the caps apply after ranking), then the sections order
        // by their best row.
        Panel::Root if searching => {
            let chat_hits = rank_by(chats, |c| chat_score(c, filter));
            let note_hits = rank_by(notes, |n| note_score(n, filter));
            let mut sections: Vec<Section> = [
                ranked_section("Conversations", chat_hits.into_iter().take(MAX_ROOT_CHATS).map(|(score, c)| (score, chat_item(c))).collect()),
                ranked_section("Notes", note_hits.into_iter().take(MAX_ROOT_CHATS).map(|(score, n)| (score, note_item(n))).collect()),
            ]
            .into_iter()
            .flatten()
            .collect();
            sections.extend(search_sections(matches, filter));
            rank_sections(&mut sections);
            sections
        }
        Panel::Explorer(_) if searching => search_sections(matches, filter),
        Panel::Explorer(dir) => explorer_sections(dir, root, recents, listing),
        Panel::Root => {
            let mut items = vec![Item {
                label: "Conversations".into(),
                description: Some(format!("{} in this project", chats.len())),
                row: Row::Conversations,
            }];
            if !notes.is_empty() {
                items.push(Item {
                    label: "Notes".into(),
                    description: Some(format!("{} in this chat", notes.len())),
                    row: Row::Notes,
                });
            }
            // With no folder to read (`!rootPath`) there is nothing to explore.
            if has_root {
                items.push(Item {
                    label: "Explorer".into(),
                    description: Some(format!("Files and folders in {}/", folder_name(root))),
                    row: Row::Explorer,
                });
            }
            if canvas.is_some() {
                items.push(Item {
                    label: "Canvas".into(),
                    description: Some("Selection and layers on the current page".into()),
                    row: Row::Canvas,
                });
            }
            vec![Section::of(None, items)]
        }
    }
}

/// `canvasSections`: the Selection row, then the page's layers under the page's name.
fn canvas_sections(listing: Option<&CanvasListing>, filter: &str) -> Vec<Section> {
    let notice = |text: &str| vec![Section { heading: None, notice: Some(text.to_owned()), items: Vec::new(), rank: 0.0 }];
    let page = match listing {
        None | Some(CanvasListing::Loading) => return notice(LISTING_LOADING),
        Some(CanvasListing::Error) => return notice(CANVAS_ERROR),
        Some(CanvasListing::Ready(page)) => page,
    };
    let item = |(pick, detail): &(CanvasPick, String)| Item { label: pick.label.clone(), description: Some(detail.clone()), row: Row::CanvasLayer(pick.clone()) };
    let mut sections = Vec::new();
    if let Some(selection) = page.selection.as_ref().filter(|(pick, _)| match_score(filter, &[&pick.label, "selection"], &[]).is_some()) {
        sections.push(Section::of(Some("Selection".into()), vec![item(selection)]));
    }
    let layers: Vec<Item> = rank_by(&page.layers, |(pick, _)| match_score(filter, &[&pick.label], &[])).into_iter().map(|(_, layer)| item(layer)).collect();
    if !layers.is_empty() {
        sections.push(Section::of(Some(page.page_name.clone().unwrap_or_else(|| "Page".into())), layers));
    }
    sections
}

fn entry_item(e: &Entry, description: Option<String>) -> Item {
    Item {
        label: e.name.clone(),
        description,
        row: if e.dir { Row::Dir(e.clone()) } else { Row::File(e.clone()) },
    }
}

/// `explorerSections`: at the project root the Recent section sits above the root listing.
fn explorer_sections(dir: &str, root: &str, recents: &[Entry], listing: Option<&Listing>) -> Vec<Section> {
    let all: Vec<&Entry> = match listing {
        Some(Listing::Ready(entries)) => entries.iter().collect(),
        _ => Vec::new(),
    };
    let notice = match listing {
        None | Some(Listing::Loading) => Some(LISTING_LOADING.to_owned()),
        Some(Listing::Error) => Some(LISTING_ERROR.to_owned()),
        Some(Listing::Ready(_)) if all.is_empty() => Some(LISTING_EMPTY.to_owned()),
        Some(Listing::Ready(_)) => None,
    };
    let items: Vec<Item> = all.iter().take(MAX_LISTING_ENTRIES).map(|e| entry_item(e, None)).collect();
    let hidden = all.len() - items.len();
    let mut sections = Vec::new();
    let heading = if dir == root {
        if !recents.is_empty() {
            sections.push(Section::of(
                Some("Recent".into()),
                recents.iter().map(|e| entry_item(e, Some(e.rel_path.clone()))).collect(),
            ));
        }
        Some(format!("{}/", folder_name(root)))
    } else {
        let rel = relative_dir(root, dir);
        let folder = Entry {
            name: folder_name(dir).to_owned(),
            rel_path: rel.trim_end_matches('/').to_owned(),
            abs_path: format!("{dir}/"),
            dir: true,
            ignored: false,
        };
        sections.push(Section::of(
            None,
            vec![Item { label: "Use this folder".into(), description: Some(rel), row: Row::UseFolder(folder) }],
        ));
        None
    };
    sections.push(Section { heading, notice, items, rank: 0.0 });
    if hidden > 0 {
        sections.push(Section {
            heading: None,
            notice: Some(format!("{hidden} more not shown. Type a name to search.")),
            items: Vec::new(),
            rank: 0.0,
        });
    }
    sections
}

/// Every item in order, for the highlight.
pub fn flat(sections: &[Section]) -> Vec<&Item> {
    sections.iter().flat_map(|s| s.items.iter()).collect()
}
