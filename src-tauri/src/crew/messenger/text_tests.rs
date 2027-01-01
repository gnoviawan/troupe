#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn only_links_to_files_lose_their_address() {
    let markdown = "See [the menu](menu%20new.pdf), ![photo](<my photo (1).png> \"May\") and \
                    [the shop](https://shop.example/a).\n[mail](mailto:a@b.example) [] [x] `[a](b)`\n\
                    ```\n[in code](stays.md)\n```\n[plan (v2)](plan(2).md) [](notes/day.md)";
    let (said, links) = without_files(markdown);
    assert_eq!(
        said,
        "See the menu, photo and [the shop](https://shop.example/a).\n\
         [mail](mailto:a@b.example) [] [x] `[a](b)`\n\
         ```\n[in code](stays.md)\n```\nplan (v2) day.md"
    );
    let expected = [
        "menu%20new.pdf",
        "my photo (1).png",
        "plan(2).md",
        "notes/day.md",
    ];
    assert_eq!(links, expected);
}

#[test]
fn an_address_of_this_computer_is_none_of_the_internet() {
    for address in ["https://a.example", "mailto:a@b.example", "WWW.a.example"] {
        assert!(is_internet(address), "{address}");
    }
    for address in [
        "file:///home/a.md",
        "a.md",
        "/home/a.md",
        "C:\\a.md",
        "a.md:12",
        "",
    ] {
        assert!(!is_internet(address), "{address}");
    }
}

#[test]
fn the_beginning_ends_where_a_paragraph_does() {
    assert_eq!(beginning(&"é".repeat(BEGINNING)), None);
    let paragraph = "one two. ".repeat(20);
    let long = format!("{paragraph}\n\n").repeat(40);
    let cut = beginning(&long).unwrap();
    assert!(cut.ends_with("one two."));
    assert!(
        long[cut.len()..].starts_with(" \n\n"),
        "between two paragraphs"
    );
    let words = "word ".repeat(BEGINNING);
    assert!(beginning(&words).unwrap().ends_with("word"));
    let one = "é".repeat(BEGINNING + 1);
    assert_eq!(beginning(&one).unwrap().chars().count(), BEGINNING);
}
