//! Builds the app's icon into bot-chat.exe, so the taskbar, Alt+Tab, the Start
//! menu and File Explorer show Bot Chat's face instead of Windows' generic
//! program picture. Uses the Windows SDK's resource compiler (rc.exe); if it
//! isn't installed the build still works, just without the icon.

use std::path::PathBuf;
use std::process::Command;

fn rc_exe() -> Option<PathBuf> {
    let kits = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?).join("Windows Kits").join("10").join("bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits).ok()?.filter_map(|e| e.ok()).map(|e| e.path().join("x64").join("rc.exe")).filter(|p| p.is_file()).collect();
    versions.sort();
    versions.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=assets/bot-chat.rc");
    println!("cargo:rerun-if-changed=assets/bot-chat.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe (Windows SDK) not found: bot-chat.exe is built without its icon");
        return;
    };
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("bot-chat.res");
    let done = Command::new(rc).arg("/nologo").arg("/fo").arg(&out).arg("assets/bot-chat.rc").status();
    match done {
        // Only the app itself gets the icon (not the test program).
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=bot-chat={}", out.display()),
        other => println!("cargo:warning=the icon wasn't built in (rc.exe: {other:?})"),
    }
}
