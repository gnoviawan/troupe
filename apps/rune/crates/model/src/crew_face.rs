//! A Crew member's face: a flat animal drawn by `ui::crew_face`, stored in the host's
//! `member.avatar` string as `face2:<kind>.<tone>.<mood>.<mark>.<gear>`, and the state the
//! face acts out from its home chat's activity.
//!
//! Members saved before faces existed (a portrait key, or no avatar) get a face derived from
//! their id, so their look never changes between launches.

use crate::chat_activity::Record;

/// The `member.avatar` prefix of a face.
pub const PREFIX: &str = "face2:";

pub const SPECIES: [&str; 6] = ["Cat", "Bunny", "Panda", "Corgi", "Owl", "Penguin"];
pub const TONES: [&str; 8] = [
    "Glacier", "Peach", "Honey", "Blush", "Iris", "Jade", "Cloud", "Slate",
];
pub const LOOKS: [&str; 4] = ["Sweet", "Curious", "Happy", "Calm"];
pub const MARKS: [&str; 3] = ["Plain", "Stripes", "Freckles"];
pub const GEAR: [&str; 6] = ["None", "Headphones", "Glasses", "Beret", "Bow", "Sprout"];

/// How long a face stays happy after its chat's turn ends.
pub const DONE_SECS: f64 = 4.0;

/// One face. Every field is an index into its table above, always in range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face {
    pub kind: u8,
    pub tone: u8,
    pub mood: u8,
    pub mark: u8,
    pub gear: u8,
}

/// One of the five things a face is made of, for the pickers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Kind,
    Tone,
    Mood,
    Mark,
    Gear,
}

impl Part {
    pub const ALL: [Part; 5] = [Part::Kind, Part::Tone, Part::Mood, Part::Mark, Part::Gear];

    #[must_use]
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Part::Kind => &SPECIES,
            Part::Tone => &TONES,
            Part::Mood => &LOOKS,
            Part::Mark => &MARKS,
            Part::Gear => &GEAR,
        }
    }

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Part::Kind => "Character",
            Part::Tone => "Color",
            Part::Mood => "Expression",
            Part::Mark => "Markings",
            Part::Gear => "Accessory",
        }
    }

    fn len(self) -> u64 {
        self.names().len() as u64
    }
}

impl Face {
    #[must_use]
    pub const fn new(kind: u8, tone: u8, mood: u8, mark: u8, gear: u8) -> Face {
        Face {
            kind,
            tone,
            mood,
            mark,
            gear,
        }
    }

    #[must_use]
    pub fn get(self, part: Part) -> u8 {
        match part {
            Part::Kind => self.kind,
            Part::Tone => self.tone,
            Part::Mood => self.mood,
            Part::Mark => self.mark,
            Part::Gear => self.gear,
        }
    }

    /// The face with `part` set to `value`, wrapped into range.
    #[must_use]
    pub fn with(mut self, part: Part, value: u64) -> Face {
        let value = (value % part.len()) as u8;
        match part {
            Part::Kind => self.kind = value,
            Part::Tone => self.tone = value,
            Part::Mood => self.mood = value,
            Part::Mark => self.mark = value,
            Part::Gear => self.gear = value,
        }
        self
    }

    /// The `member.avatar` string.
    #[must_use]
    pub fn encode(self) -> String {
        format!(
            "{PREFIX}{}.{}.{}.{}.{}",
            self.kind, self.tone, self.mood, self.mark, self.gear
        )
    }

    /// A `face2:` string. Out-of-range numbers wrap into range, so a face saved by a newer
    /// client with more choices still draws; a malformed string is no face.
    #[must_use]
    pub fn parse(avatar: &str) -> Option<Face> {
        let mut fields = avatar.strip_prefix(PREFIX)?.split('.');
        let mut face = Face::default();
        for part in Part::ALL {
            let value: u64 = fields.next()?.parse().ok()?;
            face = face.with(part, value);
        }
        Some(face)
    }

    /// Every field drawn from `seed`. The same seed always gives the same face.
    #[must_use]
    pub fn from_seed(seed: u64) -> Face {
        let mut x = mix(seed);
        let mut face = Face::default();
        for part in Part::ALL {
            face = face.with(part, x % part.len());
            x /= part.len();
        }
        face
    }

