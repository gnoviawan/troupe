//! Which of the files that count get a row under the answer. The design has it
//! as a table, and so have the tests.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::look::Walk;
use super::names::Named;
use super::{kind, How, Made, Row, Stamped};

/// More than these are one row for their folder, or stand behind "8 more files".
const MAX_ROWS: usize = 3;

/// The rows of a turn after which `walk` was found. `is_alone` when the member
/// worked in no other chat meanwhile.
pub fn rows(walk: &Walk, named: &Named, tools: &HashSet<PathBuf>, is_alone: bool) -> Made {
    let is_left = |file: &&Stamped| !named.shown.contains(&file.path);
    let names = named.files.iter();
    let files = names.filter_map(|path| walk.files.iter().find(|file| &file.path == path));
    // A script that made the invoice is not the invoice.
    let (mut files, programs): (Vec<&Stamped>, Vec<&Stamped>) =
        files.filter(is_left).partition(|file| is_for_people(file));
    let mut folders: Vec<(PathBuf, Vec<&Stamped>)> = Vec::new();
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
            folders.push((folder.clone(), inside));
        } else {
            let known = files.clone();
            let new = inside.into_iter().filter(is_left);
            files.extend(new.filter(|file| !known.contains(file)));
        }
    }
    let others = others(walk, tools, is_alone);
    if files.is_empty() && folders.is_empty() {
        return not_named(others, is_left, programs);
    }
    // To name many files of one folder is to name the folder.
    let below = common_folder(&files).filter(|_| folders.is_empty() && files.len() > MAX_ROWS);
    if let Some(below) = below {
        let is_there =
            |file: &Stamped| file.below.as_ref().is_some_and(|at| at.starts_with(&below));
        let mut inside = files.clone();
        inside.extend(
            others
                .iter()
                .filter(|file| is_there(file) && !files.contains(file)),
        );
        folders.push((below, inside));
    }
    let is_inside = |file: &&Stamped| folders.iter().any(|(_, inside)| inside.contains(file));
    files.retain(|file| !is_inside(file));
    let others = others.into_iter().filter(is_left);
    let others = others.filter(|file| !files.contains(file) && !is_inside(file));
    let (versions, mut behind): (Vec<&Stamped>, Vec<&Stamped>) =
        others.partition(|file| files.iter().any(|named| is_version(named, file)));
    behind.retain(|file| files.iter().any(|named| is_of_series(named, file)));
    behind.extend(programs);
    let mut rows = one_each(files);
    let folders = folders.into_iter();
    rows.extend(folders.map(|(below, files)| folder(below, &files)));
    rows.extend(one_each(versions));
    first_ones(rows, behind)
}

/// What a person would open and what is surely of this chat, named or not.
fn others<'a>(walk: &'a Walk, tools: &HashSet<PathBuf>, is_alone: bool) -> Vec<&'a Stamped> {
    let counts = |file: &&Stamped| {
        let is_from_here = is_alone || tools.contains(&file.path);
        let is_of_turn = file.in_turn && !file.is_doubtful;
        is_of_turn && file.how != How::Placed && is_from_here && is_for_people(file)
    };
    let files = walk.files.iter().filter(|_| walk.is_whole).filter(counts);
    files.collect()
}

/// The answer names nothing, or only the `programs` that made it.
fn not_named(
    others: Vec<&Stamped>,
    is_left: impl Fn(&&Stamped) -> bool,
    programs: Vec<&Stamped>,
) -> Made {
    let left: Vec<&Stamped> = others.iter().copied().filter(is_left).collect();
    if left.len() <= MAX_ROWS && programs.is_empty() {
        return first_ones(one_each(left), programs);
    }
    let below = common_folder(&others).filter(|_| left.len() > MAX_ROWS);
    if let Some(below) = below {
        return first_ones(vec![folder(below, &others)], programs);
    }
    let (results, mut notes): (Vec<&Stamped>, Vec<&Stamped>) =
        left.into_iter().partition(is_result);
    notes.extend(programs);
    first_ones(one_each(results), notes)
}

/// Whether `file` is what the answer names, once more: the contract as PDF beside
/// the one in Word, or the logos 1 to 4. The page that a PDF was made from is not.
fn is_version(named: &Stamped, file: &Stamped) -> bool {
    let is_same_kind = named.path.extension() == file.path.extension();
    (is_same_kind || is_result(&file)) && family(&named.path) == family(&file.path)
}

/// Whether it may be one of several that belong together: the pictures of a week
/// in one folder, or the menu of each branch in its own.
fn is_of_series(named: &Stamped, file: &Stamped) -> bool {
    let (named, file) = (&named.path, &file.path);
    let is_beside = named.parent() == file.parent() && named.extension() == file.extension();
    is_beside || named.file_name() == file.file_name()
}

/// The folder of a file and the letters in its name, without numbers and signs.
fn family(path: &Path) -> (Option<&Path>, String) {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let letters = name.chars().filter(|letter| letter.is_alphabetic());
    let letters = letters.flat_map(char::to_lowercase).collect();
    (path.parent(), letters)
}

fn is_for_people(file: &Stamped) -> bool {
    file.path.file_name().is_some_and(kind::is_for_people)
}

fn is_result(file: &&Stamped) -> bool {
    file.path.file_name().is_some_and(kind::is_result)
}

fn one_each(files: Vec<&Stamped>) -> Vec<Row> {
    files.into_iter().cloned().map(Row::File).collect()
}

fn folder(below: PathBuf, files: &[&Stamped]) -> Row {
    let files = files.iter().copied().cloned().collect();
    Row::Folder { below, files }
}

/// The folder below the home folder that has all of `files`.
fn common_folder(files: &[&Stamped]) -> Option<PathBuf> {
    let mut below = files.first()?.below.as_ref()?.parent()?.to_path_buf();
    for file in files {
        while !file.below.as_ref()?.starts_with(&below) {
            below.pop();
        }
    }
    (!below.as_os_str().is_empty()).then_some(below)
}

/// The first of `rows`. The others and `behind` stand behind "8 more files", or
/// `behind` alone when there is nothing else.
fn first_ones(mut rows: Vec<Row>, behind: Vec<&Stamped>) -> Made {
    let mut behind = one_each(behind);
    if rows.is_empty() {
        rows.append(&mut behind);
    }
    let mut more = rows.split_off(rows.len().min(MAX_ROWS));
    more.append(&mut behind);
    Made {
        rows,
        more,
        seen: Vec::new(),
    }
}
