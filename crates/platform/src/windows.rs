//! Which programs have windows on the Windows desktop.

use std::time::Duration;

use ::windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::RemoteDesktop::{
            WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
            WTSQuerySessionInformationW, WTSSessionInfoEx,
        },
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId,
            IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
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

/// Every other program's visible window with a title, front to back.
fn windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole enumeration.
        unsafe {
            // Asking our own window for its title waits for the thread that draws it,
            // which may itself be waiting for the caller: skip ours before asking.
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process != std::process::id()
                && IsWindowVisible(window).as_bool()
                && GetWindowTextLengthW(window) > 0
            {
                (*(list.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during this call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows
}

/// Programs that show a window, to pick from in the editor.
pub fn open_programs() -> Vec<String> {
    let mut names: Vec<String> = windows().into_iter().filter_map(program_of).collect();
    names.sort();
    names.dedup();
    names
}

/// The window of a program, given by its path or file name.
pub(crate) fn window_of(program: &str) -> Option<HWND> {
    let file = program.rsplit(['\\', '/']).next()?.to_lowercase();
    let file = if file.ends_with(".exe") { file } else { format!("{file}.exe") };
    windows().into_iter().find(|w| program_of(*w).as_deref() == Some(&file))
}

/// The full path of a program that has a window, for its icon.
pub(crate) fn program_path_of(program: &str) -> Option<String> {
    let window = window_of(program)?;
    let mut process = 0;
    // SAFETY: the window comes from our own live list; the out value is local.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
    }
    crate::audio::process_path(process)
}

/// Restores the window and brings it to the front.
pub(crate) fn raise(window: HWND) {
    // SAFETY: a window that has closed meanwhile only makes the calls fail.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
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

/// How long the mouse and keyboard have been left alone.
pub fn idle_time() -> Duration {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the structure carries its own size; the other call takes nothing.
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return Duration::ZERO;
        }
        // Both count milliseconds in 32 bits and wrap together.
        Duration::from_millis(GetTickCount().wrapping_sub(info.dwTime).into())
    }
}

/// Title and artist of the media session Windows shows in its own overlay.
pub fn now_playing() -> Option<(String, String)> {
    use ::windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    let manager = Manager::RequestAsync().ok()?.get().ok()?;
    let session = manager.GetCurrentSession().ok()?;
    let media = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = media.Title().ok()?.to_string();
    let artist = media.Artist().ok()?.to_string();
    (!title.is_empty()).then_some((title, artist))
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use ::windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP, WS_VISIBLE,
        },
        core::w,
    };

    #[test]
    fn listing_windows_does_not_wait_for_our_own() {
        let (shown, wait_shown) = mpsc::channel();
        let (finish, wait_finish) = mpsc::channel::<()>();
        // A titled window whose thread handles no messages, as a busy interface does.
        let owner = thread::spawn(move || {
            // SAFETY: a system window class; the window is destroyed on its own thread.
            unsafe {
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("DeckFlux test"),
                    WS_POPUP | WS_VISIBLE,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                shown.send(()).unwrap();
                let _ = wait_finish.recv();
                let _ = DestroyWindow(window);
            }
        });
        wait_shown.recv().unwrap();
        let (done, wait_done) = mpsc::channel();
        thread::spawn(move || done.send(super::windows().len()));
        let listed = wait_done.recv_timeout(Duration::from_secs(5));
        finish.send(()).unwrap();
        owner.join().unwrap();
        assert!(listed.is_ok(), "waited for our own window");
    }
}
