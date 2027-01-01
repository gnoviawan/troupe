//! The emoji beside the face of a teammate who reads a message of a group. They come from what the
//! message is about, from the teammate's job and from a general list, by the id of the turn: every
//! device shows the same ones, and so does the next look at the group.

/// How many signs one face takes turns with.
pub const PER_FACE: usize = 3;
/// More letters of a message than this say nothing new about its subject.
const LOOKED_AT: usize = 2_000;

/// One who reads a message.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    /// The id of their turn.
    pub turn: &'a str,
    pub job: &'a str,
    pub message: &'a str,
}

/// Each one is drawn by a system that knows Unicode 11, and is in colour without a sign that asks for
/// it. None says yes, no, well done or how somebody feels.
const GENERAL: &[&str] = &[
    "👀", "🤔", "🧐", "💭", "📖", "🔎", "📝", "📚", "🧠", "🧩", "🧭", "📄", "📑", "🔖", "📎", "📌", "📓", "📒", "📘", "📗", "📙", "📰", "📜", "🦉", "🔦",
];

/// A subject: its signs, and the words that tell of it in English and in Indonesian.
struct Subject {
    signs: &'static [&'static str],
    words: &'static [&'static str],
}

const SUBJECTS: &[Subject] = &[
    Subject {
        signs: &["💰", "🧾", "💳"],
        words: &[
            "price", "cost", "money", "pay", "paid", "payment", "invoice", "bill", "budget", "discount", "refund", "fee", "tax", "finance", "bookkeeper", "bookkeeping",
            "accounting", "accountant", "cashier", "harga", "biaya", "uang", "bayar", "dibayar", "pembayaran", "tagihan", "diskon", "anggaran", "pajak", "keuangan", "kasir", "rupiah",
        ],
    },
    Subject {
        signs: &["📷", "🎨", "🎬"],
        words: &[
            "photo", "picture", "image", "post", "video", "reel", "instagram", "design", "designer", "logo", "poster", "banner", "content", "social media", "foto", "gambar", "unggah",
            "unggahan", "konten", "desain", "desainer", "spanduk",
        ],
    },
    Subject {
        signs: &["📅", "⏰", "⏳"],
        words: &[
            "date", "time", "when", "today", "tomorrow", "week", "weekend", "month", "schedule", "deadline", "calendar", "planner", "planning", "monday", "tuesday", "wednesday",
            "thursday", "friday", "saturday", "sunday", "kapan", "tanggal", "jam", "hari", "besok", "lusa", "minggu", "pekan", "bulan", "jadwal", "tenggat", "senin", "selasa", "rabu",
            "kamis", "jumat", "sabtu",
        ],
    },
    Subject {
        signs: &["📦", "🚚", "🛒"],
        words: &[
            "parcel", "package", "delivery", "deliver", "shipping", "shipment", "courier", "stock", "inventory", "order", "warehouse", "wholesale", "supplier", "shop", "store", "paket", "kirim",
            "dikirim", "pengiriman", "kurir", "stok", "persediaan", "pesanan", "barang", "gudang", "grosir", "pemasok", "toko",
        ],
    },
    Subject {
        signs: &["🐛", "💻", "🔧"],
        words: &[
            "bug", "code", "error", "crash", "server", "website", "app", "api", "deploy", "release", "test", "developer", "engineer", "programmer", "software", "kode", "eror", "galat", "aplikasi",
            "situs", "rusak", "pengembang",
        ],
    },
    Subject { signs: &["🌷", "🌻", "💐"], words: &["thanks", "thank you", "thx", "terima kasih", "terimakasih", "makasih", "trims"] },
    Subject {
        signs: &["📊", "🧮", "📋"],
        words: &["number", "report", "sales", "chart", "total", "data", "analyst", "analytics", "spreadsheet", "survey", "angka", "laporan", "penjualan", "grafik", "jumlah", "analis", "survei"],
    },
    Subject {
        signs: &["📧", "📨", "📬"],
        words: &["email", "mail", "inbox", "letter", "newsletter", "surel", "surat"],
    },
    Subject {
        signs: &["🎧", "📞"],
        words: &["customer", "client", "support", "call", "phone", "regulars", "pelanggan", "klien", "dukungan", "telepon"],
    },
    Subject {
        signs: &["📣", "🎯"],
        words: &["marketing", "campaign", "promo", "promotion", "ads", "advert", "launch", "pemasaran", "kampanye", "promosi", "iklan", "peluncuran"],
    },
    Subject {
        signs: &["☕", "🍰", "🍜"],
        words: &["coffee", "tea", "bean", "roasting", "roaster", "food", "menu", "lunch", "dinner", "cake", "recipe", "kitchen", "kopi", "teh", "biji", "makan", "makanan", "kue", "resep", "dapur"],
    },
    Subject {
        signs: &["🧳", "🚆", "🌍"],
        words: &["travel", "trip", "flight", "hotel", "airport", "visa", "perjalanan", "penerbangan", "bandara", "liburan"],
    },
    Subject {
        signs: &["🔬", "🔭"],
        words: &["research", "researcher", "study", "compare", "riset", "peneliti", "penelitian", "bandingkan"],
    },
];

