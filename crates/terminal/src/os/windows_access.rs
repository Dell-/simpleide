//! Windows: who may reach the host. The lists of the runtime folder and of the socket file are the control; the look
//! at the peer's process is the second layer.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use super::windows_elevation::{Standing, Witnesses, may_meet};
use crate::values::{FolderFault, WindowRights};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
    WAIT_OBJECT_0,
};
#[cfg(feature = "test-support")]
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorControl,
    GetTokenInformation, InitializeSecurityDescriptor, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED, SECURITY_DESCRIPTOR, SID_AND_ATTRIBUTES, SetKernelObjectSecurity,
    SetSecurityDescriptorOwner, TOKEN_GROUPS, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenElevation,
    TokenElevationType, TokenGroups, TokenIntegrityLevel, TokenUser, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx, OPEN_EXISTING, READ_CONTROL, WRITE_OWNER,
};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, IO_REPARSE_TAG_AF_UNIX, SE_GROUP_ENABLED, SE_GROUP_USE_FOR_DENY_ONLY,
    SECURITY_DESCRIPTOR_REVISION,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

#[cfg(feature = "test-support")]
thread_local! {
    static CALLS_BEFORE_A_FAILURE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// The call `after` of this thread, counted from 0, reads as a failure, that one alone.
#[cfg(feature = "test-support")]
pub fn set_test_failing_call(after: Option<u32>) {
    CALLS_BEFORE_A_FAILURE.set(after);
}

/// `result` is a system call's, 0 for a failure.
pub(super) fn done(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    // After the look above: reading a thread's own value clears the system's last error.
    #[cfg(feature = "test-support")]
    if let Some(left) = CALLS_BEFORE_A_FAILURE.get() {
        CALLS_BEFORE_A_FAILURE.set(left.checked_sub(1));
        if left == 0 {
            return Err(io::Error::other("a failure of a test"));
        }
    }
    Ok(())
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// The process `pid`, to be opened when its connection is made: from then on its number cannot pass to another.
pub(super) fn open_peer(pid: u32) -> io::Result<OwnedHandle> {
    // SAFETY: the call takes numbers alone.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    done(i32::from(!process.is_null()))?;
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(process) })
}

/// Whether `process` may be the other end of a connection: it has this process's user and integrity level, and
/// Administrators is in force in both or in neither. Any call that fails is a refusal.
pub(super) fn check_peer(process: &OwnedHandle) -> io::Result<()> {
    let theirs = standing_of(process.as_raw_handle())?;
    // SAFETY: the pseudo handle of this process is always open.
    let ours = standing_of(unsafe { GetCurrentProcess() })?;
    if !may_meet(&theirs, &ours) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn standing_of(process: HANDLE) -> io::Result<Standing<TokenSid>> {
    // The level keeps a sandboxed program of this user out, and an ordinary window from an elevated host. A program
    // started with fewer rights may keep both, so Administrators is compared too.
    Ok(Standing {
        user: TokenSid::of(process, TokenUser)?,
        level: TokenSid::of(process, TokenIntegrityLevel)?,
        administrators: administrators_in_force(process)?,
    })
}

fn administrators_in_force(process: HANDLE) -> io::Result<bool> {
    let token = token_of(process)?;
    group_in_force(token.as_raw_handle(), |sid| {
        // SAFETY: the SID lives in the answer that is held.
        unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0 }
    })
}

