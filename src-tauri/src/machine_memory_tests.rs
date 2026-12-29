//! CI runs this on Linux, macOS and Windows.

use super::*;

#[test]
fn this_machine_says_how_much_memory_it_has() {
    let total = total_bytes();
    let gib = 1_u64 << 30;
    assert!(
        total.is_some_and(|bytes| bytes > gib && bytes < 64 * 1024 * gib),
        "{total:?}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn the_limit_of_a_container_or_a_service_counts() {
    let dir = tempfile::tempdir().unwrap();
    let limit = |group: &str, file: &str, says: &str| {
        let group = dir.path().join(group);
        std::fs::create_dir_all(&group).unwrap();
        std::fs::write(group.join(file), says).unwrap();
    };
    let lowest = |groups: &str| lowest_limit(groups, dir.path());

    let service = "0::/system.slice/troupe.service\n";
    assert_eq!(lowest(service), None, "the system shows none");
    limit("system.slice/troupe.service", "memory.max", "max\n");
    assert_eq!(lowest(service), None);
    limit("system.slice/troupe.service", "memory.max", "4294967296\n");
    assert_eq!(lowest(service), Some(4 << 30));
    limit("system.slice", "memory.max", "2147483648\n");
    assert_eq!(lowest(service), Some(2 << 30), "a group around it");
    assert_eq!(lowest("0::/user.slice\n"), None, "not its own");
    limit("", "memory.max", "1073741824\n");
    assert_eq!(lowest("0::/\n"), Some(1 << 30), "a container");

    let old = "7:cpu,cpuacct:/docker/abc\n5:memory:/docker/abc\n1:name=systemd:/docker/abc\n";
    assert_eq!(lowest(old), None);
    limit("memory", "memory.limit_in_bytes", "4294967296\n");
    assert_eq!(lowest(old), Some(4 << 30), "the path is the machine's");
    let unlimited = "9223372036854771712\n";
    limit("memory/docker/abc", "memory.limit_in_bytes", unlimited);
    assert_eq!(lowest(old), Some(4 << 30));
}
