//! A file link in a chat reply, resolved the way React's `file-path-links.ts` does: the link
//! may only name a file under the chat's folder or its project's root, and only a path the
//! host confirms is a file opens.
//!
//! [`candidates`] is `buildResolutionCandidates` over `getAllowedRoots`: a relative link joins
//! each root in turn (the chat's folder first), a `..` that climbs out of the root drops that
//! root, and an absolute link survives only inside one of them. [`Probe`] then walks the
//! candidates with `GET /fs/info`, falling back to `GET /fs/read` when the host refuses the
//! info route (`FORBIDDEN`), as `resolveFilePathCandidate` does.

/// Why a link did not open (`FilePathResolutionResult`'s reasons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Neither the chat nor its project has a folder.
    MissingContext,
    /// No allowed root holds the path.
    NotFound,
    /// The path is a folder.
    NotFile,
}

/// The toast React shows for `failure` (`getErrorMessage`).
#[must_use]
pub fn message(raw: &str, failure: Failure) -> String {
    let candidate = extract_candidate(raw);
    match failure {
        Failure::MissingContext => {
            format!("No project or working directory found; set a project/cwd to open paths: {candidate}")
        }
        Failure::NotFile => format!("Path is a directory, not a file: {candidate}"),
        Failure::NotFound => format!("File not found: {candidate}"),
    }
}

const WRAPPERS: [(char, char); 5] = [('`', '`'), ('"', '"'), ('\'', '\''), ('(', ')'), ('[', ']')];

/// `trimWrappedPath`: one layer of quotes, brackets or backticks off.
fn trim_wrapped(value: &str) -> &str {
    let value = value.trim();
    for (open, close) in WRAPPERS {
        if value.len() >= 2 && value.starts_with(open) && value.ends_with(close) {
            return value[1..value.len() - 1].trim();
        }
    }
    value
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `stripLinePosition`: drops a `:line[:col]` or `#L12[C3][-L20[C4]]` suffix.
#[must_use]
pub fn strip_line_position(value: &str) -> &str {
    if let Some(hash) = value.rfind('#') {
        let frag = &value[hash + 1..];
        if is_line_fragment(frag) {
            return &value[..hash];
        }
    }
    let mut end = value.len();
    for _ in 0..2 {
        match value[..end].rfind(':') {
            Some(i) if all_digits(&value[i + 1..end]) => end = i,
            _ => break,
        }
    }
    // `:col` without a `:line` before it is a `:line` alone; either way at most two parts go.
    &value[..end]
}

fn is_line_fragment(frag: &str) -> bool {
    fn line_col(s: &str, optional_l: bool) -> Option<&str> {
        let s = match s.strip_prefix(['L', 'l']) {
            Some(rest) => rest,
            None if optional_l => s,
            None => return None,
        };
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let mut rest = &s[digits..];
        if let Some(col) = rest.strip_prefix(['C', 'c']) {
            let n = col.bytes().take_while(u8::is_ascii_digit).count();
            if n == 0 {
                return None;
            }
            rest = &col[n..];
        }
        Some(rest)
    }
    let Some(rest) = line_col(frag, false) else { return false };
    if rest.is_empty() {
        return true;
    }
    rest.strip_prefix('-').and_then(|r| line_col(r, true)).is_some_and(str::is_empty)
}

/// `extractPathCandidate`: the path a raw link names.
#[must_use]
pub fn extract_candidate(raw: &str) -> &str {
    strip_line_position(trim_wrapped(raw))
}

/// `parseLinePosition`: the line a raw link asks for (`a.rs:12:3`, `a.rs#L12-L20`).
#[must_use]
pub fn line(raw: &str) -> Option<usize> {
    let value = trim_wrapped(raw);
    let suffix = value[strip_line_position(value).len()..].trim_start_matches([':', '#', 'L', 'l']);
    let digits = suffix.bytes().take_while(u8::is_ascii_digit).count();
    suffix[..digits].parse().ok().filter(|line| *line > 0)
}

/// `localLinkPath`: the local path the target of a Markdown link names, with the line of an
/// `#L12` fragment as `:12`. None for what stays an ordinary link: another scheme (`tel:123`
/// too), an `#anchor`, a remote share, and escapes that don't decode.
#[must_use]
pub fn local_link_path(url: &str) -> Option<String> {
    let url = crate::js_trim(url);
    let (target, fragment) = url.split_once('#').unwrap_or((url, ""));
    let target = target.split('?').next().unwrap_or(target);
    let path = if target.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:")) {
        file_url_path(&target[5..])?
    } else {
        let path = percent_decode(target)?;
        let drive = path.len() > 2 && is_drive(&path.replace('\\', "/"));
        if is_share(&path) || (!drive && !is_file_and_line(&path) && has_scheme(&path)) {
            return None;
        }
        path
    };
    if path.is_empty() || path.contains(|c: char| c.is_ascii_control()) {
        return None;
    }
    // A line in the path itself wins.
    let colon = path.rfind(':').is_some_and(|at| all_digits(&path[at + 1..]));
    if colon || !is_line_fragment(fragment) {
        return Some(path);
    }
    let digits: String = fragment[1..].chars().take_while(char::is_ascii_digit).collect();
    Some(format!("{path}:{digits}"))
}

