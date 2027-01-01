//! Which emoji stands beside the face of who reads a message of a group.

use std::collections::BTreeSet;

use super::{PER_FACE, Reader, all, of};

const ASK: &str = "Gayo Wine is 20% off on Saturday. What do we still need before Friday?";

fn reader<'a>(turn: &'a str, job: &'a str, message: &'a str) -> Reader<'a> {
    Reader { turn, job, message }
}

fn one(turn: &str, job: &str, message: &str) -> Vec<&'static str> {
    of(&[reader(turn, job, message)]).remove(0)
}

/// How many of a hundred turns get a sign of `signs`.
fn of_hundred(job: &str, message: &str, signs: &[&str]) -> usize {
    (0..100).filter(|n| one(&format!("turn-{n}"), job, message).iter().any(|sign| signs.contains(sign))).count()
}

#[test]
fn a_turn_has_the_same_signs_on_every_device() {
    let readers = [reader("t1", "Shop lead", ASK), reader("t2", "Social media", ASK), reader("t3", "Customer care", ASK)];
    assert_eq!(of(&readers), of(&readers));
    // Who was asked after them changes nothing for them.
    assert_eq!(of(&readers)[..2], of(&readers[..2])[..]);
    let drawn: BTreeSet<_> = (0..40).map(|n| one(&format!("turn-{n}"), "", "")).collect();
    assert!(drawn.len() > 30, "another turn has others: {drawn:?}");
}

#[test]
fn nobody_in_a_row_has_a_sign_of_somebody_else() {
    for message in [ASK, "", "Terima kasih, paketnya sudah sampai?"] {
        let turns: Vec<String> = (0..8).map(|n| format!("{message}-{n}")).collect();
        let readers: Vec<Reader<'_>> = turns.iter().map(|turn| reader(turn, "Delivery", message)).collect();
        let signs = of(&readers);
        assert!(signs.iter().all(|own| own.len() == PER_FACE), "{signs:?}");
        let each: BTreeSet<&str> = signs.iter().flatten().copied().collect();
        assert_eq!(each.len(), 8 * PER_FACE, "{signs:?}");
    }
    // A very large group shares some, and everybody has one.
    let turns: Vec<String> = (0..60).map(|n| n.to_string()).collect();
    let readers: Vec<Reader<'_>> = turns.iter().map(|turn| reader(turn, "", ASK)).collect();
    assert!(of(&readers).iter().all(|own| !own.is_empty()));
}

#[test]
fn what_the_message_is_about_has_its_sign() {
    for (message, signs) in [
        ("How much is the price for 20 bags", ["💰", "🧾", "💳"]),
        ("Harganya berapa sekarang", ["💰", "🧾", "💳"]),
        ("Is the POST ready", ["📷", "🎨", "🎬"]),
        ("Tolong ubah fotonya", ["📷", "🎨", "🎬"]),
        ("Can we do it tomorrow", ["📅", "⏰", "⏳"]),
        ("Besok buka jam 9", ["📅", "⏰", "⏳"]),
        ("Where are the parcels", ["📦", "🚚", "🛒"]),
        ("Stok tinggal sedikit", ["📦", "🚚", "🛒"]),
        ("There is a bug in it", ["🐛", "💻", "🔧"]),
        ("Kode ini eror", ["🐛", "💻", "🔧"]),
        ("Thank you all", ["🌷", "🌻", "💐"]),
        ("Terima kasih semuanya", ["🌷", "🌻", "💐"]),
        ("Any idea?", ["🤔", "💭", "🔎"]),
    ] {
        assert_eq!(of_hundred("", message, &signs), 100, "{message}");
    }
    let parcel = ["📦", "🚚", "🛒"];
    assert_eq!(of_hundred("", "Hello there", &parcel), 0);
    assert_eq!(of_hundred("", "A stocking is no subject", &parcel), 0, "only whole words");
}

#[test]
fn the_job_has_its_sign_beside_it() {
    let (code, money) = (["🐛", "💻", "🔧"], ["💰", "🧾", "💳"]);
    assert_eq!(of_hundred("Software engineer", "Hello there", &code), 100);
    assert_eq!(of_hundred("Keuangan", "Hello there", &money), 100);
    assert_eq!(of_hundred("Software engineer", "What does it cost", &code), 100, "with one of the message");
    assert_eq!(of_hundred("Software engineer", "What does it cost", &money), 100);
}

/// Nothing that reads as an answer, as a judgement or as a mood, and nobody.
#[test]
fn no_sign_answers_judges_or_feels() {
    let forbidden = "👍 👎 ❌ ✅ ✔ ⛔ 🚫 ❗ ❓ ❕ ❔ 💯 🆗 🏆 🎉 🔥 💩 😡 😠 😂 🤣 🙄 😴 🥱 😭 😢 😍 😊 🙂 🙃 🤓 🤨 😐 🤷 🙏 👏 👌 ✋ 🤝 🙋 💪 ❤ 💔 💤 📉 📈 🐌";
    let forbidden: BTreeSet<&str> = forbidden.split(' ').collect();
    for sign in all() {
        assert!(!forbidden.contains(sign), "{sign}");
        let mut letters = sign.chars();
        let code = u32::from(letters.next().expect("a letter"));
        assert!(letters.next().is_none(), "{sign} is one letter, without a skin, a flag or a sign that asks for colour");
        let is_person = matches!(code, 0x1F440..=0x1F450 | 0x1F464..=0x1F487 | 0x1F574..=0x1F57A | 0x1F590..=0x1F596 | 0x1F5E3 | 0x1F90C..=0x1F91F | 0x1F926 | 0x1F930..=0x1F93E | 0x1F9B5..=0x1F9BB | 0x1F9CD..=0x1F9CF | 0x1F9D1..=0x1F9DF);
        assert!(!is_person || sign == "👀" || sign == "🤔", "{sign}");
        // The blocks of Unicode 11 and before, without what was put between them later.
        let is_old = matches!(code, 0x23F0 | 0x23F3 | 0x2615 | 0x1F300..=0x1F64F | 0x1F680..=0x1F6D2 | 0x1F910..=0x1F93E | 0x1F940..=0x1F970 | 0x1F973..=0x1F976 | 0x1F980..=0x1F9A2 | 0x1F9B0..=0x1F9B9 | 0x1F9C0..=0x1F9C2 | 0x1F9D0..=0x1F9FF);
        assert!(is_old, "{sign} {code:x}");
    }
}
