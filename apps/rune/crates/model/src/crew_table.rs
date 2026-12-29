//! A file with columns (csv, tsv) as the table the viewer draws. What is in a cell stays as it was
//! written: nothing is worked out, also not what begins with `=`.

use troupe_crew_words::letters::wide;

use crate::editor::stats::grouped;

/// The most lines that are drawn, the head among them, and the most columns.
pub const LINES: usize = 200;
pub const COLUMNS: usize = 20;
/// How many lines are looked at to find what stands between the columns.
const LOOKED_AT: usize = 20;
/// The most letters of one cell.
const CELL: usize = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<Column>,
    /// The lines under the head. Each has as many cells as there are `columns`.
    pub rows: Vec<Vec<String>>,
    /// How many lines the file has, the head among them.
    lines: usize,
    /// How many columns its widest line has.
    wide: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub head: String,
    /// Everything drawn under the head is a number.
    pub is_number: bool,
    /// Of what is drawn under the head, what most likely takes the most room.
    pub longest: String,
}

impl Table {
    /// The table `text` is. None when it has no columns, or when its quotes don't close: that is
    /// shown as it stands.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (between, text) = match said_between(text) {
            Some((between, rest)) => (between, rest),
            None => (find_between(text)?, text),
        };
        let (mut first, mut lines, mut wide) = (Vec::new(), 0, 0);
        let is_closed = records(text, between, |record| {
            lines += 1;
            wide = wide.max(record.len());
            if first.len() < LINES {
                first.push(record.iter().take(COLUMNS).map(|cell| one_line(cell)).collect::<Vec<_>>());
            }
            true
        });
        // One line is a head with nothing under it.
        if !is_closed || lines < 2 || wide < 2 {
            return None;
        }
        let shown = wide.min(COLUMNS);
        for row in &mut first {
            row.resize(shown, String::new());
        }
        let head = first.remove(0);
        let columns = head.into_iter().enumerate().map(|(at, head)| Column::of(head, first.iter().map(|row| row[at].as_str()))).collect();
        Some(Self { columns, rows: first, lines, wide })
    }

    /// What to say when not all of it is drawn.
    #[must_use]
    pub fn rest(&self) -> Option<String> {
        let lines = (self.lines > LINES).then(|| format!("{} lines", grouped(self.lines)));
        let columns = (self.wide > COLUMNS).then(|| format!("{} columns", grouped(self.wide)));
        let all = lines.into_iter().chain(columns).collect::<Vec<_>>().join(" and ");
        (!all.is_empty()).then(|| format!("Save a copy to see all {all}."))
    }
}

impl Column {
    fn of<'a>(head: String, cells: impl Iterator<Item = &'a str> + Clone) -> Self {
        let mut said = cells.clone().filter(|cell| !matches!(*cell, "" | "-")).peekable();
        let is_number = said.peek().is_some() && said.all(is_number);
        let longest = cells.max_by_key(|cell| room(cell)).unwrap_or_default().to_owned();
        Self { is_number, longest, head }
    }
}

/// About how much room `words` take, in quarters of a digit. Nobody has the letters here to measure.
fn room(words: &str) -> usize {
    let one = |c: char| match c {
        'i' | 'j' | 'l' | 't' | 'f' | 'r' | 'I' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | '(' | ')' | '-' | ' ' => 2,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 6,
        '\u{1100}'.. => 7,
        c if c.is_uppercase() => 5,
        _ => 4,
    };
    words.chars().map(one).sum()
}

