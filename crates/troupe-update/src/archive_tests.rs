//! The Rune archive checks: manifest parse and asset checks, the platform key, the size,
//! sha256 and signature refusals, the install and the unpacker's refusals. The fixtures are
//! signed with a throwaway key (`fixtures/test.key.pub`) whose secret key is not kept.

use std::fs;

use sha2::{Digest, Sha256};

use crate::archive::{self, Asset, Installed, Manifest};

const TEST_PUBKEY: &str = include_str!("../fixtures/test.key.pub");

fn key() -> minisign_verify::PublicKey {
    crate::resolve_public_key(TEST_PUBKEY).expect("test key")
}

fn archive_fixture() -> (&'static [u8], &'static str, &'static str) {
    if cfg!(windows) {
        (
            include_bytes!("../fixtures/good.zip"),
            include_str!("../fixtures/good.zip.sig"),
            "zip",
        )
    } else {
        (
            include_bytes!("../fixtures/good.tar.gz"),
            include_str!("../fixtures/good.tar.gz.sig"),
            "tar.gz",
        )
    }
}

fn platform() -> &'static str {
    archive::platform_key().unwrap_or("linux-x64")
}

fn asset_for(version: &str, bytes: &[u8], signature: &str, ext: &str) -> Asset {
    let platform = platform();
    Asset {
        file: format!("troupe-rune-{version}-{platform}.{ext}"),
        url: format!("https://github.com/gnoviawan/troupe/releases/download/nightly/troupe-rune-{version}-{platform}.{ext}"),
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size: bytes.len() as u64,
        signature: signature.to_owned(),
    }
}

fn manifest_json(version: &str, asset: &Asset) -> String {
    serde_json::json!({
        "schema": 1,
        "version": version,
        "pub_date": "2026-12-03T00:00:00Z",
        "platforms": { platform(): {
            "file": asset.file, "url": asset.url, "sha256": asset.sha256,
            "size": asset.size, "signature": asset.signature,
        }},
    })
    .to_string()
}

#[test]
fn a_manifest_parses_and_names_this_platform_asset() {
    let (bytes, sig, ext) = archive_fixture();
    let asset = asset_for("0.6.130", bytes, sig, ext);
    let manifest: Manifest = serde_json::from_str(&manifest_json("0.6.130", &asset)).unwrap();
    assert_eq!(manifest.version, "0.6.130");
    let got = manifest.asset(platform()).unwrap();
    assert_eq!(got.size, bytes.len() as u64);
    assert!(manifest.asset("plan9-x64").is_err());
}

#[test]
fn a_manifest_with_a_wrong_schema_or_file_is_refused() {
    let (bytes, sig, ext) = archive_fixture();
    let asset = asset_for("0.6.130", bytes, sig, ext);
    let mut manifest: Manifest = serde_json::from_str(&manifest_json("0.6.130", &asset)).unwrap();
    manifest.schema = 2;
    assert!(manifest.asset(platform()).is_err());
    manifest.schema = 1;
    manifest.version = "../0.6.130".into();
    assert!(manifest.asset(platform()).is_err());
    manifest.version = "0.6.131".into();
    assert!(format!("{:#}", manifest.asset(platform()).unwrap_err()).contains("unexpected"));
}

#[test]
fn the_platform_key_matches_the_published_targets() {
    let expected = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("macos", "aarch64") => Some("macos-aarch64"),
        ("macos", "x86_64") => Some("macos-x64"),
        _ => None,
    };
    assert_eq!(archive::platform_key(), expected);
    assert_eq!(
        archive::archive_name("1.2.3", "windows-x64"),
        "troupe-rune-1.2.3-windows-x64.zip"
    );
    assert_eq!(
        archive::archive_name("1.2.3", "linux-x64"),
        "troupe-rune-1.2.3-linux-x64.tar.gz"
    );
    assert_eq!(
        archive::archive_name("1.2.3", "macos-aarch64"),
        "troupe-rune-1.2.3-macos-aarch64.tar.gz"
    );
}

#[test]
fn verify_refuses_a_bad_signature_sha256_or_size() {
    let (bytes, sig, ext) = archive_fixture();
    let good = asset_for("9.9.1", bytes, sig, ext);
    archive::verify(bytes, &good, &key()).unwrap();

    let wrong_sig = if cfg!(windows) {
        include_str!("../fixtures/good.tar.gz.sig")
    } else {
        include_str!("../fixtures/good.zip.sig")
    };
    let bad_sig = asset_for("9.9.1", bytes, wrong_sig, ext);
    assert!(format!(
        "{:#}",
        archive::verify(bytes, &bad_sig, &key()).unwrap_err()
    )
    .contains("signature"));

    let mut bad_size = good.clone();
    bad_size.size += 1;
    assert!(format!(
        "{:#}",
        archive::verify(bytes, &bad_size, &key()).unwrap_err()
    )
    .contains("bytes"));

    let mut tampered = bytes.to_vec();
    tampered[10] ^= 0xff;
    assert!(format!(
        "{:#}",
        archive::verify(&tampered, &good, &key()).unwrap_err()
    )
    .contains("sha256"));
}

