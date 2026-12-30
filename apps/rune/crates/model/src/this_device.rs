//! This device's name (build contract 2026-12-18, data shape 4; React `describeThisDevice`):
//! "Chrome on Windows", "Safari on iPhone", "Rune on Windows". A client sends it as the device
//! name when it enrolls, so the owner's device list says what each device is. Records already
//! enrolled keep their names. `src/shared/remote-access/this-device-vectors.json` holds the cases
//! both clients replay.

/// The operating system, first match wins: `(any of these, name)`.
const OS: &[(&[&str], &str)] = &[
    (&["iphone", "ipod"], "iPhone"),
    (&["ipad"], "iPad"),
    (&["android"], "Android"),
    (&["cros"], "ChromeOS"),
    (&["windows", "win32", "win64"], "Windows"),
    (&["mac os", "macintosh", "macos", "darwin"], "Mac"),
    (&["linux", "x11"], "Linux"),
];

/// The browser, first match wins: `(any of these, name)`.
const BROWSER: &[(&[&str], &str)] = &[
    (&["edg/", "edga/", "edgios/"], "Edge"),
    (&["opr/", "opera"], "Opera"),
    (&["samsungbrowser/"], "Samsung Internet"),
    (&["firefox/", "fxios/"], "Firefox"),
    (&["crios/", "chrome/", "chromium/"], "Chrome"),
    (&["safari/"], "Safari"),
];

fn first_match(input: &str, rules: &[(&[&str], &'static str)]) -> Option<&'static str> {
    rules.iter().find(|(needles, _)| needles.iter().any(|needle| input.contains(needle))).map(|(_, name)| *name)
}

/// "{name} on {os}" from a browser's user agent (`app` `None`) or a native client's platform
/// (`app` its name, such as `Some("Rune")`). Without an OS the name alone; without a name
/// "Browser on {os}"; with neither, "Browser".
#[must_use]
pub fn describe_this_device(user_agent_or_platform: &str, app: Option<&str>) -> String {
    let input = user_agent_or_platform.to_lowercase();
    let os = first_match(&input, OS).or_else(|| (input.trim() == "ios").then_some("iPhone"));
    let name = app.or_else(|| first_match(&input, BROWSER));
    match (name, os) {
        (Some(name), Some(os)) => format!("{name} on {os}"),
        (Some(name), None) => name.to_owned(),
        (None, Some(os)) => format!("Browser on {os}"),
        (None, None) => "Browser".to_owned(),
    }
}

#[cfg(test)]
#[path = "this_device_tests.rs"]
mod tests;
