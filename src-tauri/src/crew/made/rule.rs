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
    let is_shown = |file: &Stamped| named.shown.contains(&file.path);
    let mut files: Vec<Stamped> = Vec::new();
    let of_path = |path| walk.files.iter().find(|file| &file.path == path);
    files.extend(
        named
            .files
            .iter()
            .filter_map(of_path)
            .filter(|file| !is_shown(file))
            .cloned(),
    );
    let mut folders: Vec<Row> = Vec::new();
    // What a folder holds is known only when all was looked at.
    for folder in named.folders.iter().filter(|_| walk.is_whole) {
        let is_inside = |file: &&Stamped| {
            let below = file.below.as_ref();
            is_for_people(file) && below.is_some_and(|below| below.starts_with(folder))
        };
        let inside: Vec<Stamped> = walk.files.iter().filter(is_inside).cloned().collect();
        if inside.len() > MAX_ROWS {
            folders.push(Row::Folder {
                below: folder.clone(),
                files: inside,
            });
        } else {
            let is_new = |file: &Stamped| !is_shown(file) && !files.contains(file);
            let new: Vec<Stamped> = inside.into_iter().filter(is_new).collect();
            files.extend(new);
        }
    }
    if files.is_empty() && folders.is_empty() {
        return not_named(walk, is_shown, tools, is_alone);
    }
    if files.len() + folders.len() > MAX_ROWS {
        if folders.is_empty() {
            if let Some(row) = in_one_folder(&files) {
                return first_ones(vec![row]);
            }
        }
        files.retain(|file| !folders.iter().any(|row| row.holds(file)));
    }
    first_ones(files.into_iter().map(Row::File).chain(folders).collect())
}

/// The answer names nothing: what a person would open, when it is little or in
/// one folder, and surely of this chat.
fn not_named(
    walk: &Walk,
    is_shown: impl Fn(&Stamped) -> bool,
    tools: &HashSet<PathBuf>,
    is_alone: bool,
) -> Made {
    if !walk.is_whole {
        return Made::default();
    }
    let counts = |file: &&Stamped| {
        let is_from_here = is_alone || tools.contains(&file.path);
        file.in_turn && file.how != How::Placed && is_from_here && is_for_people(file)
    };
    let files: Vec<Stamped> = walk.files.iter().filter(counts).cloned().collect();
    let left: Vec<Stamped> = files
        .iter()
        .filter(|file| !is_shown(file))
        .cloned()
        .collect();
    if left.len() <= MAX_ROWS {
        return first_ones(left.into_iter().map(Row::File).collect());
    }
    first_ones(in_one_folder(&files).into_iter().collect())
}

fn is_for_people(file: &Stamped) -> bool {
    file.path.file_name().is_some_and(kind::is_for_people)
}

/// One row for all of `files`, when they are in one folder below the home folder.
fn in_one_folder(files: &[Stamped]) -> Option<Row> {
    let mut folder = files.first()?.below.as_ref()?.parent()?.to_path_buf();
    for file in files {
        while !file.below.as_ref()?.starts_with(&folder) {
            folder.pop();
        }
    }
    (!folder.as_os_str().is_empty()).then(|| Row::Folder {
        below: folder,
        files: files.to_vec(),
    })
}

fn first_ones(mut rows: Vec<Row>) -> Made {
    let more = rows.split_off(rows.len().min(MAX_ROWS));
    Made { rows, more }
}
