//! What an answer names, in whatever language: its links, what stands between
//! backticks, whole paths, and the names of the files and folders that count.
//! Names are looked for in the words, not words for names, so one with spaces is
//! found without any marks.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

use super::{kind, look, Stamped, Turn};
use crate::crew::rooms::works::file_in;

/// The bytes of an answer that are read.
const MAX_READ: usize = 64 * 1024;
/// The marks of an answer that are looked up on the disk.
const MAX_MARKS: usize = 100;
/// "in" and "of" are words, even where a folder is called so.
const SHORTEST_FOLDER: usize = 3;

/// In the order of the answer, each once.
#[derive(Debug, Default)]
pub struct Named {
    pub files: Vec<PathBuf>,
    /// Below the home folder.
    pub folders: Vec<PathBuf>,
    /// The pictures that the answer shows itself.
    pub shown: HashSet<PathBuf>,
}

/// A name that is marked as one, and where in the answer.
struct Mark {
    at: usize,
    name: String,
    is_picture: bool,
}

/// Finds what is named in the answer and the proofs of `turn`. A file that
/// counts and is not in `files` yet is added there.
pub fn named(turn: &Turn, tools: &HashSet<PathBuf>, files: &mut Vec<Stamped>) -> Named {
    let answer = &turn.answer[..turn.answer.floor_char_boundary(MAX_READ)];
    let mut text = without_blocks(answer);
    let mut marks = marks(&text);
    for proof in turn.proofs {
        let name = file_in(proof).to_string();
        text.push('\n');
        marks.push(Mark {
            at: text.len(),
            name: name.clone(),
            is_picture: false,
        });
        text.push_str(&name);
    }
    let mut shown = HashSet::new();
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for mark in marks.iter().take(MAX_MARKS) {
        let readings = readings(&mark.name);
        let file = readings.iter().find_map(|name| look::one(turn, name));
        let Some(file) = file else {
            // It may be the name of a file in some folder.
            for name in &readings[1..] {
                text.push('\n');
                text.push_str(name);
            }
            continue;
        };
        if mark.is_picture {
            shown.insert(file.path.clone());
        }
        found.push((mark.at, file.path.clone()));
        if !files.iter().any(|known| known.path == file.path) {
            files.push(file);
        }
    }
    // Only ASCII, so that every place in the text stays the same.
    let mut text = Text::new(text.replace('\\', "/"));
    found.extend(text.files(turn, tools, files));
    Named {
        folders: in_order(text.folders(turn, files)),
        files: in_order(found),
        shown,
    }
}

fn in_order(mut found: Vec<(usize, PathBuf)>) -> Vec<PathBuf> {
    found.sort();
    let mut seen = HashSet::new();
    let paths = found.into_iter().map(|(_, path)| path);
    paths.filter(|path| seen.insert(path.clone())).collect()
}

/// `answer` without its blocks of code: what a list of a folder shows is not
/// what the answer is about.
fn without_blocks(answer: &str) -> String {
    let mut is_block = false;
    let mut text = String::new();
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            is_block = !is_block;
        } else if !is_block {
            text.push_str(line);
        }
        text.push('\n');
    }
    text
}

/// The links, what is between backticks, and whole paths.
fn marks(text: &str) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut add = |at: usize, name: &str, is_picture: bool| {
        marks.push(Mark {
            at,
            name: name.to_string(),
            is_picture,
        });
    };
    for (at, _) in text.match_indices("](") {
        let opens = text[..at].rfind('[');
        let is_picture = opens.is_some_and(|open| text[..open].ends_with('!'));
        if let Some(target) = target(&text[at + 2..]) {
            add(at, target, is_picture);
        }
    }
    let mut line_at = 0;
    for line in text.split_inclusive('\n') {
        let mut at = line_at;
        for (n, piece) in line.split('`').enumerate() {
            if n % 2 == 1 {
                add(at, piece, false);
            }
            at += piece.len() + 1;
        }
        let mut at = line_at;
        for word in line.split(' ') {
            let name =
                word.trim_matches(|c: char| c.is_whitespace() || "()[]<>*_\"'`,;:!?".contains(c));
            let is_drive = matches!(name.as_bytes(), [_, b':', b'\\' | b'/', ..]);
            if name.starts_with('/') || name.starts_with("~/") || is_drive {
                add(at, name.trim_end_matches('.'), false);
            }
            at += word.len() + 1;
        }
        line_at += line.len();
    }
    marks
}

/// Where a link leads whose address begins at the start of `rest`. The name of a
/// file may have brackets and spaces.
fn target(rest: &str) -> Option<&str> {
    let line = rest.lines().next()?;
    if let Some(line) = line.strip_prefix('<') {
        return line.split_once('>').map(|(target, _)| target);
    }
    let mut open = 0_usize;
    let end = line.char_indices().find_map(|(at, c)| {
        match c {
            '(' => open += 1,
            ')' if open == 0 => return Some(at),
            ')' => open -= 1,
            _ => {}
        }
        None
    })?;
    let target = line[..end].trim();
    // `invoice.pdf "The invoice"`
    let without_title = target
        .strip_suffix('"')
        .and_then(|target| target.split_once(" \""));
    Some(without_title.map_or(target, |(target, _)| target))
}

