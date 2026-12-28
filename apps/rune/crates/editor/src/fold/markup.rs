//! Folds of HTML: from the end of an opening tag to its closing tag, and the code in scripts and
//! styles.

use super::{Lex, Span, code};

pub(super) fn html(text: &[char]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut open: Vec<(String, usize)> = Vec::new();
    let (mut at, mut line) = (0, 0);
    // Where `end` is from `from` on, or the end of the text.
    let find = |from: usize, end: &str| {
        let end: Vec<char> = end.chars().collect();
        let same = |w: &[char]| w.iter().zip(&end).all(|(a, b)| a.eq_ignore_ascii_case(b));
        text[from..].windows(end.len()).position(same).map_or(text.len(), |i| from + i)
    };
    while at < text.len() {
        let rest = &text[at..];
        let next = if rest.starts_with(&['<', '!', '-', '-']) {
            (find(at + 4, "-->") + 3).min(text.len())
        } else if rest[0] == '<' && rest.get(1).is_some_and(|c| c.is_ascii_alphabetic() || *c == '/') {
            let end = tag_end(text, at);
            let closes = rest[1] == '/';
            let name: String = rest[1 + usize::from(closes)..].iter().take_while(|c| c.is_alphanumeric() || **c == '-' || **c == ':').collect();
            let name = name.to_ascii_lowercase();
            let begins = line + text[at..end].iter().filter(|c| **c == '\n').count();
            if closes {
                // What it holds and has no closing tag ends with it, as `<br>` and `<li>`.
                if let Some(i) = open.iter().rposition(|(other, _)| *other == name) {
                    if line > open[i].1 {
                        out.push(Span { start: open[i].1, end: line + 1 });
                    }
                    open.truncate(i);
                }
                end
            } else if text[..end].ends_with(&['/', '>']) {
                end
            } else {
                open.push((name.clone(), begins));
                if name == "script" || name == "style" {
                    let close = find(end, &format!("</{name}"));
                    let lex = if name == "style" { Lex::Css } else { Lex::Script { jsx: false } };
                    out.extend(code::scan(&text[end..close], lex, begins));
                    close
                } else {
                    end
                }
            }
        } else {
            at + 1
        };
        line += text[at..next].iter().filter(|c| **c == '\n').count();
        at = next;
    }
    out
}

/// Past the `>` of the tag at `at`; one in a quoted attribute isn't it.
fn tag_end(text: &[char], at: usize) -> usize {
    let mut quote = None;
    for (i, c) in text.iter().enumerate().skip(at + 1) {
        match (quote, *c) {
            (None, '>') => return i + 1,
            (None, '"' | '\'') => quote = Some(*c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    text.len()
}
