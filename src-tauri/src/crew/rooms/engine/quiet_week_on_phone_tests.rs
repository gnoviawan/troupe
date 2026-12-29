//! Nothing came in from the phone for a week. After that the messenger may give
//! the next message any number, and the crew has to get it all the same. It has
//! nothing twice, also when all of it comes again.

use super::*;

impl Shop {
    /// Mia had `text`, and nothing else came in.
    async fn where_mia_read(text: &str) -> Self {
        let shop = Self::open(vec![]).await;
        shop.hears(text).await;
        gets(&shop.mia, 1).await;
        until(|| shop.dina.store().begun().unwrap().is_empty()).await;
        shop.telegram.goes_by_the_numbers();
        shop
    }

    /// It was quiet for more than six days, and now the host looks again.
    async fn after_a_quiet_week(self) -> Self {
        let looks = self.telegram.calls_of("getUpdates").len();
        self.dina.was_quiet_for(6 * DAY_MS + 1000);
        let shop = self.starts_again(RemotePolicy::Unrestricted).await;
        until(|| shop.telegram.calls_of("getUpdates").len() > looks).await;
        shop
    }
}

#[tokio::test]
async fn a_message_with_a_lower_number_is_one_turn() {
    let shop = Shop::where_mia_read("Mia, did the roaster answer?").await;
    let shop = shop.after_a_quiet_week().await;
    shop.telegram.numbers_from(7);
    shop.hears("Mia, and the price?").await;
    gets(&shop.mia, 2).await;
    // From here on it asks for what comes after that again.
    shop.hears("Mia, thank you").await;
    gets(&shop.mia, 3).await;
    until(|| shop.telegram.calls_of("getUpdates").last().unwrap()["offset"] == 9).await;
    a_moment().await;
    let all = [
        "Mia, did the roaster answer?",
        "Mia, and the price?",
        "Mia, thank you",
    ];
    assert_eq!(texts(&shop.mia), all);
    assert!(shop.dina.says().is_empty());
}

/// Asked without a number the messenger gives all that it still has.
#[tokio::test]
async fn what_comes_again_after_a_restart_is_no_second_turn() {
    let shop = Shop::where_mia_read("Mia, did the roaster answer?").await;
    shop.telegram.fail_next("getUpdates", Fault::Twice);
    let shop = shop.after_a_quiet_week().await;
    shop.hears("Mia, and the price?").await;
    gets(&shop.mia, 2).await;
    a_moment().await;
    let all = ["Mia, did the roaster answer?", "Mia, and the price?"];
    assert_eq!(texts(&shop.mia), all);
    assert!(shop.dina.says().is_empty(), "nobody is greeted again");
}
