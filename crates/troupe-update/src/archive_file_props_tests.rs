//! Differential properties for checking and unpacking an update archive from a file (#3012,
//! P1.3am), from c1ab0d98d (#2794): Rune's updater held the whole archive in memory under a
//! total-time limit, so a slow 116 MB download failed. The archive now streams to a temp file,
//! and `verify_file` and `unpack_file` read it from there in 64 KiB chunks. Each must reach the
//! same verdict as the in-memory `verify` and `unpack` they replace:
//! - `verify_file`: archives up to about three read chunks long, against a manifest whose size
//!   is sometimes off and whose sha256 is sometimes wrong, uppercased or padded with
//!   whitespace. Archives are the signed fixture, random bytes signed with a throwaway key made
//!   for the run (so a good signature spans chunks too), or random bytes under a signature
//!   that doesn't match.
//! - `unpack_file`: random tar.gz or zip archives with allowed, unexpected, nested, `./` and
//!   repeated names, sometimes cut short. Some bodies don't compress, so archives run past one
//!   64 KiB read. Tar names are written into the header as given, since
//!   the tar builder would strip a leading `./`. Both paths must agree on the result and leave the
//!   same files. A model fixes the expected result as well, so a bug both paths share still
//!   fails.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::sync::OnceLock;

use proptest::prelude::*;
use proptest::sample::select;
use sha2::{Digest, Sha256};

use crate::archive::{self, Asset};

const TEST_PUBKEY: &str = include_str!("../fixtures/test.key.pub");
const SIGNED: &[u8] = include_bytes!("../fixtures/good.tar.gz");
const SIGNATURE: &str = include_str!("../fixtures/good.tar.gz.sig");

fn key() -> minisign_verify::PublicKey {
    crate::resolve_public_key(TEST_PUBKEY).expect("test key")
}

/// A throwaway Ed25519 keypair made once per run, so archives past one read chunk can be signed:
/// the fixtures' secret key is not kept.
fn fresh() -> &'static (minisign::SecretKey, String) {
    static FRESH: OnceLock<(minisign::SecretKey, String)> = OnceLock::new();
    FRESH.get_or_init(|| {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .expect("a keypair");
        (pair.sk, pair.pk.to_base64())
    })
}

/// `len` bytes that don't compress, from `seed` (xorshift64).
fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// An error and its whole context chain, or `ok`.
fn verdict(result: anyhow::Result<()>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(e) => format!("{e:#}"),
    }
}

/// How the manifest's sha256 is written.
#[derive(Clone, Copy, Debug)]
enum Sha {
    Exact,
    Upper,
    Padded,
    /// One hex digit changed.
    Wrong(usize),
}

/// An archive with the signature and key its manifest carries, and whether that signature is
/// good for its bytes.
struct Signed {
    bytes: Vec<u8>,
    signature: String,
    key: minisign_verify::PublicKey,
    good: bool,
}

/// The signed fixture; random bytes up to about three 64 KiB chunks signed with the throwaway
/// key; or random bytes under the fixture's signature, which never verify.
fn archive(kind: u8, len: usize, seed: u64) -> Signed {
    match kind % 3 {
        0 => Signed {
            bytes: SIGNED.to_vec(),
            signature: SIGNATURE.to_owned(),
            key: key(),
            good: true,
        },
        1 => {
            let bytes = noise(len, seed);
            let (sk, pk) = fresh();
            let signature = minisign::sign(None, sk, &bytes[..], None, None)
                .expect("a signature")
                .to_string();
            let key = minisign_verify::PublicKey::from_base64(pk).expect("the throwaway key");
            Signed {
                bytes,
                signature,
                key,
                good: true,
            }
        }
        _ => Signed {
            bytes: noise(len, seed),
            signature: SIGNATURE.to_owned(),
            key: key(),
            good: false,
        },
    }
}

fn sha_form() -> impl Strategy<Value = Sha> {
    prop_oneof![
        Just(Sha::Exact),
        Just(Sha::Upper),
        Just(Sha::Padded),
        (0usize..64).prop_map(Sha::Wrong),
    ]
}

fn asset_for(bytes: &[u8], signature: &str, size_off: i8, sha: Sha) -> Asset {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha256 = match sha {
        Sha::Exact => hex,
        Sha::Upper => hex.to_ascii_uppercase(),
        Sha::Padded => format!(" \t{hex}\n"),
        Sha::Wrong(i) => {
            let mut digits = hex.into_bytes();
            digits[i] = if digits[i] == b'0' { b'1' } else { b'0' };
            String::from_utf8(digits).expect("hex")
        }
    };
    Asset {
        file: "troupe-rune-9.9.9-linux-x64.tar.gz".to_owned(),
        url: "https://github.com/gnoviawan/troupe/releases/download/nightly/a.tar.gz".to_owned(),
        sha256,
        size: (bytes.len() as i64 + i64::from(size_off)).max(0) as u64,
        signature: signature.to_owned(),
    }
}

/// An archive entry: its name, the name it unpacks as when allowed, and its bytes.
type Entry = ((&'static str, Option<&'static str>), Vec<u8>);

/// An entry name an archive may carry, and the name it unpacks as when it is allowed. Allowed
/// names come up four times as often, so whole valid archives and repeats of an allowed name
/// are common.
fn entry_name() -> impl Strategy<Value = (&'static str, Option<&'static str>)> {
    let allowed = select(
        &[
            ("troupe-rune", Some("troupe-rune")),
            ("troupe-server", Some("troupe-server")),
            ("VERSION", Some("VERSION")),
            ("./troupe-rune", Some("troupe-rune")),
            ("./VERSION", Some("VERSION")),
        ][..],
    );
    let refused = select(
        &[
            ("notes.txt", None),
            ("bin/troupe-rune", None),
            ("troupe-rune.exe", None),
        ][..],
    );
    prop_oneof![4 => allowed, 1 => refused]
}

