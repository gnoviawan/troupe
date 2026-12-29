//! The words of Crew's Apps page: the shelf of apps that suit a small shop, a plain name for a
//! catalog listing, the job an app fits, and what a consent warning, a failed connect or a first
//! check says to someone who does not write software. The MCP page of Settings keeps the
//! catalog's own words (`settings::mcp_catalog`, `settings::mcp_install`).

use crate::settings::mcp_install::{Failure, Probe};

/// An app the shelf offers.
#[derive(Debug, PartialEq, Eq)]
pub struct ShelfApp {
    /// The exact name in the MCP registry, published by the app's own maker.
    pub listing: &'static str,
    pub title: &'static str,
    /// What it lets a teammate do.
    pub line: &'static str,
    /// Beginnings of the words in a job it suits.
    jobs: &'static [&'static str],
}

/// What the shelf may show. An app is on it only while this computer's catalog has the listing
/// and can install it, so the page shows fewer when some are gone. No maker publishes Gmail,
/// WhatsApp or Instagram there; Zapier and Buffer are the makers who reach them.
pub static SHELF: [ShelfApp; 8] = [
    ShelfApp {
        listing: "com.zapier/mcp",
        title: "Zapier",
        line: "Reach Gmail, Google Sheets, Calendar and more",
        jobs: &[
            "inbox", "email", "mail", "sheet", "calendar", "admin", "bookkeep",
        ],
    },
    ShelfApp {
        listing: "com.buffer/mcp",
        title: "Buffer",
        line: "Plan and schedule social media posts",
        jobs: &[
            "instagram",
            "facebook",
            "tiktok",
            "social",
            "post",
            "content",
            "marketing",
        ],
    },
    ShelfApp {
        listing: "com.canva.mcp/mcp",
        title: "Canva",
        line: "Make and edit designs, posts and menus",
        jobs: &["design", "instagram", "social", "content", "marketing"],
    },
    ShelfApp {
        listing: "com.notion/mcp",
        title: "Notion",
        line: "Find, read and write your pages and lists",
        jobs: &["note", "document", "knowledge", "admin", "research"],
    },
    ShelfApp {
        listing: "com.airtable/mcp",
        title: "Airtable",
        line: "Read and update your tables",
        jobs: &["stock", "order", "inventory", "bookkeep", "data"],
    },
    ShelfApp {
        listing: "com.stripe/mcp",
        title: "Stripe",
        line: "Look up payments, customers and invoices",
        jobs: &["bookkeep", "invoice", "payment", "finance", "accounting"],
    },
    ShelfApp {
        listing: "net.todoist/mcp",
        title: "Todoist",
        line: "Add, sort and finish your to-dos",
        jobs: &["admin", "planning", "task", "schedul", "assistant"],
    },
    ShelfApp {
        listing: "com.wix/mcp",
        title: "Wix",
        line: "Look after your website, shop and bookings",
        jobs: &["website", "shop", "booking", "store", "order"],
    },
];

/// How many of them the page shows at once.
pub const SHELF_ROOM: usize = 6;

#[must_use]
pub fn on_shelf(listing: &str) -> Option<&'static ShelfApp> {
    SHELF.iter().find(|app| app.listing == listing)
}

/// Whether every word of `query` is in the app's name or its line.
#[must_use]
pub fn shelf_matches(app: &ShelfApp, query: &str) -> bool {
    let words = format!("{} {} {}", app.title, app.line, app.jobs.join(" ")).to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|term| words.contains(term))
}

/// Parts of a registry name that say nothing about who made the app.
const NOT_A_MAKER: [&str; 16] = [
    "com", "org", "net", "io", "ai", "app", "dev", "co", "id", "me", "xyz", "www", "api", "github",
    "mcp", "server",
];

