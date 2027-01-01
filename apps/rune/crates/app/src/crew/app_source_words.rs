//! What a check looks for, in the words of the person who set it up: "Looks for new mail in
//! INBOX." Read from the app's own names, so it says less where they say less.

use model::crew_app_source::{NamedTemplate, plain, readable};

/// Words of a tool's name that only say it reads.
const READS: [&str; 11] = ["search", "list", "get", "find", "fetch", "read", "query", "check", "show", "browse", "lookup"];
/// Words the line says on its own, or that say nothing about what is found.
const SAID: [&str; 6] = ["new", "all", "recent", "latest", "my", "the"];
/// Names of a detail that say where a check looks.
const PLACES: [&str; 14] = [
    "folder", "label", "channel", "mailbox", "calendar", "project", "repo", "repository", "board", "sheet", "table", "store",
    "shop", "workspace",
];
/// Short words a plain name may have.
const SHORT: [&str; 8] = ["to", "of", "by", "in", "on", "at", "no", "or"];
/// The longest place that is said in the line.
const PLACE_SHOWN: usize = 40;

/// Whether a detail's name says what it is to someone who has never seen the app's own words:
/// "folder" and "shopName" do, "q" and "user_id" do not.
pub(super) fn plain_name(name: &str) -> bool {
    let words = readable(name).to_lowercase();
    words.split(' ').all(|word| {
        word.chars().all(char::is_alphabetic) && (word.chars().count() > 2 || SHORT.contains(&word))
    })
}

/// "Looks for new mail in INBOX." `app` is what the app is called, and `given` what it is asked
/// with.
pub(super) fn looks_for(app: &str, tool: &str, given: &[NamedTemplate]) -> String {
    let words = readable(tool).to_lowercase();
    let mut words: Vec<&str> = words.split(' ').collect();
    let all = words.len();
    if words.first().is_some_and(|word| READS.contains(word)) {
        words.remove(0);
    } else if words.last().is_some_and(|word| READS.contains(word)) {
        words.pop();
    }
    let reads = words.len() < all;
    words.retain(|word| !SAID.contains(word));
    let what = words.join(" ");
    let place = given.iter().find_map(place_of).map_or_else(String::new, |place| format!(" in {place}"));
    if reads && plain_name(&what) {
        format!("Looks for new {what}{place}.")
    } else {
        format!("Looks for anything new in {app}{}.", place.replacen(" in ", ", in ", 1))
    }
}

fn place_of(given: &NamedTemplate) -> Option<String> {
    let name = readable(&given.name).to_lowercase();
    let value = plain(given.value.trim());
    let place = name.split(' ').any(|word| PLACES.contains(&word) || word.strip_suffix('s').is_some_and(|one| PLACES.contains(&one)));
    let id = name.split(' ').any(|word| word == "id");
    (place && !id && !value.is_empty() && value.chars().count() <= PLACE_SHOWN).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(name: &str, value: &str) -> NamedTemplate {
        NamedTemplate { name: name.into(), value: value.into() }
    }

    #[test]
    fn a_check_reads_as_what_it_looks_for() {
        for (tool, details, said) in [
            ("search_mail", vec![given("limit", "20"), given("folder", "INBOX")], "Looks for new mail in INBOX."),
            ("list_labels", vec![], "Looks for new labels."),
            ("getRecentOrders", vec![given("status", "open")], "Looks for new orders."),
            ("mail_search", vec![], "Looks for new mail."),
            // Names that say nothing leave only the app's.
            ("orders", vec![], "Looks for anything new in Shop."),
            ("search", vec![given("channel", "#sales")], "Looks for anything new in Shop, in #sales."),
            ("list_v2_items", vec![], "Looks for anything new in Shop."),
            ("list_messages", vec![given("channel_id", "C0923")], "Looks for new messages."),
        ] {
            assert_eq!(looks_for("Shop", tool, &details), said, "{tool}");
        }
    }

    #[test]
    fn only_a_name_in_words_is_plain() {
        for name in ["folder", "shopName", "sort_by", "Reply to"] {
            assert!(plain_name(name), "{name}");
        }
        for name in ["q", "user_id", "max2", "", "__"] {
            assert!(!plain_name(name), "{name}");
        }
    }
}