    /// Shuffle: a different character and colour, and a fresh look, marking and accessory. A face
    /// that looks like one in `taken` is passed over while any other is left, even if that means
    /// keeping the character or the colour.
    #[must_use]
    pub fn shuffled(self, seed: u64, taken: &[Face]) -> Face {
        let next = Face::from_seed(seed);
        let turn = |n: u64| Face {
            kind: ((u64::from(self.kind) + 1 + (u64::from(next.kind) + n) % 5) % 6) as u8,
            tone: ((u64::from(self.tone) + 1 + (u64::from(next.tone) + n) % 7) % 8) as u8,
            ..next
        };
        // 5 and 7 share no factor, so 35 turns go through every such pair once.
        (0..35).map(turn).find(|face| !face.looks_like_one_of(taken)).unwrap_or_else(|| turn(0).free(taken))
    }

    /// Whether somebody in `faces` has this character in this colour.
    fn looks_like_one_of(self, faces: &[Face]) -> bool {
        faces.iter().any(|f| (f.kind, f.tone) == (self.kind, self.tone))
    }

    /// This face, or the nearest one nobody in `taken` has: another colour first, then another
    /// character. Two faces that differ only in expression, markings or accessory are hard to tell
    /// apart when small, so they count as the same until every character has every colour.
    #[must_use]
    pub fn free(self, taken: &[Face]) -> Face {
        let looks = Part::Tone.len() * Part::Kind.len();
        let all = Part::ALL.into_iter().map(Part::len).product::<u64>();
        let nth = |mut n: u64| {
            let mut face = self;
            for part in [Part::Tone, Part::Kind, Part::Mood, Part::Mark, Part::Gear] {
                face = face.with(part, u64::from(self.get(part)) + n % part.len());
                n /= part.len();
            }
            face
        };
        let look = (0..looks).map(nth).find(|face| !face.looks_like_one_of(taken));
        look.or_else(|| (0..all).map(nth).find(|face| !taken.contains(face))).unwrap_or(self)
    }

    /// The face a member draws: its saved `face2:` value, else one derived from its id.
    #[must_use]
    pub fn of_member(id: &str, avatar: Option<&str>) -> Face {
        avatar
            .and_then(Face::parse)
            .unwrap_or_else(|| Face::from_seed(stable_hash(id)))
    }

    /// The face's name for assistive technology, such as "Glacier Cat".
    #[must_use]
    pub fn label(self) -> String {
        format!(
            "{} {}",
            TONES[usize::from(self.tone)],
            SPECIES[usize::from(self.kind)]
        )
    }

    /// A stable fraction in `0..1` that spreads faces' blinks apart.
    #[must_use]
    pub fn phase(self) -> f32 {
        let key = self.encode();
        (stable_hash(&key) % 1000) as f32 / 1000.0
    }
}

/// What a face acts out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FaceState {
    #[default]
    Idle,
    Working,
    Done,
}

impl FaceState {
    pub const ALL: [FaceState; 3] = [FaceState::Idle, FaceState::Working, FaceState::Done];

    /// A busy chat is Working; a turn that just ended is Done; anything else is Idle.
    #[must_use]
    pub fn of_chat(record: Option<&Record>, just_ended: bool) -> FaceState {
        if record.is_some_and(|r| r.busy) {
            FaceState::Working
        } else if just_ended {
            FaceState::Done
        } else {
            FaceState::Idle
        }
    }
}

/// A `chat_activity` delta moved a chat from `before` to `after`: true when a turn has just
/// ended there (it stopped being busy, became unread, or reports a newer turn end).
#[must_use]
pub fn turn_ended(before: Option<&Record>, after: Option<&Record>) -> bool {
    let busy = |r: Option<&Record>| r.is_some_and(|r| r.busy);
    let unread = |r: Option<&Record>| r.is_some_and(|r| r.unread);
    fn end(r: Option<&Record>) -> Option<(u64, &str)> {
        r.and_then(|r| r.turn_end.as_ref())
            .map(|e| (e.seq, e.log_epoch.as_str()))
    }
    !busy(after)
        && (busy(before)
            || (unread(after) && !unread(before))
            || (end(after).is_some() && end(after) != end(before)))
}

/// FNV-1a: fixed by definition, unlike `std`'s hashers, so a face derived from an id is the
/// same on every launch, platform and version.
#[must_use]
pub fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// SplitMix64's finalizer: nearby seeds give unrelated faces.
fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
#[path = "crew_face_tests.rs"]
mod tests;
