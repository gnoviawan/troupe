//! The addresses Troupe knows, pure: a page of the host's list, and the list on screen that grows page
//! by page. Read leniently, so an address this build can't read never hides the others.
//!
//! Nothing here has `Debug`: an address must not get into a log.

use serde::Deserialize;
use serde_json::Value;

use crate::crew_room_words::name_list;

/// How an address came to be known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum How {
    /// The person wrote it.
    Wrote,
    /// They allowed something to it.
    Went,
    /// A way a newer host added.
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownAddress {
    pub address: String,
    #[serde(default)]
    pub how: How,
    /// The last time, epoch ms.
    #[serde(default)]
    pub last_at: u64,
    /// The groups it is from, when it is from nowhere else and each of them keeps to itself.
    #[serde(default)]
    pub only_in: Vec<String>,
    /// A site that a mail address there keeps known, also without this row.
    #[serde(default)]
    pub stays: bool,
}

impl KnownAddress {
    /// "You wrote it · 12 Dec".
    #[must_use]
    pub fn origin(&self, when: Option<&str>) -> String {
        let how = match self.how {
            How::Wrote => Some("You wrote it"),
            How::Went => Some("You allowed it"),
            How::Other => None,
        };
        how.into_iter().chain(when).collect::<Vec<_>>().join(" \u{b7} ")
    }
}

/// "Only in Board team, which keeps to itself". None without a name.
#[must_use]
pub fn kept_line(groups: &[&str]) -> Option<String> {
    match groups {
        [] => None,
        [one] => Some(format!("Only in {one}, which keeps to itself")),
        more => Some(format!("Only in {}, which keep to themselves", name_list(more))),
    }
}

/// One answer of `crew_addresses`.
pub struct Page {
    pub rows: Vec<KnownAddress>,
    /// How many there are, whatever was searched for.
    pub total: u64,
    pub next: Option<String>,
}

#[must_use]
pub fn page(value: &Value) -> Option<Page> {
    let rows = value.get("addresses")?.as_array()?;
    Some(Page {
        rows: rows.iter().filter_map(|row| KnownAddress::deserialize(row).ok()).collect(),
        total: total(value)?,
        next: value.get("next").and_then(Value::as_str).map(str::to_owned),
    })
}

/// How many there are, in a page and in the answer to a removal.
#[must_use]
pub fn total(value: &Value) -> Option<u64> {
    value.get("total")?.as_u64()
}

/// What of the list was read so far, the newest first.
#[derive(Default)]
pub struct Listing {
    /// What was searched for.
    pub words: String,
    pub rows: Vec<KnownAddress>,
    /// Where the next page starts.
    pub next: Option<String>,
}

impl Listing {
    /// The first page was read for `words`. What was read below it stays when it still joins on, so
    /// that a list somebody scrolled does not get short under them.
    pub fn first(&mut self, words: String, page: Page) {
        let join = page.rows.last().filter(|_| page.next.is_some() && self.words == words);
        let join = join.and_then(|last| self.rows.iter().position(|row| row.address == last.address));
        let below = join.map(|at| self.rows.split_off(at + 1)).unwrap_or_default();
        self.words = words;
        self.rows = page.rows;
        let read = self.rows.len();
        self.add(below);
        if self.rows.len() == read {
            self.next = page.next;
        }
    }

    pub fn more(&mut self, page: Page) {
        self.add(page.rows);
        self.next = page.next;
    }

    /// An address that was used again moves up, so a page can have one that is here already.
    fn add(&mut self, rows: Vec<KnownAddress>) {
        for row in rows {
            if !self.has(&row.address) {
                self.rows.push(row);
            }
        }
    }

    #[must_use]
    pub fn has(&self, address: &str) -> bool {
        self.rows.iter().any(|row| row.address == address)
    }

    pub fn remove(&mut self, address: &str) {
        self.rows.retain(|row| row.address != address);
    }

