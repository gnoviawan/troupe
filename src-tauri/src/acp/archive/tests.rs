use super::*;

#[test]
fn looks_like_spawnable_detects_shebang_elf_macho() {
    assert!(looks_like_spawnable(b"#!/bin/bash\n"));
    assert!(looks_like_spawnable(b"\x7fELF\x02\x01"));
    assert!(looks_like_spawnable(&[0xcf, 0xfa, 0xed, 0xfe, 0, 0]));
    assert!(!looks_like_spawnable(b"{\"ok\":true}"));
    assert!(!looks_like_spawnable(b""));
}

#[cfg(unix)]
#[test]
fn mark_spawnables_makes_companion_node_executable() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("termul-acp-exec-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let node = dir.join("node");
    let script = dir.join("cursor-agent");
    let text = dir.join("readme.txt");

    {
        let mut f = std::fs::File::create(&node).unwrap();
        f.write_all(&[0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0]).unwrap();
    }
    {
        let mut f = std::fs::File::create(&script).unwrap();
        f.write_all(b"#!/usr/bin/env bash\necho hi\n").unwrap();
    }
    std::fs::write(&text, b"hello").unwrap();

    for p in [&node, &script, &text] {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    mark_spawnables_in_tree(&dir);

    let node_mode = std::fs::metadata(&node).unwrap().permissions().mode() & 0o111;
    let script_mode = std::fs::metadata(&script).unwrap().permissions().mode() & 0o111;
    let text_mode = std::fs::metadata(&text).unwrap().permissions().mode() & 0o111;
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(node_mode, 0o111);
    assert_eq!(script_mode, 0o111);
    assert_eq!(text_mode, 0);
}

#[test]
fn extract_archive_rejects_unknown_extension() {
    let dir = std::env::temp_dir().join(format!("termul-acp-rej-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("evil.7z");
    std::fs::write(&archive, b"").unwrap();
    let dest = dir.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    let result = extract_archive(&archive, &dest);
    assert!(result.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn caps_fit_the_antigravity_linux_archive() {
    let download_bytes = 273_964_075;
    let unpacked_bytes = 853_578_776;
    assert!(download_bytes <= MAX_ARCHIVE_BYTES);
    assert!(unpacked_bytes <= MAX_EXTRACTED_BYTES);
}

#[test]
fn archive_too_large_message_names_size_and_cap() {
    assert_eq!(
        archive_too_large_message(Some(1_100_000_000)),
        "archive is 1050 MiB, above the 1024 MiB download cap"
    );
    assert_eq!(
        archive_too_large_message(None),
        "archive is larger than the 1024 MiB download cap"
    );
}

#[test]
fn download_kind_accepts_archives_and_the_bare_executable() {
    let archive = Some(DownloadKind::Archive);
    assert_eq!(download_kind("https://e.com/a.zip", "./a"), archive);
    assert_eq!(download_kind("https://e.com/a.tar.gz?t=1", "./a"), archive);
    assert_eq!(download_kind("https://e.com/A.TGZ", "./a"), archive);

    let executable = Some(DownloadKind::Executable);
    assert_eq!(
        download_kind(
            "https://e.com/x64/cli_windows_x64.exe",
            "./cli_windows_x64.exe"
        ),
        executable
    );
    assert_eq!(
        download_kind("https://e.com/duo-linux-x64?t=1", "./duo-linux-x64"),
        executable
    );
}

#[test]
fn download_kind_rejects_what_the_host_cannot_install() {
    for (url, cmd) in [
        ("http://e.com/a.zip", "./a"),
        ("http://e.com/a.exe", "./a.exe"),
        ("https://e.com/goose.tar.bz2", "./goose"),
        ("https://e.com/setup.exe", "./agent.exe"),
        ("https://e.com/download/", "./muse"),
        ("https://e.com/agent.exe", "./bin/agent.exe"),
        ("https://e.com/agent.exe", ""),
    ] {
        assert_eq!(download_kind(url, cmd), None, "{url} for {cmd}");
    }
}