/// Whether the group that `wanted` picks is enabled in `token`, and not only there to deny.
fn group_in_force(token: HANDLE, wanted: impl Fn(PSID) -> bool) -> io::Result<bool> {
    let mut length = 0;
    // SAFETY: with no room the call only says how much it needs.
    unsafe { GetTokenInformation(token, TokenGroups, null_mut(), 0, &mut length) };
    let mut buffer = vec![0u64; (length as usize).div_ceil(size_of::<u64>())];
    // SAFETY: the call writes at most the size it is given.
    done(unsafe { GetTokenInformation(token, TokenGroups, buffer.as_mut_ptr().cast(), length, &mut length) })?;
    let groups = buffer.as_ptr().cast::<TOKEN_GROUPS>();
    // SAFETY: the buffer holds the structure, whose array is as long as its count says.
    let groups = unsafe {
        let first = (&raw const (*groups).Groups).cast::<SID_AND_ATTRIBUTES>();
        std::slice::from_raw_parts(first, (*groups).GroupCount as usize)
    };
    Ok(groups.iter().any(|group| {
        group.Attributes & SE_GROUP_ENABLED as u32 != 0
            && group.Attributes & SE_GROUP_USE_FOR_DENY_ONLY as u32 == 0
            && wanted(group.Sid)
    }))
}

/// # Safety
/// Both point to a SID.
unsafe fn equal_sids(one: PSID, other: PSID) -> bool {
    // SAFETY: the caller's promise.
    unsafe { EqualSid(one, other) != 0 }
}

/// The system's SID for its text; the caller frees it.
#[cfg(feature = "test-support")]
fn sid_from(text: &str) -> PSID {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let mut sid = null_mut();
    // SAFETY: the string ends with a zero.
    assert_ne!(unsafe { ConvertStringSidToSidW(text.as_ptr(), &mut sid) }, 0, "no SID");
    sid
}

/// The comparison `check_peer` makes, of two SIDs given as text: a test has no second account.
#[cfg(feature = "test-support")]
pub fn same_sids(one: &str, other: &str) -> bool {
    let (one, other) = (sid_from(one), sid_from(other));
    // SAFETY: two SIDs the system made.
    let same = unsafe { equal_sids(one, other) };
    // SAFETY: the conversion allocated them.
    unsafe {
        LocalFree(one);
        LocalFree(other);
    }
    same
}

