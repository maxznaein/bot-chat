//! Keeps a shared copy of Bot Chat up to date by itself. Every few hours it reads a small note on
//! Google Drive ("botchat-update.json": the newest build number and its signature); if there's a newer
//! build it downloads it, checks the signature against the key built into this app (so only builds
//! signed on Max's laptop are ever used), and swaps it in. The new version starts next time Bot Chat opens.
//! Builds made without BOTCHAT_BUILD (the ones on Max's own laptop) never update themselves.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// This build's number (0 = a home build that doesn't update itself).
pub const BUILD: u64 = parse(option_env!("BOTCHAT_BUILD"));
/// A Google Doc holding {"build": N, "sig": ..., "file": <Drive id of that build>}, read as plain text.
const MANIFEST: &str = "https://docs.google.com/document/d/1NN6WczXW6E8R8uesV2P17qFmraxIBA45SFZMwujj-0M/export?format=txt";

fn package_url(id: &str) -> Option<String> {
    id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_').then(|| format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"))
}
/// The public half of the signing key on Max's laptop (P-256, uncompressed).
const PUBLIC_KEY: &str = "04b20e2f4279768b88925b29a0938e53ecf6054de86c91a958d9d2875df945bf6f47304ce7c57208a0729ecdc2ff6556a1c7f42f96ef5fc12a5ba261aab8680032";

