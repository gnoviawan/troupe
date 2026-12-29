use super::*;

/// How `answer` begins, or nothing.
fn first(answer: &str) -> String {
    first_words(answer).unwrap_or_default()
}

#[test]
fn a_plain_answer_stays_as_it_is() {
    assert_eq!(first("The order is on its way."), "The order is on its way.");
    assert_eq!(first("Pesanan sudah dikirim ke Bu Sari, besok pagi sampai."), "Pesanan sudah dikirim ke Bu Sari, besok pagi sampai.");
    assert_eq!(first("One line\nand the next."), "One line and the next.");
    assert_eq!(first("  \n\n"), "");
}

#[test]
fn a_heading_leads_to_the_text_under_it() {
    assert_eq!(first("# Weekly report\n\nSales went up."), "Weekly report: Sales went up.");
    assert_eq!(first("Weekly report\n======\nSales went up."), "Weekly report: Sales went up.");
    assert_eq!(first("**Weekly report**\nSales went up."), "Weekly report: Sales went up.");
    assert_eq!(first("## All done! ##\nSales went up."), "All done! Sales went up.");
    assert_eq!(first("**Prices:**\nThey went up."), "Prices: They went up.");
    assert_eq!(first("# C#\nA language."), "C#: A language.");
    assert_eq!(first("#1 in the shop"), "#1 in the shop");
}

#[test]
fn a_list_reads_as_a_sentence() {
    assert_eq!(first("I found three\n\n- Gayo\n- Toraja\n* Kintamani\n\nGayo is cheapest"), "I found three: Gayo; Toraja; Kintamani. Gayo is cheapest");
    assert_eq!(first("1. Call Bima.\n2. Send the offer."), "Call Bima. Send the offer.");
    assert_eq!(first("The plan:\n- [ ] Invoice sent\n- [x] Rice ordered"), "The plan: ☐ Invoice sent; Rice ordered");
    assert_eq!(first("- [ ] Invoice sent"), "☐ Invoice sent", "nobody has done it");
    assert_eq!(first("- [ ] ![A picture](a.png)"), "");
    assert_eq!(first("- **Rice**\n  The good one\n- **Sugar**"), "Rice: The good one; Sugar");
    assert_eq!(first("It cost\n12. That is much."), "It cost 12. That is much.");
    assert_eq!(first("Prices rose 1.5 percent - a lot."), "Prices rose 1.5 percent - a lot.");
}

#[test]
fn quotes_and_short_lines_keep_their_words() {
    assert_eq!(first("> We open at nine\n\nThat is what they wrote."), "We open at nine. That is what they wrote.");
    assert_eq!(first("Price: 5  \nName: Ana\\\nCity: Solo"), "Price: 5. Name: Ana. City: Solo");
}

#[test]
fn marks_go_and_what_only_looks_like_one_stays() {
    assert_eq!(first("**Bold**, *slanted*, ***both*** and __bold__."), "Bold, slanted, both and bold.");
    assert_eq!(first("**_Both_** and `a_name` in `` a `b` ``"), "Both and a_name in a `b`");
    assert_eq!(first("5 * 3 is 15, my_file_name, ~5 to ~6, 2 ** x"), "5 * 3 is 15, my_file_name, ~5 to ~6, 2 ** x");
    assert_eq!(first(r"Not \*bold\* and \# no heading"), "Not *bold* and # no heading");
    assert_eq!(first("Salt &amp; pepper<br>and <b>more</b> for a < b"), "Salt & pepper and more for a < b");
    assert_eq!(first("Write <your name> here <a long one>"), "Write <your name> here <a long one>");
}

#[test]
fn a_link_keeps_its_words_and_an_address_goes() {
    assert_eq!(first("See [the offer](https://shop.example.com/a_(b)) today."), "See the offer today.");
    assert_eq!(first("See [**the offer**][1] today.\n\n[1]: https://shop.example.com \"Shop\""), "See the offer today.");
    assert_eq!(first("It is at https://shop.example.com/a?b=c. Have a look."), "It is at shop.example.com. Have a look.");
    assert_eq!(first("Look (https://shop.example.com/a) or **www.example.com** first"), "Look (shop.example.com) or example.com first");
    assert_eq!(first("See [https://example.com](https://example.com), it is good"), "See example.com, it is good");
    assert_eq!(first("Mail <https://www.example.com/a/> to anna@example.com"), "Mail example.com to anna@example.com");
    assert_eq!(first("It runs at http://ana@localhost:3000/a#b!"), "It runs at localhost:3000!");
    assert_eq!(first("It is so[^1] and [so](what they said).\n\n[^1]: A note"), "It is so and [so](what they said).");
    assert_eq!(first("https://example.com"), "");
    assert_eq!(first("Here it is:\n\n<https://example.com/a>\n\nHave a look."), "Here it is: … Have a look.");
}

