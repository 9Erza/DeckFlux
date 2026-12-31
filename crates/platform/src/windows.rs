//! Which programs have windows on the Windows desktop.

use ::windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::RemoteDesktop::{
            WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
            WTSQuerySessionInformationW, WTSSessionInfoEx,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId,
            IsWindowVisible,
        },
    },
    core::{BOOL, PWSTR},
};

use crate::audio::process_name;

fn program_of(window: HWND) -> Option<String> {
    let mut process = 0;
    // SAFETY: a stale or null window only makes the call return nothing.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process_name(process)
}

/// The file name of the program whose window is in front, for example `obs64.exe`.
pub fn foreground_program() -> Option<String> {
    // SAFETY: no arguments; a null window is handled above.
    program_of(unsafe { GetForegroundWindow() })
}

/// Programs that show a window, to pick from in the editor.
pub fn open_programs() -> Vec<String> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole enumeration.
        unsafe {
            if IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0 {
                (*(list.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during this call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    let mut names: Vec<String> = windows.into_iter().filter_map(program_of).collect();
    names.sort();
    names.dedup();
    names
}

/// Whether the user's session is locked.
pub fn locked() -> bool {
    let mut buffer = PWSTR::null();
    let mut bytes = 0;
    // SAFETY: on success the buffer holds `bytes` bytes of the asked class, which
    // is checked before reading it, and is freed right after.
    unsafe {
        let session = WTS_CURRENT_SESSION;
        let asked = WTSSessionInfoEx;
        if WTSQuerySessionInformationW(None, session, asked, &mut buffer, &mut bytes).is_err() {
            return false;
        }
        let locked = bytes as usize >= size_of::<WTSINFOEXW>() && {
            let info = &*buffer.0.cast::<WTSINFOEXW>();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK
        };
        WTSFreeMemory(buffer.0.cast());
        locked
    }
}