    /// Puts `row` where it was by its time. One below all that was read comes with the next page.
    pub fn put_back(&mut self, row: KnownAddress) {
        let at = self.rows.partition_point(|other| other.last_at >= row.last_at);
        if self.has(&row.address) || (at == self.rows.len() && self.next.is_some()) {
            return;
        }
        self.rows.insert(at, row);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn answer(rows: &[(&str, u64)], next: Option<&str>) -> Page {
        let rows: Vec<Value> = rows.iter().map(|(address, at)| json!({"address": address, "how": "wrote", "lastAt": at})).collect();
        let mut value = json!({"addresses": rows, "total": 9});
        if let Some(next) = next {
            value["next"] = json!(next);
        }
        page(&value).expect("a page")
    }

    fn shown(list: &Listing) -> Vec<&str> {
        list.rows.iter().map(|row| row.address.as_str()).collect()
    }

    /// Two pages of two, with a third one to come.
    fn two_pages() -> Listing {
        let mut list = Listing::default();
        list.first(String::new(), answer(&[("a.example", 9), ("b.example", 8)], Some("8-1")));
        list.more(answer(&[("c.example", 7), ("d.example", 6)], Some("6-1")));
        list
    }

    #[test]
    fn a_page_is_read_as_far_as_it_can_be() {
        let read = page(&json!({
            "addresses": [
                {"address": "roaster.example", "how": "went", "lastAt": 5, "onlyIn": ["board"], "stays": true},
                {"address": "biji.example", "how": "dreamt"},
                {"how": "wrote"}
            ],
            "total": 212
        }));
        let read = read.expect("a page");
        assert_eq!((read.rows.len(), read.total, read.next), (2, 212, None));
        let (first, second) = (&read.rows[0], &read.rows[1]);
        assert_eq!((first.how, first.last_at, first.stays), (How::Went, 5, true));
        assert_eq!(first.only_in, ["board"]);
        assert_eq!((second.how, second.stays), (How::Other, false));
        assert!(page(&json!({"rules": []})).is_none());
    }

    #[test]
    fn a_row_says_how_it_came_to_be_known() {
        let row = |how| KnownAddress { address: "roaster.example".into(), how, last_at: 0, only_in: Vec::new(), stays: false };
        assert_eq!(row(How::Wrote).origin(Some("12 Dec")), "You wrote it \u{b7} 12 Dec");
        assert_eq!(row(How::Went).origin(Some("Yesterday")), "You allowed it \u{b7} Yesterday");
        assert_eq!(row(How::Other).origin(Some("12 Dec")), "12 Dec");
        assert_eq!(row(How::Wrote).origin(None), "You wrote it");
    }

    #[test]
    fn a_group_that_keeps_to_itself_is_named() {
        assert_eq!(kept_line(&[]), None);
        assert_eq!(kept_line(&["Board team"]).as_deref(), Some("Only in Board team, which keeps to itself"));
        let two = kept_line(&["Board team", "Shop team"]);
        assert_eq!(two.as_deref(), Some("Only in Board team and Shop team, which keep to themselves"));
    }

    #[test]
    fn an_address_that_moved_up_is_listed_once() {
        let mut list = two_pages();
        list.more(answer(&[("d.example", 6), ("e.example", 5)], None));
        assert_eq!(shown(&list), ["a.example", "b.example", "c.example", "d.example", "e.example"]);
        assert_eq!(list.next, None);
    }

    #[test]
    fn the_first_page_read_again_keeps_what_was_read_below_it() {
        let mut list = two_pages();
        list.first(String::new(), answer(&[("a.example", 9), ("c.example", 7)], Some("7-1")));
        assert_eq!(shown(&list), ["a.example", "c.example", "d.example"], "b is gone");
        assert_eq!(list.next.as_deref(), Some("6-1"));

        // Nothing of it is known any more, so nothing says what stands between.
        list.first(String::new(), answer(&[("y.example", 99), ("z.example", 98)], Some("98-1")));
        assert_eq!(shown(&list), ["y.example", "z.example"]);
        assert_eq!(list.next.as_deref(), Some("98-1"));
    }

    #[test]
    fn another_search_starts_a_list_of_its_own() {
        let mut list = two_pages();
        list.first("a".into(), answer(&[("a.example", 9), ("b.example", 8)], Some("8-1")));
        assert_eq!(shown(&list), ["a.example", "b.example"]);
        assert_eq!(list.next.as_deref(), Some("8-1"));
        list.first(String::new(), answer(&[("a.example", 9)], None));
        assert_eq!((shown(&list), &list.next), (vec!["a.example"], &None));
    }

    #[test]
    fn what_was_removed_goes_back_to_its_place() {
        let mut list = two_pages();
        let row = |list: &Listing, address: &str| list.rows.iter().find(|row| row.address == address).cloned().expect("a row");
        let (b, d) = (row(&list, "b.example"), row(&list, "d.example"));
        list.remove("b.example");
        list.remove("d.example");
        list.put_back(b.clone());
        list.put_back(b);
        assert_eq!(shown(&list), ["a.example", "b.example", "c.example"]);
        list.put_back(d.clone());
        assert!(!list.has("d.example"), "the next page has it");
        list.next = None;
        list.put_back(d);
        assert_eq!(shown(&list), ["a.example", "b.example", "c.example", "d.example"]);
    }
}
