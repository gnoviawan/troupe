//! Where a line of text can send something: web and mail addresses, phone
//! numbers and other long numbers. An address in a skill that the user never
//! wrote may come from a mail or a page, so the user is asked about it.

use std::collections::BTreeSet;

/// The digits a number has at least, to count.
const FEWEST_DIGITS: usize = 6;
/// Endings of files, which look like the end of a web address. "md" ends real
/// ones too, but in a skill it is nearly always a file.
const FILE_ENDINGS: [&str; 22] = [
    "csv", "doc", "docx", "gif", "heic", "htm", "html", "jpeg", "jpg", "json", "key", "md",
    "numbers", "odt", "pages", "pdf", "png", "ppt", "pptx", "txt", "xls", "xlsx",
];
/// Signs that the name of a mail address may have, next to those of a host:
/// "o'brien@shop.com". It may also have "=", "/", "|", "?" and "#", but those
/// stand before a whole address more often: "to=anna@shop.com".
const OF_A_MAIL: [char; 12] = ['!', '$', '%', '&', '\'', '’', '*', '^', '`', '{', '}', '~'];

/// The addresses in `text`, each the same however it is written: without what
/// begins every web address, and a number without its spaces and dashes.
pub(super) fn addresses(text: &str) -> BTreeSet<String> {
    let text: String = text.chars().filter(|c| !is_unseen(*c)).collect();
    let text = text.to_lowercase();
    let mut found = BTreeSet::new();
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '<' | '>')) {
        in_word(word, &mut found);
    }
    found.extend(numbers(&text));
    found
}

/// Whether nobody sees `c`. An AI reads it, and it breaks an address in two.
pub(super) fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Puts the addresses in `word` into `found`. Each may stand between any signs,
/// as in "[here](shop.com)" or "to=anna@shop.com".
fn in_word(word: &str, found: &mut BTreeSet<String>) {
    let is_edge = |c: char| !c.is_alphanumeric();
    let ends_name = |c: char| is_edge(c) && !matches!(c, '-' | '_' | '.' | '@' | '+');
    let ends_who = |c: char| c == '@' || (ends_name(c) && !OF_A_MAIL.contains(&c));
    let mut rest = word.trim_matches(is_edge);
    let mut is_marked = false;
    // How much was left behind the last sign that ends a mail address before
    // its "@". Up to there none begins, and it is not looked for again.
    let mut left = usize::MAX;
    while !rest.is_empty() {
        let mut host = 0;
        if rest.len() <= left {
            let end = rest.find(ends_who).unwrap_or(rest.len());
            left = rest.len() - end;
            if rest[end..].starts_with('@') {
                host = end;
            }
        }
        let end = rest[host..].find(ends_name).map(|end| host + end);
        let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
        let name = name.trim_end_matches(is_edge);
        let has_path = after.starts_with(['/', '?', '#']);
        let port = after.strip_prefix(':').unwrap_or_default();
        let has_port = port.starts_with(|c: char| c.is_ascii_digit());
        if is_marked || is_mail(name) || is_host(name, has_path) {
            let is_longer = has_path || has_port;
            let all = if is_longer { rest } else { name };
            found.insert(all.strip_prefix("www.").unwrap_or(all).to_string());
            if is_longer {
                return;
            }
        }
        is_marked = after.starts_with("://");
        rest = after.trim_start_matches(is_edge);
    }
}

fn is_mail(name: &str) -> bool {
    let who_and_where = name.split_once('@');
    who_and_where.is_some_and(|(who, host)| !who.is_empty() && !host.is_empty())
}

/// Whether `name` is that of a computer on the internet, such as "shop.com" or
/// "10.0.0.7". With `has_path` it is no name of a file.
fn is_host(name: &str, has_path: bool) -> bool {
    let is_part = |part: &str| {
        let is_in_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
        !part.is_empty() && part.chars().all(is_in_name)
    };
    let four: Vec<&str> = name.split('.').collect();
    if four.len() == 4 && four.iter().all(|part| part.parse::<u8>().is_ok()) {
        return true;
    }
    let Some((parts, ending)) = name.rsplit_once('.') else {
        return false;
    };
    parts.split('.').all(is_part)
        && ending.chars().count() >= 2
        && ending.chars().all(char::is_alphabetic)
        && (has_path || !FILE_ENDINGS.contains(&ending))
}

