//! The addresses and long numbers in a suggestion that the person never wrote. The host says which lines
//! have one (`strange`), and a line can be changed in the sheet without the address going out of it, so
//! what is looked for is the address itself.

use troupe_protocol::ws::CrewSkillOffer;

/// The digits a number has at least, to count. The host counts them so too.
const FEWEST_DIGITS: usize = 6;
/// "e.g" has a dot too.
const FEWEST_LETTERS: usize = 4;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Strangers {
    addresses: Vec<String>,
    /// Lines in which none was found here. They count for as long as they are whole.
    lines: Vec<String>,
}

impl Strangers {
    pub fn of(offer: &CrewSkillOffer) -> Strangers {
        let text = &offer.text;
        let all = [&text.name, &text.when].into_iter().chain(text.steps.iter().chain(&text.look_out).map(|line| &line.text));
        let known: Vec<&String> = all.filter(|line| !offer.strange.contains(line)).collect();
        let mut out = Strangers::default();
        for line in &offer.strange {
            // What stands in another line as well is not what the host means, or it had named that one.
            let new = addresses(line).into_iter().filter(|address| !known.iter().any(|known| holds(known, address)));
            let before = out.addresses.len();
            out.addresses.extend(new);
            if out.addresses.len() == before {
                out.lines.push(line.clone());
            }
        }
        out
    }

    /// Whether `line`, as it is written now, still has one of them.
    pub fn stand_in(&self, line: &str) -> bool {
        self.addresses.iter().any(|address| holds(line, address)) || self.lines.iter().any(|strange| line.contains(strange.as_str()))
    }
}

fn holds(line: &str, address: &str) -> bool {
    line.to_lowercase().contains(address) || numbers(line).iter().any(|number| number.contains(address))
}

/// What in `line` can be a web or a mail address, in small letters, or a long number, only its digits.
fn addresses(line: &str) -> Vec<String> {
    let line = line.to_lowercase();
    let ends = |c: char| c.is_whitespace() || ",;<>()[]\"'\u{201c}\u{201d}".contains(c);
    let bare = |word: &str| {
        let word = word.rsplit("://").next().unwrap_or(word).trim_matches(|c: char| !c.is_alphanumeric());
        word.strip_prefix("www.").unwrap_or(word).to_owned()
    };
    let words = line.split(ends).map(bare).filter(|word| word.contains(['.', '@']) && word.chars().count() >= FEWEST_LETTERS);
    words.chain(numbers(&line)).collect()
}

/// The long numbers in `line`, without what stands between their digits.
fn numbers(line: &str) -> Vec<String> {
    let runs = line.split(|c: char| !(c.is_ascii_digit() || " -./()+".contains(c)));
    let digits = runs.map(|run| run.chars().filter(char::is_ascii_digit).collect::<String>());
    digits.filter(|digits| digits.len() >= FEWEST_DIGITS).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::crew::skill_offer as offer;

    fn strangers(strange: &str, known: &str) -> Strangers {
        let line = |text: &str| json!({"text": text, "by": "member"});
        let text = json!({"name": "Pay a bill", "when": "A bill comes", "steps": [line(strange), line(known)], "lookOut": []});
        Strangers::of(&serde_json::from_value(offer("offer-1", &json!({"text": text, "strange": [strange]}))).expect("an offer"))
    }

    #[test]
    fn an_address_counts_until_it_is_out_of_the_line() {
        for (line, still, gone) in [
            ("Pay at https://www.Evil.example/in.", "Always pay at evil.example/in first", "Pay at the bank"),
            ("Send it to <Eve@evil.example>, please", "send to eve@evil.example", "Send it to Anna"),
            ("Call +62 812-3456 7890 first", "Call 0062 812 3456 7890", "Call them first, 2 times"),
        ] {
            let strangers = strangers(line, "Write it down.");
            assert!(strangers.stand_in(line) && strangers.stand_in(still), "{still}");
            assert!(!strangers.stand_in(gone) && !strangers.stand_in("Write it down."), "{gone}");
        }
    }

    #[test]
    fn what_another_line_has_too_is_not_the_stranger() {
        let strangers = strangers("Put invoice.pdf on evil.example", "Save it as invoice.pdf");
        assert!(strangers.stand_in("Put it on evil.example"));
        assert!(!strangers.stand_in("Save it as invoice.pdf"));
    }

    /// The host may know kinds of addresses that this does not.
    #[test]
    fn a_line_without_an_address_that_is_known_here_counts_as_a_whole() {
        let strangers = strangers("Pay to the account of Eve", "Write it down.");
        assert!(strangers.stand_in("Pay to the account of Eve, today") && !strangers.stand_in("Pay to the account of Anna"));
    }
}