/// What the marked `name` may mean, the likeliest first.
fn readings(name: &str) -> Vec<String> {
    let name = file_in(name);
    // `file:///C:/invoice.pdf`
    let name = match name.strip_prefix('/') {
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => drive,
        _ => name,
    };
    let mut readings = vec![name.to_string()];
    let decoded = percent_decode_str(name).decode_utf8_lossy().into_owned();
    let place = |name: &str| Some(name.rsplit_once('#')?.0.to_string());
    readings.extend(place(name));
    readings.extend(place(&decoded));
    readings.push(decoded);
    readings
}

/// A path as an answer writes it.
fn written(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The ways to write `below`, a path below the home folder.
fn ways(turn: &Turn, below: &Path) -> Vec<String> {
    let homes = std::iter::once(turn.home).chain(turn.home_is_also.iter().map(|home| &**home));
    let whole = homes.map(|home| written(&home.join(below)));
    let below = written(below);
    whole.chain([format!("./{below}"), below.clone()]).collect()
}

struct Text {
    text: String,
    small: String,
    /// What was read as a name already.
    used: Vec<Range<usize>>,
}

impl Text {
    fn new(text: String) -> Self {
        Self {
            small: text.to_ascii_lowercase(),
            text,
            used: Vec::new(),
        }
    }

    /// The files whose name or path is in the text. Longer names go first:
    /// "Old invoice.pdf" does not name "invoice.pdf".
    fn files(
        &mut self,
        turn: &Turn,
        tools: &HashSet<PathBuf>,
        files: &[Stamped],
    ) -> Vec<(usize, PathBuf)> {
        let mut names: BTreeMap<String, Vec<&Stamped>> = BTreeMap::new();
        for file in files {
            let Some(below) = &file.below else { continue };
            let name = below.file_name().map(|name| written(Path::new(name)));
            for name in ways(turn, below).into_iter().chain(name) {
                let of_name = names.entry(name.to_ascii_lowercase()).or_default();
                if !of_name.contains(&file) {
                    of_name.push(file);
                }
            }
        }
        let mut found = Vec::new();
        for (name, of_name) in longest_first(names) {
            let Some(at) = self.find(&name, true) else {
                continue;
            };
            let is_whole = |file: &Stamped| {
                let below = file.below.as_deref().map(written);
                below.is_some_and(|below| below.eq_ignore_ascii_case(&name))
            };
            let likeliest = of_name
                .into_iter()
                .max_by_key(|file| (is_whole(file), tools.contains(&file.path), file.at));
            found.extend(likeliest.map(|file| (at, file.path.clone())));
        }
        found
    }

    /// The folders that hold something a person opens and are in the text as
    /// they are written on the disk: "two invoices" does not name "Invoices".
    fn folders(&mut self, turn: &Turn, files: &[Stamped]) -> Vec<(usize, PathBuf)> {
        let mut folders = BTreeSet::new();
        for below in files.iter().filter_map(|file| file.below.as_deref()) {
            if below.file_name().is_some_and(kind::is_for_people) {
                let above = below.ancestors().skip(1);
                folders.extend(above.filter(|folder| !folder.as_os_str().is_empty()));
            }
        }
        let mut names: BTreeMap<String, Vec<&Path>> = BTreeMap::new();
        for folder in folders {
            let name = folder.file_name().map(|name| written(Path::new(name)));
            for name in ways(turn, folder).into_iter().chain(name) {
                let of_name = names.entry(name).or_default();
                if !of_name.contains(&folder) {
                    of_name.push(folder);
                }
            }
        }
        let mut found = Vec::new();
        for (name, of_name) in longest_first(names) {
            if name.chars().count() < SHORTEST_FOLDER {
                continue;
            }
            // Of two with one name nobody knows which.
            if let (&[folder], Some(at)) = (&of_name[..], self.find(&name, false)) {
                found.push((at, folder.to_path_buf()));
            }
        }
        found
    }

    /// Where `name` stands first as a name of its own. Every such place is used
    /// up.
    fn find(&mut self, name: &str, in_small: bool) -> Option<usize> {
        let text = if in_small { &self.small } else { &self.text };
        let mut first = None;
        for (at, _) in text.match_indices(name) {
            let place = at..at + name.len();
            let is_used = |used: &Range<usize>| used.start < place.end && place.start < used.end;
            if !self.used.iter().any(is_used) && stands_alone(text, &place) {
                self.used.push(place);
                first.get_or_insert(at);
            }
        }
        first
    }
}

fn longest_first<T>(names: BTreeMap<String, T>) -> Vec<(String, T)> {
    let mut names: Vec<_> = names
        .into_iter()
        .filter(|(name, _)| !name.is_empty())
        .collect();
    names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    names
}

/// Whether what is around `place` is not a part of the name there.
fn stands_alone(text: &str, place: &Range<usize>) -> bool {
    // Letters without capitals are of scripts that put no space between words.
    let goes_on = |c: char| c.is_numeric() || c.is_lowercase() || c.is_uppercase() || c == '_';
    let before = text[..place.start].chars().next_back();
    let mut after = text[place.end..].chars();
    let is_begun = before.is_some_and(|c| goes_on(c) || "-./%~".contains(c));
    let is_left_open = match after.next() {
        Some('.' | '/') => after.next().is_some_and(goes_on),
        Some(c) => goes_on(c),
        None => false,
    };
    !is_begun && !is_left_open
}