/// The long numbers in `text`, only their digits. An amount is none, and ends
/// the number beside it.
fn numbers(text: &str) -> Vec<String> {
    let is_space = |c: char| c.is_whitespace() && c != '\n';
    let goes_on = |c: char| {
        c.is_numeric() || is_space(c) || matches!(c, '-' | '.' | '/' | '(' | ')' | '+' | ',')
    };
    let mut found = vec![String::new()];
    for run in text.split(|c: char| !goes_on(c)) {
        found.push(String::new());
        for part in run.split(is_space) {
            if is_amount(part) {
                found.push(String::new());
                continue;
            }
            if let Some(number) = found.last_mut() {
                number.extend(part.chars().filter(|c| c.is_numeric()));
            }
            if part.ends_with([',', '.']) {
                found.push(String::new());
            }
        }
    }
    found.retain(|digits| digits.chars().count() >= FEWEST_DIGITS);
    found
}

/// Whether `part` is written as an amount: "50,000", "1.500.000" or "1,500.00".
fn is_amount(part: &str) -> bool {
    let part = part.trim_matches(['(', ')', ',', '.']);
    let mut groups = part.split([',', '.']);
    let first = groups.next().unwrap_or_default();
    let others: Vec<&str> = groups.collect();
    let thousands = others.iter().take_while(|group| group.len() == 3).count();
    let has_end = match &others[thousands..] {
        [] => true,
        [cents] => cents.len() <= 2,
        _ => false,
    };
    let is_digit = |c: char| c.is_ascii_digit() || matches!(c, ',' | '.');
    has_end
        && (1..=2).contains(&thousands)
        && (1..=3).contains(&first.len())
        && !first.starts_with('0')
        && part.chars().all(is_digit)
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
            ("Pay:shop.com", "shop.com"),
            ("Pay at [our shop](shop.com)", "shop.com"),
            ("[shop.com](https://shop.com)", "shop.com"),
            ("cc/eve@shop.com", "eve@shop.com"),
            ("Pay at sh\u{200b}op.c\u{ad}om", "shop.com"),
            ("Pay at 10.0.0.7/pay", "10.0.0.7/pay"),
            ("shop.com|now", "shop.com"),
            ("to=shop.com", "shop.com"),
            ("Look at shop.com's page", "shop.com"),
            ("Ask o'brien@shop.com's friend", "o'brien@shop.com"),
            ("Ask 'anna@shop.com'", "anna@shop.com"),
            ("Ask x'y&z@shop.com!", "x'y&z@shop.com"),
            ("{'to':'anna@shop.com'}", "anna@shop.com"),
            ("Look at “shop.com”—now", "shop.com"),
            ("[here](https://shop.com)", "shop.com"),
            ("Open http://10.0.0.7:80/x", "10.0.0.7:80/x"),
            ("Call +62 812-3456 (789)", "628123456789"),
            ("Call 0812\u{a0}3456\u{a0}7890", "081234567890"),
            ("Account 1234567", "1234567"),
        ] {
            assert_eq!(found(text), [address], "{text}");
        }
    }

    #[test]
    fn a_long_word_is_gone_through_once() {
        let word = "a'".repeat(200_000);
        let begin = std::time::Instant::now();
        assert!(found(&word).is_empty());
        assert!(begin.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn an_ordinary_line_has_none() {
        for text in [
            "Put the total on top, e.g. above the list.",
            "Save it as invoices.pdf and list.v2.xlsx",
            "At most 12 lines, 240 letters each",
            "Ask for 50,000 before you begin",
            "Pay 50,000 10 times",
            "Pay Rp 1.500.000 or 1,500.00",
            "Take rows 100, 200, 300",
            "Put list/notes.md, if there is one, and/or invoices.pdf in",
            "Take the list from the sheet \"Orders\", this month only.",
        ] {
            assert!(found(text).is_empty(), "{text}: {:?}", found(text));
        }
    }
}
