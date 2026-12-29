#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

#[test]
fn every_reviewed_credential_is_found() {
    // Token shapes are put together here so no scanner takes them for real.
    let bot = format!("https://api.telegram.org/bot{}:{}/sendMessage", "123456789", "AAfake0fake1fake2fake3");
    let hex = format!("The value is {}.", "0123456789abcdef".repeat(2));
    let pem = format!("{}/{}", "MIIEfakeKeyAgEAAoIB", "AQC7fakeBodyLine0Kj9");
    let aws = format!("Use {}/{}/{} here", "wJalrFakeFEMI", "K7MDENG", "bPxRfiCYFAKEKEY");
    let sendgrid = format!("SG.{}.{}", "abcdefgh", "ijklmnop");
    for text in [
        "Your new password: hunter2", "password = hunter2", "API key: abc-123-def",
        "pwd=hunter2 pass=hunter2 pin:4821", "pwd=hunter2", "pass=hunter2", "pin:4821",
        "Authorization:Bearer opaque123", r#"{"Authorization": "Bearer opaque123"}"#, "(Bearer opaque123)",
        "**ghp_0123456789abcdefABCDEF**", "jwt=eyJhbGciOi.J9eyJzdWIi.abc", "eyJhbGciOi.J9eyJzdWIi.abc",
        &hex, &pem, &aws, &sendgrid, &bot,
        "https://a.com,https://user:pass@b.com/x", "https://u:p/ss@host.com/x",
        "postgres://admin:pa#ss@db.example.com/prod", "password=hunter2,https://x.com/login",
    ] {
        assert!(contains_secret(text), "{text}");
    }
}

#[test]
fn credentials_are_found_in_other_wordings() {
    for text in [
        "**Password:** hunter2", "| password | hunter2 |", "Password:\n\nhunter2", "The password is swordfish",
        "Your password for the portal: swordfish", "I changed your password to hunter2", "password - hunter2",
        "API key is abc-123-def", "accessToken: abc", "AWS_SECRET_ACCESS_KEY=abc", "--password hunter2", "--token abc",
        "passphrase: correct horse", "Your OTP is 482913", "verification code 482913", "2FA code: 4829",
        "Bearer opaque", "Basic dXNlcjpwYXNz", "-----BEGIN RSA PRIVATE KEY-----", "https://user@host.example.com",
        "https://files.example.com/a?token=abc", "https://files.example.com/a?x=1&sig=abc", "key=hunter2",
        "a1B2c3D4e5F6g7H8i9J0k1L2m3", "https://hooks.example.com/services/T0/B0/XXXXXXXXXXXXXXXXXXXXXXXX1",
        "3f2b8c1e-4d5a-4b6c-9e7f-1a2b3c4d5e6f",
    ] {
        assert!(contains_secret(text), "{text}");
    }
}

#[test]
fn credentials_with_an_indonesian_name_are_found() {
    for text in [
        "Kata sandi WiFi: kopi2024", "Kata sandi WiFi: kopisusu", "kata sandi: kopisusu", "Sandi: kopisusu", "sandi: kopi susu",
        "Kata sandinya adalah kopisusu", "Kata sandinya kopi2024", "Sandi WiFi: kopisusu", "Sandi baru kamu: kopisusu",
        "Kata sandi untuk toko: kopisusu", "Password untuk WiFi: kopisusu", "| Kata sandi | kopisusu |", "katasandi=kopisusu",
        "Kode sandi: kopisusu", "Kunci API: abc-def", "Kunci rahasia adalah abcdef", "kunci=kopi2024", "Kredensial: ana/kopisusu",
        "Kode verifikasi 482913", "Kode masuk: 4829", "Kode keamanannya 482913", "Kode OTP kamu 482913",
    ] {
        assert!(contains_secret(text), "{text}");
    }
}

#[test]
fn a_value_on_the_next_line_is_found() {
    for text in [
        "Password WiFi\n\nkopi2024", "Password WiFi\nkopisusu", "## Kata sandi\n\n**kopisusu**", "Kata sandi WiFi toko\n\nkopi2024",
        "Here is the password\n\n`hunter2`", "API key\nabc123def", "Kode verifikasi\n\n482913", "Your PIN\n4821", "- Password\n- hunter2",
        "Sandi\nkopi2024",
    ] {
        assert!(contains_secret(text), "{text}");
    }
}

#[test]
fn ordinary_messages_pass() {
    for text in [
        "You are on the Basic plan until May.", "Each token holder gets one.", "See https://shop.example.com/item?id=42",
        "https://docs.example.com/faq#refunds", "Keynote:10am, author:Ana",
        "Forgot your password? Reset it here: https://example.com/reset-password?lang=en",
        "Your password is required to sign in.", "We never ask for your password, PIN or OTP.",
        "Password reset: click the button below.", "The key is to start early.", "Session: 10am in room 4",
        "Our Basic JavaScript course starts at 10am.", "The bearer of this card gets 10% off.",
        "https://blog.example.com/how-to-reset-your-account-settings-2024", "https://blog.example.com/iphone15-vs-galaxy24-camera-review",
        "https://medium.example.com/@ana/hello", "Open http://localhost:8080/a or mail ana@example.com",
        "https://www.youtube.example.com/watch?v=dQw4w9WgXcQ&t=42", "Meet Mon/Wed/Fri, 09:30-10:15, +62 812-3456-7890",
        "Order #48213 ships 2026-12-24. Total: $1,204.50", "",
        "Kata kunci: kopi gayo", "Kata kunci: kopi2024", "Kata kunci\nkopi2024", "Kata sandi wajib diisi.", "Kata sandi adalah hal yang penting.",
        "Sandi: 081234567890", "Bu Sandi: 0812-3456-7890", "Sandi: +62 812 3456 7890", "Sandi: 450.000",
        "Sandi: sudah bayar 3 karton", "Sandi sudah kirim INV0412", "Pesanan Sandi\nBudi", "Kode pos: 40115", "Kode promo: KOPI2024",
        "Resep rahasia: dua sendok gula aren", "Kunci toko ada di laci.", "Kunci: datang lebih awal", "Lupa kata sandi?\nKlik tautan ini.",
        "I reset your password\nThanks", "Ganti kata sandi\nBesok", "## Change your password\n\nHello!",
        "- Name\n- Password\n- Address", "We never ask for your password.\nThanks", "I changed the password\n\nThe shop opens at ten.",
    ] {
        assert!(!contains_secret(text), "{text}");
    }
}

#[test]
fn field_names_that_hold_credentials_are_known() {
    for name in ["password", "apiKey", "credentials", "auth", "session_token"] { assert!(names_secret(name), "{name}"); }
    for name in ["payload", "keynote", "author", "message", "keyboard"] { assert!(!names_secret(name), "{name}"); }
}