#[test]
fn a_signature_failure_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rune");
    let (bytes, _, ext) = archive_fixture();
    let wrong_sig = if cfg!(windows) {
        include_str!("../fixtures/good.tar.gz.sig")
    } else {
        include_str!("../fixtures/good.zip.sig")
    };
    let asset = asset_for("9.9.2", bytes, wrong_sig, ext);
    assert!(archive::install(&root, "9.9.2", &asset, bytes, &key()).is_err());
    assert!(!root.join("9.9.2").exists());
    assert!(archive::installed_versions(&root).is_empty());
}

#[test]
fn installs_a_signed_archive_once_and_lists_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rune");
    let (bytes, sig, ext) = archive_fixture();
    for v in ["9.9.1", "9.10.0", "9.11.0"] {
        let asset = asset_for(v, bytes, sig, ext);
        assert_eq!(
            archive::install(&root, v, &asset, bytes, &key()).unwrap(),
            Installed::New
        );
    }
    let asset = asset_for("9.9.1", bytes, sig, ext);
    assert_eq!(
        archive::install(&root, "9.9.1", &asset, b"x", &key()).unwrap(),
        Installed::Already
    );
    assert_eq!(
        archive::installed_versions(&root),
        vec!["9.11.0".to_owned(), "9.10.0".to_owned(), "9.9.1".to_owned()]
    );
    // The kept version and the newer one (an update waiting for the next start) stay.
    archive::remove_older_versions(&root, "9.10.0");
    assert_eq!(
        archive::installed_versions(&root),
        vec!["9.11.0".to_owned(), "9.10.0".to_owned()]
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn the_unpacker_refuses_traversal_and_links() {
    for fixture in [
        &include_bytes!("../fixtures/traversal.tar.gz")[..],
        &include_bytes!("../fixtures/symlink.tar.gz")[..],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let err = format!(
            "{:#}",
            archive::unpack(fixture, false, dir.path()).unwrap_err()
        );
        assert!(
            err.contains("outside its root") || err.contains("not a regular file"),
            "{err}"
        );
    }
}

#[test]
fn versions_are_plain_semver() {
    for ok in ["0.6.117", "1.2.3-nightly.20261203.1.gabc", "10.0.0-rc.1"] {
        assert!(archive::is_version(ok), "{ok}");
    }
    for bad in [
        "../1.2.3",
        "1.2",
        "1.2.3/..",
        "1.2.3-..",
        "1.2.3-a/b",
        "",
        "1.2.3-",
    ] {
        assert!(!archive::is_version(bad), "{bad}");
    }
}

#[test]
fn only_project_origins_are_accepted() {
    assert!(crate::validate_binary_url(
        "https://github.com/gnoviawan/troupe/releases/download/nightly/a.tar.gz"
    )
    .is_ok());
    assert!(crate::validate_binary_url("https://example.com/a.tar.gz").is_err());
    assert!(
        crate::validate_binary_url("https://github.com/gnoviawan/troupe/../evil/a.tar.gz").is_err()
    );
}

#[cfg(unix)]
#[test]
fn a_deflated_zip_unpacks() {
    use std::io::Write as _;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("troupe-rune", opts).unwrap();
        w.write_all(&b"rune ".repeat(1000)).unwrap();
        w.start_file("VERSION", opts).unwrap();
        w.write_all(b"9.9.1\n").unwrap();
        w.finish().unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    archive::unpack(buf.get_ref(), true, dir.path()).unwrap();
    assert_eq!(fs::read(dir.path().join("troupe-rune")).unwrap().len(), 5000);
}

#[test]
fn the_manifest_url_pins_stable_to_the_shell_version_and_nightly_to_the_moving_release() {
    use archive::{rune_manifest_url, Channel};
    assert_eq!(
        rune_manifest_url(Channel::Stable, "0.8.0"),
        "https://github.com/gnoviawan/troupe/releases/download/v0.8.0/rune-stable.json"
    );
    assert_eq!(
        rune_manifest_url(Channel::Nightly, "0.8.3"),
        "https://github.com/gnoviawan/troupe/releases/download/nightly/rune-nightly.json"
    );
}

#[test]
fn only_nightly_reads_as_the_nightly_channel() {
    use archive::Channel;
    assert_eq!(Channel::parse(Some("nightly")), Channel::Nightly);
    assert_eq!(Channel::parse(Some(" Nightly ")), Channel::Nightly);
    assert_eq!(Channel::parse(Some("stable")), Channel::Stable);
    assert_eq!(Channel::parse(Some("insider")), Channel::Stable);
    assert_eq!(Channel::parse(Some("beta")), Channel::Stable);
    assert_eq!(Channel::parse(None), Channel::Stable);
}

#[test]
fn a_manifest_reads_its_default_client_and_older_ones_have_none() {
    let (bytes, sig, ext) = archive_fixture();
    let asset = asset_for("0.8.0", bytes, sig, ext);
    let plain: Manifest = serde_json::from_str(&manifest_json("0.8.0", &asset)).unwrap();
    assert_eq!(plain.default_client, None);
    let mut value: serde_json::Value =
        serde_json::from_str(&manifest_json("0.8.0", &asset)).unwrap();
    value["defaultClient"] = "react".into();
    let killed: Manifest = serde_json::from_value(value).unwrap();
    assert_eq!(killed.default_client.as_deref(), Some("react"));
    // The schema is unchanged: the field is optional and the asset still checks out.
    assert!(killed.asset(platform()).is_ok());
}
