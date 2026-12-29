//! Somebody else's words in a message of a person: lines that begin with `> `. A reply has what it
//! answers as one such line over the person's own words, "> Bima: How it begins", and a message from
//! a phone has what was forwarded or answered there. The app and the host write and read them here,
//! so there is one judge of what the person said themselves.

/// The most letters of a message that a reply quotes, with the "…" of what was cut.
pub const MOST: usize = 300;
/// How a command of a teammate's AI begins in the text that an app keeps of a message.
const COMMAND: char = '\u{e004}';

/// What a message answers: whose words, and how they begin.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reply {
    pub name: String,
    /// On one line, at most [`MOST`] letters.
    pub words: String,
}

impl Reply {
    /// The reply to `words` of `name`, as they are read on a screen. None when there is nothing in
    /// them to quote.
    #[must_use]
    pub fn to(name: &str, words: &str) -> Option<Self> {
        let words = cut(&one_line(words));
        // The first ": " of the line ends the name.
        (!words.is_empty()).then(|| Self { name: one_line(name).replace(": ", " "), words })
    }

    /// What goes before what the person `typed` and what goes after it, to make the message that goes
    /// out: the quote stands over their words, and under a command, which an AI takes only as the first
    /// word there is.
    #[must_use]
    pub fn around(&self, typed: &str) -> (String, String) {
        let quote = lines(&format!("{}: {}", self.name, self.words)).unwrap_or_default();
        match typed.trim().is_empty() {
            true => (quote, String::new()),
            false if is_command(typed) => (String::new(), format!("\n\n{quote}")),
            false => (format!("{quote}\n\n"), String::new()),
        }
    }

    /// The message that goes out.
    #[must_use]
    pub fn over(&self, typed: &str) -> String {
        let (before, after) = self.around(typed);
        format!("{before}{typed}{after}")
    }

    /// Reads "Name: words", the line of a quote without its sign.
    fn read(line: &str) -> Option<Self> {
        let (name, words) = line.split_once(": ").filter(|(name, words)| !name.is_empty() && !words.is_empty())?;
        Some(Self { name: name.to_owned(), words: words.to_owned() })
    }
}

fn is_command(typed: &str) -> bool {
    typed.trim_start().starts_with(['/', COMMAND])
}

/// What `message` answers, and the rest of it. A quote of another form, such as a forwarded message,
/// stays in the rest.
#[must_use]
pub fn split(message: &str) -> (Option<Reply>, &str) {
    let read = || {
        let quote = message.strip_prefix("> ")?;
        let (quote, typed) = match quote.split_once('\n') {
            Some((quote, typed)) => (quote, typed.strip_prefix('\n')?),
            None => (quote, ""),
        };
        Some((Reply::read(quote)?, typed))
    };
    let under_command = || {
        let (typed, quote) = message.rsplit_once("\n\n> ").filter(|(typed, quote)| is_command(typed) && !quote.contains('\n'))?;
        Some((Reply::read(quote)?, typed))
    };
    read().or_else(under_command).map_or((None, message), |(reply, typed)| (Some(reply), typed))
}

/// `text` of somebody else with `> ` before each line. Whatever a teammate or a screen may take for
/// the end of a line is one, so nothing gets out of the quote. None for no words.
#[must_use]
pub fn lines(text: &str) -> Option<String> {
    let text = text.trim().replace("\r\n", "\n");
    if text.is_empty() {
        return None;
    }
    let lines = text.split(is_line_end).map(|line| format!("> {line}"));
    Some(escape_troupe_tags(&lines.collect::<Vec<_>>().join("\n")))
}

/// A run of lines of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Typed(String),
    /// Somebody else's words. Without the sign that begins each line of a quote.
    Quoted(String),
}

/// All the words of `text`, with each quote by itself. What stands between two parts keeps its
/// distance, so blank lines around one are not in it.
#[must_use]
pub fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<(bool, Vec<&str>)> = Vec::new();
    for line in text.split('\n') {
        let quoted = line.strip_prefix('>');
        let line = quoted.map_or(line, |line| line.strip_prefix(' ').unwrap_or(line));
        match parts.last_mut() {
            Some((is_quote, lines)) if *is_quote == quoted.is_some() => lines.push(line),
            _ => parts.push((quoted.is_some(), vec![line])),
        }
    }
    let parts = parts.into_iter().map(|(is_quote, lines)| (is_quote, lines.join("\n").trim_matches('\n').to_owned()));
    let parts = parts.filter(|(_, words)| !words.is_empty());
    parts.map(|(is_quote, words)| if is_quote { Part::Quoted(words) } else { Part::Typed(words) }).collect()
}

/// Escape every Troupe tag opener in text that somebody else controls, whatever its case, so it
/// cannot close or imitate the blocks that the host puts around a message.
#[must_use]
pub fn escape_troupe_tags(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut escaped = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &lower[at..];
        let next = match (rest.find("<troupe-"), rest.find("</troupe-")) {
            (Some(open), Some(close)) => open.min(close),
            (Some(open), None) => open,
            (None, Some(close)) => close,
            (None, None) => break,
        };
        escaped.push_str(&text[at..at + next]);
        escaped.push_str("&lt;");
        at += next + 1;
    }
    escaped.push_str(&text[at..]);
    escaped
}

/// Whatever a teammate or a screen may take for the end of a line.
#[must_use]
pub const fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `text` with one space between its words, as it goes out. The signs of the private range go too: an
/// app keeps a picked file or a command between two of them.
fn one_line(text: &str) -> String {
    let is_between = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{e000}'..='\u{f8ff}');
    let words = text.split(is_between);
    escape_troupe_tags(&words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "))
}

/// `text` in at most [`MOST`] letters, cut between two words. One long word, such as a link, is cut
/// where the room ends.
fn cut(text: &str) -> String {
    let Some((room, _)) = text.char_indices().nth(MOST - 1).filter(|_| text.chars().count() > MOST) else {
        return text.to_owned();
    };
    let ends = if text[room..].starts_with(' ') { Some(room) } else { text[..room].rfind(' ') };
    format!("{}…", text[..ends.filter(|end| *end > room / 2).unwrap_or(room)].trim_end())
}

#[cfg(test)]
#[path = "quote_tests.rs"]
mod tests;
