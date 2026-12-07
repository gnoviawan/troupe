//! Credential files start with a protected owner-only DACL.
use std::{fs::File, io, os::windows::{ffi::OsStrExt, io::FromRawHandle}, path::Path};
use windows_sys::Win32::{Foundation::LocalFree, Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES}, Storage::FileSystem::{CreateFileW, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE}};

pub(crate) fn create(path: &Path) -> io::Result<File> {
    unsafe {
        use windows_sys::Win32::{Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER, Authorization::ConvertSidToStringSidW}, System::Threading::{GetCurrentProcess, OpenProcessToken}, Foundation::CloseHandle};
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 { return Err(io::Error::last_os_error()); }
        let mut size = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
        let mut data = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, data.as_mut_ptr().cast(), size, &mut size);
        let error = io::Error::last_os_error();
        CloseHandle(token);
        if ok == 0 { return Err(error); }
        let user = &*(data.as_ptr().cast::<TOKEN_USER>());
        let mut sid = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 { return Err(io::Error::last_os_error()); }
        let mut len = 0;
        while *sid.add(len) != 0 { len += 1; }
        let sid_text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, len));
        LocalFree(sid.cast());
        let sddl: Vec<u16> = format!("O:{sid_text}D:P(A;;FA;;;{sid_text})(A;;FA;;;SY)").encode_utf16().chain(Some(0)).collect();
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, std::ptr::null_mut()) == 0 { return Err(io::Error::last_os_error()); }
        let attributes = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = CreateFileW(path.as_ptr(), FILE_GENERIC_WRITE, 0, &attributes, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE { return Err(error); }
        Ok(File::from_raw_handle(handle))
    }
}

#[cfg(test)]
#[path = "device_windows_tests.rs"]
mod tests;
