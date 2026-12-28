//! What the picture store keeps, lets go and reads while a chat scrolls (gh-2666).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::ChatImages;

const PNG: &[u8] = include_bytes!("../../ui/src/viewers/fixtures/red-4x3.png");
/// A decoded picture of 4 by 3 pixels.
const PIXELS: usize = 48;

/// Pictures inside the text (`data:`), in files and on the web, two of each and one more file.
const PICTURES: usize = 7;

#[derive(Clone, Debug)]
enum Step {
    /// A frame draws these pictures, then the app polls.
    Frame(BTreeSet<usize>),
    /// The read of a picture ends: that many bytes after the picture itself, or a refusal.
    Read(usize, Option<usize>),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => prop::collection::btree_set(0..PICTURES, 0..4).prop_map(Step::Frame),
        2 => (0..PICTURES, prop::option::weighted(0.8, 0..200usize)).prop_map(|(picture, size)| Step::Read(picture, size)),
    ]
}

fn key(picture: usize) -> String {
    match picture {
        // Text after the image data keeps the two apart.
        0 | 1 => format!("data:image/png;n={picture};base64,{}", encoded(PNG)),
        2 | 3 => format!("https://example.com/{picture}.png"),
        _ => format!("/w/{picture}.png"),
    }
}

fn encoded(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &byte)| n | u32::from(byte) << (16 - 8 * i));
        for at in 0..=chunk.len() {
            out.push(DIGITS[(n >> (18 - 6 * at)) as usize & 63] as char);
        }
    }
    out
}

/// What the store holds for one picture, and the frame that used it last.
#[derive(Clone, Copy, Debug)]
struct Kept {
    cost: usize,
    used: u64,
}

struct Chat {
    images: std::rc::Rc<ChatImages>,
    budget: usize,
    frame: u64,
    kept: BTreeMap<usize, Kept>,
    reading: BTreeSet<usize>,
}

impl Chat {
    fn holds(&self, picture: usize) -> bool {
        self.images.seen.borrow().contains_key(&key(picture))
    }

    fn frame(&mut self, drawn: &BTreeSet<usize>) -> Result<(), TestCaseError> {
        let mut ask = BTreeSet::new();
        for &picture in drawn {
            let shown = self.images.get(&key(picture));
            if picture < 2 {
                shown.expect("a picture inside the text").wait().expect("it decodes");
                self.kept.entry(picture).or_insert(Kept { cost: PIXELS, used: 0 });
            } else if !self.kept.contains_key(&picture) {
                prop_assert!(shown.is_none(), "{picture} shows before it was read");
                ask.extend((!self.reading.contains(&picture)).then_some(picture));
            } else {
                let refused = self.kept[&picture].cost == 0;
                prop_assert_eq!(shown.is_none(), refused, "{} was read", picture);
            }
            if let Some(kept) = self.kept.get_mut(&picture) {
                kept.used = self.frame;
            }
        }

        let wanted = self.images.take_wanted();
        let number = |key: &String| (0..PICTURES).find(|picture| self::key(*picture) == *key).expect("one of them");
        let web: BTreeSet<usize> = wanted.web.iter().map(number).collect();
        let files: BTreeSet<usize> = wanted.files.iter().map(number).collect();
        prop_assert_eq!(wanted.web.len() + wanted.files.len(), ask.len(), "each picture is read once");
        prop_assert_eq!(&web | &files, ask.clone());
        prop_assert!(web.iter().all(|picture| (2..4).contains(picture)) && files.iter().all(|picture| *picture >= 4));
        self.reading.extend(ask);

        self.check_dropped()?;
        self.frame += 1;
        Ok(())
    }

    /// The poll let go of just enough, longest unused first, and of nothing on screen.
    fn check_dropped(&mut self) -> Result<(), TestCaseError> {
        let before = self.kept.clone();
        self.kept.retain(|picture, _| self.images.seen.borrow().contains_key(&key(*picture)));
        let total: usize = self.kept.values().map(|kept| kept.cost).sum();
        let dropped: Vec<Kept> = before.iter().filter(|(picture, _)| !self.kept.contains_key(picture)).map(|(_, kept)| *kept).collect();
        let costly = || self.kept.values().filter(|kept| kept.cost > 0);
        prop_assert!(dropped.iter().all(|kept| kept.used < self.frame), "a picture on screen went");
        prop_assert!(dropped.iter().all(|gone| gone.cost > 0 && costly().all(|kept| gone.used <= kept.used)), "a newer picture went first");
        prop_assert!(total <= self.budget || costly().all(|kept| kept.used == self.frame), "{total} bytes kept for {}", self.budget);
        if let Some(last) = dropped.iter().map(|kept| kept.used).max() {
            // One of those used in the last frame that lost any was needed to fit.
            let needed = dropped.iter().filter(|kept| kept.used == last).any(|kept| total + kept.cost > self.budget);
            prop_assert!(needed, "more went than had to");
        }
        for picture in 0..PICTURES {
            prop_assert_eq!(self.holds(picture), self.kept.contains_key(&picture), "{}", picture);
            let bytes = self.images.bytes_for(&key(picture)).map(|bytes| bytes.len());
            let expected = if picture < 2 { Some(PNG.len()) } else { self.kept.get(&picture).filter(|kept| kept.cost > 0).map(|kept| kept.cost - PIXELS) };
            prop_assert_eq!(bytes, expected, "the bytes of {}", picture);
        }
        Ok(())
    }

    fn read(&mut self, picture: usize, size: Option<usize>) -> Result<(), TestCaseError> {
        let bytes = size.map(|size| [PNG, &vec![0; size]].concat());
        let cost = bytes.as_ref().map_or(0, |bytes| bytes.len() + PIXELS);
        let asked = self.reading.remove(&picture);
        prop_assert_eq!(self.images.loaded(&key(picture), bytes), asked, "an answer nobody asked for");
        if asked {
            if cost > 0 {
                let image = self.images.seen.borrow()[&key(picture)].clone();
                image.expect("a picture").wait().expect("it decodes");
            }
            // It counts as used in the frame to come, so that it is drawn once.
            self.kept.insert(picture, Kept { cost, used: self.frame });
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Whatever scrolls by: a picture is read once and again only after it went, the store
    /// lets the longest unused ones go until the rest fit, and never one that is on screen.
    #[test]
    fn the_store_keeps_what_was_used_last_within_its_budget(
        budget in 0..1200usize,
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let images = ChatImages::new(std::sync::Arc::new(|| {}));
        images.set_budget(budget);
        let mut chat = Chat { images, budget, frame: 0, kept: BTreeMap::new(), reading: BTreeSet::new() };
        for step in &steps {
            match step {
                Step::Frame(drawn) => chat.frame(drawn)?,
                Step::Read(picture, size) => chat.read(*picture, *size)?,
            }
        }
    }
}
