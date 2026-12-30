//! A `conpty.dll` that somebody planted: it notes its load in the file `CONPTY_NOTE` names, and it refuses every
//! pseudoconsole. The lane builds it beside the test programs.

const PROCESS_ATTACH: u32 = 1;
const E_FAIL: i32 = 0x8000_4005_u32 as i32;

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(_: *mut std::ffi::c_void, reason: u32, _: *mut std::ffi::c_void) -> i32 {
    if reason == PROCESS_ATTACH
        && let Some(note) = std::env::var_os("CONPTY_NOTE")
    {
        let _ = std::fs::write(note, "");
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePseudoConsole() -> i32 {
    E_FAIL
}

#[unsafe(no_mangle)]
pub extern "system" fn ResizePseudoConsole() -> i32 {
    E_FAIL
}

#[unsafe(no_mangle)]
pub extern "system" fn ClosePseudoConsole() {}
