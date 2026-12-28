//! How much memory this host may use.

/// The physical memory in bytes, or the limit of the container or service this
/// runs in when that is lower; `None` when the system does not say.
pub(crate) fn total_bytes() -> Option<u64> {
    let known = [read(), group_limit()].into_iter().flatten();
    known.filter(|bytes| *bytes > 0).min()
}

#[cfg(target_os = "linux")]
fn group_limit() -> Option<u64> {
    let groups = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    lowest_limit(&groups, std::path::Path::new("/sys/fs/cgroup"))
}

#[cfg(not(target_os = "linux"))]
const fn group_limit() -> Option<u64> {
    None
}

/// The lowest memory limit of the control `groups` a process is in, as
/// `/proc/self/cgroup` lists them, and of all groups around them. In a container
/// the listed path may be that of the machine, which is not there; its own
/// limit is then in the top folder.
#[cfg(target_os = "linux")]
fn lowest_limit(groups: &str, mount: &std::path::Path) -> Option<u64> {
    let limits = groups.lines().filter_map(|line| {
        let mut parts = line.splitn(3, ':').skip(1);
        let (controllers, group) = (parts.next()?, parts.next()?);
        // Version 2 names no controllers.
        let (top, file) = if controllers.is_empty() {
            (mount.to_path_buf(), "memory.max")
        } else if controllers.split(',').any(|name| name == "memory") {
            (mount.join("memory"), "memory.limit_in_bytes")
        } else {
            return None;
        };
        let around = std::path::Path::new(group.trim_start_matches('/')).ancestors();
        // Without a limit version 2 says "max", and version 1 a number above
        // the memory of any machine.
        around
            .filter_map(|group| std::fs::read_to_string(top.join(group).join(file)).ok())
            .filter_map(|limit| limit.trim().parse::<u64>().ok())
            .min()
    });
    limits.min()
}

#[cfg(unix)]
fn read() -> Option<u64> {
    // SAFETY: `sysconf` has no preconditions.
    let (pages, page_size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    // It answers -1 for what it does not know.
    u64::try_from(pages)
        .ok()?
        .checked_mul(u64::try_from(page_size).ok()?)
}

#[cfg(windows)]
fn read() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    // SAFETY: a struct of integers, for which all zeros is a value.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).ok()?;
    // SAFETY: `status` is writable for the call and says its own size.
    let answered = unsafe { GlobalMemoryStatusEx(&mut status) };
    (answered != 0).then_some(status.ullTotalPhys)
}

#[cfg(test)]
#[path = "machine_memory_tests.rs"]
mod tests;
