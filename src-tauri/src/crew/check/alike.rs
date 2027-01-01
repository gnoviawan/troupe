//! What a site is, and what looks like a known one and is not.
//!
//! [`Sites`] finds a likeness by hash. Each known site stands under a few looks
//! of it: with the letters folded that look alike, with each one letter left
//! out, and by its name. A new site has the same looks when it is nearly the
//! same, so nothing is compared with all that is known.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::net::IpAddr;

use super::{Address, AddressKind, Almost, Likeness};

/// Mail services of which everybody may be a customer. An address there says
/// nothing about others there, and one that is almost there is a typing slip or
/// worse. Real ones that are almost another are here too: "mail.com".
const PUBLIC_MAIL: [&str; 44] = [
    "126.com",
    "163.com",
    "aol.com",
    "email.com",
    "fastmail.com",
    "gmail.com",
    "gmx.at",
    "gmx.com",
    "gmx.de",
    "gmx.net",
    "googlemail.com",
    "hey.com",
    "hotmail.co.uk",
    "hotmail.com",
    "hotmail.fr",
    "icloud.com",
    "live.com",
    "mac.com",
    "mail.com",
    "mail.ru",
    "me.com",
    "msn.com",
    "naver.com",
    "outlook.co.id",
    "outlook.com",
    "pm.me",
    "proton.me",
    "protonmail.com",
    "qq.com",
    "rocketmail.com",
    "telkom.net",
    "tuta.com",
    "tutanota.com",
    "web.de",
    "yahoo.co.id",
    "yahoo.co.in",
    "yahoo.co.jp",
    "yahoo.co.uk",
    "yahoo.com",
    "yahoo.com.sg",
    "yandex.com",
    "yandex.ru",
    "ymail.com",
    "zoho.com",
];

/// Sites whose links go anywhere, and do not say where.
const SHORT_LINKS: [&str; 22] = [
    "adf.ly",
    "bit.ly",
    "bitly.com",
    "bl.ink",
    "buff.ly",
    "cutt.ly",
    "dub.sh",
    "goo.gl",
    "is.gd",
    "lnkd.in",
    "ow.ly",
    "rb.gy",
    "rebrand.ly",
    "s.id",
    "short.io",
    "shorturl.at",
    "t.co",
    "t.ly",
    "tiny.cc",
    "tinyurl.com",
    "tr.ee",
    "v.gd",
];

/// Letters that look like another one, which stands in front of them.
const LOOKS_LIKE: [(char, &str); 22] = [
    ('a', "аαɑ"),
    ('c', "сϲ"),
    ('d', "ԁ"),
    ('e', "еёε"),
    ('g', "ɡ"),
    ('h', "һհ"),
    ('i', "іїıι"),
    ('j', "јϳ"),
    ('k', "кκ"),
    ('l', "1ӏł"),
    ('m', "м"),
    ('n', "пηո"),
    ('o', "0оοօø"),
    ('p', "рρ"),
    ('q', "ԛ"),
    ('s', "ѕ"),
    ('t', "тτ"),
    ('u', "υս"),
    ('v', "νѵ"),
    ('w', "ωԝ"),
    ('x', "хχ"),
    ('y', "уγ"),
];

/// The letters a name has at least, to be compared by one letter or by itself.
/// Of shorter ones too many are real.
const FEWEST_LETTERS: usize = 5;
/// Sites compared of those with one look. Names in a row, such as "shop1" to
/// "shop900", have many looks in common.
const MOST_COMPARED: usize = 32;
/// No host and no mail address is longer. Text that is, has no likeness: it
/// would be copied once for each of its letters.
const LONGEST: usize = 254;
/// Parts of a name between dashes that are put together again.
const MOST_PARTS: usize = 8;

/// What somebody registers: "shop.co.id" for "mail.shop.co.id". In lower case
/// and readable, so an "xn--" name and its letters are the same.
pub(super) fn site(host: &str) -> String {
    site_of(&readable(host)).to_string()
}

/// The "xn--" form when a part of `host` has letters of two scripts, or other
/// letters that all look like Latin ones. Else `host`.
pub(super) fn shown_host(host: &str) -> String {
    if !readable(host).split('.').any(is_disguised) {
        return host.to_string();
    }
    idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_string())
}

