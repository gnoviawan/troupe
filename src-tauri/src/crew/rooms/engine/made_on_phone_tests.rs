//! The files that the crew makes, as they come to Dina's phone: which ones, in
//! which order, and what is said of those that stay on the computer.
//!
//! The host's look at the files works on the installed crew. So these tests put
//! the rows of a turn into that of the shop while the turn runs.

use super::*;
use crate::acp::host_mcp::chat_reader::talks;
use crate::crew::made::{answers_for_test, looks_for_test, Looking};

impl Shop {
    /// Mia's home has a file `name`, which says `words`.
    fn has(&self, name: &str, words: &str) {
        std::fs::write(self.home().join(name), words).unwrap();
    }

    /// The turn `turn` of `chat` made the files that `named` names.
    fn keeps_rows(&self, chat: &str, turn: &str, named: &str) {
        let rows = answers_for_test(&self.host.crew, "mia", chat, turn, named);
        assert!(!rows.is_empty());
    }

    /// Mia's next turn makes the files that `named` names, and says `text`.
    async fn makes(&self, chat: &str, held: &mut VecDeque<Held>, named: &str, text: &str) {
        let (release, runs) = held.pop_front().unwrap();
        runs.await.unwrap();
        let turn = self.host.engine.sink.running_turn(chat).unwrap();
        self.keeps_rows(chat, &turn, named);
        if !text.is_empty() {
            self.host.say_in(chat, "mia", text);
        }
        release.send(()).unwrap();
    }

    /// The same for one whose files the host still looks for afterwards.
    async fn makes_slowly(&self, held: &mut VecDeque<Held>, named: &str, text: &str) -> Looking {
        let (release, runs) = held.pop_front().unwrap();
        runs.await.unwrap();
        let chat = chat_of("mia");
        let turn = self.host.engine.sink.running_turn(&chat).unwrap();
        let looking = looks_for_test(&self.host.crew, "mia", &chat, &turn, text);
        self.keeps_rows(&chat, &turn, named);
        self.host.say_in(&chat, "mia", text);
        release.send(()).unwrap();
        looking
    }
}

/// The name of each file and what is in it.
fn files(shown: &[Shown]) -> Vec<(&str, &str)> {
    let files = shown.iter().filter_map(|one| {
        let file = one.file.as_deref()?;
        Some((one.text.as_str(), file))
    });
    files.collect()
}

#[tokio::test]
async fn what_she_made_comes_in_the_order_of_the_rows_and_then_what_she_only_links() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("invoice.txt", "Rp 90");
    shop.has("list.txt", "Gayo");
    shop.has("old.csv", "Rp 80");
    let asked = shop.asks("Mia, the invoice");
    let text = "It is ready. See [the old one](old.csv) and [the list](list.txt).";
    let named = "invoice.txt and list.txt";
    shop.makes(&chat_of("mia"), &mut held, named, text).await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "It is ready. See the old one and the list.");
    assert_eq!(shown[0].answers, Some(asked));
    let expected = [
        ("invoice.txt", "Rp 90"),
        ("list.txt", "Gayo"),
        ("old.csv", "Rp 80"),
    ];
    assert_eq!(files(&shown), expected);
    assert!(shown[1..].iter().all(|file| file.silent));
}

#[tokio::test]
async fn five_files_go_and_the_rest_is_counted() {
    let (shop, mut held) = Shop::talks(1).await;
    let names: Vec<String> = (1..=7).map(|n| format!("bean{n}.txt")).collect();
    names.iter().for_each(|name| shop.has(name, "Gayo"));
    shop.asks("Mia, a list of each bean");
    let named = names.join(", ");
    shop.makes(&chat_of("mia"), &mut held, &named, "Here they are.")
        .await;
    let shown = shop.dina.sees().await;
    let words = "Here they are.\n\n2 files of this are only on your computer.";
    assert_eq!(shown[0].text, words);
    let files = files(&shown);
    assert_eq!(files.len(), 5);
    let first: Vec<&str> = files.iter().take(3).map(|(name, _)| *name).collect();
    assert_eq!(first, ["bean1.txt", "bean2.txt", "bean3.txt"]);
}

/// One press on the phone would open it.
#[tokio::test]
async fn a_program_and_a_file_with_a_false_name_stay_on_the_computer() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("menu.txt", "Gayo 90");
    shop.has("setup.sh", "#!/bin/sh");
    shop.has("invoice.pdf", "Rp 90");
    shop.has("old.pdf", "Rp 80");
    shop.asks("Mia, the menu");
    let named = "menu.txt, setup.sh and invoice.pdf";
    let text = "Here it is, and [the old one](old.pdf).";
    shop.makes(&chat_of("mia"), &mut held, named, text).await;
    let shown = shop.dina.sees().await;
    let stay = "3 files of this are only on your computer.";
    assert!(shown[0].text.ends_with(stay), "{}", shown[0].text);
    assert_eq!(files(&shown), [("menu.txt", "Gayo 90")]);
}

