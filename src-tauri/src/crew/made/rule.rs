//! Which of the files that count get a row under the answer. The design has it
//! as a table, and so have the tests.

use std::collections::HashSet;
use std::path::PathBuf;

use super::look::Walk;
use super::names::Named;
use super::{kind, How, Made, Row, Stamped};

/// More than these are one row for their folder.
const MAX_ROWS: usize = 3;

/// The rows of a turn after which `walk` was found. `is_alone` when the member
/// worked in no other chat meanwhile.
pub fn rows(walk: &Walk, named: &Named, tools: &HashSet<PathBuf>, is_alone: bool) -> Made {
    let is_left = |file: &&Stamped| !named.shown.contains(&file.path);
    let names = named.files.iter();
    let files = names.filter_map(|path| walk.files.iter().find(|file| &file.path == path));
    let mut files: Vec<&Stamped> = files.filter(is_left).collect();
    let mut folders: Vec<(&PathBuf, Vec<&Stamped>)> = Vec::new();
    // What a folder holds is known only when all was looked at.
    for folder in named.folders.iter().filter(|_| walk.is_whole) {
        let is_inside = |file: &&Stamped| {
            let below = file.below.as_ref();
            !file.is_doubtful
                && is_for_people(file)
                && below.is_some_and(|below| below.starts_with(folder))
        };
        let inside: Vec<&Stamped> = walk.files.iter().filter(is_inside).collect();
        if inside.len() > MAX_ROWS {
            folders.push((folder, inside));
        } else {
            let known = files.clone();
            let new = inside.into_iter().filter(is_left);
            files.extend(new.filter(|file| !known.contains(file)));
        }
    }
    if files.is_empty() && folders.is_empty() {
        return not_named(walk, is_left, tools, is_alone);
    }
    if files.len() + folders.len() > MAX_ROWS {
        if let Some(row) = in_one_folder(&files).filter(|_| folders.is_empty()) {
            return first_ones(vec![row]);
        }
        files.retain(|file| !folders.iter().any(|(_, inside)| inside.contains(file)));
    }
    let mut rows: Vec<Row> = files.into_iter().cloned().map(Row::File).collect();
    let folders = folders.into_iter();
    rows.extend(folders.map(|(below, files)| folder(below.clone(), &files)));
    first_ones(rows)
}

/// The answer names nothing: what a person would open, when it is little or in
/// one folder, and surely of this chat.
fn not_named(
    walk: &Walk,
    is_left: impl Fn(&&Stamped) -> bool,
    tools: &HashSet<PathBuf>,
    is_alone: bool,
) -> Made {
    let counts = |file: &&Stamped| {
        let is_from_here = is_alone || tools.contains(&file.path);
        let is_of_turn = file.in_turn && !file.is_doubtful;
        is_of_turn && file.how != How::Placed && is_from_here && is_for_people(file)
    };
    let files = walk.files.iter().filter(|_| walk.is_whole).filter(counts);
    let files: Vec<&Stamped> = files.collect();
    let left: Vec<&Stamped> = files.iter().copied().filter(is_left).collect();
    if left.len() <= MAX_ROWS {
        return first_ones(left.into_iter().cloned().map(Row::File).collect());
    }
    first_ones(in_one_folder(&files).into_iter().collect())
}

fn is_for_people(file: &Stamped) -> bool {
    file.path.file_name().is_some_and(kind::is_for_people)
}

fn folder(below: PathBuf, files: &[&Stamped]) -> Row {
    let files = files.iter().copied().cloned().collect();
    Row::Folder { below, files }
}

/// One row for all of `files`, when they are in one folder below the home folder.
fn in_one_folder(files: &[&Stamped]) -> Option<Row> {
    let mut below = files.first()?.below.as_ref()?.parent()?.to_path_buf();
    for file in files {
        while !file.below.as_ref()?.starts_with(&below) {
            below.pop();
        }
    }
    (!below.as_os_str().is_empty()).then(|| folder(below, files))
}

fn first_ones(mut rows: Vec<Row>) -> Made {
    let more = rows.split_off(rows.len().min(MAX_ROWS));
    Made {
        rows,
        more,
        seen: Vec::new(),
    }
}