fn token_of(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: the process handle is open.
    done(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

pub(super) fn window_rights() -> WindowRights {
    // SAFETY: the pseudo handle of this process is always open.
    let Ok(token) = token_of(unsafe { GetCurrentProcess() }) else { return WindowRights::CannotTell };
    // Both classes asked for here answer with one 32-bit number.
    let number = |class: TOKEN_INFORMATION_CLASS| {
        let (mut value, mut length) = (0u32, 0);
        let size = size_of_val(&value) as u32;
        // SAFETY: the call writes at most the size it is given.
        done(unsafe {
            GetTokenInformation(token.as_raw_handle(), class, (&raw mut value).cast(), size, &mut length)
        })?;
        Ok(value)
    };
    super::windows_elevation::rights_of(number(TokenElevation), number(TokenElevationType), witnesses)
}

/// What `window_rights` asks further of an elevated token of the type Default, asked of this process.
fn witnesses() -> io::Result<Witnesses> {
    // SAFETY: the pseudo handle of this process is always open.
    let own = standing_of(unsafe { GetCurrentProcess() })?;
    // Only an administrator writes there.
    let policy = |name| machine_number(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", name);
    Ok(Witnesses {
        standing: Standing { user: own.user.text()?, level: own.level.text()?, administrators: own.administrators },
        enable_lua: policy("EnableLUA"),
        filter_administrator_token: policy("FilterAdministratorToken"),
    })
}

/// The 32-bit number of a value under the machine's part of the registry; None where there is no such value, an error
/// for a value of another kind.
fn machine_number(key: &str, name: &str) -> io::Result<Option<u32>> {
    let (key, name) = (wide(Path::new(key)), wide(Path::new(name)));
    let mut value = 0u32;
    let mut size = size_of_val(&value) as u32;
    // SAFETY: both strings end with a zero; the call writes at most the size it is given.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    // For a test's failure, of an absent value too.
    done(1)?;
    match status {
        ERROR_SUCCESS => Ok(Some(value)),
        ERROR_FILE_NOT_FOUND => Ok(None),
        failed => Err(io::Error::from_raw_os_error(failed as i32)),
    }
}

#[cfg(feature = "test-support")]
pub fn test_witnesses() -> io::Result<Witnesses> {
    witnesses()
}

/// The reader of the policy, of any value: a test names ones that every Windows has.
#[cfg(feature = "test-support")]
pub fn test_machine_number(key: &str, name: &str) -> io::Result<Option<u32>> {
    machine_number(key, name)
}

/// A SID of a process's token, held in the buffer the system wrote it into.
struct TokenSid(Vec<u64>);

impl TokenSid {
    /// `class` is one whose answer starts with a `SID_AND_ATTRIBUTES`.
    fn of(process: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<TokenSid> {
        let token = token_of(process)?;
        // A SID is at most 68 bytes, the structure before it 16.
        let mut buffer = vec![0u64; 16];
        let size = size_of_val(buffer.as_slice()) as u32;
        let mut length = 0;
        // SAFETY: the call writes at most the size it is given.
        done(unsafe {
            GetTokenInformation(token.as_raw_handle(), class, buffer.as_mut_ptr().cast(), size, &mut length)
        })?;
        Ok(TokenSid(buffer))
    }

    fn own_user() -> io::Result<TokenSid> {
        // SAFETY: the pseudo handle of this process is always open.
        TokenSid::of(unsafe { GetCurrentProcess() }, TokenUser)
    }

    fn text(&self) -> io::Result<String> {
        let mut text = null_mut();
        // SAFETY: the SID lives in a buffer that is held.
        done(unsafe { ConvertSidToStringSidW(self.sid(), &mut text) })?;
        // SAFETY: the system's strings end with a zero.
        let length = (0..).take_while(|&at| unsafe { *text.add(at) } != 0).count();
        // SAFETY: as many characters were just seen there.
        let string = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
        // SAFETY: the conversion allocated it.
        unsafe { LocalFree(text.cast()) };
        Ok(string)
    }

    fn sid(&self) -> PSID {
        // SAFETY: the buffer starts with the structure the system wrote.
        unsafe { (*self.0.as_ptr().cast::<SID_AND_ATTRIBUTES>()).Sid }
    }
}

impl PartialEq for TokenSid {
    fn eq(&self, other: &TokenSid) -> bool {
        // SAFETY: both SIDs live in buffers that are held.
        unsafe { equal_sids(self.sid(), other.sid()) }
    }
}

/// `path` itself, a link not followed, opened for `access`.
fn open_itself(path: &Path, access: u32) -> io::Result<OwnedHandle> {
    // SAFETY: the path ends with a zero.
    let file = unsafe {
        CreateFileW(
            wide(path).as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    };
    if file == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    let file = unsafe { OwnedHandle::from_raw_handle(file) };
    // For a test's failure, which comes after the handle is owned: an open one would keep a removed name.
    done(1)?;
    Ok(file)
}

fn tag_of(file: &OwnedHandle) -> io::Result<FILE_ATTRIBUTE_TAG_INFO> {
    // SAFETY: a structure of numbers.
    let mut tag: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the call writes at most the size it is given.
    done(unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            std::ptr::from_mut(&mut tag).cast(),
            size_of_val(&tag) as u32,
        )
    })?;
    Ok(tag)
}

fn is_socket(attributes: u32, tag: u32) -> bool {
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && tag == IO_REPARSE_TAG_AF_UNIX
}

/// What a path itself is, a link not followed, with its owner and list.
struct Looked {
    file: OwnedHandle,
    attributes: u32,
    tag: u32,
    owner: PSID,
    list: *mut ACL,
    /// Holds `owner` and `list`.
    descriptor: PSECURITY_DESCRIPTOR,
}

impl Drop for Looked {
    fn drop(&mut self) {
        // SAFETY: the system allocated it.
        unsafe { LocalFree(self.descriptor) };
    }
}

impl Looked {
    fn at(path: &Path) -> io::Result<Looked> {
        let file = open_itself(path, READ_CONTROL | FILE_READ_ATTRIBUTES)?;
        let tag = tag_of(&file)?;
        let (mut owner, mut list, mut descriptor) = (null_mut(), null_mut(), null_mut());
        // SAFETY: the handle is open; the three answers are written.
        let failed = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut list,
                null_mut(),
                &mut descriptor,
            )
        };
        if failed != 0 {
            return Err(io::Error::from_raw_os_error(failed as i32));
        }
        let attributes = tag.FileAttributes;
        Ok(Looked { file, attributes, tag: tag.ReparseTag, owner, list, descriptor })
    }

    fn belongs_to(&self, user: &TokenSid) -> bool {
        // SAFETY: both SIDs live in buffers that are held.
        !self.owner.is_null() && unsafe { EqualSid(self.owner, user.sid()) } != 0
    }

    /// The owner is `user` and the list allows nobody but that user and the system.
    fn admits_only(&self, user: &TokenSid) -> Result<(), &'static str> {
        if !self.belongs_to(user) {
            return Err("belongs to another user");
        }
        // No list at all admits everyone, as on a file system that keeps none.
        if self.list.is_null() {
            return Err("has no list");
        }
        // SAFETY: the list lives in the descriptor.
        let entries = u32::from(unsafe { (*self.list).AceCount });
        for index in 0..entries {
            let mut entry = null_mut();
            // SAFETY: the index is below the list's count.
            if unsafe { GetAce(self.list, index, &mut entry) } == 0 {
                return Err("has a list that cannot be read");
            }
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            // SAFETY: every entry starts with a header; an allowing one holds its SID from `SidStart` on.
            let ours = unsafe {
                u32::from((*entry).Header.AceType) == ACCESS_ALLOWED_ACE_TYPE && {
                    let sid: PSID = (&raw mut (*entry).SidStart).cast();
                    EqualSid(sid, user.sid()) != 0 || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                }
            };
            if !ours {
                return Err("has a list that admits others");
            }
        }
        Ok(())
    }

    fn list_is_protected(&self) -> bool {
        let (mut control, mut revision) = (0, 0);
        // SAFETY: the descriptor is held.
        let asked = unsafe { GetSecurityDescriptorControl(self.descriptor, &mut control, &mut revision) };
        asked != 0 && control & SE_DACL_PROTECTED != 0
    }
}