#[tokio::test]
async fn a_file_that_changed_since_is_not_sent_and_dina_is_told_where_it_is() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("menu.txt", "Gayo 90");
    shop.asks("Mia, the menu");
    let (release, runs) = held.pop_front().unwrap();
    runs.await.unwrap();
    let chat = chat_of("mia");
    let turn = shop.host.engine.sink.running_turn(&chat).unwrap();
    shop.keeps_rows(&chat, &turn, "menu.txt");
    shop.has("menu.txt", "Gayo 90, and what nobody asked for");
    shop.host.say_in(&chat, "mia", "Here it is.");
    release.send(()).unwrap();
    let shown = shop.dina.sees().await;
    let words: Vec<&str> = shown.iter().map(|one| one.text.as_str()).collect();
    let changed = "menu.txt has changed since then. It is on your computer.";
    assert_eq!(words, ["Here it is.", changed]);
    assert!(files(&shown).is_empty());
}

#[tokio::test]
async fn an_answer_without_words_says_what_was_made() {
    let (shop, mut held) = Shop::talks(2).await;
    let chat = chat_of("mia");
    shop.has("invoice.txt", "Rp 90");
    let asked = shop.asks("Mia, the invoice");
    shop.makes(&chat, &mut held, "invoice.txt", "").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "Mia made invoice.txt");
    assert_eq!(shown[0].answers, Some(asked));
    assert_eq!(files(&shown), [("invoice.txt", "Rp 90")]);

    // So does one that comes later, when a helper reported.
    shop.has("list.csv", "Gayo");
    shop.host.goes_on_in(&chat, "mia", "subagent-wake-1").await;
    shop.makes(&chat, &mut held, "list.csv", "").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "Mia made list.csv");
    assert_eq!(files(&shown), [("list.csv", "Gayo")]);
}

#[tokio::test]
async fn an_answer_waits_for_a_slow_look_only_so_long_and_its_files_come_after_it() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("menu.txt", "Gayo 90");
    let asked = shop.asks("Mia, the menu");
    let looking = shop
        .makes_slowly(&mut held, "menu.txt", "Here it is.")
        .await;
    let ended = std::time::Instant::now();
    let shown = shop.dina.sees().await;
    assert!(ended.elapsed() >= Duration::from_millis(250), "it waited");
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].text, "Here it is.");

    drop(looking);
    let shown = shop.dina.sees().await;
    assert_eq!(files(&shown), [("menu.txt", "Gayo 90")]);
    assert_eq!((shown[0].answers, shown[0].silent), (Some(asked), true));
    a_moment().await;
    assert!(shop.dina.says().is_empty(), "it comes once");
}

#[tokio::test]
async fn what_was_made_before_a_limit_comes_with_the_answer_after_it() {
    let (mut turns, mut held) = held(1);
    turns.insert(0, FakeTurn::AtLimit);
    let shop = Shop::made(turns, true).await;
    shop.opens();
    shop.asks("Mia, the menu");
    gets(&shop.mia, 1).await;
    shop.is_at_limit(now() + HOUR_MS);
    shop.dina.hears().await;
    let chat = chat_of("mia");
    let history = shop.host.acp.persistence().unwrap();
    let cut_off = talks(&history, &chat).await.unwrap().pop().unwrap();
    shop.has("menu.txt", "Gayo 90");
    shop.keeps_rows(&chat, &cut_off.turn.unwrap(), "menu.txt");

    shop.host.goes_on_in(&chat, "mia", "claude-limit-1").await;
    shop.answers(&mut held, "Here it is.").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "Here it is.");
    assert_eq!(files(&shown), [("menu.txt", "Gayo 90")]);
}

#[tokio::test]
async fn a_member_of_a_group_brings_what_it_made_there() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("plan.txt", "Friday");
    let asked = shop.asks("Launch, are we ready?");
    let chat = group_chat_of("mia");
    shop.makes(&chat, &mut held, "plan.txt", "").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "Mia in Launch made plan.txt");
    assert_eq!(shown[0].answers, Some(asked));
    assert_eq!(files(&shown), [("plan.txt", "Friday")]);
}

/// The file lies in her home like any other, and only its row says for whom it
/// is.
#[tokio::test]
async fn what_was_made_for_a_group_that_keeps_to_itself_goes_nowhere() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.has("year.txt", "Rp 1");
    shop.keeps_rows(&group_chat_of("mia"), "earlier", "year.txt");
    shop.change_group(|group| group.keeps_to_itself = true);
    shop.asks("Mia, how was the year?");
    shop.answers(&mut held, "Good, see [the year](year.txt).")
        .await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown.len(), 1);
    let words = "Good, see the year.\n\nOne file of this is only on your computer.";
    assert_eq!(shown[0].text, words);
}