/// The path of a `file:` URL on this machine (`fileUrlPath`); `rest` follows the scheme.
fn file_url_path(rest: &str) -> Option<String> {
    let rest = match rest.strip_prefix("//") {
        Some(after) => {
            let at = after.find('/').unwrap_or(after.len());
            if at > 0 && !after[..at].eq_ignore_ascii_case("localhost") {
                return None;
            }
            &after[at..]
        }
        None => rest,
    };
    let path = percent_decode(rest)?;
    if !path.starts_with('/') || path == "/" || is_share(&path) {
        return None;
    }
    let drive = path.as_bytes()[1].is_ascii_alphabetic() && path.as_bytes().get(2) == Some(&b':');
    Some(if drive { path[1..].to_owned() } else { path })
}

fn is_share(path: &str) -> bool {
    let mut chars = path.chars();
    let mut slash = || chars.next().is_some_and(|c| matches!(c, '/' | '\\'));
    slash() && slash()
}

/// `name.ext:42[:7]`. Without the extension it is a scheme and its number, like `tel:123`.
fn is_file_and_line(path: &str) -> bool {
    let name = strip_line_position(path);
    name.len() < path.len()
        && !name.contains([':', '/', '\\'])
        && name.rsplit_once('.').is_some_and(|(_, extension)| !extension.is_empty())
}

fn has_scheme(path: &str) -> bool {
    path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

/// `decodeURIComponent`; None where it throws.
fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut hex = || bytes.next().and_then(|b| char::from(b).to_digit(16));
        let (high, low) = (hex()?, hex()?);
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).ok()
}

fn normalize(value: &str) -> String {
    let value = value.replace('\\', "/");
    let collapse = |s: &str| {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            if !(ch == '/' && out.ends_with('/')) {
                out.push(ch);
            }
        }
        out
    };
    match value.strip_prefix("//") {
        Some(rest) => format!("//{}", collapse(rest)),
        None => collapse(&value),
    }
}

fn is_drive(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/'
}

fn is_absolute(value: &str) -> bool {
    let value = value.replace('\\', "/");
    value.starts_with('/') || is_drive(&value)
}

fn join(base: &str, candidate: &str) -> String {
    let base = base.replace('\\', "/");
    let candidate = candidate.replace('\\', "/");
    normalize(&format!("{}/{}", base.trim_end_matches('/'), candidate.trim_start_matches('/')))
}

