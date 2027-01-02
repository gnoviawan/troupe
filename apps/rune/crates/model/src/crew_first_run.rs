//! Crew's first run: who Crew Master suggests from a few words about the user's day. The match is a
//! small word table on this device, in English and Indonesian; no agent reads the answer here.

use crate::crew::{JOBS, clip_role_bytes, member_slug};
use crate::crew_face::Face;

/// How many people one answer may suggest.
pub const MAX_SUGGESTED: usize = 4;

/// Someone Crew Master can suggest: a job, the name it starts with, and the words that point to it.
#[derive(Debug, PartialEq, Eq)]
pub struct Person {
    pub name: &'static str,
    pub job: &'static str,
    /// The one line their row and job tile show.
    pub line: &'static str,
    pub role: &'static str,
    pub face: Face,
    /// Whole lowercase words; a trailing `*` matches every word that starts with it.
    words: &'static [&'static str],
}

/// The chief of staff: always the first row, never picked by a word. "Crew Master" is only the name
/// they start with: the person changes it in About, and a crew hired before has "Nina" or "Master Crew".
pub static CREW_MASTER: Person = Person {
    name: "Crew Master",
    job: "Chief of staff",
    line: "Hands jobs to the right person and tells you what needs you",
    role: "Run the crew. Hand each job to the teammate it fits, follow up, and tell the owner what needs them. When nobody fits, suggest who to add and the group they work in, so that the owner only has to say yes. Ask before anything leaves this computer.",
    face: Face::new(4, 0, 0, 0, 2),
    words: &[],
};

const fn job(name: &'static str, at: usize, line: &'static str, words: &'static [&'static str]) -> Person {
    let (job, face, role) = JOBS[at];
    Person { name, job, line, role, face, words }
}

/// Everyone Crew Master can suggest, in the order they stand on the page.
pub static PEOPLE: [Person; 10] = [
    Person {
        name: "Leo",
        job: "Inbox",
        line: "Sorts email, drafts replies, chases late invoices",
        role: "Sort the inbox, draft replies and chase late invoices. Ask before sending an email.",
        face: Face::new(3, 2, 2, 0, 0),
        words: &["email*", "inbox", "surel"],
    },
    Person {
        name: "Mia",
        job: "Customer chat",
        line: "Answers WhatsApp questions about stock and orders",
        role: "Answer customer messages about stock, prices and orders. Ask before sending a reply.",
        face: Face::new(0, 1, 0, 1, 1),
        words: &["customer*", "chat", "chats", "whatsapp", "wa", "pelanggan", "pembeli"],
    },
    Person {
        name: "Raka",
        job: "Instagram",
        line: "Writes posts and plans the week",
        role: "Write posts and plan the week on Instagram. Ask before publishing.",
        face: Face::new(5, 5, 1, 0, 3),
        words: &["instagram", "ig", "social", "sosial", "medsos", "tiktok", "posts", "posting*", "konten"],
    },
    Person {
        name: "Bima",
        job: "Bookkeeping",
        line: "Matches payments to invoices in your sheet",
        role: "Match payments to invoices and keep the sheet up to date. Ask before changing a record.",
        face: Face::new(2, 2, 0, 0, 2),
        words: &[
            "payment*", "invoic*", "bookkeep*", "accounting", "receipt*", "tax", "taxes", "pembayaran", "faktur",
            "tagihan", "pembukuan", "keuangan", "pajak",
        ],
    },
    job(
        "Dimas",
        2,
        "Orders, stock and couriers",
        &["orders", "ordering", "stock", "inventory", "shipping", "courier*", "pesanan", "stok", "pengiriman", "kurir"],
    ),
    job(
        "Tari",
        1,
        "Bookings, reminders, your calendar",
        &["calendar*", "booking*", "appointment*", "reminder*", "scheduling", "kalender", "jadwal*", "reservasi"],
    ),
    job(
        "Sari",
        0,
        "Captions, product pages, the newsletter",
        &["writing", "copywriting", "newsletter*", "blog*", "caption*", "article*", "menulis", "tulisan", "artikel"],
    ),
    job("Oki", 3, "Keeps the shop site up to date", &["website*", "webshop*", "homepage", "situs", "web"]),
    job(
        "Rani",
        4,
        "Promo images and menu boards",
        &["design*", "poster*", "banner*", "flyer*", "logo*", "desain*", "brosur"],
    ),
    job(
        "Tomo",
        5,
        "Prices, suppliers, competitors",
        &["research*", "competitor*", "supplier*", "riset", "pesaing", "pemasok"],
    ),
];

/// Who to suggest, and whether the answer named any of their work.
#[derive(Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub people: Vec<&'static Person>,
    /// False when nothing matched: the people are a common start.
    pub matched: bool,
}

impl Person {
    fn fits(&self, words: &[String]) -> bool {
        self.words.iter().any(|want| match want.strip_suffix('*') {
            Some(start) => words.iter().any(|w| w.starts_with(start)),
            None => words.iter().any(|w| w == want),
        })
    }
}

/// The person whose job this is, for a job tile's name and line.
#[must_use]
pub fn person(job: &str) -> Option<&'static Person> {
    PEOPLE.iter().find(|p| p.job == job)
}

/// The people whose work `answer` names, at most four. Nothing named suggests a common start.
#[must_use]
pub fn suggest(answer: &str) -> Suggestion {
    let words: Vec<String> = answer
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let people: Vec<_> = PEOPLE.iter().filter(|p| p.fits(&words)).take(MAX_SUGGESTED).collect();
    if people.is_empty() {
        let people = ["Inbox", "Customer chat", "Writer"].into_iter().filter_map(person).collect();
        return Suggestion { people, matched: false };
    }
    Suggestion { people, matched: true }
}

/// The ROLE.md a hire starts with: the job, the user's own words, and the language to reply in.
/// The user's words are what gets clipped at the host's byte cap.
#[must_use]
pub fn role_text(job: &str, answer: &str) -> String {
    const END: &str = "Reply in the user's language.";
    let about = answer.trim();
    if about.is_empty() {
        return format!("{}\n\n{END}", clip_role_bytes(job));
    }
    let mut role = format!("{job}\n\n## About the business\n\n");
    let room = crate::crew::MAX_ROLE_BYTES.saturating_sub(role.len() + END.len() + 2);
    let mut end = about.len().min(room);
    while !about.is_char_boundary(end) {
        end -= 1;
    }
    role.push_str(&about[..end]);
    role.push_str("\n\n");
    role.push_str(END);
    role
}

/// What a teammate the user added by hand does: their job title is all there is to go on.
#[must_use]
pub fn custom_role(job: &str) -> String {
    match job.trim() {
        "" => "Help with the work the user hands you. Ask before anything leaves this computer.".to_owned(),
        job => format!("Your job is {job}. Ask before anything leaves this computer."),
    }
}

/// A member id for `name` that is not in `taken`: `leo`, else `leo-2`, `leo-3`.
#[must_use]
pub fn free_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let slug = member_slug(name);
    if !taken(&slug) {
        return slug;
    }
    let mut n = 2_u32;
    loop {
        let end = format!("-{n}");
        // Slugs are ASCII and at most 48 bytes on the host.
        let id = format!("{}{end}", slug[..slug.len().min(48 - end.len())].trim_end_matches('-'));
        if !taken(&id) {
            return id;
        }
        n += 1;
    }
}

#[cfg(test)]
#[path = "crew_first_run_tests.rs"]
mod tests;