/// Why a host may not listen in `folder`; nothing is changed.
pub fn check_folder(folder: &Path) -> Result<(), String> {
    judge(folder).map_err(|(_, reason)| format!("{} {reason}", folder.display()))
}

/// `check_folder` as the launch words it. None also for what the folder's maker or the path's length already refuses.
pub(super) fn folder_fault(folder: &Path) -> Option<FolderFault> {
    judge(folder).err().and_then(|(fault, _)| fault)
}

fn judge(folder: &Path) -> Result<(), (Option<FolderFault>, String)> {
    let refused = |fault: Option<FolderFault>, reason: &str| Err((fault, reason.to_owned()));
    if !folder.is_absolute() {
        return refused(None, "is not an absolute path");
    }
    let (looked, user) = match Looked::at(folder).and_then(|looked| Ok((looked, TokenSid::own_user()?))) {
        Ok(both) => both,
        Err(error) => {
            return refused(Some(FolderFault::Unreadable(error.to_string())), &format!("cannot be read: {error}"));
        }
    };
    // A link or a junction can be pointed elsewhere by whoever made it.
    if looked.attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return refused(Some(FolderFault::Link), "is a link");
    }
    if looked.attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return refused(None, "is not a folder");
    }
    if let Err(reason) = looked.admits_only(&user) {
        let another = !looked.belongs_to(&user);
        return refused(Some(if another { FolderFault::AnotherUsers } else { FolderFault::OpenToOthers }), reason);
    }
    if !looked.list_is_protected() {
        return refused(Some(FolderFault::OpenToOthers), "takes its list from the folder above");
    }
    if !super::host::socket_fits(folder) {
        return refused(None, "has too long a path for a socket");
    }
    Ok(())
}