pub(super) fn is_public_mail(site: &str) -> bool {
    PUBLIC_MAIL.contains(&site)
}

pub(super) fn is_short_link(site: &str) -> bool {
    SHORT_LINKS.contains(&site)
}

/// What the user knows. Each address is taken out as often as it was added.
///
/// 5,000 sites of 16 letters and as many mail addresses take about 6 MB: some
/// 170,000 looks of 16 bytes in a tree, and each name twice.
pub(super) struct Sites {
    sites: HashMap<String, Entry>,
    mails: HashMap<String, Entry>,
    /// The hash of each look, and the number of the entry that has it.
    looks: BTreeSet<(u64, u32)>,
    /// The site or mail address of each number.
    names: HashMap<u32, String>,
    next: u32,
}

#[derive(Clone, Copy)]
struct Entry {
    number: u32,
    /// 0 for a public mail service that was never added.
    times: u32,
}

/// What an entry is found by.
#[derive(Hash)]
enum Look<'a> {
    /// A site with its letters folded.
    Folded(&'a str),
    /// A site, whole or with one letter left out.
    Site(&'a str),
    /// The name of a site, without its ending.
    Name(&'a str),
    /// A mail address, whole or with one letter before the "@" left out.
    Mail(&'a str),
}

impl Look<'_> {
    fn number(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

impl Default for Sites {
    fn default() -> Self {
        let mut sites = Self {
            sites: HashMap::new(),
            mails: HashMap::new(),
            looks: BTreeSet::new(),
            names: HashMap::new(),
            next: 0,
        };
        for site in PUBLIC_MAIL {
            let number = sites.enter(site, &looks_of_site(site));
            let entry = Entry { number, times: 0 };
            sites.sites.insert(site.to_string(), entry);
        }
        sites
    }
}

impl Sites {
    /// Mail and Site, others are passed over. An address at a misspelt public
    /// service does not make its site known, and neither does a short link.
    pub(super) fn add(&mut self, address: &Address) {
        let Some(host) = host_of(address) else { return };
        let site = site(host);
        if address.kind == AddressKind::Mail {
            if let Some(entry) = self.mails.get_mut(&address.key) {
                entry.times += 1;
            } else {
                let number = self.enter(&address.key, &looks_of_mail(&address.key));
                let entry = Entry { number, times: 1 };
                self.mails.insert(address.key.clone(), entry);
            }
        }
        if !self.can_be_known(&site) {
            return;
        }
        if let Some(entry) = self.sites.get_mut(&site) {
            entry.times += 1;
        } else {
            let number = self.enter(&site, &looks_of_site(&site));
            self.sites.insert(site, Entry { number, times: 1 });
        }
    }

    pub(super) fn remove(&mut self, address: &Address) {
        let Some(host) = host_of(address) else { return };
        let site = site(host);
        if address.kind == AddressKind::Mail {
            if !self.mails.contains_key(&address.key) {
                return;
            }
            if let Some(number) = take_one(&mut self.mails, &address.key, false) {
                self.leave(number, &looks_of_mail(&address.key));
            }
        }
        if self.can_be_known(&site) {
            let stays = is_public_mail(&site);
            if let Some(number) = take_one(&mut self.sites, &site, stays) {
                self.leave(number, &looks_of_site(&site));
            }
        }
    }

    /// Whether an address at the site of `host` was added.
    pub(super) fn knows(&self, host: &str) -> bool {
        self.knows_site(&site(host))
    }

    /// The known one that `address` looks like and is not. `None` when its site
    /// is known, except for [`Likeness::Name`].
    pub(super) fn almost(&self, address: &Address) -> Option<Almost> {
        let host = readable(host_of(address)?);
        let site = site_of(&host);
        if is_short_link(site) {
            return None;
        }
        if !self.knows_site(site) && !is_public_mail(site) {
            let (like, likeness) = self.almost_site(&host, site, &|_| true)?;
            return Some(almost_of(like, likeness));
        }
        if self.mails.contains_key(&address.key) {
            return None;
        }
        self.almost_by_name(address, |_| true)
    }

    /// What the site of `address` looks like, also when it is known itself.
    /// Only a site that `counts`, which its own must not.
    pub(super) fn almost_by_site(
        &self,
        address: &Address,
        counts: impl Fn(&str) -> bool,
    ) -> Option<Almost> {
        let host = readable(host_of(address)?);
        let (like, likeness) = self.almost_site(&host, site_of(&host), &counts)?;
        Some(almost_of(like, likeness))
    }

    /// The mail address at the same site that `address` looks like, also when it
    /// is known itself. Only one that `is_older` counts.
    pub(super) fn almost_by_name(
        &self,
        address: &Address,
        is_older: impl Fn(&str) -> bool,
    ) -> Option<Almost> {
        let like = self.almost_mail(address, &is_older)?;
        Some(almost_of(like, Likeness::Name))
    }

    fn knows_site(&self, site: &str) -> bool {
        self.sites.get(site).is_some_and(|entry| entry.times > 0)
    }

    /// The first site that `counts`.
    fn almost_site(
        &self,
        host: &str,
        site: &str,
        counts: &dyn Fn(&str) -> bool,
    ) -> Option<(&str, Likeness)> {
        let folded = fold(site);
        let mut same = self.with(&Look::Folded(&folded));
        if let Some(like) = same.find(|like| fold(like) == folded && counts(like)) {
            return Some((like, Likeness::Letters));
        }
        if let Some(like) = self.one_letter_off(site, counts) {
            return Some((like, Likeness::OneLetter));
        }
        let name = name_of(site);
        let mut same = self.with(&Look::Name(name));
        if let Some(like) = same.find(|like| name_of(like) == name && counts(like)) {
            return Some((like, Likeness::Ending));
        }
        let word = groups(name, '-').find_map(|group| {
            let mut same = self.with(&Look::Name(&group));
            same.find(|like| name_of(like) == group && counts(like))
        });
        if let Some(like) = word {
            return Some((like, Likeness::Word));
        }
        let front = host.strip_suffix(site)?.strip_suffix('.')?;
        let is_known = |site: &str| self.knows_site(site) || is_public_mail(site);
        let mut fronts = fronts(front).filter(|front| is_known(front) && counts(front));
        let (like, _) = self.sites.get_key_value(fronts.next()?)?;
        Some((like.as_str(), Likeness::Front))
    }

    fn one_letter_off(&self, site: &str, counts: &dyn Fn(&str) -> bool) -> Option<&str> {
        let sites = cuts(site);
        let mut like = sites.iter().flat_map(|cut| self.with(&Look::Site(cut)));
        like.find(|like| is_one_letter_off(like, site) && counts(like))
    }

    fn almost_mail(&self, address: &Address, counts: &dyn Fn(&str) -> bool) -> Option<&str> {
        if address.kind != AddressKind::Mail {
            return None;
        }
        let (who, host) = address.key.rsplit_once('@')?;
        let mails = cuts(who).into_iter().map(|cut| format!("{cut}@{host}"));
        for mail in mails {
            let mut like = self.with(&Look::Mail(&mail));
            let is_off = |like: &&str| {
                let parts = like.rsplit_once('@');
                parts.is_some_and(|(old, at)| at == host && is_one_letter_off(old, who))
                    && counts(like)
            };
            if let Some(like) = like.find(is_off) {
                return Some(like);
            }
        }
        None
    }

    fn can_be_known(&self, site: &str) -> bool {
        if is_public_mail(site) {
            return true;
        }
        // The public ones were entered first, so they are always among those
        // that are compared.
        let folded = fold(site);
        let mut same = self.with(&Look::Folded(&folded));
        let is_misspelt = same.any(|like| is_public_mail(like) && fold(like) == folded)
            || cuts(site).iter().any(|cut| {
                let mut like = self.with(&Look::Site(cut));
                like.any(|like| is_public_mail(like) && is_one_letter_off(like, site))
            });
        !is_misspelt && !is_short_link(site)
    }

    /// The sites or mail addresses that have `look`. Two looks may have one
    /// hash, so the caller compares.
    fn with(&self, look: &Look) -> impl Iterator<Item = &str> {
        let number = look.number();
        let entries = self.looks.range((number, 0)..=(number, u32::MAX));
        let entries = entries.take(MOST_COMPARED);
        entries.filter_map(move |(_, entry)| self.names.get(entry).map(String::as_str))
    }

    fn enter(&mut self, name: &str, looks: &[u64]) -> u32 {
        let number = self.next;
        self.next = self.next.wrapping_add(1);
        self.names.insert(number, name.to_string());
        self.looks.extend(looks.iter().map(|look| (*look, number)));
        number
    }

    fn leave(&mut self, number: u32, looks: &[u64]) {
        self.names.remove(&number);
        for look in looks {
            self.looks.remove(&(*look, number));
        }
    }
}

/// Takes `name` out once. Its number when it is gone now, which it never is
/// when it `stays`.
fn take_one(entries: &mut HashMap<String, Entry>, name: &str, stays: bool) -> Option<u32> {
    let entry = entries.get_mut(name)?;
    entry.times = entry.times.saturating_sub(1);
    if entry.times > 0 || stays {
        return None;
    }
    entries.remove(name).map(|entry| entry.number)
}

fn almost_of(like: &str, likeness: Likeness) -> Almost {
    Almost {
        like: like.to_string(),
        is_public: is_public_mail(like),
        likeness,
        may_name: true,
    }
}

/// The host of a mail address or a link.
fn host_of(address: &Address) -> Option<&str> {
    let host = match address.kind {
        AddressKind::Mail => address.key.rsplit_once('@').map(|(_, host)| host),
        AddressKind::Site => address.key.split(['/', '?', '#', ':']).next(),
        AddressKind::Phone | AddressKind::Account => None,
    };
    host.filter(|host| !host.is_empty())
}

fn readable(host: &str) -> String {
    let host = host.trim_end_matches('.');
    if host.is_ascii() && !host.to_ascii_lowercase().contains("xn--") {
        return host.to_ascii_lowercase();
    }
    match idna::domain_to_unicode(host) {
        (host, Ok(())) => host,
        _ => host.to_lowercase(),
    }
}

/// [`site`] of a readable host.
fn site_of(host: &str) -> &str {
    if host.parse::<IpAddr>().is_ok() {
        return host;
    }
    psl::domain_str(host).unwrap_or(host)
}

/// "roaster" of "roaster.example".
fn name_of(site: &str) -> &str {
    let ending = psl::suffix_str(site).filter(|ending| ending.len() < site.len());
    let name = ending.and_then(|ending| site.strip_suffix(ending)?.strip_suffix('.'));
    name.unwrap_or(site)
}

fn has_enough_letters(name: &str) -> bool {
    name.chars().count() >= FEWEST_LETTERS
}

fn looks_of_site(site: &str) -> Vec<u64> {
    let mut looks = vec![Look::Folded(&fold(site)).number()];
    let name = name_of(site);
    if has_enough_letters(name) {
        looks.extend(cuts(site).iter().map(|cut| Look::Site(cut).number()));
        // "gmail-shop.example" is no sign of anything.
        if !is_public_mail(site) {
            looks.push(Look::Name(name).number());
        }
    }
    looks
}

fn looks_of_mail(mail: &str) -> Vec<u64> {
    let parts = mail.rsplit_once('@');
    let Some((who, host)) = parts.filter(|(who, _)| has_enough_letters(who)) else {
        return Vec::new();
    };
    let mails = cuts(who).into_iter().map(|cut| format!("{cut}@{host}"));
    mails.map(|mail| Look::Mail(&mail).number()).collect()
}

/// `text`, and `text` with each one letter left out. Two texts that are one
/// letter apart, or have two swapped, have one of these in common. `text` alone
/// when it is over [`LONGEST`].
fn cuts(text: &str) -> BTreeSet<String> {
    let letters = text.char_indices().filter(|_| text.len() <= LONGEST);
    let without = letters.map(|(at, letter)| {
        let after = &text[at + letter.len_utf8()..];
        format!("{}{after}", &text[..at])
    });
    without.chain([text.to_string()]).collect()
}

/// Whether one letter is more, less or other, or two neighbours are swapped.
fn is_one_letter_off(one: &str, other: &str) -> bool {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let (short, long) = if one.len() <= other.len() {
        (one, other)
    } else {
        (other, one)
    };
    let same = short.iter().zip(&long).take_while(|(a, b)| a == b).count();
    let (short, long) = (&short[same..], &long[same..]);
    match long.len() - short.len() {
        0 if short.is_empty() => false,
        0 => {
            let is_swapped = short.len() > 1
                && (short[0], short[1]) == (long[1], long[0])
                && short[2..] == long[2..];
            short[1..] == long[1..] || is_swapped
        }
        1 => *short == long[1..],
        _ => false,
    }
}

/// `text` as it looks: "r0aster", and "roaster" with a Cyrillic "о", are
/// "roaster".
fn fold(text: &str) -> String {
    let folded: String = text.chars().map(fold_letter).collect();
    folded.replace("rn", "m").replace("vv", "w")
}

fn fold_letter(letter: char) -> char {
    if letter.is_ascii_alphabetic() {
        return letter;
    }
    let mut looks = LOOKS_LIKE.iter();
    let like = looks.find(|(_, letters)| letters.contains(letter));
    like.map_or(letter, |(like, _)| *like)
}

/// Whether "Troupe" stands in `text`, also with other letters that look like its
/// own or with signs between them. A letter that is not of a plain keyboard, and
/// a digit, may be any of them: "Troupé" and "Tr0upe".
pub(in crate::crew) fn sounds_like_troupe(text: &str) -> bool {
    const TROUPE: [char; 6] = ['t', 'r', 'o', 'u', 'p', 'e'];
    if text.contains(is_drawn_letter) {
        return true;
    }
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    let letters: Vec<char> = letters.flat_map(char::to_lowercase).collect();
    letters.windows(TROUPE.len()).any(|some| {
        let mut pairs = some.iter().zip(TROUPE);
        let same = pairs
            .clone()
            .filter(|(is, needs)| fold_letter(**is) == *needs);
        // "Pietro 250" has three of them.
        same.count() > 3
            && pairs.all(|(is, needs)| fold_letter(*is) == needs || !is.is_ascii_alphabetic())
    })
}

/// A sign that is a whole letter in another dress: wide, in a circle, or one of
/// those for formulas.
fn is_drawn_letter(c: char) -> bool {
    matches!(c, '\u{ff21}'..='\u{ff5a}' | '\u{24b6}'..='\u{24e9}'
        | '\u{1d400}'..='\u{1d7ff}' | '\u{1f130}'..='\u{1f189}')
}

/// Whether a part of a host has letters that are there to look like others.
fn is_disguised(part: &str) -> bool {
    let is_latin = |c: &char| {
        c.is_ascii_alphabetic() || matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
    };
    let letters = part.chars().filter(|c| c.is_alphabetic());
    let (latin, others): (Vec<char>, Vec<char>) = letters.partition(is_latin);
    let look_latin = others.iter().all(|c| fold_letter(*c).is_ascii());
    !others.is_empty() && (!latin.is_empty() || look_latin)
}

/// Each run of parts of `name`, but not all of it: "my-roaster" gives "my" and
/// "roaster".
fn groups(name: &str, between: char) -> impl Iterator<Item = String> + '_ {
    let parts: Vec<&str> = name.split(between).take(MOST_PARTS).collect();
    let all = name.split(between).count();
    let count = parts.len();
    let runs = (1..=count).flat_map(move |len| (0..=count - len).map(move |from| (from, len)));
    let runs = runs.filter(move |(_, len)| *len < all);
    runs.map(move |(from, len)| parts[from..from + len].join(&between.to_string()))
}

/// Each two to four neighbouring parts of the front of a host.
fn fronts(front: &str) -> impl Iterator<Item = &str> {
    let starts = front.match_indices('.').map(|(at, _)| at + 1);
    let starts = std::iter::once(0).chain(starts);
    starts.flat_map(move |from| {
        let rest = &front[from..];
        let ends = rest.match_indices('.').map(|(at, _)| at);
        let ends = ends.chain([rest.len()]).skip(1).take(3);
        ends.map(move |end| &rest[..end])
    })
}

#[cfg(test)]
#[path = "alike_tests.rs"]
mod tests;
