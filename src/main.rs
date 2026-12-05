//! Bot Chat: a desktop chat app for your personal Bots, rebuilt to look like
//! the original. `--screenshot <file.png>` draws ~120 frames, saves the window
//! picture and exits (used by Craft Anything's checks).

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod outlook;
mod pdfview;
mod mcp;
mod mcp_auth;
mod chromeaddon;
// Saved keys on Linux (Windows has Credential Manager, a Mac the Keychain).
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
mod filestore;
mod botpc;
mod update;
mod install;
mod chatapps;
mod chatgpt_plan;
mod balance;
mod pages;
mod botshare;
mod localai;
mod secrets;
mod templates;
mod character;
mod connect;
mod control;
mod firefly;
mod google;
mod group;
mod office;
mod pictures;
mod packs;
mod web;
mod control_policy;
mod chat_view;
mod images;
mod info_pane;
mod keystore;
mod listen;
mod markdown;
mod meeting;
mod model;
mod names;
mod overlays;
mod park;
mod phone;
mod push;
mod reply;
mod routines;
mod search;
mod settings_view;
mod sidebar;
mod skills;
mod stt;
mod team;
mod theme;
mod tts;
mod voice;
mod vview;
mod widgets;

use std::path::PathBuf;

/// The original window measured 1273×1392 in the reference picture.
const CHECK_SIZE: [f32; 2] = [1273.0, 1392.0];
/// The original's first-run size and minimum (electron main: bounds 1040×760, min 512×520).
const NORMAL_SIZE: [f32; 2] = [1040.0, 760.0];
const MIN_SIZE: [f32; 2] = [512.0, 520.0];
const ICON_SIZE: u32 = 64;

fn screenshot_arg() -> Result<Option<PathBuf>, String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            return match args.next() {
                Some(p) => Ok(Some(PathBuf::from(p))),
                None => Err("--screenshot needs a file name, like --screenshot shot.png".into()),
            };
        }
    }
    Ok(None)
}

/// The window and taskbar icon: the pink Bot face on transparent ground.
fn icon() -> egui::IconData {
    let n = ICON_SIZE as f32;
    let poly: Vec<(f32, f32)> = widgets::BLOB.iter().map(|(x, y)| (n / 2.0 + x * n * 0.46, n / 2.0 + y * n * 0.46 + 2.0)).collect();
    let inside = |px: f32, py: f32| {
        let mut odd = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
                odd = !odd;
            }
            j = i;
        }
        odd
    };
    let eye = |px: f32, py: f32| {
        [(0.04f32, -0.5f32, -0.12f32), (0.44, -0.56, -0.18)].iter().any(|(dx, t, b)| {
            let x = n / 2.0 + dx * n * 0.46;
            (px - x).abs() < n * 0.05 && py > n / 2.0 + t * n * 0.46 && py < n / 2.0 + b * n * 0.46
        })
    };
    let mut rgba = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let mut cover = 0.0;
            let mut white = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (px, py) = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                    if inside(px, py) {
                        cover += 1.0 / 16.0;
                        if eye(px, py) {
                            white += 1.0 / 16.0;
                        }
                    }
                }
            }
            let w = if cover > 0.0 { white / cover } else { 0.0 };
            let mixc = |a: f32, b: f32| (a * (1.0 - w) + b * w) as u8;
            rgba.extend_from_slice(&[mixc(249.0, 255.0), mixc(52.0, 255.0), mixc(152.0, 255.0), (cover * 255.0) as u8]);
        }
    }
    egui::IconData { rgba, width: ICON_SIZE, height: ICON_SIZE }
}

