//! The user's SID, access lists as text, and tokens of a weaker caller.
#![allow(dead_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, DACL_SECURITY_INFORMATION, DuplicateTokenEx, GetFileSecurityW, GetLengthSid,
    GetTokenInformation, ImpersonateLoggedOnUser, OWNER_SECURITY_INFORMATION, RevertToSelf, SID_AND_ATTRIBUTES,
    SecurityImpersonation, SetFileSecurityW, SetTokenInformation, TOKEN_ALL_ACCESS, TOKEN_MANDATORY_LABEL,
    TOKEN_USER, TokenImpersonation, TokenIntegrityLevel, TokenUser,
};
use windows_sys::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub const LOW: &str = "S-1-16-4096";

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn text_of(pointer: *const u16) -> String {
    // SAFETY: the system's strings end with a zero.
    let length = (0..).take_while(|&place| unsafe { *pointer.add(place) } != 0).count();
    // SAFETY: as above.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer, length) })
}

fn own_token() -> HANDLE {
    let mut token = null_mut();
    // SAFETY: the pseudo handle of this process is always open.
    assert_ne!(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut token) }, 0);
    token
}

/// The user of this process, in a buffer that holds the structure and its SID.
fn user() -> Vec<u64> {
    let mut buffer = vec![0u64; 32];
    let mut length = 0;
    let token = own_token();
    // SAFETY: the call writes at most the size it is given.
    assert_ne!(unsafe { GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), 256, &mut length) }, 0);
    // SAFETY: opened above.
    unsafe { CloseHandle(token) };
    buffer
}

pub fn user_sid() -> String {
    let buffer = user();
    // SAFETY: the buffer holds the token's user.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text = null_mut();
    // SAFETY: the SID lives in the buffer.
    assert_ne!(unsafe { ConvertSidToStringSidW(sid, &mut text) }, 0);
    text_of(text)
}

/// Gives `path` the list that `sddl` describes, as it stands: nothing is inherited into it.
pub fn set_list(path: &Path, sddl: &str) {
    let mut descriptor = null_mut();
    // SAFETY: the string ends with a zero; the descriptor is left to the process's end.
    let made = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(sddl).as_ptr(), 1, &mut descriptor, null_mut()) };
    assert_ne!(made, 0, "{sddl}");
    // SAFETY: both are valid.
    let set = unsafe { SetFileSecurityW(wide(path).as_ptr(), DACL_SECURITY_INFORMATION, descriptor) };
    assert_ne!(set, 0, "{sddl}: {}", std::io::Error::last_os_error());
}

/// `run` under `home` with the list a runtime folder has: a socket binds in no other folder.
pub fn private_folder(home: &Path) -> std::path::PathBuf {
    let folder = home.join("run");
    std::fs::create_dir_all(&folder).expect("the folder is made");
    set_list(&folder, &format!("D:P(A;OICI;FA;;;{})", user_sid()));
    folder
}

/// The owner and list of `path` as text.
pub fn security_of(path: &Path) -> String {
    let asked = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut buffer = vec![0u64; 512];
    let mut length = 0;
    // SAFETY: the call writes at most the size it is given.
    let got = unsafe { GetFileSecurityW(wide(path).as_ptr(), asked, buffer.as_mut_ptr().cast(), 4096, &mut length) };
    assert_ne!(got, 0, "{}", std::io::Error::last_os_error());
    let mut text = null_mut();
    // SAFETY: the buffer holds a descriptor.
    let made = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(buffer.as_mut_ptr().cast(), 1, asked, &mut text, null_mut())
    };
    assert_ne!(made, 0);
    text_of(text)
}

fn sid(text: &str) -> *mut std::ffi::c_void {
    let mut sid = null_mut();
    // SAFETY: the string ends with a zero; the SID is left to the process's end.
    assert_ne!(unsafe { ConvertStringSidToSidW(wide(text).as_ptr(), &mut sid) }, 0);
    sid
}

/// A token of this user in which `text`, a SID, only denies.
pub fn only_denying(text: &str) -> HANDLE {
    let disabled = SID_AND_ATTRIBUTES { Sid: sid(text), Attributes: 0 };
    let mut token = null_mut();
    // SAFETY: one SID to disable, nothing else.
    let made = unsafe { CreateRestrictedToken(own_token(), 0, 1, &disabled, 0, null(), 0, null(), &mut token) };
    assert_ne!(made, 0);
    token
}

/// A token of this user in which the user's own SID only denies.
pub fn without_the_user() -> HANDLE {
    only_denying(&user_sid())
}

/// Sets the integrity level of `token`; a process may only lower its own.
fn set_level(token: HANDLE, level: &str) {
    let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid(level), Attributes: SE_GROUP_INTEGRITY as u32 } };
    // SAFETY: the structure and its SID live through the call.
    let set = unsafe {
        let length = size_of_val(&label) as u32 + GetLengthSid(label.Label.Sid);
        SetTokenInformation(token, TokenIntegrityLevel, std::ptr::from_ref(&label).cast(), length)
    };
    assert_ne!(set, 0, "{}", std::io::Error::last_os_error());
}

/// An impersonation token of this process's own, at `level` if one is given.
pub fn own_copy(level: Option<&str>) -> HANDLE {
    let mut token = null_mut();
    // SAFETY: the token is open.
    let made = unsafe {
        DuplicateTokenEx(own_token(), TOKEN_ALL_ACCESS, null(), SecurityImpersonation, TokenImpersonation, &mut token)
    };
    assert_ne!(made, 0);
    if let Some(level) = level {
        set_level(token, level);
    }
    token
}

/// Lowers this whole process to low integrity, for good.
pub fn lower_this_process() {
    set_level(own_token(), LOW);
}

/// Runs `work` on this thread as the caller that `token` describes.
pub fn as_caller<T>(token: HANDLE, work: impl FnOnce() -> T) -> T {
    // SAFETY: the token is open.
    assert_ne!(unsafe { ImpersonateLoggedOnUser(token) }, 0);
    let done = work();
    // SAFETY: ends the impersonation above.
    assert_ne!(unsafe { RevertToSelf() }, 0);
    done
}
