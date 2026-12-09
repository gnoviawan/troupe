//! The Settings search box: a subsequence matcher with proximity scoring over a flat index of
//! settings. Port of `src/renderer/lib/settings-search.ts`; the indexes are `search_index`.

/// One searchable setting, flattened across every page (`SettingsSearchEntry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The page the setting is on (`categoryId`).
    pub page: &'static str,
    pub label: &'static str,
    /// Empty when the entry has none.
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    /// The row a result scrolls to (`anchorId`); None opens the page only.
    pub anchor: Option<&'static str>,
    /// The closed disclosure the row sits in, opened before the jump (`SETTINGS_REVEAL_EVENT`).
    pub reveal: Option<&'static str>,
    /// Where the row exists.
    pub runtime: Runtime,
}

/// Which runtimes draw a row (`DESKTOP_ONLY_ANCHORS`, `WEB_ONLY_ANCHORS`, the translucent rail).
/// An entry whose row this client does not draw yet is `Unported`, so search never offers a
/// result that leads nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Any,
    Desktop,
    Web,
    /// The macOS desktop only. The translucent sidebar row is hidden on Windows, Linux and the web.
    Macos,
    /// A row this client does not draw yet. Paired devices stay here until that screen lands.
    Unported,
}

/// A matching entry and its score; higher is better (`SettingsSearchResult`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub entry: &'static Entry,
    pub score: i32,
}

fn boundary(c: char) -> bool {
    matches!(c, ' ' | '-' | '_' | '/')
}

/// `fuzzyScore`: whether every character of `query` appears in `text` in order, ignoring case,
/// and how well. Consecutive matches, word starts and an early first match score higher.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    if q.len() > t.len() {
        return None;
    }
    let mut score = 0i32;
    let mut from = 0usize;
    let mut prev: Option<usize> = None;
    for ch in q {
        let found = from + t[from..].iter().position(|c| *c == ch)?;
        if prev.is_some_and(|p| found == p + 1) {
            score += 6;
        }
        let before = if found > 0 { t[found - 1] } else { ' ' };
        if boundary(before) {
            score += 4;
        }
        let gap = match prev {
            Some(p) => found - p - 1,
            None => found,
        };
        score -= gap.min(4) as i32;
        prev = Some(found);
        from = found + 1;
    }
    Some(score)
}

/// `scoreEntry`: the best of the label (+20), keyword (+10) and description (+5) scores.
pub fn score_entry(query: &str, entry: &Entry) -> Option<i32> {
    let q = query.trim();
    if q.is_empty() {
        return Some(0);
    }
    let mut best = fuzzy_score(q, entry.label).map(|s| s + 20);
    let mut take = |s: Option<i32>, bonus: i32| {
        if let Some(s) = s {
            best = Some(best.map_or(s + bonus, |b| b.max(s + bonus)));
        }
    };
    if !entry.description.is_empty() {
        take(fuzzy_score(q, entry.description), 5);
    }
    for keyword in entry.keywords {
        take(fuzzy_score(q, keyword), 10);
    }
    best
}

/// `searchSettings`: the matching entries, best first, ties by label. A blank query matches
/// nothing, so the rail lists its pages.
pub fn search(query: &str, index: &[&'static Entry]) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = index
        .iter()
        .filter_map(|entry| score_entry(q, entry).map(|score| Hit { entry, score }))
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.entry.label.to_lowercase().cmp(&b.entry.label.to_lowercase()))
            .then_with(|| a.entry.label.cmp(b.entry.label))
    });
    hits
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
