//! The addresses in words, those of the user and those that a tool gave. Which
//! kind a long number is nobody can say from words, so it comes out as each kind
//! that it can be.

use super::{alike, Address, AddressKind};
use crate::crew::addresses::addresses;

/// The digits a phone number has at least and at most.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 8..=15;
/// The signs of an IBAN.
const IBAN_SIGNS: std::ops::RangeInclusive<usize> = 15..=34;

/// Every address in `text`, each once.
pub(super) fn addresses_in(text: &str) -> Vec<Address> {
    let mut found = Vec::new();
    for address in addresses(text) {
        if address.chars().all(char::is_numeric) {
            found.extend(of_number(&address));
        } else {
            found.extend(of_word(&address));
        }
    }
    found.extend(ibans(text));
    found
}

/// What a number can be.
fn of_number(digits: &str) -> Vec<Address> {
    if !digits.is_ascii() {
        return Vec::new();
    }
    let account = address(AddressKind::Account, digits, digits);
    let phone = digits.trim_start_matches('0');
    let is_phone = PHONE_DIGITS.contains(&phone.len());
    let phone = is_phone.then(|| address(AddressKind::Phone, phone, digits));
    phone.into_iter().chain([account]).collect()
}

/// A mail address, a site or a short link, as `addresses` has it.
fn of_word(word: &str) -> Option<Address> {
    let end = word.find(['/', '?', '#']).unwrap_or(word.len());
    let (before, path) = word.split_at(end);
    let (who, host) = match before.rsplit_once('@') {
        Some((who, host)) => (who, host),
        None => ("", before),
    };
    let host = host.split(':').next().unwrap_or(host);
    if !host.contains('.') {
        return None;
    }
    let shown = alike::shown_host(host);
    // "https://anna@shop.example/pay" goes to the site.
    if !who.is_empty() && !path.starts_with('/') {
        let key = format!("{who}@{host}");
        return Some(address(AddressKind::Mail, &key, &format!("{who}@{shown}")));
    }
    if alike::is_short_link(&alike::site(host)) {
        return Some(address(AddressKind::Site, word, word));
    }
    Some(address(AddressKind::Site, host, &shown))
}

fn address(kind: AddressKind, key: &str, shown: &str) -> Address {
    Address {
        kind,
        key: key.to_string(),
        shown: shown.to_string(),
    }
}

/// The IBANs in `text`, with or without spaces.
fn ibans(text: &str) -> Vec<Address> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_alphanumeric()) {
        rest = &rest[start..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        let word = &rest[..end.unwrap_or(rest.len())];
        let iban = iban_at(word, rest);
        found.extend(iban.map(|iban| address(AddressKind::Account, &iban, &iban)));
        rest = &rest[word.len()..];
    }
    found
}

/// The one that `text` begins with, whose first word is `first`. Its own check
/// digits say where it ends.
fn iban_at(first: &str, text: &str) -> Option<String> {
    let (country, digits) = (first.get(..2)?, first.get(2..4)?);
    let is_head = country.chars().all(|c| c.is_ascii_alphabetic())
        && digits.chars().all(|c| c.is_ascii_digit());
    if !is_head {
        return None;
    }
    let mut iban = String::new();
    let words = text.split(|c: char| !c.is_ascii_alphanumeric());
    for word in words.take(*IBAN_SIGNS.end()) {
        if iban.len() + word.len() > *IBAN_SIGNS.end() {
            return None;
        }
        iban.push_str(&word.to_ascii_uppercase());
        if IBAN_SIGNS.contains(&iban.len()) && has_right_digits(&iban) {
            return Some(iban);
        }
    }
    None
}

fn has_right_digits(iban: &str) -> bool {
    let (head, account) = iban.split_at(4);
    let signs = account.chars().chain(head.chars());
    let rest = signs.filter_map(|c| c.to_digit(36)).fold(0, |rest, sign| {
        let shift = if sign > 9 { 100 } else { 10 };
        (rest * shift + sign) % 97
    });
    rest == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(AddressKind, String)> {
        let found = addresses_in(text).into_iter();
        found.map(|address| (address.kind, address.key)).collect()
    }

    #[test]
    fn a_word_is_a_mail_address_or_a_site() {
        let mail = |key: &str| vec![(AddressKind::Mail, key.to_string())];
        let site = |key: &str| vec![(AddressKind::Site, key.to_string())];
        for (text, address) in [
            (
                "Send it to Sari@Tokosari.example.",
                mail("sari@tokosari.example"),
            ),
            (
                "mailto:sari@tokosari.example?subject=Hi",
                mail("sari@tokosari.example"),
            ),
            (
                "https://www.pay.shop.example:80/in",
                site("pay.shop.example"),
            ),
            ("https://sari@pay.example/in", site("pay.example")),
            ("https://bit.ly/3kopi", site("bit.ly/3kopi")),
        ] {
            assert_eq!(found(text), address, "{text}");
        }
        assert!(found("Look at the list, please").is_empty());
    }

    #[test]
    fn a_long_number_is_each_kind_that_it_can_be() {
        let account = |key: &str| (AddressKind::Account, key.to_string());
        let phone = |key: &str| (AddressKind::Phone, key.to_string());
        assert_eq!(
            found("0878 5555 1212"),
            [phone("87855551212"), account("087855551212")]
        );
        assert_eq!(found("1234567"), [account("1234567")]);
    }

    #[test]
    fn an_iban_ends_where_its_check_digits_say() {
        let iban = (AddressKind::Account, "GB82WEST12345698765432".to_string());
        for text in [
            "Pay GB82 WEST 1234 5698 7654 32 today",
            "gb82west12345698765432",
        ] {
            assert!(found(text).contains(&iban), "{text}");
        }
        assert!(!found("GB83 WEST 1234 5698 7654 32").contains(&iban));
    }
}
