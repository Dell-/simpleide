//! Windows: the runtime folder is made here; `terminal` judges it before a host listens in it.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, TOKEN_QUERY, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// `result` is a system call's, 0 for a failure.
fn done(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The SID of this process's user, as a list's text names it.
fn own_sid() -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the pseudo handle of this process is always open.
    done(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // SAFETY: a new handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A SID is at most 68 bytes, the structure before it 16.
    let mut buffer = [0u64; 16];
    let mut length = 0;
    // SAFETY: the call writes at most the size it is given.
    done(unsafe {
        let size = size_of_val(&buffer) as u32;
        GetTokenInformation(token.as_raw_handle(), TokenUser, buffer.as_mut_ptr().cast(), size, &mut length)
    })?;
    let mut text: *mut u16 = null_mut();
    // SAFETY: the buffer starts with the structure the system wrote, and its SID lives in the buffer.
    done(unsafe { ConvertSidToStringSidW((*buffer.as_ptr().cast::<SID_AND_ATTRIBUTES>()).Sid, &mut text) })?;
    // SAFETY: the system's string ends with a zero.
    let length = (0..).take_while(|&place| unsafe { *text.add(place) } != 0).count();
    // SAFETY: as above.
    let owned = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    // SAFETY: the conversion allocated it.
    unsafe { LocalFree(text.cast()) };
    Ok(owned)
}

/// Makes `folder` with a list that names this user alone, from the first moment of its life; what is inside takes
/// the list over. Whatever has the name already is left as it is.
pub(super) fn make_runtime_folder(folder: &Path) -> io::Result<()> {
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let user = own_sid()?;
    // The owner is named: an elevated process would otherwise give the folder to the administrators.
    let text: Vec<u16> = format!("O:{user}D:P(A;OICI;FA;;;{user})").encode_utf16().chain([0]).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: the string ends with a zero.
    done(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut())
    })?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends with a zero and the descriptor lives through the call.
    let made = done(unsafe { CreateDirectoryW(path.as_ptr(), &attributes) });
    // SAFETY: the conversion allocated it.
    unsafe { LocalFree(descriptor) };
    made.or_else(|error| match error.raw_os_error() {
        Some(code) if code == ERROR_ALREADY_EXISTS as i32 => Ok(()),
        _ => Err(error),
    })
}