/// The first line of some files says what stands between the columns (`sep=;`).
fn said_between(text: &str) -> Option<(char, &str)> {
    let rest = text.strip_prefix("sep=").or_else(|| text.strip_prefix("SEP="))?;
    let between = rest.chars().next().filter(|c| !matches!(c, '\r' | '\n' | '"'))?;
    let rest = &rest[between.len_utf8()..];
    Some((between, rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n'))?))
}

/// What stands between the columns: what cuts the most of the first lines into equally many. A tab
/// goes before the others, because nobody writes one by accident.
fn find_between(text: &str) -> Option<char> {
    let cuts = |between: char| {
        let mut widths = Vec::new();
        records(text, between, |record| {
            widths.push(record.len());
            widths.len() < LOOKED_AT
        });
        let of_width = |width: usize| widths.iter().filter(|w| **w == width).count();
        widths.iter().filter(|width| **width > 1).map(|width| (of_width(*width), between == '\t', *width)).max()
    };
    ['\t', ';', ','].into_iter().filter_map(|between| Some((cuts(between)?, between))).max_by_key(|(cut, _)| *cut).map(|(_, between)| between)
}

/// Gives `each` line of the table until it says no. A cell in quotes may have line ends in it, and
/// two quotes there are one. Empty lines are left out. False when a quote never closes.
fn records(text: &str, between: char, mut each: impl FnMut(&[String]) -> bool) -> bool {
    let mut letters = text.chars().peekable();
    let mut record: Vec<String> = Vec::new();
    let mut cell = String::new();
    // Inside quotes, and whether this cell had some.
    let (mut inside, mut quoted) = (false, false);
    while let Some(letter) = letters.next() {
        if inside {
            match letter {
                '"' if letters.next_if_eq(&'"').is_some() => cell.push('"'),
                '"' => inside = false,
                _ => cell.push(letter),
            }
        } else if letter == between {
            record.push(std::mem::take(&mut cell));
            quoted = false;
        } else if matches!(letter, '\n' | '\r') {
            if letter == '\r' {
                letters.next_if_eq(&'\n');
            }
            let is_empty = record.is_empty() && cell.is_empty() && !quoted;
            record.push(std::mem::take(&mut cell));
            quoted = false;
            if !is_empty && !each(&record) {
                return true;
            }
            record.clear();
        } else if letter == '"' && !quoted && cell.trim().is_empty() {
            cell.clear();
            (inside, quoted) = (true, true);
        } else {
            cell.push(letter);
        }
    }
    if inside {
        return false;
    }
    if !record.is_empty() || !cell.is_empty() || quoted {
        record.push(cell);
        each(&record);
    }
    true
}

/// A cell on one line, and not longer than anybody reads there.
fn one_line(cell: &str) -> String {
    let flat = |c: char| if c.is_control() { ' ' } else { c };
    let cell = cell.trim();
    let mut line: String = cell.chars().take(CELL).map(flat).collect();
    if cell.chars().nth(CELL).is_some() {
        line.push('…');
    }
    line
}

/// Whether a cell is an amount, as people write it: a sign, a currency, a percent sign, and groups of
/// three. A date is none, nor what begins with a zero, like a telephone number.
fn is_number(cell: &str) -> bool {
    const MONEY: [&str; 10] = ["Rp.", "Rp", "IDR", "USD", "EUR", "GBP", "$", "€", "£", "¥"];
    fn unsigned(cell: &str) -> &str {
        cell.strip_prefix(['+', '-', '\u{2212}']).unwrap_or(cell).trim_start()
    }
    let bare = unsigned(cell);
    let bare = unsigned(MONEY.iter().find_map(|money| bare.strip_prefix(*money)).unwrap_or(bare).trim_start());
    let bare = MONEY.iter().copied().chain(["%"]).find_map(|after| bare.strip_suffix(after)).unwrap_or(bare).trim_end();
    let is_mark = |c: char| matches!(c, '.' | ',' | '\'' | ' ' | '\u{a0}' | '\u{202f}');
    let parts: Vec<&str> = bare.split(is_mark).collect();
    if parts.iter().any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if first.len() > 1 && first.starts_with('0') {
        return false;
    }
    match parts.len() {
        1 => true,
        // One point or comma may stand before any number of digits, a space only before three.
        2 => bare.contains(['.', ',']) || last.len() == 3,
        more => first.len() <= 3 && parts[1..more - 1].iter().all(|part| part.len() == 3),
    }
}

/// How much of the letters of a file could be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Letters {
    /// The words are the very bytes of the file.
    #[default]
    Same,
    /// It is written another way, and every letter is known.
    Other,
    /// It is written another way that nothing in it names. Letters nobody can be sure of are marked.
    Lost,
}

/// Said over a text with marked letters.
pub const LOST: &str = "Some letters can't be read here. Save a copy to see them.";

/// The words in the bytes of a text or a table. None when they are no words.
#[must_use]
pub fn words(bytes: Vec<u8>) -> Option<(String, Letters)> {
    let (words, letters) = if let Some((pair, text)) = wide(&bytes) {
        let units = text.chunks_exact(2).map(|two| pair([two[0], two[1]]));
        let words: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
        let letters = if words.contains(char::REPLACEMENT_CHARACTER) { Letters::Lost } else { Letters::Other };
        (words, letters)
    } else {
        match String::from_utf8(bytes) {
            Ok(words) => (words, Letters::Same),
            Err(other) => (String::from_utf8_lossy(other.as_bytes()).into_owned(), Letters::Lost),
        }
    };
    (!words.contains('\0')).then_some((words, letters))
}

#[cfg(test)]
#[path = "crew_table_tests.rs"]
mod tests;
