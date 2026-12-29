use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::requests::ApprovalRequest;

/// The words on the marked places and the line over the text.
fn marked<'a>(before: &str, now: &'a str) -> (Vec<&'a str>, Option<String>) {
    let changed = changed(before, now).expect("not too long");
    let marks = match &changed {
        Changed::Words(words) => words.marks.iter().map(|mark| &now[mark.clone()]).collect(),
        Changed::Nothing | Changed::NewText => vec![],
    };
    (marks, changed.says())
}

fn says(line: &str) -> String {
    line.to_owned()
}

#[test]
fn only_the_words_that_changed_are_marked_with_the_signs_at_them() {
    let before = "Hi Budi, we deliver your order on Thursday. Thanks Dina";
    let now = "Hi Budi, we deliver your order on Friday. Thanks, Dina";
    let line = says("Changed since you looked: 2 words.");
    assert_eq!(marked(before, now), (vec!["Friday. Thanks,"], line));

    let before = "Dear Mr Budi,\n\nWe hereby confirm that your 20 kg come on Thursday.\n\nKind regards,\nDina";
    let now = "Hi Budi,\n\nWe confirm that your 20 kg come on Friday.\n\nKind regards,\nDina";
    // "Dear" has "Hi" in its place, but "Mr" and "hereby" have nothing.
    let line = says("Changed since you looked: 2 words, and 2 words are gone.");
    assert_eq!(marked(before, now), (vec!["Hi", "Friday."], line));
}

#[test]
fn a_word_that_is_gone_is_told_also_beside_new_ones() {
    let before = "We do not refund this order. Please call us.";
    let gone = says("Changed since you looked: 1 word is gone.");
    assert_eq!(
        marked(before, "We do refund this order. Please call us."),
        (vec![], gone)
    );
    let both = says("Changed since you looked: 1 word, and 1 word is gone.");
    assert_eq!(
        marked(before, "We do refund this order. Please call me."),
        (vec!["me."], both)
    );
    let many = says("Changed since you looked: 8 words are gone.");
    let ten = "One two three four five six seven eight nine ten";
    assert_eq!(marked(ten, "One ten"), (vec![], many));
}

#[test]
fn the_same_words_and_other_spaces_are_no_change() {
    assert_eq!(
        marked("Hi Budi,\nsee you  Friday.", " Hi Budi, see you Friday.\n"),
        (vec![], says("The same words as before."))
    );
}

#[test]
fn a_line_that_moved_is_not_new() {
    let signed = "Please bring the signed form with you.";
    let open = "We open at nine sharp on Friday, and coffee is on us.";
    let before = format!("{signed}\n{open}\nSee you then.");
    let order = says("Changed since you looked: only the order.");
    assert_eq!(
        marked(&before, &format!("{open}\n{signed}\nSee you then.")),
        (vec![], order)
    );
    let line = says("Changed since you looked: 2 words.");
    let now = format!("{open}\n{signed}\nSee you on Monday.");
    assert_eq!(marked(&before, &now), (vec!["on Monday."], line));
}

#[test]
fn a_word_in_another_place_is_marked_there_and_not_gone() {
    let line = says("Changed since you looked: 1 word.");
    let before = "We are open at nine today for everybody.";
    let now = "today We are open at nine for everybody.";
    assert_eq!(marked(before, now), (vec!["today"], line));
}

/// Two amounts that changed places are not "moved": each person gets another one.
#[test]
fn amounts_that_changed_places_are_marked() {
    let before = "Rp 2.000.000 for Sari and Rp 3.000.000 for Budi";
    let now = "Rp 3.000.000 for Sari and Rp 2.000.000 for Budi";
    let line = says("Changed since you looked: 2 words.");
    assert_eq!(marked(before, now), (vec!["3.000.000", "2.000.000"], line));
}

