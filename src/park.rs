//! Keeps Bot Chat working for the phone while its window is minimised.
//!
//! A minimised window gets no frames on Windows, and everything the phone asks
//! for (messages, replies, calls, saving) is done in the window's frame loop,
//! so minimising Bot Chat froze the phone until the window came back.
//!
//! While phone access is on, a minimised window is "parked" instead: put back
//! as a normal window far off the screen, without taking the keyboard. To the
//! person it looks minimised (nothing on screen, still on the taskbar), but
//! the frame loop keeps running. Clicking it on the taskbar (or Alt+Tab)
//! gives it the keyboard, and the app then moves it back to where it was.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static WANTED: AtomicBool = AtomicBool::new(false);
static PARKED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Since it was parked, the window has been without the keyboard at least once.
static LOST_FOCUS: AtomicBool = AtomicBool::new(false);
/// Where the window was (left, top, right, bottom), whether it was maximised, and when it was parked.
static HOME: Mutex<Option<([i32; 4], bool, std::time::Instant)>> = Mutex::new(None);

/// Far enough away for any set of monitors.
const AWAY: i32 = -30_000;

/// Phone access is on (park when minimised) or off (leave minimising alone).
pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    if on && !STARTED.swap(true, Ordering::Relaxed) {
        std::thread::spawn(watch);
    }
}

/// The window is off screen, standing in for "minimised".
pub fn parked() -> bool {
    PARKED.load(Ordering::Relaxed)
}

fn parked_for() -> Option<std::time::Duration> {
    HOME.lock().ok().and_then(|h| h.map(|(_, _, at)| at.elapsed()))
}

/// Called every frame with whether the window has the keyboard. A parked
/// window comes back when it is given the keyboard again after having been
/// without it (the person picked it on the taskbar or with Alt+Tab). If it
/// somehow never lost the keyboard, it comes back after a few seconds rather
/// than sit out of sight taking what's typed.
pub fn focus(focused: bool) {
    if !parked() {
        return;
    }
    let Some(age) = parked_for() else { return };
    if !focused {
        LOST_FOCUS.store(true, Ordering::Relaxed);
    } else if (LOST_FOCUS.load(Ordering::Relaxed) && age > std::time::Duration::from_millis(700)) || age > std::time::Duration::from_secs(5) {
        unpark();
    }
}

/// The window's place while parked isn't one to remember.
pub fn sane_position(x: f32, y: f32) -> bool {
    x > -5000.0 && y > -5000.0 && x < 20_000.0 && y < 20_000.0
}

#[cfg(not(windows))]
fn watch() {}

#[cfg(not(windows))]
pub fn unpark() {
    PARKED.store(false, Ordering::Relaxed);
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    pub type Hwnd = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Placement {
        pub length: u32,
        pub flags: u32,
        pub show_cmd: u32,
        pub min: [i32; 2],
        pub max: [i32; 2],
        pub normal: Rect,
    }
    pub const SW_SHOWNOACTIVATE: u32 = 4;
    pub const SW_MAXIMIZE: i32 = 3;
    pub const SW_SHOWMAXIMIZED: u32 = 3;
    pub const WPF_RESTORETOMAXIMIZED: u32 = 2;
    pub const HWND_BOTTOM: Hwnd = 1 as Hwnd;
    pub const SWP_NOZORDER: u32 = 4;
    pub const SWP_NOACTIVATE: u32 = 0x10;
    #[link(name = "user32")]
    extern "system" {
        pub fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
        pub fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        pub fn IsIconic(h: Hwnd) -> i32;
        pub fn GetWindowPlacement(h: Hwnd, p: *mut Placement) -> i32;
        pub fn SetWindowPlacement(h: Hwnd, p: *const Placement) -> i32;
        pub fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, ht: i32, flags: u32) -> i32;
        pub fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
        pub fn GetForegroundWindow() -> Hwnd;
        pub fn GetShellWindow() -> Hwnd;
        pub fn SetForegroundWindow(h: Hwnd) -> i32;
    }

    /// This program's own "Bot Chat" window.
    pub fn own_window() -> Option<Hwnd> {
        let title: Vec<u16> = "Bot Chat".encode_utf16().chain(std::iter::once(0)).collect();
        let mut h: Hwnd = std::ptr::null_mut();
        for _ in 0..64 {
            // SAFETY: plain window lookups with a NUL-terminated title.
            h = unsafe { FindWindowExW(std::ptr::null_mut(), h, std::ptr::null(), title.as_ptr()) };
            if h.is_null() {
                return None;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid == std::process::id() {
                return Some(h);
            }
        }
        None
    }
}

