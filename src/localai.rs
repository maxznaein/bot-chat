//! Local AI with Ollama: which models are on this PC (with their sizes), whether one is big
//! enough to follow a Bot's instructions, and a one-click download of a good one.
//! Everything runs on this PC; downloads come from Ollama's own library and only start when
//! the person presses Download.

use std::io::BufRead;
use std::sync::Mutex;

const OLLAMA: &str = "http://localhost:11434";

/// The model to suggest for this computer: (name, download size, why). A laptop without a
/// graphics card runs everything on its processor, so it gets a small, quick model; a Mac with
/// an Apple chip or a PC with an NVIDIA card runs bigger (smarter) models just as fast.
/// All are "instruct" models that answer straight away (no long private thinking first).
pub fn recommended() -> (&'static str, &'static str, &'static str) {
    static PICK: std::sync::OnceLock<(&str, &str, &str)> = std::sync::OnceLock::new();
    *PICK.get_or_init(|| pick_for(memory_gb(), fast_chip()))
}

fn pick_for(gb: u64, fast: bool) -> (&'static str, &'static str, &'static str) {
    match (fast, gb) {
        (true, 24..) => ("qwen3:14b", "9.3 GB", "your computer has a fast AI chip and plenty of memory"),
        (true, 12..) => ("qwen3:8b", "5.2 GB", "your computer has a fast AI chip"),
        _ => ("qwen3:4b-instruct", "2.5 GB", "it's quick on a computer without a graphics card"),
    }
}

/// Memory (RAM) in GB, or 0 if unknown.
pub fn memory_gb() -> u64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx { len: u32, load: u32, total: u64, avail: u64, page_total: u64, page_avail: u64, virt_total: u64, virt_avail: u64, ext: u64 }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(m: *mut MemoryStatusEx) -> i32;
        }
        let mut m = MemoryStatusEx { len: std::mem::size_of::<MemoryStatusEx>() as u32, load: 0, total: 0, avail: 0, page_total: 0, page_avail: 0, virt_total: 0, virt_avail: 0, ext: 0 };
        // SAFETY: m is a correctly sized MEMORYSTATUSEX with its length filled in.
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            return m.total / 1_000_000_000;
        }
        0
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output().ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok()).map_or(0, |b| b / 1_000_000_000)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::fs::read_to_string("/proc/meminfo").ok()
            .and_then(|t| t.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse::<u64>().ok()))
            .map_or(0, |kb| kb / 1_000_000)
    }
}

/// Does this computer have a chip that runs AI models fast: an Apple chip, or an NVIDIA card?
pub fn fast_chip() -> bool {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return true;
    }
    let mut c = std::process::Command::new("nvidia-smi");
    c.arg("-L");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.output().is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("GPU"))
}

/// Is this local model small (so it gets the short version of a Bot's rules)? Checked once per model.
pub fn is_small(name: &str) -> bool {
    static SEEN: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
    if let Some(&(_, s)) = SEEN.lock().ok().and_then(|v| v.iter().find(|(n, _)| n == name).cloned()).as_ref() {
        return s;
    }
    let small = models().and_then(|m| m.into_iter().find(|m| m.name == name || m.name == format!("{name}:latest"))).map_or(true, |m| m.bytes < SMALL);
    if let Ok(mut v) = SEEN.lock() {
        v.push((name.to_string(), small));
    }
    small
}
/// Models under this size (on disk) read a Bot's full rules too slowly on most computers.
const SMALL: u64 = 6_000_000_000;
/// Models smaller than this (on disk) are too small to follow a Bot's instructions well.
const TOO_SMALL: u64 = 1_600_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub name: String,
    pub bytes: u64,
}

impl Model {
    pub fn too_small(&self) -> bool {
        self.bytes > 0 && self.bytes < TOO_SMALL
    }
    pub fn label(&self) -> String {
        let gb = self.bytes as f64 / 1e9;
        if self.too_small() { format!("{} ({gb:.1} GB, too small for Bots)", self.name) } else { format!("{} ({gb:.1} GB)", self.name) }
    }
}