#[test]
fn struck_words_go() {
    assert_eq!(first("~~The order is confirmed.~~ The order was cancelled."), "The order was cancelled.");
    assert_eq!(first("It costs ~~**90**~~ 80, not ~~100~~."), "It costs 80, not.");
    assert_eq!(first("<del>Paid.</del> Not paid, <s>today</s> tomorrow."), "Not paid, tomorrow.");
    assert_eq!(first("From ~5 to ~~6 kilos"), "From ~5 to ~~6 kilos", "nothing ends it");
    assert_eq!(first("~~All of it~~"), "");
}

#[test]
fn what_a_table_or_code_stood_for_is_not_the_next_sentence() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |";
    let paid = "All the others are paid.";
    assert_eq!(first(&format!("These invoices are **unpaid**:\n\n{table}\n\n{paid}")), format!("These invoices are unpaid: … {paid}"));
    assert_eq!(first(&format!("**Unpaid:**\n{table}\n\n{paid}")), format!("Unpaid: … {paid}"));
    assert_eq!(first(&format!("## Unpaid\n\n{table}\n\n{paid}")), format!("Unpaid: … {paid}"));
    assert_eq!(first(&format!("It looks so:\n\n![The chart](a.png)\n\n{paid}")), format!("It looks so: … {paid}"));
    assert_eq!(first(&format!("These are unpaid:\n{table}")), "These are unpaid: …");
    assert_eq!(first(&format!("Sales went up.\n\n{table}\n\n{paid}")), format!("Sales went up. {paid}"));
}

#[test]
fn code_tables_pictures_and_lines_are_left_out() {
    assert_eq!(first("| Shop | Price |\n|---|---:|\n| Gayo | 5 |\n\nGayo is cheapest."), "Gayo is cheapest.");
    assert_eq!(first("Shop | Price\n--- | ---\nGayo | 5\n\nGayo is cheapest."), "Gayo is cheapest.");
    assert_eq!(first("```sh\nls -la\n```\nThat lists them."), "That lists them.");
    assert_eq!(first("Do this:\n\n    ls -la\n\nThat lists them."), "Do this: … That lists them.");
    assert_eq!(first("![The chart](chart.png)\n\n---\n\nSales went up."), "Sales went up.");
    assert_eq!(first("[![Chart](a.png)](https://example.com) Sales<!-- not this --> went up."), "Sales went up.");
}

#[test]
fn an_answer_without_words_for_a_notification_has_none() {
    for answer in ["```\nrm -r build\n```", "~~~\nnever closed", "|a|b|\n|-|-|\n|1|2|", "![A picture](a.png)", "---", "...", "\u{200b}\u{200d}"] {
        assert_eq!(first_words(answer), None);
    }
}

#[test]
fn a_long_answer_ends_between_two_words() {
    let said = first(&"seven letters ".repeat(30));
    assert!(said.ends_with("letters…") || said.ends_with("seven…"), "{said}");
    assert!((130..=MOST).contains(&said.chars().count()), "{said}");
    let whole = format!("{}.", "a".repeat(MOST - 1));
    assert_eq!(first(&whole), whole);
}

#[test]
fn a_very_long_word_is_cut_where_the_room_ends() {
    let long = "a".repeat(400);
    assert_eq!(first(&long), format!("{}…", "a".repeat(MOST - 1)));
    assert_eq!(first(&format!("Here: {long}")), format!("Here: {}…", "a".repeat(MOST - 7)));
}

#[test]
fn a_letter_is_what_a_person_sees_as_one() {
    let family = "👨\u{200d}👩\u{200d}👧";
    for letter in [family, "🇮🇩", "👍🏽", "e\u{301}", "❤\u{fe0f}", "1\u{fe0f}\u{20e3}", "नि"] {
        let whole = letter.repeat(MOST);
        assert_eq!(first(&whole), whole);
        assert_eq!(first(&letter.repeat(MOST + 1)), format!("{}…", letter.repeat(MOST - 1)));
    }
    assert_eq!(first("Done 🎉"), "Done 🎉");
    assert_eq!(first("👍"), "👍");
}

#[test]
fn nothing_turns_or_hides_the_words() {
    assert_eq!(first("Pay \u{202e}drawkcab\u{202c} to\u{200b} An\u{ad}na\u{7} now\u{2028}please"), "Pay drawkcab to Anna now please");
    assert_eq!(first("\u{2067}مرحبا\u{2069} يا سارة"), "مرحبا يا سارة");
}

#[test]
fn only_the_opening_is_looked_at() {
    let answer = format!("{}\n\nThe end.", "code ".repeat(3000));
    assert!(opening(&answer).len() <= 4096);
    assert_eq!(opening(opening(&answer)), opening(&answer));
    assert_eq!(first(&answer), first(opening(&answer)));
    assert_eq!(opening("short"), "short");
    // A letter of several bytes on the edge does no harm.
    assert!(opening(&"é".repeat(5000)).len() <= 4096);
}

#[test]
fn one_line_leaves_marks_alone() {
    assert_eq!(one_line("ls  *.txt\n\u{202e}| wc", 60), "ls *.txt | wc");
    assert_eq!(one_line("Five suppliers for beans", 14), "Five supplier…");
    assert_eq!(one_line("Five suppliers for beans", 17), "Five suppliers…");
}
