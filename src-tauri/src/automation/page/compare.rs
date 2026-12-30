//! What changed on a page: which lines went and which came, and where. A line
//! that only moved did not change, and one in which only a date or a time
//! differs changed when [`Days::is_news`] says so.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::dates::{without, Dated, Days};

/// Two pages with more lines in between than this are not lined up; all of it
/// is then one change.
const MAX_CELLS: usize = 4_000_000;
/// Places left out at most. A page that has more of them changes all over.
const MAX_RESTLESS: usize = 200;

/// Something that changed: the lines at one place of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    /// The line above, which is how the place is known again.
    pub above: Digested,
    pub below: Digested,
    /// The line above as it stands there.
    pub after: Option<String>,
    pub was: Vec<String>,
    pub now: Vec<String>,
    /// The lines of the older text it covers.
    went: Range<usize>,
}

impl Change {
    /// Whether something that stood there went or became something else. A list
    /// that only grows is news each time, and not a place without rest.
    pub(super) fn has_gone(&self) -> bool {
        !self.was.is_empty()
    }

    /// Whether `later`, found by another look, is still this one.
    pub(super) fn says(&self, later: &Self, days: &Days) -> bool {
        let same = |one: &[String], two: &[String]| {
            one.len() == two.len()
                && one.iter().zip(two).all(|(one, two)| {
                    let (one, two) = (days.read(one), days.read(two));
                    one.text == two.text && !days.is_news(&one, &two)
                })
        };
        same(&self.was, &later.was) && same(&self.now, &later.now)
    }

    /// What stands there now, to tell one change of a place from the next.
    pub(super) fn now_digest(&self, days: &Days) -> Digested {
        let lines: Vec<String> = self.now.iter().map(|line| days.read(line).key()).collect();
        digest(&lines.join("\n"))
    }
}

/// A line, as short as it can be kept.
pub(super) type Digested = String;

/// A place that changes all the time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Restless {
    above: Digested,
    below: Digested,
    /// The most lines seen there.
    lines: usize,
}

/// Adds the places of `changes` to those that are left out, where something went.
pub(super) fn leave_out(restless: &mut Vec<Restless>, changes: &[Change]) {
    for change in changes.iter().filter(|change| change.has_gone()) {
        let lines = change.was.len().max(change.now.len());
        let known = restless
            .iter()
            .position(|place| place.above == change.above);
        if let Some(at) = known {
            restless[at].lines = restless[at].lines.max(lines);
            restless[at].below.clone_from(&change.below);
        } else if restless.len() < MAX_RESTLESS {
            restless.push(Restless {
                above: change.above.clone(),
                below: change.below.clone(),
                lines,
            });
        }
    }
}

/// `lines` without those of restless places, and how many those are.
pub(super) fn steady(lines: &[String], restless: &[Restless]) -> (Vec<String>, usize) {
    if restless.is_empty() {
        return (lines.to_vec(), 0);
    }
    let keys: Vec<Digested> = lines.iter().map(|line| digest(&without(line))).collect();
    let mut kept = Vec::with_capacity(lines.len());
    let mut above = String::new();
    let mut at = 0;
    while at < lines.len() {
        if let Some(place) = restless.iter().find(|place| place.above == above) {
            let rest = &keys[at..];
            let reach = rest.len().min(place.lines + 1);
            // The place may have fewer lines now. When the line below it is not
            // there, it is not the same place, and nothing is left out.
            at += if place.below.is_empty() && rest.len() <= place.lines {
                rest.len()
            } else {
                let below = rest[..reach].iter().position(|key| *key == place.below);
                below.unwrap_or(0)
            };
        }
        let Some(line) = lines.get(at) else { break };
        kept.push(line.clone());
        above.clone_from(&keys[at]);
        at += 1;
    }
    let left_out = lines.len() - kept.len();
    (kept, left_out)
}

/// The lines of two texts by what makes them the same line.
struct Matched {
    /// Of each line of the older text.
    old: Vec<String>,
    /// Of each line of the newer one: as in `old` for a line that is there too.
    new: Vec<String>,
    /// Lines of the older text whose date is another one in the newer text, and
    /// where. It is no news.
    dated: Vec<(usize, usize)>,
}