fn curl() -> std::process::Command {
    let mut c = std::process::Command::new(crate::CURL);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// The chat models on this PC (not embedding models, and not Bot Chat's own copies).
pub fn models() -> Option<Vec<Model>> {
    let out = curl().args(["-s", "-m", "3", &format!("{OLLAMA}/api/tags")]).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(parse(&v))
}

fn parse(v: &serde_json::Value) -> Vec<Model> {
    let mut list: Vec<Model> = v["models"].as_array().into_iter().flatten().filter_map(|m| {
        let name = m["name"].as_str()?.to_string();
        (!name.contains("embed") && !name.starts_with("botchat-")).then(|| Model { name, bytes: m["size"].as_u64().unwrap_or(0) })
    }).collect();
    // Biggest (usually best) first.
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    list
}

/// A download in progress or finished: Ok("Downloading… 42%") / Ok("Ready") / Err(problem).
static PULL: Mutex<Option<Result<String, String>>> = Mutex::new(None);

pub fn pull_status() -> Option<Result<String, String>> {
    PULL.lock().ok()?.clone()
}

pub fn pulling() -> bool {
    matches!(pull_status(), Some(Ok(s)) if s != "Ready")
}

fn set(r: Result<String, String>) {
    if let Ok(mut p) = PULL.lock() {
        *p = Some(r);
    }
}

/// Downloads a model from Ollama's library in the background (only when the person asks).
pub fn pull(name: &'static str, ctx: egui::Context) {
    set(Ok("Starting the download\u{2026}".into()));
    std::thread::spawn(move || {
        let body = format!("{{\"model\":\"{name}\"}}");
        let child = curl().args(["-s", "-N", "-X", "POST", &format!("{OLLAMA}/api/pull"), "-d", &body]).stdout(std::process::Stdio::piped()).spawn();
        let Ok(mut child) = child else {
            set(Err("Couldn't reach Ollama. Is it installed and running?".into()));
            return;
        };
        let mut done = false;
        if let Some(out) = child.stdout.take() {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                if let Some(e) = v["error"].as_str() {
                    set(Err(format!("Ollama couldn't download it: {e}")));
                    let _ = child.wait();
                    return;
                }
                let status = v["status"].as_str().unwrap_or("");
                if status == "success" {
                    done = true;
                } else if let (Some(t), Some(c)) = (v["total"].as_u64(), v["completed"].as_u64()) {
                    if t > 100_000_000 {
                        set(Ok(format!("Downloading\u{2026} {}%", c * 100 / t.max(1))));
                    }
                } else if !status.is_empty() {
                    set(Ok(format!("Downloading\u{2026} ({status})")));
                }
                ctx.request_repaint();
            }
        }
        let _ = child.wait();
        set(if done { Ok("Ready".into()) } else { Err("The download stopped. Check your internet and try again.".into()) });
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_models_are_flagged_and_copies_hidden() {
        let v = serde_json::json!({ "models": [
            { "name": "qwen3:0.6b", "size": 522_000_000u64 },
            { "name": "botchat-qwen3-0.6b:latest", "size": 522_000_000u64 },
            { "name": "nomic-embed-text:latest", "size": 274_000_000u64 },
            { "name": "qwen3:8b", "size": 5_200_000_000u64 }
        ]});
        let m = parse(&v);
        assert_eq!(m.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["qwen3:8b", "qwen3:0.6b"]);
        assert!(m[1].too_small() && !m[0].too_small());
        assert!(m[1].label().contains("too small"));
    }

    #[test]
    fn bigger_models_only_for_fast_computers() {
        assert_eq!(pick_for(31, false).0, "qwen3:4b-instruct");
        assert_eq!(pick_for(16, true).0, "qwen3:8b");
        assert_eq!(pick_for(32, true).0, "qwen3:14b");
        assert_eq!(pick_for(0, false).0, "qwen3:4b-instruct");
        assert!(memory_gb() > 0);
    }
}
