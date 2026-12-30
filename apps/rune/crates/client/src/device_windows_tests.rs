use super::create;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{Foundation::LocalFree, Security::{Authorization::GetNamedSecurityInfoW, Authorization::SE_FILE_OBJECT, GetAce, GetSecurityDescriptorControl, EqualSid, CreateWellKnownSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SE_DACL_PROTECTED}};

#[test]
fn credential_file_has_only_owner_and_system_access() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("client.json");
    drop(create(&path).unwrap());
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let mut owner = std::ptr::null_mut();
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = std::ptr::null_mut();
        assert_eq!(GetNamedSecurityInfoW(path.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION, &mut owner, std::ptr::null_mut(), &mut acl, std::ptr::null_mut(), &mut descriptor), 0);
        let mut control = 0;
        let mut revision = 0;
        assert_ne!(GetSecurityDescriptorControl(descriptor, &mut control, &mut revision), 0);
        assert_ne!(control & SE_DACL_PROTECTED, 0);
        assert!(!acl.is_null());
        assert_eq!((*acl).AceCount, 2);
        let mut system = [0u32; 17];
        let mut size = std::mem::size_of_val(&system) as u32;
        assert_ne!(CreateWellKnownSid(WinLocalSystemSid, std::ptr::null_mut(), system.as_mut_ptr().cast(), &mut size), 0);
        let mut owners = 0;
        let mut systems = 0;
        for index in 0..2 {
            let mut ace = std::ptr::null_mut();
            assert_ne!(GetAce(acl, index, &mut ace), 0);
            assert!(!ace.is_null());
            let ace = &*(ace.cast::<ACCESS_ALLOWED_ACE>());
            assert_eq!(ace.Header.AceType, 0);
            assert_eq!(ace.Header.AceFlags, 0);
            let sid = (&ace.SidStart as *const u32).cast_mut().cast();
            if EqualSid(sid, owner) != 0 { owners += 1; }
            else { assert_ne!(EqualSid(sid, system.as_mut_ptr().cast()), 0); systems += 1; }
        }
        assert_eq!((owners, systems), (1, 1));
        LocalFree(descriptor);
    }
}