/// `canonicalizeAbsolutePath`: `.` and `..` folded; `None` for a relative path or a `..` above
/// the filesystem root.
fn canonical(value: &str) -> Option<String> {
    let normalized = normalize(value);
    let (root, remainder) = if is_drive(&normalized) {
        (format!("{}/", &normalized[..2]), normalized[3..].to_owned())
    } else if let Some(rest) = normalized.strip_prefix("//") {
        let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() < 2 {
            return None;
        }
        (format!("//{}/{}", segments[0], segments[1]), segments[2..].join("/"))
    } else if let Some(rest) = normalized.strip_prefix('/') {
        ("/".to_owned(), rest.to_owned())
    } else {
        return None;
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in remainder.split('/').filter(|s| !s.is_empty()) {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let joined = parts.join("/");
    Some(if joined.is_empty() {
        root
    } else if root == "/" {
        format!("/{joined}")
    } else {
        normalize(&format!("{root}/{joined}"))
    })
}

/// `isPathWithinRoot`: case-insensitive for drive letters and UNC shares.
fn within(path: &str, root: &str) -> bool {
    let fold = is_drive(path) || is_drive(root) || path.starts_with("//") || root.starts_with("//");
    let (path, root) = if fold { (path.to_lowercase(), root.to_lowercase()) } else { (path.to_owned(), root.to_owned()) };
    if path == root {
        return true;
    }
    if root == "/" {
        return path.starts_with('/');
    }
    path.starts_with(&format!("{root}/"))
}

/// The absolute paths a link may name, in the order to try them: the chat's folder (`cwd`)
/// first, then the project's root. A link that escapes both, or names a folder by its trailing
/// slash, fails here without asking the host.
pub fn candidates(raw: &str, cwd: Option<&str>, project_root: Option<&str>) -> Result<Vec<String>, Failure> {
    let candidate = extract_candidate(raw);
    if candidate.ends_with('/') || candidate.ends_with('\\') {
        return Err(Failure::NotFile);
    }
    let mut roots: Vec<String> = Vec::new();
    for root in [cwd, project_root].into_iter().flatten().filter(|r| !r.trim().is_empty()) {
        if let Some(root) = canonical(root)
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    if roots.is_empty() {
        return Err(Failure::MissingContext);
    }
    let paths: Vec<String> = if is_absolute(candidate) {
        canonical(candidate).filter(|abs| roots.iter().any(|r| within(abs, r))).into_iter().collect()
    } else {
        let mut paths = Vec::new();
        for root in &roots {
            if let Some(resolved) = canonical(&join(root, candidate))
                && within(&resolved, root)
                && !paths.contains(&resolved)
            {
                paths.push(resolved);
            }
        }
        paths
    };
    if paths.is_empty() { Err(Failure::NotFound) } else { Ok(paths) }
}

/// What the host said about one candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// `/fs/info` read it as a file.
    File,
    /// `/fs/info` read it as a folder.
    Folder,
    /// `/fs/info` refused with `FORBIDDEN` (a remote peer): verify by reading it.
    Forbidden,
    /// `/fs/info` failed otherwise (most often: no such path).
    Missing,
    /// `/fs/read` returned the file.
    ReadOk,
    /// `/fs/read` failed because the path is a folder.
    ReadFolder,
    /// `/fs/read` failed because the path does not exist.
    ReadMissing,
    /// `/fs/read` failed for another reason: the file is there but unreadable, so it opens
    /// and the editor shows the real error rather than a different root's file.
    ReadOther,
}

/// The next thing a [`Probe`] needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `GET /fs/info?path=`.
    Info(String),
    /// `GET /fs/read?path=`.
    Read(String),
    /// Open this file.
    Open(String),
    /// Nothing to open.
    Fail(Failure),
}

/// Walks the candidates one host answer at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    paths: Vec<String>,
    index: usize,
    saw_folder: bool,
    /// The last step was a `/fs/read` (after a refused `/fs/info`).
    reading: bool,
}

impl Probe {
    /// The probe and its first step.
    #[must_use]
    pub fn start(paths: Vec<String>) -> (Self, Step) {
        let probe = Self { paths, index: 0, saw_folder: false, reading: false };
        let step = probe.current();
        (probe, step)
    }

    fn current(&self) -> Step {
        match self.paths.get(self.index) {
            Some(path) => Step::Info(path.clone()),
            None => Step::Fail(if self.saw_folder { Failure::NotFile } else { Failure::NotFound }),
        }
    }

    /// The candidate the last step asked about.
    #[must_use]
    pub fn path(&self) -> Option<&str> {
        self.paths.get(self.index).map(String::as_str)
    }

    /// Whether the step waiting on the host is a `/fs/read`.
    #[must_use]
    pub fn reading(&self) -> bool {
        self.reading
    }

    /// The host's answer for the current candidate; the next step.
    pub fn answer(&mut self, answer: Answer) -> Step {
        let Some(path) = self.paths.get(self.index).cloned() else { return self.current() };
        self.reading = false;
        match answer {
            Answer::File | Answer::ReadOk | Answer::ReadOther => return Step::Open(path),
            Answer::Forbidden => {
                self.reading = true;
                return Step::Read(path);
            }
            Answer::Folder | Answer::ReadFolder => self.saw_folder = true,
            Answer::Missing | Answer::ReadMissing => {}
        }
        self.index += 1;
        self.current()
    }
}

/// Reads a failed `/fs/read` message as React's `MISSING_PATH_ERROR_REGEX` and directory check.
#[must_use]
pub fn read_failure(message: &str) -> Answer {
    let lower = message.to_lowercase();
    if lower.contains("cannot read a directory") {
        Answer::ReadFolder
    } else if lower.contains("no such file")
        || lower.contains("cannot find the file")
        || lower.contains("cannot find the path")
        || lower.contains("the system cannot find")
    {
        Answer::ReadMissing
    } else {
        Answer::ReadOther
    }
}

#[cfg(test)]
#[path = "file_links_tests.rs"]
mod tests;
