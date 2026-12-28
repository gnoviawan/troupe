use super::*;
use crate::chat_media::ImageSource;

#[test]
fn a_key_names_its_group_and_file_and_nothing_else_does() {
    let made = key("shop-team", "4f0c");
    assert_eq!(of_key(&made), Some(("shop-team", "4f0c")));
    assert_eq!(
        ImageSource::from_key(&made),
        Some(ImageSource::File(made.clone())),
        "the chats' pictures read it"
    );
    for other in ["/home/a/b.png", "crew-file:", "crew-file:shop-team", "crew-file:/4f0c"] {
        assert_eq!(of_key(other), None, "{other}");
    }
}

#[test]
fn only_short_text_shows_in_the_talk() {
    assert_eq!(words(b"a,b\n1,2"), Some("a,b\n1,2"));
    assert_eq!(words(&[0xff, 0xfe, 0x00]), None);
    assert_eq!(words(b"PK\0\0"), None);
    assert_eq!(words(&vec![b'a'; 64 * 1024]), None);
}

#[test]
fn the_line_counts_the_files_on_their_way() {
    assert_eq!(sending(0, 1), "Sending your file");
    assert_eq!(sending(0, 3), "Sending file 1 of 3");
    assert_eq!(sending(3, 3), "Sending file 3 of 3");
}