fn entry_body() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => proptest::collection::vec(any::<u8>(), 0..64),
        1 => (0usize..150_000, any::<u8>())
            .prop_map(|(len, b)| (0..len).map(|i| (i % 251) as u8 ^ b).collect()),
        // Bodies that don't compress, so the archive itself runs past one 64 KiB read.
        1 => (0usize..70_000, any::<u64>()).prop_map(|(len, seed)| noise(len, seed)),
    ]
}

/// A tar.gz, or a zip when `zip`, holding `entries` in order.
fn build(entries: &[Entry], zip: bool) -> Vec<u8> {
    if zip {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for ((name, _), body) in entries {
            w.start_file(*name, opts).expect("zip entry");
            w.write_all(body).expect("zip body");
        }
        w.finish().expect("zip");
        buf.into_inner()
    } else {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for ((name, _), body) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(tar::EntryType::Regular);
            // The name goes into the header as written: `set_path` would strip a leading `./`,
            // which other tar writers keep.
            header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            header.set_cksum();
            tar.append(&header, &body[..]).expect("tar entry");
        }
        tar.into_inner().expect("tar").finish().expect("gz")
    }
}

/// Every file `dir` holds, with its bytes and (on Unix) its mode.
fn tree(dir: &Path) -> BTreeMap<String, (Vec<u8>, u32)> {
    fs::read_dir(dir)
        .expect("the unpack folder")
        .map(|entry| {
            let entry = entry.expect("an entry");
            let path = entry.path();
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                fs::metadata(&path).expect("metadata").permissions().mode() & 0o777
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, (fs::read(&path).expect("a file"), mode))
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn verify_file_reaches_the_in_memory_verdict(
        (kind, len, seed) in (0u8..3, 0usize..200_000, any::<u64>()),
        size_off in prop_oneof![4 => Just(0i8), 1 => -2i8..=2],
        sha in sha_form(),
    ) {
        let Signed { bytes, signature, key, good } = archive(kind, len, seed);
        let asset = asset_for(&bytes, &signature, size_off, sha);
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("archive");
        fs::write(&path, &bytes).expect("the archive");
        let in_memory = verdict(archive::verify(&bytes, &asset, &key));
        let from_file = verdict(archive::verify_file(&path, &asset, &key));
        prop_assert_eq!(&from_file, &in_memory, "{:?} size {} of {}", sha, asset.size, bytes.len());
        // A signed archive passes exactly when its manifest is right; the others never pass.
        let right = asset.size == bytes.len() as u64 && !matches!(sha, Sha::Wrong(_));
        prop_assert_eq!(from_file == "ok", good && right, "{} ({} bytes)", from_file, bytes.len());
    }

    #[test]
    fn unpack_file_reaches_the_in_memory_result(
        entries in proptest::collection::vec((entry_name(), entry_body()), 0..5),
        zip in any::<bool>(),
        cut in prop_oneof![3 => Just(None), 1 => any::<prop::sample::Index>().prop_map(Some)],
    ) {
        let mut entries = entries;
        if zip {
            // A zip writer refuses a repeated raw name; `./VERSION` after `VERSION` still
            // repeats one.
            let mut raw = Vec::new();
            entries.retain(|((name, _), _)| {
                let first = !raw.contains(name);
                raw.push(*name);
                first
            });
        }
        let mut bytes = build(&entries, zip);
        if let Some(at) = cut {
            bytes.truncate(at.index(bytes.len()));
        }
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("archive");
        fs::write(&path, &bytes).expect("the archive");
        let (memory_dest, file_dest) = (dir.path().join("memory"), dir.path().join("file"));
        fs::create_dir(&memory_dest).expect("a folder");
        fs::create_dir(&file_dest).expect("a folder");
        let in_memory = verdict(archive::unpack(&bytes, zip, &memory_dest));
        let from_file = verdict(archive::unpack_file(&path, zip, &file_dest));
        prop_assert_eq!(&from_file, &in_memory);
        let unpacked = tree(&file_dest);
        prop_assert_eq!(&unpacked, &tree(&memory_dest));

        // The model: a whole archive of allowed, distinct names that holds the Rune exe unpacks
        // to exactly its entries, the exes executable; anything else fails.
        let names: Vec<Option<&str>> = entries.iter().map(|((_, name), _)| *name).collect();
        let mut distinct = names.clone();
        distinct.sort();
        distinct.dedup();
        let valid = cut.is_none()
            && names.iter().all(Option::is_some)
            && distinct.len() == names.len()
            && names.contains(&Some(crate::archive::rune_exe_name()));
        if valid {
            prop_assert_eq!(&from_file, "ok");
            let want: BTreeMap<String, (Vec<u8>, u32)> = entries
                .iter()
                .map(|((_, name), body)| {
                    let name = name.expect("allowed");
                    // `VERSION` keeps the default mode, which depends on the umask.
                    let mode = if name == "VERSION" { unpacked[name].1 } else { 0o755 };
                    (name.to_owned(), (body.clone(), mode))
                })
                .collect();
            prop_assert_eq!(unpacked, want);
        } else if cut.is_none() {
            prop_assert_ne!(from_file, "ok");
        }
    }
}