/// The web-request program: Windows has curl.exe built in; Macs and Linux have curl.
#[cfg(windows)]
pub const CURL: &str = "curl.exe";
#[cfg(not(windows))]
pub const CURL: &str = "curl";

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--after-update") {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    // The updater runs a downloaded version with this before trusting it.
    if std::env::args().any(|a| a == "--self-check") {
        println!("botchat {}", update::BUILD);
        std::process::exit(0);
    }
    // For testing updates without a window: runs the same scheduled checks, prints what the person would be told, and ends.
    if std::env::args().any(|a| a == "--update-watch") {
        update::start(true);
        for _ in 0..600 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Some(said) = update::news() {
                println!("{said}");
                std::process::exit(0);
            }
            if update::READY.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                println!("ready: update {}", update::READY.load(std::sync::atomic::Ordering::SeqCst));
                std::process::exit(0);
            }
        }
        println!("nothing happened");
        std::process::exit(1);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    filestore::install();
    std::panic::set_hook(Box::new(|info| tell_problem(&format!("Bot Chat stopped because of a problem:

{info}"))));
    // `--control-selftest "<app name>" out.png`: checks the Control this PC
    // Windows layer only (opens that Start menu app, saves one screenshot,
    // reads the screen's controls); no AI, no clicks, no typing.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--control-selftest") {
        control::win::dpi_aware();
        let which = args.get(2).cloned().unwrap_or_else(|| "notepad".into());
        let out = PathBuf::from(args.get(3).cloned().unwrap_or_else(|| "control-selftest.png".into()));
        match control::selftest(&which, &out) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // `--connect-google`: Google sign-in from the key file in Downloads; the
    // outcome (never a secret) goes to google-connect.txt in Bot Chat's folder.
    if args.get(1).map(String::as_str) == Some("--connect-google") {
        let said = match google::connect_from_downloads() {
            Ok(s) => format!("connected as {}", if s.email.is_empty() { "(email not read)" } else { s.email.as_str() }),
            Err(e) => format!("not connected: {e}"),
        };
        if let Some(dir) = model::app_dir() {
            let _ = std::fs::write(dir.join("google-connect.txt"), &said);
        }
        println!("{said}");
        return Ok(());
    }
    // `--connect-firefly <address>`: Firefly sign-in (opens the browser, then waits
    // for the key page to be copied); the outcome (never the key) goes to firefly-connect.txt.
    if args.get(1).map(String::as_str) == Some("--connect-firefly") {
        let said = match firefly::sign_in(args.get(2).map(String::as_str).unwrap_or("hillside.fireflycloud.net")) {
            Ok(s) => format!("connected as {}", if s.name.is_empty() { "(name not read)" } else { s.name.as_str() }),
            Err(e) => format!("not connected: {e}"),
        };
        if let Some(dir) = model::app_dir() {
            let _ = std::fs::write(dir.join("firefly-connect.txt"), &said);
        }
        println!("{said}");
        return Ok(());
    }
    // A shared copy installs itself (with shortcuts) the first time, then opens from there.
    if install::run() {
        return Ok(());
    }
    let shot = match screenshot_arg() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let checking = shot.is_some();
    let data = match (checking, std::env::var_os("BOTCHAT_DATA")) {
        (false, _) => model::load(),
        // For pictures of a conversation: read a saved-chats file without writing to it.
        (true, Some(path)) => model::load_from(std::path::Path::new(&path)),
        (true, None) => model::Data::fresh(),
    };
    let mut data = data;
    if !checking {
        catch_crashes();
        // Start-up rescue: if the last start never showed a window, start this one in a plain window
        // (its saved size and place may be what stopped it).
        if let Some(d) = model::app_dir() {
            let marker = d.join("starting");
            if marker.exists() {
                data.layout.window = None;
                data.layout.maximized = false;
            }
            let _ = std::fs::create_dir_all(&d);
            let _ = std::fs::write(&marker, b"1");
        }
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Bot Chat")
        .with_icon(std::sync::Arc::new(icon()))
        .with_decorations(false)
        .with_drag_and_drop(true)
        .with_min_inner_size(MIN_SIZE);
    if checking {
        viewport = viewport.with_inner_size(CHECK_SIZE).with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    } else {
        match data.layout.window {
            Some([x, y, w, h]) if w >= MIN_SIZE[0] && h >= MIN_SIZE[1] && park::sane_position(x, y) => {
                viewport = viewport.with_position([x, y]).with_inner_size([w, h]);
            }
            _ => viewport = viewport.with_inner_size(NORMAL_SIZE),
        }
        if data.layout.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    if !checking {
        update::start(data.settings.auto_updates);
    }
    let r = eframe::run_native("Bot Chat", options, Box::new(move |cc| Ok(Box::new(app::BotApp::new(cc, data, shot)))));
    if let Err(e) = &r {
        tell_problem(&format!("Bot Chat couldn't open its window: {e}"));
    }
    r
}

/// A crash that isn't a Rust panic (for example in a graphics driver) still says what happened.
fn catch_crashes() {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Record {
            code: u32,
            flags: u32,
            next: *mut Record,
            address: *mut std::ffi::c_void,
        }
        #[repr(C)]
        struct Pointers {
            record: *mut Record,
            context: *mut std::ffi::c_void,
        }
        extern "system" fn on_crash(p: *mut Pointers) -> i32 {
            let (code, at) = unsafe { p.as_ref().and_then(|p| p.record.as_ref()).map(|r| (r.code, r.address as usize)).unwrap_or((0, 0)) };
            tell_problem(&format!("Bot Chat crashed (Windows error 0x{code:08X} at 0x{at:X}). Open it again: it will start in a plain window. If it keeps happening, send Max this message."));
            1
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn SetUnhandledExceptionFilter(f: Option<extern "system" fn(*mut Pointers) -> i32>) -> *mut std::ffi::c_void;
        }
        unsafe {
            SetUnhandledExceptionFilter(Some(on_crash));
        }
    }
}

/// Shows a problem in a plain Windows message box (and keeps it in Bot Chat's folder as problem.txt),
/// so a failed start is never silent.
fn tell_problem(text: &str) {
    if let Some(dir) = model::app_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("problem.txt"), text);
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (w(text), w("Bot Chat"));
        unsafe {
            MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10);
        }
    }
}
