use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

#[derive(Debug, PartialEq, Eq)]
pub enum Elevated {
    /// The program ran; its exit code.
    Exited(u32),
    /// The user said no to Windows' permission prompt.
    Declined,
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Runs `exe` as administrator (one UAC prompt) and waits for it to exit. Blocks.
///
/// # Errors
/// When Windows can't start it for another reason than a declined prompt.
pub fn run(exe: &Path, args: &str, show: bool) -> Result<Elevated, String> {
    let (verb, file, params) = (
        wide("runas".as_ref()),
        wide(exe.as_os_str()),
        wide(args.as_ref()),
    );
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: if show { SW_SHOWNORMAL } else { SW_HIDE },
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: the strings are NUL-terminated and outlive the call.
    if unsafe { ShellExecuteExW(&raw mut info) } == 0 {
        let e = std::io::Error::last_os_error();
        return if e.raw_os_error() == Some(ERROR_CANCELLED.cast_signed()) {
            Ok(Elevated::Declined)
        } else {
            Err(format!("starting {}: {e}", exe.display()))
        };
    }
    if info.hProcess.is_null() {
        return Err(format!("starting {}: no process handle", exe.display()));
    }
    let mut code = 0;
    // SAFETY: `hProcess` is ours (SEE_MASK_NOCLOSEPROCESS) and closed once, below.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        let result = if GetExitCodeProcess(info.hProcess, &raw mut code) == 0 {
            Err(format!(
                "{}: {}",
                exe.display(),
                std::io::Error::last_os_error()
            ))
        } else {
            Ok(Elevated::Exited(code))
        };
        CloseHandle(info.hProcess);
        result
    }
}
