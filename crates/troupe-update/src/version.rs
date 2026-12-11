//! Version comparison with full SemVer 2.0 prerelease precedence, shared by the server
//! self-update, the classic app's Rune handoff and Rune's own updater.

use std::cmp::Ordering;

#[derive(Debug)]
struct ParsedSemver {
    core: [u64; 3],
    prerelease: Vec<String>,
}

/// Normalize a version for comparison: trim, strip a leading `v`, drop build
/// metadata (`+...`). The prerelease segment (`-rc.1`, `-nightly.*`) is
/// preserved so prerelease precedence is honored across channels.
pub fn normalize_version(version: &str) -> String {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    // A leading `v`/`V` is already stripped above; drop build metadata only.
    trimmed.split('+').next().unwrap_or(trimmed).to_owned()
}

fn parse_semver(version: &str) -> ParsedSemver {
    let (core_str, pre_str) = match version.find('-') {
        Some(idx) => (&version[..idx], &version[idx + 1..]),
        None => (version, ""),
    };
    let mut core = [0u64; 3];
    for (idx, part) in core_str.split('.').take(3).enumerate() {
        core[idx] = part.parse::<u64>().unwrap_or(0);
    }
    let prerelease = if pre_str.is_empty() {
        Vec::new()
    } else {
        pre_str.split('.').map(String::from).collect()
    };
    ParsedSemver { core, prerelease }
}

fn is_numeric_identifier(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

/// Compare two prerelease identifier lists per SemVer 2.0 precedence.
fn compare_prerelease(a: &[String], b: &[String]) -> Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        match (a.get(i), b.get(i)) {
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let x_num = is_numeric_identifier(x);
                let y_num = is_numeric_identifier(y);
                match (x_num, y_num) {
                    (true, true) => {
                        let xi: u64 = x.parse().unwrap_or(0);
                        let yi: u64 = y.parse().unwrap_or(0);
                        match xi.cmp(&yi) {
                            Ordering::Equal => continue,
                            other => return other,
                        }
                    }
                    // Numeric identifiers always precede alphanumeric ones.
                    (true, false) => return Ordering::Less,
                    (false, true) => return Ordering::Greater,
                    (false, false) => match x.cmp(y) {
                        Ordering::Equal => continue,
                        other => return other,
                    },
                }
            }
            (None, None) => break,
        }
    }
    Ordering::Equal
}

/// Compare two versions with full SemVer 2.0 prerelease precedence.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa = parse_semver(&normalize_version(a));
    let pb = parse_semver(&normalize_version(b));

    for i in 0..3 {
        match pa.core[i].cmp(&pb.core[i]) {
            Ordering::Equal => continue,
            other => return other,
        }
    }

    let a_has = !pa.prerelease.is_empty();
    let b_has = !pb.prerelease.is_empty();
    match (a_has, b_has) {
        (false, false) => Ordering::Equal,
        // A release (no prerelease) is greater than any prerelease.
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        (true, true) => compare_prerelease(&pa.prerelease, &pb.prerelease),
    }
}

/// True when `manifest_version` is strictly greater than `current_version`
/// (SemVer prerelease precedence).
pub fn is_newer(manifest_version: &str, current_version: &str) -> bool {
    compare_versions(manifest_version, current_version) == Ordering::Greater
}