fn matched(was: &[String], now: &[String], days: &Days) -> Matched {
    let read = |lines: &[String]| -> (Vec<Dated>, Vec<String>) {
        let lines: Vec<Dated> = lines.iter().map(|line| days.read(line)).collect();
        let keys = lines.iter().map(Dated::key).collect();
        (lines, keys)
    };
    let ((was, old), (now, mut new)) = (read(was), read(now));
    let mut on_new: HashMap<&str, usize> = HashMap::new();
    for key in &new {
        *on_new.entry(key).or_default() += 1;
    }
    // Of a line that is there several times, as many are the same as both have.
    let take = |count: Option<&mut usize>| {
        count.filter(|count| **count > 0).is_some_and(|count| {
            *count -= 1;
            true
        })
    };
    let mut on_both: HashMap<&str, usize> = HashMap::new();
    let mut other_date: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (at, key) in old.iter().enumerate() {
        if take(on_new.get_mut(key.as_str())) {
            *on_both.entry(key).or_default() += 1;
        } else {
            other_date.entry(&was[at].text).or_default().push_back(at);
        }
    }
    let mut dated = Vec::new();
    for (at, key) in new.iter().enumerate() {
        if take(on_both.get_mut(key.as_str())) {
            continue;
        }
        let known = other_date.get_mut(now[at].text.as_str());
        if let Some(known) = known.and_then(VecDeque::pop_front) {
            if !days.is_news(&was[known], &now[at]) {
                dated.push((known, at));
            }
        }
    }
    for (known, at) in &dated {
        new[*at].clone_from(&old[*known]);
    }
    Matched { old, new, dated }
}

/// `was` with the dates of `now` where they are no news. Known at once, as they
/// would be news some days later.
pub(super) fn with_dates(was: &[String], now: &[String], days: &Days) -> Vec<String> {
    let mut text = was.to_vec();
    for (known, at) in matched(was, now, days).dated {
        text[known].clone_from(&now[at]);
    }
    text
}

/// What `now` has that `was` had not, and the other way round. A line that is on
/// both as often only moved.
pub(super) fn changes(was: &[String], now: &[String], days: &Days) -> Vec<Change> {
    let Matched { old, new, .. } = matched(was, now, days);
    // How often each line is on the new page more than on the old one.
    let mut more: HashMap<&str, i64> = HashMap::new();
    for line in &new {
        *more.entry(line).or_default() += 1;
    }
    for line in &old {
        *more.entry(line).or_default() -= 1;
    }
    let place = |line: Option<&String>| -> Digested {
        line.map(|line| digest(&without(line))).unwrap_or_default()
    };
    let mut found = Vec::new();
    for (went, came) in gaps(&old, &new) {
        let mut left = |lines: &[String], keys: &[String], sign: i64| -> Vec<String> {
            let mut kept = Vec::new();
            for (line, key) in lines.iter().zip(keys) {
                if let Some(count) = more
                    .get_mut(key.as_str())
                    .filter(|count| **count * sign > 0)
                {
                    *count -= sign;
                    kept.push(line.clone());
                }
            }
            kept
        };
        let gone = left(&was[went.clone()], &old[went.clone()], -1);
        let added = left(&now[came.clone()], &new[came.clone()], 1);
        if gone.is_empty() && added.is_empty() {
            continue;
        }
        let above = went.start.checked_sub(1);
        found.push(Change {
            above: place(above.and_then(|at| was.get(at))),
            after: above.and_then(|at| was.get(at)).cloned(),
            below: place(was.get(went.end)),
            was: gone,
            now: added,
            went,
        });
    }
    found
}

/// `was` after only these of its [`changes`]. A line that moved stays where it
/// was, so that it is there once.
pub(super) fn with_only(was: &[String], taken: &[&Change]) -> Vec<String> {
    let mut text = Vec::with_capacity(was.len());
    let mut at = 0;
    for change in taken {
        text.extend_from_slice(&was[at..change.went.start]);
        let mut gone = change.was.iter().peekable();
        for line in &was[change.went.clone()] {
            if gone.next_if(|gone| *gone == line).is_none() {
                text.push(line.clone());
            }
        }
        text.extend_from_slice(&change.now);
        at = change.went.end;
    }
    text.extend_from_slice(&was[at..]);
    text
}

type Gap = (Range<usize>, Range<usize>);

/// The stretches between lines that both have in the same order, longest order
/// first.
fn gaps(old: &[String], new: &[String]) -> Vec<Gap> {
    let same_start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (rest_old, rest_new) = (&old[same_start..], &new[same_start..]);
    let same_end = rest_old
        .iter()
        .rev()
        .zip(rest_new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &rest_old[..rest_old.len() - same_end];
    let b = &rest_new[..rest_new.len() - same_end];
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let width = b.len() + 1;
    if a.len().saturating_mul(width) > MAX_CELLS {
        let (old_end, new_end) = (same_start + a.len(), same_start + b.len());
        return vec![(same_start..old_end, same_start..new_end)];
    }
    // `best[i * width + j]`: how many lines `a[i..]` and `b[j..]` have in common.
    let mut best = vec![0_u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * width + j] = if a[i] == b[j] {
                best[(i + 1) * width + j + 1] + 1
            } else {
                best[(i + 1) * width + j].max(best[i * width + j + 1])
            };
        }
    }
    let mut gaps = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut from = (0, 0);
    let mut close = |from: (usize, usize), i: usize, j: usize| {
        if from != (i, j) {
            gaps.push((
                same_start + from.0..same_start + i,
                same_start + from.1..same_start + j,
            ));
        }
    };
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            close(from, i, j);
            i += 1;
            j += 1;
            from = (i, j);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    close(from, a.len(), b.len());
    gaps
}

pub(super) fn digest(text: &str) -> Digested {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
