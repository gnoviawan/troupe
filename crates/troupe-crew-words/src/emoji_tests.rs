use super::one;

#[test]
fn one_emoji_is_one_however_it_is_put_together() {
    for emoji in [
        "👍",
        "🎉",
        "✅",
        "⏳",
        "🫡",
        "👍🏽",
        "❤️",
        "🧑‍🔧",
        "🧑🏾‍💻",
        "🤷🏻‍♀️",
        "❤️‍🔥",
        "🙂‍↔️",
        "👨‍👩‍👧‍👦",
    ] {
        assert_eq!(one(emoji).as_deref(), Some(emoji), "{emoji}");
    }
}

#[test]
fn an_old_symbol_is_the_same_with_and_without_its_sign() {
    assert_eq!(one("❤").as_deref(), Some("❤\u{FE0F}"));
    assert_eq!(one("☝\u{FE0F}🏽").as_deref(), Some("☝🏽"));
}

#[test]
fn anything_else_is_none() {
    for text in [
        "",
        " ",
        "ok",
        "1",
        "1️⃣",
        "👍👍",
        "👍 👍",
        "👍!",
        "🇮🇩",
        "🏳️‍🌈",
        "🏴󠁧󠁢󠁥󠁮󠁧󠁿",
        "🏁",
        "🏽",
        "👍\u{200D}",
        "\u{200D}👍",
        "\u{FE0F}",
        "✓",
        "©",
        "☺︎",
        ":+1:",
        "https://example.com/a.png",
    ] {
        assert_eq!(one(text), None, "{text:?}");
    }
}