/// Looks a few times a second: a minimised window, with phone access on, is parked.
#[cfg(windows)]
fn watch() {
    use win::*;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if !WANTED.load(Ordering::Relaxed) {
            continue;
        }
        let Some(h) = own_window() else { continue };
        // SAFETY: plain Win32 calls on this program's own window with a correctly sized struct.
        unsafe {
            if IsIconic(h) == 0 {
                continue;
            }
            let mut p = Placement { length: std::mem::size_of::<Placement>() as u32, ..Default::default() };
            if GetWindowPlacement(h, &mut p) == 0 {
                continue;
            }
            let already = PARKED.load(Ordering::Relaxed);
            let (home, was_max) = match HOME.lock().ok().and_then(|g| *g) {
                // Minimised again while parked: its home is the one remembered.
                Some((r, m, _)) if already => (r, m),
                _ => ([p.normal.left, p.normal.top, p.normal.right, p.normal.bottom], p.flags & WPF_RESTORETOMAXIMIZED != 0 || p.show_cmd == SW_SHOWMAXIMIZED),
            };
            let (w, ht) = ((home[2] - home[0]).max(400), (home[3] - home[1]).max(300));
            if let Ok(mut g) = HOME.lock() {
                *g = Some((home, was_max, std::time::Instant::now()));
            }
            if !already {
                LOST_FOCUS.store(false, Ordering::Relaxed);
            }
            PARKED.store(true, Ordering::Relaxed);
            // Un-minimise without taking the keyboard, then move it away at once.
            // (SetWindowPlacement alone won't do it: Windows pulls an off-screen
            // placement back onto a monitor; SetWindowPos is taken as given.)
            p.flags = 0;
            p.show_cmd = SW_SHOWNOACTIVATE;
            SetWindowPlacement(h, &p);
            SetWindowPos(h, HWND_BOTTOM, AWAY, AWAY, w, ht, SWP_NOACTIVATE);
            // Out of sight shouldn't keep the keyboard: hand it to the desktop.
            if GetForegroundWindow() == h {
                let shell = GetShellWindow();
                if !shell.is_null() {
                    SetForegroundWindow(shell);
                }
            }
        }
    }
}

/// Puts the parked window back where it was (the person asked for it).
#[cfg(windows)]
pub fn unpark() {
    use win::*;
    if !PARKED.swap(false, Ordering::Relaxed) {
        return;
    }
    let Some((home, was_max, _)) = HOME.lock().ok().and_then(|mut g| g.take()) else { return };
    let Some(h) = own_window() else { return };
    // SAFETY: plain Win32 calls on this program's own window.
    unsafe {
        SetWindowPos(h, std::ptr::null_mut(), home[0], home[1], home[2] - home[0], home[3] - home[1], SWP_NOZORDER);
        if was_max {
            ShowWindow(h, SW_MAXIMIZE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parked_place_is_never_remembered() {
        assert!(sane_position(0.0, 0.0) && sane_position(-8.0, -8.0) && sane_position(1920.0, 300.0));
        assert!(!sane_position(AWAY as f32, AWAY as f32) && !sane_position(-32000.0, -32000.0));
        assert!(!parked());
        focus(true);
        assert!(!parked());
    }
}
