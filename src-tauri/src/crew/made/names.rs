//! What an answer names, in whatever language: its links, what stands between
//! backticks, whole paths, and the names of the files and folders that count.
//! Names are looked for in the words, not words for names, so one with spaces is
//! found without any marks.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

use super::{kind, look, Stamped, Turn};
use crate::crew::rooms::works::file_in;

/// The bytes of an answer that are read, and its marks that are looked up.
const MAX_READ: usize = 64 * 1024;
const MAX_MARKS: usize = 100;

/// In the order of the answer, each once.
pub struct Named {
    pub files: Vec<PathBuf>,
    /// Below the home folder.
    pub folders: Vec<PathBuf>,
    /// The pictures that the answer shows itself.
    pub shown: HashSet<PathBuf>,
}

/// Finds what is named in the answer and the proofs of `turn`. A file that
/// counts and is not in `files` yet is added there.
pub fn named(turn: &Turn, tools: &HashSet<PathBuf>, files: &mut Vec<Stamped>) -> Named {
    let answer = &turn.answer[..turn.answer.floor_char_boundary(MAX_READ)];
    let mut text = without_blocks(answer);
    for proof in turn.proofs {
        text.push_str(&format!("`{}`\n", file_in(proof)));
    }
    let (mut shown, mut found) = (HashSet::new(), Vec::new());
    for (at, name, is_picture) in marks(&text).into_iter().take(MAX_MARKS) {
        let readings = readings(&name);
        let file = readings.iter().find_map(|name| look::one(turn, name));
        let file = file.or_else(|| {
            let mut readings = readings.iter();
            readings.find_map(|name| look::in_folders(turn, name, files))
        });
        let Some(file) = file else {
            // It may be the name of a file in some folder.
            text.push_str(&readings.join("\n"));
            text.push('\n');
            continue;
        };
        if is_picture {
            shown.insert(file.path.clone());
        }
        found.push((at, file.path.clone()));
        if !files.iter().any(|known| known.path == file.path) {
            files.push(file);
        }
    }
    let text = text.replace('\\', "/");
    let mut text = Text {
        // Only ASCII, so every place stays the same.
        small: text.to_ascii_lowercase(),
        text,
        used: Vec::new(),
    };
    let paths = files.iter();
    let paths = paths.filter_map(|file| Some((file.below.as_deref()?, file)));
    let paths: BTreeMap<&Path, &Stamped> = paths.collect();
    for (at, of_name) in text.find_all(turn, paths.keys().copied(), true) {
        let of_name = of_name.into_iter().filter_map(|path| paths.get(path));
        let is_at_top = |file: &Stamped| file.path.parent() == Some(turn.home);
        let likeliest =
            of_name.max_by_key(|file| (is_at_top(file), tools.contains(&file.path), file.at));
        found.extend(likeliest.map(|file| (at, file.path.clone())));
    }
    // The folders that hold something a person opens, as they are written on the
    // disk: "two invoices" does not name "Invoices".
    let is_opened = |path: &&&Path| path.file_name().is_some_and(kind::is_for_people);
    let opened = paths.keys().filter(is_opened);
    let holders = opened.flat_map(|path| path.ancestors().skip(1));
    let holders = holders.filter(|holder| holder.file_name().is_some());
    let holders: BTreeSet<&Path> = holders.collect();
    let mut folders = Vec::new();
    for (at, of_name) in text.find_all(turn, holders.into_iter(), false) {
        // Of two with one name nobody knows which.
        if of_name.len() == 1 {
            folders.extend(of_name.into_iter().map(|folder| (at, folder.to_path_buf())));
        }
    }
    // In a folder of the user the host does not search, so of the files there
    // it knows by name those that a tool wrote. Whole paths come first.
    let mut given = look::given(turn);
    given.sort_by_key(|(names, _)| Reverse(names[0].len()));
    for (names, file) in given {
        if let Some(at) = names.iter().find_map(|name| text.find(name, true)) {
            found.push((at, file.path.clone()));
            if !files.iter().any(|known| known.path == file.path) {
                files.push(file);
            }
        }
    }
    Named {
        files: in_order(found),
        folders: in_order(folders),
        shown,
    }
}

fn in_order(mut found: Vec<(usize, PathBuf)>) -> Vec<PathBuf> {
    found.sort();
    let mut seen = HashSet::new();
    found.retain(|(_, path)| seen.insert(path.clone()));
    found.into_iter().map(|(_, path)| path).collect()
}

/// `answer` without its blocks of code: what a list of a folder shows is not
/// what the answer is about.
fn without_blocks(answer: &str) -> String {
    let mut is_block = false;
    let lines = answer.lines().filter(|line| {
        let is_edge = line.trim_start().starts_with("```");
        is_block ^= is_edge;
        !is_block && !is_edge
    });
    lines.flat_map(|line| [line, "\n"]).collect()
}

/// The links, what is between backticks, and whole paths: where each is, its
/// name, and whether it is a picture that is shown.
fn marks(text: &str) -> Vec<(usize, String, bool)> {
    let mut marks = Vec::new();
    let mut add = |at, name: &str, is_picture| marks.push((at, name.to_string(), is_picture));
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
    let ends = line.match_indices(')').map(|(at, _)| &line[..at]);
    let count = |target: &str, bracket: char| target.matches(bracket).count();
    let mut targets = ends.filter(|target| count(target, '(') == count(target, ')'));
    // `invoice.pdf "The invoice"`
    let target = targets.next()?;
    Some(target.split(" \"").next().unwrap_or(target).trim())
}

/// What the marked `name` may mean, the likeliest first.
fn readings(name: &str) -> Vec<String> {
    let name = file_in(name);
    // `file:///C:/invoice.pdf`
    let drive = name.strip_prefix('/');
    let drive = drive.filter(|name| name.get(1..2) == Some(":"));
    let name = drive.unwrap_or(name);
    let mut readings = vec![name.to_string()];
    let decoded = percent_decode_str(name).decode_utf8_lossy().into_owned();
    // `notes.md#prices`
    let place = decoded.rsplit_once('#').map(|(name, _)| name.to_string());
    readings.extend(place);
    readings.push(decoded);
    readings
}

struct Text {
    text: String,
    /// The same in small letters.
    small: String,
    /// What was read as a name already.
    used: Vec<Range<usize>>,
}

impl Text {
    /// The names of `paths`, which are below the home folder, that are in the
    /// text: where each stands first, and all that have it. Longer names go first:
    /// "Old invoice.pdf" does not name "invoice.pdf".
    fn find_all<'a>(
        &mut self,
        turn: &Turn,
        paths: impl Iterator<Item = &'a Path>,
        in_small: bool,
    ) -> Vec<(usize, BTreeSet<&'a Path>)> {
        let homes: Vec<&Path> = turn.home_is_also.iter().map(|home| &**home).collect();
        let homes = [&homes[..], &[turn.home, Path::new("."), Path::new("")]].concat();
        let mut names: BTreeMap<String, BTreeSet<&Path>> = BTreeMap::new();
        for path in paths {
            let whole = homes.iter().map(|home| home.join(path));
            for name in whole.chain(path.file_name().map(PathBuf::from)) {
                let mut name = name.to_string_lossy().replace('\\', "/");
                if in_small {
                    name.make_ascii_lowercase();
                }
                names.entry(name).or_default().insert(path);
            }
        }
        let mut names: Vec<_> = names.into_iter().collect();
        names.sort_by_key(|(name, _)| Reverse(name.len()));
        let found = names.into_iter();
        found
            .filter_map(|(name, paths)| Some((self.find(&name, in_small)?, paths)))
            .collect()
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
