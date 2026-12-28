//! How much memory this machine has.

/// The physical memory in bytes; `None` when the system does not say.
pub(crate) fn total_bytes() -> Option<u64> {
    read().filter(|bytes| *bytes > 0)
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