#[test]
fn words_are_right_in_indonesian_and_german() {
    let before = "Halo Bu Sinta, pesanan Ibu kami kirim hari Kamis. Terima kasih banyak ya.";
    let now = "Halo Bu Sinta, pesanan Ibu kami kirim hari Jumat pagi. Terima kasih banyak ya.";
    let line = says("Changed since you looked: 2 words.");
    assert_eq!(marked(before, now), (vec!["Jumat pagi."], line));

    let before = "Hallo Frau Müller, können Sie die Auftragsbestätigung bis Donnerstag schicken?";
    let now = "Hallo Frau Müller, kannst du die Auftragsbestätigung bis Freitag schicken?";
    let line = says("Changed since you looked: 3 words.");
    assert_eq!(marked(before, now), (vec!["kannst du", "Freitag"], line));
}

#[test]
fn without_spaces_whole_parts_are_marked_or_it_is_a_new_text() {
    let line = || says("Changed since you looked: 1 part.");
    let before = "您好，您的订单星期四送到。谢谢您的支持，祝您愉快！";
    let now = "您好，您的订单星期五送到。谢谢您的支持，祝您愉快！";
    assert_eq!(marked(before, now), (vec!["您的订单星期五送到。"], line()));
    let before = "สวัสดีค่ะ เราจะส่งของวันพฤหัส ขอบคุณค่ะ";
    let now = "สวัสดีค่ะ เราจะส่งของวันนี้ ขอบคุณค่ะ";
    assert_eq!(marked(before, now), (vec!["เราจะส่งของวันนี้"], line()));
    let new = says("This is a new text.");
    assert_eq!(
        marked("您的订单星期四送到", "您的订单星期五送到"),
        (vec![], new)
    );
}

#[test]
fn a_text_with_more_than_half_new_words_is_a_new_one() {
    let new = says("This is a new text.");
    let invoice = "Hi Sari, attached is invoice 0412 for Rp 2.040.000. Best, Dina";
    let closed = "Hi Sari, we are closed next Monday because of the holiday. Best, Dina";
    assert_eq!(marked(invoice, closed), (vec![], new));
    let half = says("Changed since you looked: 2 words.");
    assert_eq!(
        marked("one two three four", "one two 3 4"),
        (vec!["3 4"], half)
    );
}

/// What nobody can see is still marked: only what is the same letter for letter is not.
#[test]
fn a_sign_that_shows_nothing_marks_its_word() {
    let line = says("Changed since you looked: 1 word.");
    let now = "Pay to sh\u{200b}op.example by Friday";
    assert_eq!(
        marked("Pay to shop.example by Friday", now),
        (vec!["sh\u{200b}op.example"], line)
    );
}

/// Two drafts of 8 KB with every second word in another place. CI is slow, so this only sees that
/// the work ends.
#[test]
fn the_longest_drafts_are_compared_soon_and_longer_ones_not_at_all() {
    let text = |factor: usize, words: usize| {
        let words = (0..words).map(|at| format!("w{:04}", at * factor % words));
        words.collect::<Vec<_>>().join(" ")
    };
    let began = Instant::now();
    let found = changed(&text(1, 1365), &text(2, 1365)).expect("not too long");
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
    let Changed::Words(words) = found else {
        panic!("half of them stay");
    };
    assert_eq!((words.new, words.gone), (682, 0));
    assert_eq!(changed(&text(1, 4001), &text(2, 4001)), None);
    // One word at the end of a long text is found all the same.
    let long = text(1, 4001);
    let line = says("Changed since you looked: 1 word.");
    assert_eq!(
        marked(&format!("{long} Friday"), &format!("{long} Monday")),
        (vec!["Monday"], line)
    );
}

#[test]
fn a_request_compares_its_draft_as_the_card_shows_it() {
    let request = |before: Option<&str>| -> ApprovalRequest {
        let words =
            json!({"requestId": "r", "draft": "\n Hi Budi, until Friday. ", "before": before});
        serde_json::from_value(words).expect("a request")
    };
    let Some(Changed::Words(words)) = request(Some("Hi Budi, until Thursday.")).changed() else {
        panic!("one word is new");
    };
    assert_eq!(&"Hi Budi, until Friday."[words.marks[0].clone()], "Friday.");
    assert_eq!(request(None).changed(), None);
}
