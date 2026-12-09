use super::{mime_of, parse, Refuse};

#[test]
fn only_a_public_https_address_is_fetched() {
    assert!(parse("https://cdn.example/a.png").is_ok());
    assert_eq!(parse("http://cdn.example/a.png"), Err(Refuse::NotHttps));
    assert_eq!(
        parse("https://user:secret@cdn.example/a.png"),
        Err(Refuse::Credentials)
    );
    assert_eq!(parse("https://127.0.0.1/a.png"), Err(Refuse::Private));
    assert_eq!(
        parse("https://169.254.169.254/latest"),
        Err(Refuse::Private)
    );
    assert_eq!(parse("https://[::1]/a.png"), Err(Refuse::Private));
    assert_eq!(parse("not a url"), Err(Refuse::NotHttps));
}

#[test]
fn bytes_need_an_image_signature_or_an_image_type() {
    assert_eq!(
        mime_of(b"\x89PNG\r\n\x1a\nrest", None).as_deref(),
        Some("image/png")
    );
    assert_eq!(mime_of(b"BM....", None).as_deref(), Some("image/bmp"));
    assert_eq!(mime_of(b"<html></html>", Some("text/html")), None);
    assert_eq!(
        mime_of(b"not-an-image", Some("image/jpeg")).as_deref(),
        Some("image/jpeg")
    );
}