/// What a question brings, and a sign of money or of a part of it.
const QUESTION: &[&str] = &["🤔", "💭", "🔎"];
const MARKS: &[(char, &[&str])] = &[('?', QUESTION), ('%', SUBJECTS[0].signs), ('$', SUBJECTS[0].signs)];

/// Every sign there is, each one once.
#[must_use]
pub fn all() -> Vec<&'static str> {
    let mut all: Vec<&str> = Vec::new();
    for sign in GENERAL.iter().chain(SUBJECTS.iter().flat_map(|subject| subject.signs)) {
        if !all.contains(sign) {
            all.push(sign);
        }
    }
    all
}

/// The signs of each of `readers`, in their order. The first is the one that stays where nothing may
/// move. Two readers share none while there are enough, and what a reader has does not change with
/// those who come after them in the list.
#[must_use]
pub fn of(readers: &[Reader<'_>]) -> Vec<Vec<&'static str>> {
    let mut free = all();
    readers.iter().map(|reader| own(reader, &mut free)).collect()
}

fn own(reader: &Reader<'_>, free: &mut Vec<&'static str>) -> Vec<&'static str> {
    let (subject, job) = (about(reader.message), about(reader.job));
    let mut own = Vec::new();
    for (nth, list) in [subject.as_slice(), job.as_slice(), GENERAL, GENERAL, GENERAL].into_iter().enumerate() {
        let left: Vec<&'static str> = list.iter().copied().filter(|sign| free.contains(sign)).collect();
        if own.len() < PER_FACE && !left.is_empty() {
            let sign = left[draw(reader.turn, nth, left.len())];
            free.retain(|one| *one != sign);
            own.push(sign);
        }
    }
    if own.is_empty() {
        own.push(GENERAL[draw(reader.turn, 0, GENERAL.len())]);
    }
    let first = draw(reader.turn, PER_FACE + 2, own.len());
    own.rotate_left(first);
    own
}

/// The signs of every subject that `words` name.
fn about(words: &str) -> Vec<&'static str> {
    let words: String = words.chars().take(LOOKED_AT).flat_map(char::to_lowercase).collect();
    let parts: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect();
    let line = format!(" {} ", parts.join(" "));
    // "prices", and "harganya": the price of it.
    let has = |word: &&str| ["", "s", "nya"].iter().any(|end| line.contains(&format!(" {word}{end} ")));
    let named = SUBJECTS.iter().filter(|subject| subject.words.iter().any(has)).flat_map(|subject| subject.signs);
    let marked = MARKS.iter().filter(|(mark, _)| words.contains(*mark)).flat_map(|(_, signs)| *signs);
    named.chain(marked).copied().collect()
}

/// A number under `most` that is always the same one for `id` and `nth` (FNV-1a).
fn draw(id: &str, nth: usize, most: usize) -> usize {
    let bytes = id.bytes().chain([b' ', nth as u8]);
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    ((hash ^ (hash >> 32)) % most as u64) as usize
}

#[cfg(test)]
#[path = "crew_signs_tests.rs"]
mod tests;
