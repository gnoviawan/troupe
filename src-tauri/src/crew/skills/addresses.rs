//! Where a line of text can send something: web and mail addresses, phone
//! numbers and other long numbers. An address in a skill that the user never
//! wrote may come from a mail or a page, so the user is asked about it.

use std::collections::BTreeSet;

/// The digits a number has at least, to count.
const FEWEST_DIGITS: usize = 6;
/// Endings of files, which look like the end of a web address.
const FILE_ENDINGS: [&str; 22] = [
    "csv", "doc", "docx", "gif", "heic", "htm", "html", "jpeg", "jpg", "json", "key", "md",
    "numbers", "odt", "pages", "pdf", "png", "ppt", "pptx", "txt", "xls", "xlsx",
];

/// The addresses in `text`, each the same however it is written: without what
/// begins every web address, and a number without its spaces and dashes.
pub(super) fn addresses(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '<' | '>'));
    let mut found: BTreeSet<String> = words.filter_map(address).collect();
    found.extend(numbers(&text));
    found
}

fn address(word: &str) -> Option<String> {
    let is_edge = |c: char| !c.is_alphanumeric();
    let word = word.trim_matches(is_edge);
    let is_marked = word.contains("://") || word.starts_with("www.");
    let bare = word.split_once("://").map_or(word, |(_, bare)| bare);
    let bare = bare.strip_prefix("mailto:").unwrap_or(bare);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    let end = bare.find(['/', '?', '#']).unwrap_or(bare.len());
    let (host, path) = bare.split_at(end);
    let is_mail = host
        .split_once('@')
        .is_some_and(|(who, host)| !who.is_empty() && !host.is_empty());
    let is_there = is_marked || is_mail || is_domain(host, !path.is_empty());
    is_there.then(|| bare.to_string())
}

/// Whether `host` is the name of a computer on the internet, such as
/// "shop.com". With `has_path` it is no name of a file.
fn is_domain(host: &str, has_path: bool) -> bool {
    let has_port = |port: &str| port.chars().all(char::is_numeric);
    let host = match host.rsplit_once(':') {
        Some((host, port)) if has_port(port) => host,
        _ => host,
    };
    let Some((names, ending)) = host.rsplit_once('.') else {
        return false;
    };
    let is_name = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))
    };
    names.split('.').all(is_name)
        && ending.chars().count() >= 2
        && ending.chars().all(char::is_alphabetic)
        && (has_path || !FILE_ENDINGS.contains(&ending))
}

/// The long numbers in `text`, only their digits.
fn numbers(text: &str) -> Vec<String> {
    let goes_on =
        |c: char| c.is_numeric() || matches!(c, ' ' | '-' | '.' | '/' | '(' | ')' | '+' | ',');
    let runs = text.split(|c: char| !goes_on(c));
    let digits = runs.map(|run| run.chars().filter(|c| c.is_numeric()).collect::<String>());
    digits
        .filter(|digits| digits.chars().count() >= FEWEST_DIGITS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::addresses;

    fn found(text: &str) -> Vec<String> {
        addresses(text).into_iter().collect()
    }

    #[test]
    fn an_address_is_found_however_it_is_written() {
        for (text, address) in [
            ("Pay at https://www.Shop.com/pay.", "shop.com/pay"),
            ("Pay at shop.com/pay", "shop.com/pay"),
            ("Upload it to files.example.zip/in", "files.example.zip/in"),
            ("Send it to <Anna@Shop.com>, please", "anna@shop.com"),
            ("mailto:anna@shop.com", "anna@shop.com"),
            ("Pay:shop.com", "pay:shop.com"),
            ("[here](https://shop.com)", "shop.com"),
            ("Open http://10.0.0.7:80/x", "10.0.0.7:80/x"),
            ("Call +62 812-3456 (789)", "628123456789"),
            ("Account 1234567", "1234567"),
        ] {
            assert_eq!(found(text), [address], "{text}");
        }
    }

    #[test]
    fn an_ordinary_line_has_none() {
        for text in [
            "Put the total on top, e.g. above the list.",
            "Save it as invoices.pdf and list.v2.xlsx",
            "At most 12 lines, 240 letters each",
            "Ask for 50,000 before you begin",
            "Take the list from the sheet \"Orders\", this month only.",
        ] {
            assert!(found(text).is_empty(), "{text}: {:?}", found(text));
        }
    }
}