/// `words` with a big first letter.
pub(crate) fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// An app's name without the words of our trade: "Canva MCP" is Canva, `com.notion/mcp` is
/// Notion, "MCP Server for Xendit" is Xendit. A title without them stays as its maker wrote it.
#[must_use]
pub fn plain_name(title: Option<&str>, listing: &str) -> String {
    if let Some(app) = on_shelf(listing) {
        return app.title.to_owned();
    }
    let (maker, slug) = listing.rsplit_once('/').unwrap_or(("", listing));
    let title = title.map(str::trim).filter(|title| !title.is_empty());
    let base = title.map_or_else(|| slug.replace(['-', '_', '.'], " "), str::to_owned);
    let bare = |word: &str| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let ours = |word: &str| matches!(bare(word).as_str(), "mcp" | "mcp-server" | "mcp-servers");
    let all: Vec<&str> = base.split_whitespace().collect();
    let mut kept = Vec::new();
    for (at, word) in all.iter().enumerate() {
        // "Server" is ours only beside "MCP": "Web Server Logs" keeps it.
        let beside =
            (at > 0 && ours(all[at - 1])) || all.get(at + 1).is_some_and(|next| ours(next));
        let server = matches!(bare(word).as_str(), "server" | "servers") && beside;
        if !ours(word) && !server {
            kept.push(*word);
        }
    }
    if kept.len() < all.len() && kept.first().is_some_and(|word| bare(word) == "for") {
        kept.remove(0);
    }
    let name = kept.join(" ");
    let name =
        name.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '(' | ')' | '+' | '!'));
    match (name.is_empty(), title.is_some()) {
        (false, true) => name.to_owned(),
        (false, false) => capital(name),
        (true, _) => {
            let part = maker
                .split(['.', '-'])
                .rfind(|part| !part.is_empty() && !NOT_A_MAKER.contains(part));
            capital(part.unwrap_or("app"))
        }
    }
}

/// Words of a name that fit any job.
const ANY_JOB: [&str; 5] = ["business", "google", "microsoft", "seller", "online"];

/// Whether an app suits a job, by the shelf's words or by its own name in the job: "Instagram"
/// for the teammate who does Instagram.
#[must_use]
pub fn fits(listing: &str, title: &str, job: &str) -> bool {
    let job = job.to_lowercase();
    let words: Vec<&str> = job
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if on_shelf(listing).is_some_and(|app| {
        app.jobs
            .iter()
            .any(|start| words.iter().any(|word| word.starts_with(start)))
    }) {
        return true;
    }
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 4 && !ANY_JOB.contains(word))
        .any(|word| words.contains(&word))
}

/// What a letter tile is filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    /// The app's own colour, as `#rrggbb`.
    Own(&'static str),
    /// One of [`QUIET_TINTS`].
    Quiet(&'static str),
}

/// The colours of an app nobody knows by its colour, by the names
/// `ui::shell::rail::project_avatar_fill` knows, and blue, the theme's own.
pub const QUIET_TINTS: [&str; 8] = [
    "blue", "cyan", "green", "orange", "pink", "purple", "red", "yellow",
];

/// Apps people know by their colour. Gmail, GitHub and Notion are not here: the kit has their
/// logos.
pub static KNOWN_TINTS: [(&str, &str); 32] = [
    ("airtable", "#fcb400"),
    ("buffer", "#168eea"),
    ("canva", "#00c4cc"),
    ("dropbox", "#0061ff"),
    ("facebook", "#1877f2"),
    ("gobiz", "#00aa13"),
    ("gojek", "#00aa13"),
    ("google calendar", "#4285f4"),
    ("google docs", "#4285f4"),
    ("google drive", "#1fa463"),
    ("google forms", "#7248b9"),
    ("google sheets", "#1fa463"),
    ("instagram", "#c13584"),
    ("lazada", "#0f146d"),
    ("linkedin", "#0a66c2"),
    ("mailchimp", "#ffe01b"),
    ("messenger", "#0084ff"),
    ("outlook", "#0078d4"),
    ("paypal", "#003087"),
    ("shopee", "#ee4d2d"),
    ("shopify", "#5e8e3e"),
    ("slack", "#4a154b"),
    ("stripe", "#635bff"),
    ("telegram", "#26a5e4"),
    ("todoist", "#e44332"),
    ("tokopedia", "#03ac0e"),
    ("trello", "#0c66e4"),
    ("whatsapp", "#25d366"),
    ("wix", "#116dff"),
    ("xendit", "#0a2540"),
    ("youtube", "#ff0000"),
    ("zapier", "#ff4f00"),
];

/// The colour of an app's letter tile: its own where people know it, else a quiet one that its
/// name always gets.
#[must_use]
pub fn tint(name: &str) -> Tint {
    let name = name.trim().to_lowercase();
    // Whole words: "WhatsApp Business" is WhatsApp, and "Canvas" is not Canva.
    let known = KNOWN_TINTS.iter().find(|(known, _)| {
        name.strip_prefix(known)
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    });
    if let Some(&(_, own)) = known {
        return Tint::Own(own);
    }
    let sum = name.bytes().fold(0_usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(usize::from(byte))
    });
    Tint::Quiet(QUIET_TINTS[sum % QUIET_TINTS.len()])
}