/// Makes this process's user the owner of the socket file at `path`; its list stays. The owner of a new file is its
/// token's default one, for an elevated process the group Administrators, which the look that follows refuses.
pub fn give_socket_to_user(path: &Path) -> io::Result<()> {
    let user = TokenSid::own_user()?;
    let file = open_itself(path, WRITE_OWNER | FILE_READ_ATTRIBUTES)?;
    let seen = tag_of(&file)?;
    if !is_socket(seen.FileAttributes, seen.ReparseTag) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the path is not a socket"));
    }
    // SAFETY: a structure of numbers and pointers.
    let mut descriptor: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let descriptor = (&raw mut descriptor).cast();
    // SAFETY: the structure is written here and lives to the end.
    done(unsafe { InitializeSecurityDescriptor(descriptor, SECURITY_DESCRIPTOR_REVISION) })?;
    // SAFETY: the SID lives in a buffer that is held.
    done(unsafe { SetSecurityDescriptorOwner(descriptor, user.sid(), 0) })?;
    // SAFETY: the handle is open and the descriptor names an owner.
    done(unsafe { SetKernelObjectSecurity(file.as_raw_handle(), OWNER_SECURITY_INFORMATION, descriptor) })
}

/// `group_in_force` of a group given as text: a test reads it of tokens of its own.
#[cfg(feature = "test-support")]
pub fn test_group_in_force(token: std::os::windows::io::RawHandle, sid: &str) -> io::Result<bool> {
    let sid = sid_from(sid);
    // SAFETY: two SIDs that are held.
    let answer = group_in_force(token, |group| unsafe { equal_sids(group, sid) });
    // SAFETY: the conversion allocated it.
    unsafe { LocalFree(sid) };
    answer
}

/// The look at a socket file between its `bind` and its `listen`: until then nobody can connect.
pub(super) fn check_socket_file(path: &Path) -> io::Result<()> {
    let looked = Looked::at(path)?;
    let admitted = looked.admits_only(&TokenSid::own_user()?);
    admitted.map_err(|reason| io::Error::new(io::ErrorKind::PermissionDenied, format!("the socket {reason}")))
}

/// Which file `path` itself names (volume and number), a link not followed; none if it cannot be looked at.
pub(super) fn file_identity(path: &Path) -> Option<(u64, u64)> {
    let looked = Looked::at(path).ok()?;
    // SAFETY: a structure of numbers.
    let mut file: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open and the call writes into the structure it is given.
    done(unsafe { GetFileInformationByHandle(looked.file.as_raw_handle(), &mut file) }).ok()?;
    let number = u64::from(file.nFileIndexHigh) << 32 | u64::from(file.nFileIndexLow);
    Some((u64::from(file.dwVolumeSerialNumber), number))
}

/// Whether the process `pid` is gone, asked through a handle. A process that may not be asked is not said to be.
pub(super) fn is_gone(pid: u32) -> bool {
    // SAFETY: the call takes numbers alone.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if process.is_null() {
        // The answer for a number that no process has.
        return io::Error::last_os_error().raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32);
    }
    // SAFETY: a new handle that nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    // SAFETY: the handle is open; no wait.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_OBJECT_0 }
}

/// Whether `path` itself, a link not followed, is a socket of this user.
pub fn is_own_socket(path: &Path) -> bool {
    let Ok((looked, user)) = Looked::at(path).and_then(|looked| Ok((looked, TokenSid::own_user()?))) else {
        return false;
    };
    is_socket(looked.attributes, looked.tag) && looked.belongs_to(&user)
}
