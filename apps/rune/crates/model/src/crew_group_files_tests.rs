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
    assert_eq!(words(b"a,b\n1,2"), Ok("a,b\n1,2"));
    assert_eq!(words(&[0xff, 0xfe, 0x00]), Err(NOT_SHOWN));
    assert_eq!(words(b"PK\0\0"), Err(NOT_SHOWN));
    assert_eq!(words(&vec![b'a'; 64 * 1024]), Err(TOO_LONG));
    assert_eq!(words(&vec![0; 64 * 1024]), Err(NOT_SHOWN), "no words at all, however long");
}

#[test]
fn the_line_says_how_far_the_files_are() {
    assert_eq!(sending("photo.png", 1, 1, 40), "Sending photo.png, 40%");
    assert_eq!(sending("photo.png", 2, 3, 40), "Sending 2 of 3, 40%");
    assert_eq!(sending("photo.png", 1, 1, 0), "Sending photo.png", "nothing is there yet");
    assert_eq!(sending("photo.png", 3, 3, 100), "Sending 3 of 3, 99%", "the message is still to come");
}
