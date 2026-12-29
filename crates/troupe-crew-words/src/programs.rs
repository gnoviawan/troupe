//! Which files run something when a computer opens them. The host says of a file under an answer that it
//! is a program, and the app keeps itself and the computer's own apps from opening one, so both ask here.

/// The endings, in small letters.
const ENDINGS: &[&str] = &[
    "app", "apk", "appimage", "bash", "bat", "bin", "cmd", "com", "command", "cpl", "deb", "desktop", "dmg", "exe", "fish", "hta",
    "ipa", "jar", "js", "jse", "lnk", "msi", "msix", "pif", "pkg", "ps1", "py", "pyw", "reg", "rpm", "run", "scr", "sh", "tool", "url",
    "vbe", "vbs", "wsf", "wsh", "zsh",
];

/// Whether a file that ends in `ending` is one: small letters, without the dot.
#[must_use]
pub fn is_program(ending: &str) -> bool {
    ENDINGS.contains(&ending)
}

#[cfg(test)]
#[path = "programs_tests.rs"]
mod tests;
