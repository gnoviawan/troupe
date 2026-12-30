//! What a site's `robots.txt` lets Troupe look at (RFC 9309). Read as text
//! from outside: it is cut to size, and only `user-agent`, `allow` and
//! `disallow` count.

/// The name Troupe goes by in `robots.txt`.
const NAME: &str = "troupe";
/// More rules than any real file has for one name.
const MAX_RULES: usize = 2_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Robots {
    /// The path of each rule and whether it allows.
    rules: Vec<(String, bool)>,
}

impl Robots {
    /// The rules for Troupe, else those for everybody.
    pub(super) fn read(text: &str) -> Self {
        let (mut own, mut all): (Option<Self>, Self) = (None, Self::default());
        // Which of the two the group that is read now speaks of.
        let (mut for_own, mut for_all, mut in_names) = (false, false, false);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((field, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match field.trim().to_ascii_lowercase().as_str() {
                "user-agent" => {
                    if !in_names {
                        (for_own, for_all) = (false, false);
                    }
                    in_names = true;
                    let name = value.split('/').next().unwrap_or_default().trim();
                    if name == "*" {
                        for_all = true;
                    } else if name.eq_ignore_ascii_case(NAME) {
                        for_own = true;
                        own.get_or_insert_with(Self::default);
                    }
                }
                rule @ ("allow" | "disallow") => {
                    in_names = false;
                    if value.is_empty() {
                        continue;
                    }
                    let rule = (value.to_string(), rule == "allow");
                    let groups = [
                        own.as_mut().filter(|_| for_own),
                        Some(&mut all).filter(|_| for_all),
                    ];
                    for group in groups.into_iter().flatten() {
                        if group.rules.len() < MAX_RULES {
                            group.rules.push(rule.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        own.unwrap_or(all)
    }

    /// Whether `path`, with its query, may be fetched. The longest rule that
    /// fits decides, and of two as long the one that allows.
    pub(super) fn allows(&self, path: &str) -> bool {
        self.rules
            .iter()
            .filter(|(rule, _)| fits(rule, path))
            .max_by_key(|(rule, allows)| (rule.len(), *allows))
            .is_none_or(|(_, allows)| *allows)
    }
}

/// Whether `path` begins with `rule`, in which `*` is anything and a `$` at the
/// end is the end of the path. It never goes back further than the last `*`, so
/// no rule makes it slow.
fn fits(rule: &str, path: &str) -> bool {
    let (rule, to_end) = match rule.strip_suffix('$') {
        Some(rule) => (rule, true),
        None => (rule, false),
    };
    let mut parts = rule.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return !to_end || rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    if to_end {
        rest.ends_with(last)
    } else {
        rest.contains(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_for_troupe_go_before_those_for_everybody() {
        let robots = Robots::read(
            "User-agent: *\nDisallow: /\n\nUser-agent: other\nUser-agent: Troupe/1.0 # us\n\
             Disallow: /akun\nAllow: /akun/bantuan\n",
        );
        for (path, allowed) in [
            ("/kopi", true),
            ("/akun", false),
            ("/akun/pesanan", false),
            ("/akun/bantuan/1", true),
        ] {
            assert_eq!(robots.allows(path), allowed, "{path}");
        }
        assert!(!Robots::read("User-agent: *\nDisallow: /\n").allows("/kopi"));
        assert!(!Robots::read("user-agent: *\ndisallow: /\nallow: /$").allows("/kopi"));
        assert!(Robots::read("user-agent: *\ndisallow: /\nallow: /$").allows("/"));
    }

    #[test]
    fn a_file_that_says_nothing_allows_all() {
        for text in [
            "",
            "User-agent: *\nDisallow:",
            "User-agent: other\nDisallow: /",
            "<!doctype html><p>Not a robots file: at all</p>",
        ] {
            assert!(Robots::read(text).allows("/kopi?a=1"), "{text}");
        }
    }

    #[test]
    fn a_star_and_a_dollar_mean_what_they_say() {
        for (rule, path, fit) in [
            ("/*.pdf$", "/daftar/harga.pdf", true),
            ("/*.pdf$", "/daftar/harga.pdf?x=1", false),
            ("/cari*urut=", "/cari?q=kopi&urut=harga", true),
            ("/cari*urut=", "/cari?q=kopi", false),
            ("/kopi$", "/kopi", true),
            ("/kopi$", "/kopi/gayo", false),
            ("*/ulasan", "/kopi/ulasan/2", true),
        ] {
            assert_eq!(fits(rule, path), fit, "{rule} {path}");
        }
        let slow = "*a".repeat(500);
        assert!(!fits(&format!("{slow}b"), &"a".repeat(5_000)));
    }
}