/// The letter on that tile. Google's apps have that of their own word, or a list of them would
/// be a row of G's.
#[must_use]
pub fn tile_letter(name: &str) -> String {
    let name = name.trim();
    let own = name.strip_prefix("Google ").map_or(name, str::trim_start);
    let first = own.chars().next().or_else(|| name.chars().next());
    first.map_or_else(|| "?".to_owned(), |ch| ch.to_uppercase().collect())
}

/// The one line for the apps the list leaves out. `more` when the search has pages it has not
/// read, so there can be others.
#[must_use]
pub fn hidden_line(hidden: u64, more: bool) -> String {
    let start = if more { "At least " } else { "" };
    let n = crate::settings::mcp_catalog::count(hidden);
    if hidden == 1 {
        format!("{start}1 more doesn't run on your computer.")
    } else {
        format!("{start}{n} more don't run on your computer.")
    }
}

/// A consent warning in plain words. Every warning has some: one this build does not know sends
/// the reader to the details.
#[must_use]
pub fn consent_words(warning: &str) -> &'static str {
    match warning {
        "runs-local-code" => "It runs a program on your computer. That program can do whatever you can do there.",
        "runs-inline-code" => "It starts with code that Troupe can't check. Let someone who knows code read the details before you connect.",
        "mounts-host-path" => "It can read and change the folders named here.",
        "mounts-sensitive-path" => "It asks for a folder that gives it control of your whole computer.",
        "sends-data-remote" => "It sends what it works with over the internet to the company that runs it.",
        "mutable-tag" => "Its maker can change what runs later, without telling you.",
        "deprecated" => "Its maker has stopped looking after it.",
        "from-file" => "Some of its settings came from a file. You didn't type them.",
        _ => "There is something about this app that Troupe can't put in plain words. Read the details before you connect.",
    }
}

/// The review opens by itself for these: the plain words are not enough to say yes.
#[must_use]
pub fn needs_details(warning: &str) -> bool {
    let plain = [
        "runs-local-code",
        "mounts-host-path",
        "sends-data-remote",
        "mutable-tag",
        "deprecated",
        "from-file",
    ];
    !plain.contains(&warning)
}

/// Why an app did not connect, and what to do next.
#[must_use]
pub fn failure_words(failure: &Failure) -> &'static str {
    let code = match failure {
        Failure::Unsupported(_) => return "This app can't run on your computer. Pick another one.",
        Failure::Save => return "Troupe couldn't save this app. Start over to try again.",
        Failure::Host(code) => code.as_str(),
    };
    match code {
        "MCP_PLAN_EXPIRED" => "This page was open too long, so Troupe let it go. Start over to connect the app.",
        "MCP_PLAN_CONSUMED" | "MCP_PLAN_NOT_FOUND" | "MCP_PLAN_WRONG_CALLER" => "Troupe lost its place, for example after a lost connection. Start over to connect the app.",
        "MCP_PLAN_MISMATCH" => "The app changed after you looked at it. Start over to look again.",
        "MCP_PLAN_LIMIT" => "Too many apps wait for a yes. Close the others, then start over.",
        "MCP_CATALOG_NOT_FOUND" => "This version of the app is gone. Search for it again to connect the new one.",
        "FORBIDDEN" => "This device can only watch, so it can't connect apps. Use your computer.",
        _ => "Troupe couldn't connect this app. Start over to try again.",
    }
}

/// "2 things", for what an app offers.
#[must_use]
pub fn things(count: usize) -> String {
    if count == 1 {
        "1 thing".to_owned()
    } else {
        format!("{count} things")
    }
}

/// What the first check of a new app found. `who` is a name, or "Your crew".
#[must_use]
pub fn probe_words(probe: &Probe, app: &str, who: &str) -> String {
    match probe {
        Probe::Connected(0) => "It works.".to_owned(),
        Probe::Connected(count) => format!("It works. {who} can do {} with it.", things(*count)),
        Probe::SignInRequired => format!("One more step: sign in to {app}."),
        Probe::Disconnected(_) => {
            format!("{app} does not answer yet. Try again in a minute, from its card.")
        }
    }
}

#[cfg(test)]
#[path = "crew_apps_tests.rs"]
mod tests;