/// The "new version ready" bar was closed for now.
pub static DISMISSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens the new version and closes this one.
pub fn restart(ctx: &egui::Context) {
    if let Ok(exe) = std::env::current_exe() {
        if std::process::Command::new(exe).spawn().is_ok() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// The build waiting to start next time (0 = none).
pub static READY: AtomicU64 = AtomicU64::new(0);

/// Settings > Updates > Automatic Updates. When off, nothing downloads unless Check for Updates is pressed.
pub static AUTO: AtomicBool = AtomicBool::new(true);
/// A check or download is running right now, and how far along it is (0 to 100, roughly).
pub static BUSY: AtomicBool = AtomicBool::new(false);
pub static PERCENT: AtomicU64 = AtomicU64::new(0);
/// The person pressed Check for Updates, so the "Updating" page shows while it downloads.
pub static SHOW: AtomicBool = AtomicBool::new(false);
/// What the last check found, in words ("" = nothing yet).
pub static NOTE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn note(s: &str) {
    if let Ok(mut n) = NOTE.lock() {
        *n = s.to_string();
    }
}
pub fn last_note() -> String {
    NOTE.lock().map(|n| n.clone()).unwrap_or_default()
}

/// Check for Updates: looks now (even with Automatic Updates off) and installs a newer build if there is one.
pub fn check_now() {
    if BUILD == 0 {
        note("This copy was built on the laptop, so it doesn't update itself.");
        return;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    SHOW.store(true, Ordering::SeqCst);
    note("");
    std::thread::spawn(|| {
        match check_once() {
            Ok(Some(b)) => note(&format!("Update {b} is ready. Restart to use it.")),
            Ok(None) => note("Bot Chat is up to date."),
            Err(e) => note(&format!("Couldn't check: {e}")),
        }
        BUSY.store(false, Ordering::SeqCst);
        SHOW.store(false, Ordering::SeqCst);
    });
}

const fn parse(s: Option<&str>) -> u64 {
    let Some(s) = s else { return 0 };
    let b = s.as_bytes();
    let mut i = 0;
    let mut n: u64 = 0;
    while i < b.len() {
        if b[i] < b'0' || b[i] > b'9' {
            return 0;
        }
        n = n * 10 + (b[i] - b'0') as u64;
        i += 1;
    }
    n
}

fn hex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// What gets signed: the build number and the program itself.
pub fn signed_message(build: u64, exe: &[u8]) -> Vec<u8> {
    let mut m = format!("botchat-update:{build}:").into_bytes();
    m.extend_from_slice(exe);
    m
}

pub fn signature_ok(build: u64, exe: &[u8], sig_hex: &str) -> bool {
    use p256::ecdsa::signature::Verifier;
    let (Some(k), Some(s)) = (hex(PUBLIC_KEY), hex(sig_hex)) else { return false };
    let (Ok(key), Ok(sig)) = (p256::ecdsa::VerifyingKey::from_sec1_bytes(&k), p256::ecdsa::Signature::from_der(&s)) else { return false };
    key.verify(&signed_message(build, exe), &sig).is_ok()
}

/// `expect` is a guess at the file's size (bytes) so the bar can move; 0 = no bar.
fn download(url: &str, to: &std::path::Path, expect: u64) -> Result<(), String> {
    let mut cmd = std::process::Command::new(crate::CURL);
    cmd.args(["-sSL", "--max-time", "300", "-o"]).arg(to).arg(url);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if expect > 0 {
            let got = std::fs::metadata(to).map(|m| m.len()).unwrap_or(0);
            PERCENT.store(10 + (got * 80 / expect).min(80), Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    if status.success() { Ok(()) } else { Err("download failed".into()) }
}

fn check_once() -> Result<Option<u64>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no folder")?.to_path_buf();
    let tmp = std::env::temp_dir();
    let note = tmp.join(format!("botchat-update-{}.json", std::process::id()));
    PERCENT.store(5, Ordering::SeqCst);
    download(MANIFEST, &note, 0)?;
    let text = String::from_utf8_lossy(&std::fs::read(&note).map_err(|e| e.to_string())?).to_string();
    // The Doc comes back as text (maybe with a byte-order mark and line breaks): the note is the {...} in it.
    let json = text.find('{').and_then(|a| text.rfind('}').map(|b| &text[a..=b])).ok_or("no update note")?;
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "no update note")?;
    let _ = std::fs::remove_file(&note);
    let build = v["build"].as_u64().unwrap_or(0);
    if build <= BUILD.max(READY.load(Ordering::SeqCst)) {
        return Ok(None);
    }
    let sig = v["sig"].as_str().ok_or("unsigned")?.to_string();
    let gz = tmp.join(format!("botchat-update-{}.gz", std::process::id()));
    let url = package_url(v["file"].as_str().unwrap_or_default()).ok_or("the update note has no file")?;
    // The package is about the size of this program once zipped (roughly 40%), good enough to move the bar.
    let expect = std::fs::metadata(&exe).map(|m| m.len() * 2 / 5).unwrap_or(0);
    PERCENT.store(10, Ordering::SeqCst);
    download(&url, &gz, expect)?;
    PERCENT.store(93, Ordering::SeqCst);
    let mut new = Vec::new();
    {
        use std::io::Read;
        let f = std::fs::File::open(&gz).map_err(|e| e.to_string())?;
        flate2::read::GzDecoder::new(f).read_to_end(&mut new).map_err(|_| "the download was damaged")?;
    }
    let _ = std::fs::remove_file(&gz);
    if !signature_ok(build, &new, &sig) {
        return Err("the new version's signature didn't check out, so it wasn't used".into());
    }
    // A running program can be renamed on Windows (not overwritten): the old one steps aside.
    let staged = dir.join("bot-chat.new.exe");
    let old = dir.join("bot-chat.old.exe");
    std::fs::write(&staged, &new).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.to_string());
    }
    PERCENT.store(100, Ordering::SeqCst);
    READY.store(build, Ordering::SeqCst);
    Ok(Some(build))
}

/// Starts the checks (a minute after opening, then every 6 hours). Does nothing in home builds.
pub fn start(auto: bool) {
    AUTO.store(auto, Ordering::SeqCst);
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        let _ = std::fs::remove_file(dir.join("bot-chat.old.exe"));
    }
    // For looking at the "new version ready" page: BOTCHAT_PREVIEW_UPDATE=13 shows it (Restart just reopens this app).
    if let Some(n) = std::env::var("BOTCHAT_PREVIEW_UPDATE").ok().and_then(|v| v.parse::<u64>().ok()) {
        READY.store(n, Ordering::SeqCst);
    }
    if BUILD == 0 {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if AUTO.load(Ordering::SeqCst) && !BUSY.swap(true, Ordering::SeqCst) {
                match check_once() {
                    Ok(Some(b)) => eprintln!("Bot Chat update {b} is ready for next time."),
                    Ok(None) => {}
                    Err(e) => eprintln!("Update check: {e}"),
                }
                BUSY.store(false, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_a_bad_signature() {
        assert!(!super::signature_ok(5, b"hello", "3006020101020101"));
        assert_eq!(super::parse(Some("42")), 42);
        assert_eq!(super::parse(None), 0);
    }
}
