//! Phone access: a small web server (port 8787, on a background thread) that
//! serves one phone page and a JSON API for your chats, so you can use Bot Chat
//! from your iPhone over Tailscale. Every API call must carry the pairing token
//! (`Authorization: Bearer <token>`). The server never touches files, settings,
//! "Control this PC" or the Claude key: it reads a snapshot the window publishes
//! and hands new messages to the window, which sends them with the same reply flow.

use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const PORT: u16 = 8787;
const KEY_SERVICE: &str = "Bot Chat";
const KEY_USER: &str = "phone-token";
const MAX_BODY: usize = 64 * 1024;
const MAX_TEXT: usize = 20_000;

/// What the window has published for the phone to read.
#[derive(Default)]
pub struct Snapshot {
    pub chats: String,
    pub messages: HashMap<u64, String>,
    /// Your initial for the round badge on the phone's home screen.
    pub me: String,
    /// The home-screen icon (PNG): the main Bot's face.
    pub icon: Vec<u8>,
    /// Settings → the phone's settings sheet (JSON; never keys, only whether they're set).
    pub settings: String,
    /// For real-time calls, per chat: what the call is told (who the Bot is,
    /// the recent chat) and its ChatGPT voice. Never sent to the phone.
    pub briefs: HashMap<u64, (String, String)>,
    /// For a real-time call with the manager, per chat: how its teammates
    /// answer the jobs it hands them. Never sent to the phone.
    pub team: HashMap<u64, crate::model::Account>,
    /// The Bots' names and the person's words, so a call writes them down right.
    pub names: String,
    /// The skills there are, as JSON for the phone's + menu: name, whether
    /// it's switched on, and what it's for.
    pub skills: String,
    /// Pictures and videos in the chats, for showing on the phone: where each
    /// is on this PC, by "chat/message/attachment" (the numbers in its address).
    pub files: HashMap<String, std::path::PathBuf>,
}

/// `POST /api/chats/<id>/team`: a job for a teammate on a real-time call.
pub fn team_request(method: &str, path: &str) -> Option<u64> {
    let id = path.strip_prefix("/api/chats/")?.strip_suffix("/team")?;
    (method == "POST" && !id.is_empty() && id.len() <= 12 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.parse().ok()).flatten()
}

/// The teammate's name (up to 40 characters) and the job (up to 2000), both needed.
pub fn team_job(body: &str) -> Result<(String, String), &'static str> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "not JSON")?;
    let text = |k: &str| v[k].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let (Some(name), Some(job)) = (text("name"), text("job")) else { return Err("a name and a job are needed") };
    if name.chars().count() > 40 || job.chars().count() > 2000 {
        return Err("too long");
    }
    Ok((name, job))
}

/// `GET /api/att/<chat>/<message>/<attachment>`: the key of a picture or
/// video in a chat (see `Snapshot::files`).
pub fn media_request(method: &str, path: &str) -> Option<String> {
    let key = path.strip_prefix("/api/att/")?;
    let ok = method == "GET" && key.split('/').count() == 3 && key.split('/').all(|p| !p.is_empty() && p.len() <= 12 && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| key.to_string())
}

/// Which bytes of a file `len` long a `Range` header asks for: (first, last,
/// whether it is only part). iPhone plays a video only if it can ask for
/// parts of it. Anything it can't make sense of gets the whole file.
pub fn byte_range(header: Option<&str>, len: u64) -> (u64, u64, bool) {
    let whole = (0, len.saturating_sub(1), false);
    let Some((a, b)) = header.and_then(|h| h.trim().strip_prefix("bytes=")).and_then(|r| r.split_once('-')) else { return whole };
    if len == 0 || b.contains(',') {
        return whole;
    }
    let last = len - 1;
    match (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
        (Ok(s), Ok(e)) if s <= e && s <= last => (s, e.min(last), true),
        (Ok(s), Err(_)) if b.trim().is_empty() && s <= last => (s, last, true),
        // "bytes=-500": the last 500.
        (Err(_), Ok(n)) if a.trim().is_empty() && n > 0 => (len.saturating_sub(n), last, true),
        _ => whole,
    }
}

/// The kind of file, for the phone's browser.
pub fn media_type(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let ext = n.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// "image", "video" or "file": how the phone shows an attachment.
pub fn media_kind(name: &str) -> &'static str {
    let t = media_type(name);
    if t.starts_with("image/") {
        "image"
    } else if t.starts_with("video/") {
        "video"
    } else {
        "file"
    }
}

/// Something the phone asked the window to do.
#[derive(Debug, PartialEq)]
pub enum Inbound {
    /// A message from the phone; `call`: said on a live voice call (short spoken answer).
    Send { chat: u64, text: String, call: bool },
    Retry { chat: u64 },
    /// The phone showed this chat: its unread dot goes (saved in data.json).
    Read { chat: u64 },
    /// One of the few settings the phone may change (see `setting_allowed`).
    Setting { key: String, value: String },
    /// A problem the phone page ran into (for phone-errors.log; never the token).
    Log(String),
    /// Create New Bot on the phone (checked by `new_bot_request`).
    NewBot { name: String, about: String, instructions: String, tint: usize, shape: usize },
    /// Bot info on the phone: rename, new face, notifications (checked by `edit_bot_request`).
    EditBot { bot: u64, name: Option<String>, tint: Option<usize>, shape: Option<usize>, notifications: Option<bool>, voice: Option<String> },
    /// Bot info → … → Make primary.
    PrimaryBot { bot: u64 },
    /// Bot info → … → Delete bot (after the phone asked "are you sure").
    DeleteBot { bot: u64 },
    /// A real-time call ended: its length and what was said (true = the person).
    CallDone { chat: u64, secs: u32, turns: Vec<(bool, String)> },
    /// A Bot brought onto the call in this chat (by name).
    CallAdd { chat: u64, name: String },
    /// A Bot on a real-time call was asked to do something on this PC.
    Computer { chat: u64, task: String },
    /// A picture, video or file from the phone, saved on this PC, to go with
    /// the next message sent to that chat.
    File { chat: u64, path: std::path::PathBuf },
    /// The + menu on the phone: which AI this chat's Bot runs on ("" = Claude).
    Brain { chat: u64, to: String },
    /// The + menu on the phone: the skill in use in this chat ("" = none).
    UseSkill { chat: u64, name: String },
    /// A reaction tapped on a message (tapping it again takes it off).
    React { chat: u64, index: usize, emoji: String },
    /// The message sheet's "Mark as unread".
    Unread { chat: u64 },
    /// The phone took back a file it had added but not sent (`name`), or all of them.
    ClearFiles { chat: u64, name: Option<String> },
    /// Bot info → Routines on the phone: a new one (checked by `routine_request`).
    NewRoutine { bot: u64, what: String, time: String, repeat: crate::model::Repeat },
    /// A routine switched on or off.
    SwitchRoutine { id: u64, on: bool },
    DeleteRoutine { id: u64 },
}

/// The longest job a routine may be given from the phone.
const MAX_ROUTINE: usize = 600;

/// `POST /api/bots/<id>/routines`: a new routine, as
/// `{"what": "...", "time": "HH:MM", "repeat": "daily|weekdays|weekly|once|hourly", "day": 0-6, "date": "YYYY-MM-DD"}`.
pub fn routine_request(bot: u64, body: &str) -> Result<Inbound, &'static str> {
    use crate::model::Repeat;
    let v = serde_json::from_str::<serde_json::Value>(body).map_err(|_| "not JSON")?;
    let what = v["what"].as_str().unwrap_or("").trim().to_string();
    if what.is_empty() {
        return Err("Say what the Bot should do.");
    }
    if what.chars().count() > MAX_ROUTINE {
        return Err("That's too long for a routine.");
    }
    let time = v["time"].as_str().unwrap_or("").trim().to_string();
    let Some(at) = crate::routines::parse_time(&time) else { return Err("Times look like 07:45 or 18:30.") };
    let repeat = match v["repeat"].as_str().unwrap_or("daily") {
        "daily" => Repeat::Daily,
        "weekdays" => Repeat::Weekdays,
        "hourly" => Repeat::Hourly,
        "weekly" => match v["day"].as_u64() {
            Some(d) if d < 7 => Repeat::Weekly(d as u8),
            _ => return Err("Pick a day of the week."),
        },
        "once" => {
            let date = v["date"].as_str().unwrap_or("").trim();
            if crate::routines::parse_date(date).is_none() {
                return Err("Dates look like 2026-12-24.");
            }
            Repeat::Once(date.to_string())
        }
        _ => return Err("That isn't a way to repeat."),
    };
    Ok(Inbound::NewRoutine { bot, what, time: at.format("%H:%M").to_string(), repeat })
}

/// `POST /api/routines/<id>`: `{"on": true|false}` or `{"delete": true}`.
pub fn routine_change(id: u64, body: &str) -> Result<Inbound, &'static str> {
    let v = serde_json::from_str::<serde_json::Value>(body).map_err(|_| "not JSON")?;
    if v["delete"].as_bool() == Some(true) {
        return Ok(Inbound::DeleteRoutine { id });
    }
    match v["on"].as_bool() {
        Some(on) => Ok(Inbound::SwitchRoutine { id, on }),
        None => Err("say on or delete"),
    }
}

/// The biggest picture, video or file the phone may send (it is held in
/// memory while it arrives).
pub const MAX_UPLOAD: usize = 200 * 1024 * 1024;

/// `POST /api/chats/<id>/files`: the chat a file is being sent to.
pub fn upload_chat(method: &str, path: &str) -> Option<u64> {
    let id = path.strip_prefix("/api/chats/")?.strip_suffix("/files")?;
    if method != "POST" {
        return None;
    }
    id.parse().ok()
}

/// A file name from the phone, made safe to save under: no folders, none of
/// the characters Windows refuses, at most 80 characters, never empty.
pub fn safe_name(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let last = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last.chars().filter(|c| !c.is_control() && !"<>:\"|?*".contains(*c)).collect();
    let clean = clean.trim().trim_matches('.').trim().to_string();
    if clean.is_empty() {
        return "file".into();
    }
    if clean.chars().count() <= 80 {
        return clean;
    }
    // Too long: keep the start and the ending (".mov").
    let ext: String = clean.rsplit_once('.').map(|(_, e)| format!(".{e}")).filter(|e| e.chars().count() <= 8).unwrap_or_default();
    let head: String = clean.chars().take(80 - ext.chars().count()).collect();
    format!("{}{ext}", head.trim_end())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push(h * 16 + l);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Does taking back the file `name` also take this saved file? Itself, and
/// (for a video) the still pictures taken from it.
pub fn taken_back(saved: &str, name: &str) -> bool {
    saved == name || saved.strip_prefix(name).is_some_and(|rest| rest.starts_with(" - frame "))
}

/// A reaction is one emoji: short, and with no letters, digits or anything
/// else you could type a message with.
pub fn reaction_ok(e: &str) -> bool {
    !e.is_empty() && e.len() <= 32 && e.chars().count() <= 8 && e.chars().all(|c| !c.is_ascii() && !c.is_alphanumeric() && !c.is_control() && !c.is_whitespace())
}

/// One value from a URL's query ("?name=a%20b" -> "a%20b", still encoded).
pub fn query_text<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

/// Saves a file from the phone under Bot Chat's own folder, in a folder of
/// its own so its name stays as it was.
fn save_upload(name: &str, data: &[u8]) -> Result<std::path::PathBuf, String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::model::app_dir().ok_or("Bot Chat's folder isn't there")?.join("uploads").join(format!("{}-{n}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    std::fs::write(&path, data).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Checks a finished real-time call from the phone: up to 400 turns of
/// plain text, each from "user" or "bot"; empty ones are dropped.
pub fn call_done_request(chat: u64, body: &str) -> Result<Inbound, &'static str> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "that isn't a call")?;
    let secs = v["secs"].as_u64().unwrap_or(0).min(24 * 3600) as u32;
    let list = v["turns"].as_array().ok_or("that isn't a call")?;
    if list.len() > 400 {
        return Err("the call is too long to save");
    }
    let mut turns = Vec::new();
    for t in list {
        let user = match t["who"].as_str() {
            Some("user") => true,
            Some("bot") => false,
            _ => return Err("that isn't a call"),
        };
        let text: String = t["text"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(4000).collect();
        if !text.trim().is_empty() {
            turns.push((user, text.trim().to_string()));
        }
    }
    if turns.is_empty() {
        return Err("nothing was said");
    }
    Ok(Inbound::CallDone { chat, secs, turns })
}

/// Checks a Bot info change: only name (1–40 characters, one line), colour,
/// shape and notifications, at least one of them.
pub fn edit_bot_request(bot: u64, body: &str) -> Result<Inbound, &'static str> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "not JSON")?;
    let obj = v.as_object().ok_or("not an object")?;
    if obj.is_empty() || obj.keys().any(|k| !matches!(k.as_str(), "name" | "tint" | "shape" | "notifications" | "voice")) {
        return Err("unknown field");
    }
    let name = match obj.get("name") {
        None => None,
        Some(serde_json::Value::String(n)) => {
            let n = n.trim().to_string();
            if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control()) {
                return Err("name must be 1 to 40 characters on one line");
            }
            Some(n)
        }
        _ => return Err("name must be text"),
    };
    let index = |k: &str, len: usize| -> Result<Option<usize>, &'static str> {
        match obj.get(k) {
            None => Ok(None),
            Some(x) => x.as_u64().filter(|&i| (i as usize) < len).map(|i| Some(i as usize)).ok_or("bad colour or shape"),
        }
    };
    let tint = index("tint", crate::theme::TINTS.len())?;
    let shape = index("shape", crate::character::SHAPES.len())?;
    let notifications = match obj.get("notifications") {
        None => None,
        Some(serde_json::Value::Bool(b)) => Some(*b),
        _ => return Err("notifications must be true or false"),
    };
    // A call voice: empty (the best available) or one of ours ("kokoro:bf_emma", "piper:…", "openai:…", "windows").
    let voice = match obj.get("voice") {
        None => None,
        Some(serde_json::Value::String(v)) if v.is_empty() => Some(String::new()),
        Some(serde_json::Value::String(v)) if crate::tts::voice_id_ok(v) && (v == "windows" || ["kokoro:", "piper:", "openai:"].iter().any(|p| v.starts_with(p))) => Some(v.clone()),
        _ => return Err("unknown voice"),
    };
    Ok(Inbound::EditBot { bot, name, tint, shape, notifications, voice })
}

/// Checks a Create New Bot request: only these fields, name 1–40 characters
/// (trimmed, one line), description up to 140, instructions up to 4000, and a
/// real colour and shape.
pub fn new_bot_request(body: &str) -> Result<Inbound, &'static str> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "not JSON")?;
    let obj = v.as_object().ok_or("not an object")?;
    if obj.keys().any(|k| !matches!(k.as_str(), "name" | "description" | "instructions" | "tint" | "shape")) {
        return Err("unknown field");
    }
    let text = |k: &str| -> Result<String, &'static str> {
        match obj.get(k) {
            None | Some(serde_json::Value::Null) => Ok(String::new()),
            Some(serde_json::Value::String(s)) => Ok(s.trim().to_string()),
            _ => Err("text fields must be text"),
        }
    };
    let (name, about, instructions) = (text("name")?, text("description")?, text("instructions")?);
    let n = name.chars().count();
    if n == 0 || n > 40 || name.chars().any(|c| c.is_control()) {
        return Err("name must be 1 to 40 characters on one line");
    }
    if about.chars().count() > 140 || about.chars().any(|c| c.is_control()) {
        return Err("description is too long");
    }
    if instructions.chars().count() > 4000 || instructions.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("instructions are too long");
    }
    let index = |k: &str, len: usize| obj.get(k).and_then(|x| x.as_u64()).filter(|&i| (i as usize) < len).map(|i| i as usize).ok_or("bad colour or shape");
    let tint = index("tint", crate::theme::TINTS.len())?;
    let shape = index("shape", crate::character::SHAPES.len())?;
    Ok(Inbound::NewBot { name, about, instructions: instructions.replace("\r\n", "\n"), tint, shape })
}

/// The shapes and colours Create New Bot offers: every shape as SVG (the
/// colour is the placeholder #010203) and every Bot colour, light and dark.
fn looks() -> &'static str {
    static LOOKS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LOOKS.get_or_init(|| {
        let shapes: Vec<serde_json::Value> = crate::character::SHAPES
            .iter()
            .enumerate()
            .map(|(i, n)| json!({ "name": n, "q": crate::character::svg(i, "#010203", false), "f": crate::character::svg(i, "#010203", true) }))
            .collect();
        let colours: Vec<serde_json::Value> = crate::theme::TINTS
            .iter()
            .enumerate()
            .map(|(i, t)| json!({ "name": t.name, "light": crate::theme::tint_hex(i, false), "dark": crate::theme::tint_hex(i, true) }))
            .collect();
        json!({ "shapes": shapes, "colours": colours }).to_string()
    })
}

/// The settings the phone's settings sheet can change, and their allowed values.
pub fn setting_allowed(key: &str, value: &str) -> bool {
    match key {
        "theme" => matches!(value, "system" | "light" | "dark"),
        "voice_provider" => matches!(value, "chatgpt" | "claude"),
        "spell_check" | "reduce_motion" | "auto_updates" => matches!(value, "true" | "false"),
        _ => false,
    }
}

pub struct Shared {
    pub token: String,
    /// Settings → Trust my Tailscale devices (kept up to date by the window).
    pub trust_tailscale: std::sync::atomic::AtomicBool,
    /// `tailscale whois` answers per address, for a minute.
    pub whois: Mutex<HashMap<std::net::IpAddr, (std::time::Instant, bool)>>,
    pub snapshot: Mutex<Snapshot>,
    pub inbox: Mutex<Vec<Inbound>>,
    /// The reply being written right now, word by word, for live calls.
    pub live: Mutex<Live>,
}

/// The newest reply as it streams in: calls start speaking its first sentence
/// while the rest is still being written. `seq` goes up with every new reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub chat: u64,
    pub seq: u64,
    pub text: String,
    pub done: bool,
    pub error: Option<String>,
    /// On a group call: the voice of the Bot answering ("" = the chat's own Bot).
    pub voice: String,
}

impl Live {
    pub fn json(&self, chat: u64) -> String {
        if self.chat == chat {
            json!({ "seq": self.seq, "chat": self.chat, "text": self.text, "done": self.done, "error": self.error, "voice": self.voice }).to_string()
        } else {
            json!({ "seq": self.seq, "chat": self.chat, "text": "", "done": true, "error": null }).to_string()
        }
    }
}

/// The version of the phone page this build serves. The page sends it with
/// every request (X-Page). Raise it whenever an older page must not carry on
/// as it is: a Home Screen app can sit on the page it first loaded for hours,
/// so fixes never reach it (Max's phone ran three fixes behind all afternoon).
pub const PAGE_VERSION: &str = "4";

/// Changes whenever the phone page itself changes, so a phone that loaded an older page can offer to update.
pub fn page_id() -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in PAGE.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Shown in the chat of a phone that is on an older page.
pub const OLD_PAGE_NOTE: &str = "Bot Chat has been updated. To get the new version: swipe up from the bottom of the screen, swipe this app away, then open it again.";

/// What an older page isn't given: a real-time call (it falls back to the
/// standard call, which can't hear itself), and a retry (the note below has a
/// Retry button on old pages; it must do nothing).
pub fn old_page_refused(method: &str, path: &str, version: Option<&str>) -> bool {
    version != Some(PAGE_VERSION) && method == "POST" && path.starts_with("/api/chats/") && (path.ends_with("/realtime") || path.ends_with("/retry"))
}

/// For an older page, a chat's messages with a note on how to restart the app
/// (in the place a reply error goes, which every version of the page shows).
/// `None`: nothing to change (an up-to-date page, another answer, or a real
/// error already showing).
pub fn for_old_page(method: &str, url: &str, status: u16, text: &str, version: Option<&str>) -> Option<String> {
    let path = url.split('?').next().unwrap_or("");
    if version == Some(PAGE_VERSION) || method != "GET" || status != 200 || !path.starts_with("/api/chats/") || !path.ends_with("/messages") {
        return None;
    }
    let mut v: serde_json::Value = serde_json::from_str(text).ok()?;
    if !v.is_object() || !v["error"].is_null() {
        return None;
    }
    v["error"] = json!(OLD_PAGE_NOTE);
    Some(v.to_string())
}

/// The token from Windows Credential Manager, or a new random one saved there.
pub fn load_or_create_token() -> Result<String, String> {
    let entry = keyring::Entry::new(KEY_SERVICE, KEY_USER).map_err(|e| e.to_string())?;
    if let Ok(t) = entry.get_password() {
        if t.len() >= 32 {
            return Ok(t);
        }
    }
    let token = new_token()?;
    entry.set_password(&token).map_err(|e| e.to_string())?;
    Ok(token)
}

/// "Reset phone access": a new token, so the old link stops working.
pub fn reset_token() -> Result<String, String> {
    let entry = keyring::Entry::new(KEY_SERVICE, KEY_USER).map_err(|e| e.to_string())?;
    let token = new_token()?;
    entry.set_password(&token).map_err(|e| e.to_string())?;
    Ok(token)
}

pub(crate) fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Bot Chat's own Chrome add-on (extension/manifest.json's key gives it this fixed id).
pub const CHROME_ADDON: &str = "chrome-extension://jhhlkladcfobogeccmnbcmmgljaeaebl";

/// The Chrome add-on on this PC links in without a token: Chrome itself stamps its requests with
/// the add-on's id, which web pages can't fake, and only requests from this PC count.
pub fn chrome_addon(loopback: bool, origin: Option<&str>) -> bool {
    loopback && origin.is_some_and(|o| o.trim() == CHROME_ADDON)
}

/// Constant-time comparison of the Authorization header with the token.
pub fn authorized(header: Option<&str>, token: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else { return false };
    let (a, b) = (given.trim().as_bytes(), token.as_bytes());
    if a.len() != b.len() || token.is_empty() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A response: status, content type and body.
pub type Reply = (u16, &'static str, String);

fn json_reply(status: u16, body: String) -> Reply {
    (status, "application/json; charset=utf-8", body)
}

/// True for Tailscale addresses: 100.64.0.0/10 and fd7a:115c:a1e0::/48.
pub fn in_tailscale_range(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    let v4 = match ip {
        IpAddr::V4(a) => Some(a),
        IpAddr::V6(a) => a.to_ipv4_mapped(),
    };
    if let Some(a) = v4 {
        let o = a.octets();
        return o[0] == 100 && (o[1] & 0xc0) == 64;
    }
    let IpAddr::V6(a) = ip else { return false };
    let s = a.segments();
    s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0
}

/// The Tailscale user id in `tailscale whois --json` or `tailscale status --json` output.
fn tailscale_user(json_text: &str, from_status: bool) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let id = if from_status { &v["Self"]["UserID"] } else { &v["UserProfile"]["ID"] };
    match id {
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// Runs tailscale.exe (found on PATH or in Program Files); None if it can't run.
fn tailscale_json(args: &[&str]) -> Option<(bool, String)> {
    for exe in tailscale_candidates() {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(o) = cmd.output() {
            return Some((o.status.success(), String::from_utf8_lossy(&o.stdout).to_string()));
        }
    }
    None
}

/// Whether a device at `ip` belongs to the same Tailscale user as this PC.
/// None when Tailscale can't tell (then the address range alone decides).
fn same_tailnet_user(ip: std::net::IpAddr) -> Option<bool> {
    let (ok, me) = tailscale_json(&["status", "--json"])?;
    let me = if ok { tailscale_user(&me, true) } else { None }?;
    let ip = ip.to_string();
    let (ok, them) = tailscale_json(&["whois", "--json", &ip])?;
    Some(ok && tailscale_user(&them, false).as_deref() == Some(me.as_str()))
}

/// Whether a request from `ip` is trusted without the token: the setting is
/// on, the address is a Tailscale one, and (when Tailscale can say) the device
/// is one of yours. Answers are kept for a minute.
pub fn trusted_device(ip: Option<std::net::IpAddr>, shared: &Shared) -> bool {
    let Some(ip) = ip else { return false };
    if !shared.trust_tailscale.load(std::sync::atomic::Ordering::Relaxed) || !in_tailscale_range(ip) {
        return false;
    }
    if let Some((at, ok)) = shared.whois.lock().ok().and_then(|m| m.get(&ip).copied()) {
        if at.elapsed() < std::time::Duration::from_secs(60) {
            return ok;
        }
    }
    let ok = same_tailnet_user(ip).unwrap_or(true);
    if let Ok(mut m) = shared.whois.lock() {
        m.insert(ip, (std::time::Instant::now(), ok));
    }
    ok
}

/// Whether a request that came through Tailscale Serve (https, on this PC)
/// is from you: it reached us from this PC itself, Serve vouched for the
/// sender with Tailscale-User-Login, and that login is this PC's own.
pub fn served_login_trusted(trust: bool, loopback: bool, login: Option<&str>, own: Option<&str>) -> bool {
    match (login, own) {
        (Some(l), Some(o)) => trust && loopback && !l.trim().is_empty() && l.trim().eq_ignore_ascii_case(o.trim()),
        _ => false,
    }
}

/// This PC's Tailscale login name from `tailscale status --json`.
fn tailscale_login(status_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(status_json).ok()?;
    let id = match &v["Self"]["UserID"] {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        _ => return None,
    };
    v["User"][id.as_str()]["LoginName"].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// This PC's Tailscale login, asked at most once a minute.
fn own_login() -> Option<String> {
    static CACHE: Mutex<Option<(std::time::Instant, Option<String>)>> = Mutex::new(None);
    if let Ok(c) = CACHE.lock() {
        if let Some((at, v)) = c.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(60) {
                return v.clone();
            }
        }
    }
    let v = tailscale_json(&["status", "--json"]).filter(|(ok, _)| *ok).and_then(|(_, t)| tailscale_login(&t));
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((std::time::Instant::now(), v.clone()));
    }
    v
}

/// The https address Tailscale Serve gives this PC (for calls), once known.
static SECURE: Mutex<Option<String>> = Mutex::new(None);

pub fn secure_url() -> Option<String> {
    SECURE.lock().ok().and_then(|s| s.clone())
}

/// The https name in `tailscale status --json` (Self.DNSName), as a link.
fn secure_link(status_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(status_json).ok()?;
    let name = v["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    (name.ends_with(".ts.net") && !name.contains('/')).then(|| format!("https://{name}/"))
}

/// What to do about Tailscale Serve, from `tailscale serve status --json`:
/// Some(true) = already serving this port, Some(false) = nothing served yet
/// (safe to set up), None = something else is served there (left alone).
fn serve_state(serve_json: &str) -> Option<bool> {
    let t = serve_json.trim();
    if t.is_empty() || t == "{}" || t == "null" {
        return Some(false);
    }
    let v: serde_json::Value = serde_json::from_str(t).ok()?;
    let web = v["Web"].as_object().map(|w| w.len()).unwrap_or(0);
    let tcp = v["TCP"].as_object().map(|w| w.len()).unwrap_or(0);
    if t.contains(&format!("127.0.0.1:{PORT}")) || t.contains(&format!("localhost:{PORT}")) {
        Some(true)
    } else if web == 0 && tcp == 0 {
        Some(false)
    } else {
        None
    }
}

/// Puts Tailscale Serve (tailnet only, never Funnel) in front of the phone
/// page so Safari gets https and allows the microphone for calls. Leaves any
/// other Serve setup alone.
fn setup_serve() {
    let Some((true, status)) = tailscale_json(&["status", "--json"]) else { return };
    let Some(link) = secure_link(&status) else { return };
    let Some((_, serve)) = tailscale_json(&["serve", "status", "--json"]) else { return };
    let ready = match serve_state(&serve) {
        Some(true) => true,
        Some(false) => {
            let target = format!("http://127.0.0.1:{PORT}");
            tailscale_json(&["serve", "--bg", "--https=443", &target]).is_some_and(|(ok, _)| ok)
        }
        None => false,
    };
    if ready {
        if let Ok(mut s) = SECURE.lock() {
            *s = Some(link);
        }
    }
}

/// The page's https address on this PC's Tailscale name, once Serve is set up.
pub fn secure_address() -> Option<String> {
    SECURE.lock().ok().and_then(|s| s.clone())
}

/// Opens a chat's call in a small window of its own (Microsoft Edge showing
/// the phone page), where it runs on ChatGPT's live voice: you talk and it
/// answers within about a second, as on the phone. The window gets its own
/// Edge profile so it can be told to allow the microphone and sound without
/// asking each time. False if there's no https address yet or Edge won't start.
pub fn open_live_call(chat: u64) -> bool {
    let Some(base) = secure_address() else { return false };
    let Some(profile) = crate::model::app_dir().map(|d| d.join("call-window")) else { return false };
    let url = format!("{base}?chat={chat}&call=1");
    let edge = [std::env::var("ProgramFiles(x86)").ok(), std::env::var("ProgramFiles").ok()].into_iter().flatten().map(|p| std::path::PathBuf::from(p).join("Microsoft").join("Edge").join("Application").join("msedge.exe")).find(|p| p.exists());
    let Some(edge) = edge else { return false };
    let mut cmd = std::process::Command::new(edge);
    cmd.arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        // Its own profile, which Edge is told not to sign in or sync: left to itself, Edge signs a
        // new profile in to the person's Microsoft account and starts syncing their browsing data
        // into it. The microphone is allowed once, the first time, and remembered in this profile.
        // (Edge's switch that allows it without asking puts a warning strip across the window.)
        .args(["--window-size=420,620", "--no-first-run", "--no-default-browser-check", "--disable-sync", "--autoplay-policy=no-user-gesture-required", "--disable-features=msEdgeSidebarV2,msImplicitSignin,msImplicitSigninOnProfileCreation"]);
    cmd.spawn().is_ok()
}

/// A number in the address's query (?name=123).
fn query_number(url: &str, name: &str) -> Option<usize> {
    url.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')?.parse().ok())
}

/// Only the newest `n` messages of a chat, with how many there are in all
/// ("total") and whether older ones were left out ("more").
pub fn last_messages(json_text: &str, n: usize) -> String {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(json_text) else { return json_text.to_string() };
    let Some(list) = v["messages"].as_array_mut() else { return json_text.to_string() };
    let total = list.len();
    if total > n {
        list.drain(..total - n);
    }
    v["total"] = json!(total);
    v["more"] = json!(total > n);
    v.to_string()
}

/// Answers one request. Pure apart from the shared snapshot and inbox, so it's tested directly.
#[allow(dead_code)]
pub fn route(method: &str, url: &str, auth: Option<&str>, body: &str, shared: &Shared) -> Reply {
    route_from(method, url, auth, body, shared, false)
}

/// `route` for a request that may come from one of your trusted Tailscale devices.
pub fn route_from(method: &str, url: &str, auth: Option<&str>, body: &str, shared: &Shared, trusted: bool) -> Reply {
    let path = url.split('?').next().unwrap_or("");
    if method == "GET" && (path == "/" || path == "/index.html") {
        return (200, "text/html; charset=utf-8", assets().html.clone());
    }
    if method == "GET" && path == "/manifest.webmanifest" {
        return (200, "application/manifest+json", manifest(url, &shared.token));
    }
    // The phone's helper that shows messages while Bot Chat is closed.
    if method == "GET" && path == "/sw.js" {
        return (200, "text/javascript; charset=utf-8", crate::push::WORKER.to_string());
    }
    if !path.starts_with("/api/") {
        return json_reply(404, json!({"error": "not found"}).to_string());
    }
    if !trusted && !authorized(auth, &shared.token) {
        return json_reply(401, json!({"error": "unauthorized"}).to_string());
    }
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["api", "skills"]) => {
            let skills = shared.snapshot.lock().map(|s| s.skills.clone()).unwrap_or_default();
            json_reply(200, if skills.is_empty() { "[]".to_string() } else { skills })
        }
        ("POST", ["api", "chats", id, what @ ("brain" | "skill")]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let asked = if *what == "brain" {
                v["to"].as_str().filter(|t| crate::reply::BRAINS.contains(t)).map(|to| Inbound::Brain { chat, to: to.to_string() })
            } else {
                // "" stops the skill; otherwise it must be one of the skills there are.
                let known = |n: &str| shared.snapshot.lock().ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s.skills).ok()).is_some_and(|list| list.as_array().is_some_and(|a| a.iter().any(|k| k["name"] == n)));
                v["name"].as_str().filter(|n| n.is_empty() || known(n)).map(|name| Inbound::UseSkill { chat, name: name.to_string() })
            };
            let Some(asked) = asked else { return json_reply(400, json!({"error": "not one of the choices"}).to_string()) };
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(asked);
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("GET", ["api", "me"]) => {
            let me = shared.snapshot.lock().map(|s| s.me.clone()).unwrap_or_default();
            json_reply(200, json!({ "initial": me, "secure": secure_url(), "page": page_id() }).to_string())
        }
        ("POST", ["api", "log"]) => {
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let clip = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
            let line = format!("{} | {}", clip(v["text"].as_str().unwrap_or(""), 600), clip(v["ua"].as_str().unwrap_or(""), 200));
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::Log(line.replace(&shared.token, "[token]")));
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        // The apps list for the phone's Connect apps, and Connect (the sign-in page opens on the PC).
        ("GET", ["api", "apps"]) => json_reply(200, crate::connect::apps_json()),
        // Slack: the tokens typed on the phone are checked and kept on the PC (same as Settings).
        ("GET", ["api", "slack"]) => json_reply(200, json!({"on": crate::chatapps::slack_on()}).to_string()),
        ("POST", ["api", "slack", "connect"]) => {
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            match crate::chatapps::save_slack(v["bot"].as_str().unwrap_or(""), v["app"].as_str().unwrap_or("")) {
                Ok(m) => json_reply(200, json!({"ok": true, "message": m}).to_string()),
                Err(e) => json_reply(400, json!({"error": e}).to_string()),
            }
        }
        ("POST", ["api", "slack", "disconnect"]) => {
            crate::chatapps::disconnect_slack();
            json_reply(200, json!({"ok": true}).to_string())
        }
        ("POST", ["api", "apps", "connect"]) => {
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let name = v["name"].as_str().unwrap_or("");
            if !crate::mcp::CATALOGUE.iter().any(|c| c.1 == name) {
                return json_reply(400, json!({"error": "not one of the apps"}).to_string());
            }
            match crate::mcp::catalogue_connect(name, &egui::Context::default()) {
                Ok(()) => json_reply(202, json!({"ok": true}).to_string()),
                Err(e) => json_reply(500, json!({"error": e}).to_string()),
            }
        }
        ("GET", ["api", "voices"]) => json_reply(200, crate::tts::voices_json()),
        ("GET", ["api", "stt"]) => json_reply(200, crate::stt::info_json()),
        ("GET", ["api", "looks"]) => json_reply(200, looks().to_string()),
        ("POST", ["api", "bots"]) => match new_bot_request(body) {
            Ok(bot) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(bot);
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(e) => json_reply(400, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "bots", id]) => match id.parse::<u64>().map_err(|_| "bad bot").and_then(|id| edit_bot_request(id, body)) {
            Ok(change) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(change);
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(e) => json_reply(400, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "bots", id, "routines"]) => match id.parse::<u64>().map_err(|_| "bad bot").and_then(|id| routine_request(id, body)) {
            Ok(new) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(new);
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(e) => json_reply(400, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "routines", id]) => match id.parse::<u64>().map_err(|_| "bad routine").and_then(|id| routine_change(id, body)) {
            Ok(change) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(change);
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(e) => json_reply(400, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "bots", id, action @ ("primary" | "delete")]) => match id.parse::<u64>() {
            Ok(bot) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(if action.contains("primary") { Inbound::PrimaryBot { bot } } else { Inbound::DeleteBot { bot } });
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(_) => json_reply(400, json!({"error": "bad bot"}).to_string()),
        },
        ("GET", ["api", "settings"]) => {
            let s = shared.snapshot.lock().map(|s| s.settings.clone()).unwrap_or_default();
            json_reply(200, if s.is_empty() { "{}".into() } else { s })
        }
        ("POST", ["api", "settings"]) => {
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let (key, value) = (v["key"].as_str().unwrap_or(""), v["value"].as_str().unwrap_or(""));
            if !setting_allowed(key, value) {
                return json_reply(400, json!({"error": "that setting can't be changed from the phone"}).to_string());
            }
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::Setting { key: key.into(), value: value.into() });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("GET", ["api", "chats"]) => {
            let snap = shared.snapshot.lock().map(|s| s.chats.clone()).unwrap_or_default();
            json_reply(200, if snap.is_empty() { "[]".into() } else { snap })
        }
        ("GET", ["api", "chats", id, "live"]) => match id.parse::<u64>() {
            Ok(id) => json_reply(200, shared.live.lock().map(|l| l.json(id)).unwrap_or_default()),
            Err(_) => json_reply(404, json!({"error": "no such chat"}).to_string()),
        },
        // Messages to the phone when Bot Chat is closed: this PC's key, and the phone signing up.
        ("GET", ["api", "push", "key"]) => match crate::push::public_key() {
            Ok(k) => json_reply(200, json!({ "key": k }).to_string()),
            Err(e) => json_reply(500, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "push", "subscribe"]) => match crate::push::subscription(body) {
            Ok(sub) => {
                crate::push::add(sub);
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(Inbound::Log("push: the phone turned on messages".into()));
                }
                json_reply(201, json!({ "ok": true }).to_string())
            }
            Err(e) => json_reply(400, json!({ "error": e }).to_string()),
        },
        ("POST", ["api", "push", "test"]) => {
            crate::push::send("Bot Chat", "Messages from your Bots will show up here, even when Bot Chat is closed.", 0);
            json_reply(202, json!({ "ok": true }).to_string())
        }
        ("GET", ["api", "chats", id, "messages"]) => match id.parse::<u64>().ok().inspect(|id| crate::push::seen(*id)).and_then(|id| shared.snapshot.lock().ok()?.messages.get(&id).cloned()) {
            Some(m) => json_reply(200, match query_number(url, "limit") {
                Some(n) => last_messages(&m, n),
                None => m,
            }),
            None => json_reply(404, json!({"error": "no such chat"}).to_string()),
        },
        ("POST", ["api", "chats", id, "messages"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let text = v["text"].as_str().map(|t| t.trim().to_string()).unwrap_or_default();
            let call = v["call"].as_bool().unwrap_or(false);
            // A message may be just pictures or files (sent to the PC first).
            let with_files = v["files"].as_u64().unwrap_or(0) > 0;
            if (text.is_empty() && !with_files) || text.len() > MAX_TEXT {
                return json_reply(400, json!({"error": "text is empty or too long"}).to_string());
            }
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::Send { chat, text, call });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("POST", ["api", "chats", id, "files", "clear"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            let name = query_text(url, "name").map(safe_name);
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::ClearFiles { chat, name });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("POST", ["api", "chats", id, "react"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            let v = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
            let (Some(index), Some(emoji)) = (v["i"].as_u64(), v["emoji"].as_str().filter(|e| reaction_ok(e))) else {
                return json_reply(400, json!({"error": "that isn't a reaction"}).to_string());
            };
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::React { chat, index: index as usize, emoji: emoji.to_string() });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("POST", ["api", "chats", id, "unread"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::Unread { chat });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        ("POST", ["api", "chats", id, "read"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            if let Ok(mut inbox) = shared.inbox.lock() {
                inbox.push(Inbound::Read { chat });
            }
            json_reply(202, json!({"ok": true}).to_string())
        }
        // A Bot brought onto a call ({"name": "George"}).
        ("POST", ["api", "chats", id, "call", "add"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            let name = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| v["name"].as_str().map(|n| n.trim().chars().take(40).collect::<String>())).filter(|n| !n.is_empty());
            match name {
                Some(name) => {
                    if let Ok(mut inbox) = shared.inbox.lock() {
                        inbox.push(Inbound::CallAdd { chat, name });
                    }
                    json_reply(202, json!({"ok": true}).to_string())
                }
                None => json_reply(400, json!({"error": "say who to add"}).to_string()),
            }
        }
        // A Bot on a real-time call hands a task to Control this PC ({"task": "..."}).
        ("POST", ["api", "chats", id, "computer"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            let task = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| v["task"].as_str().map(|t| t.trim().chars().take(2000).collect::<String>())).filter(|t| !t.is_empty());
            match task {
                Some(task) => {
                    if let Ok(mut inbox) = shared.inbox.lock() {
                        inbox.push(Inbound::Computer { chat, task });
                    }
                    json_reply(202, json!({"ok": true}).to_string())
                }
                None => json_reply(400, json!({"error": "say what to do"}).to_string()),
            }
        }
        ("POST", ["api", "chats", id, "call"]) => {
            let Ok(chat) = id.parse::<u64>() else { return json_reply(404, json!({"error": "no such chat"}).to_string()) };
            if !shared.snapshot.lock().map(|s| s.messages.contains_key(&chat)).unwrap_or(false) {
                return json_reply(404, json!({"error": "no such chat"}).to_string());
            }
            match call_done_request(chat, body) {
                Ok(done) => {
                    if let Ok(mut inbox) = shared.inbox.lock() {
                        inbox.push(done);
                    }
                    json_reply(202, json!({"ok": true}).to_string())
                }
                Err(e) => json_reply(400, json!({ "error": e }).to_string()),
            }
        }
        ("POST", ["api", "chats", id, "retry"]) => match id.parse::<u64>() {
            Ok(chat) => {
                if let Ok(mut inbox) = shared.inbox.lock() {
                    inbox.push(Inbound::Retry { chat });
                }
                json_reply(202, json!({"ok": true}).to_string())
            }
            Err(_) => json_reply(404, json!({"error": "no such chat"}).to_string()),
        },
        _ => json_reply(404, json!({"error": "not found"}).to_string()),
    }
}

/// A header that can't make a page crash: a value Rust won't accept (a stray character) gives a harmless one instead.
fn hdr(name: &str, value: &str) -> tiny_http::Header {
    header(name, value).unwrap_or_else(|| tiny_http::Header::from_bytes(&b"X-Skipped"[..], &b"1"[..]).expect("a fixed header"))
}

fn header(name: &str, value: &str) -> Option<tiny_http::Header> {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).ok()
}

/// gzip for answers over 1 KB (the phone may be on a slow, relayed path).
pub fn gzip(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    if e.write_all(data).is_err() {
        return Vec::new();
    }
    e.finish().unwrap_or_default()
}

/// A short fingerprint of an answer, for ETag / 304 Not Modified.
pub fn fingerprint(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The phone page split in three: a small HTML shell (never cached) and the
/// CSS and JS at versioned addresses (/s/<fingerprint>.css|js) that the phone
/// keeps for a year, already gzipped.
pub struct Assets {
    pub html: String,
    pub css_path: String,
    pub js_path: String,
    css_gz: Vec<u8>,
    js_gz: Vec<u8>,
    css: String,
    js: String,
}

pub fn assets() -> &'static Assets {
    static A: std::sync::OnceLock<Assets> = std::sync::OnceLock::new();
    A.get_or_init(|| {
        let (Some(s0), Some(s1), Some(j0), Some(j1)) = (PAGE.find("<style>"), PAGE.find("</style>"), PAGE.rfind("<script>"), PAGE.rfind("</script>")) else {
            return Assets { html: PAGE.to_string(), css_path: String::new(), js_path: String::new(), css_gz: Vec::new(), js_gz: Vec::new(), css: String::new(), js: String::new() };
        };
        let css = PAGE[s0 + 7..s1].to_string();
        let js = PAGE[j0 + 8..j1].to_string();
        let css_path = format!("/s/{}.css", fingerprint(css.as_bytes()));
        let js_path = format!("/s/{}.js", fingerprint(js.as_bytes()));
        let html = format!("{}<link rel=\"stylesheet\" href=\"{css_path}\">{}<script src=\"{js_path}\"></script>{}", &PAGE[..s0], &PAGE[s1 + 8..j0], &PAGE[j1 + 9..]);
        Assets { html, css_gz: gzip(css.as_bytes()), js_gz: gzip(js.as_bytes()), css_path, js_path, css, js }
    })
}

/// Answers one request from the phone.
fn handle(mut req: tiny_http::Request, s: &Shared, ctx: &egui::Context) {
    fn find_header(req: &tiny_http::Request, name: &'static str) -> Option<String> {
        req.headers().iter().find(|x| x.field.equiv(name)).map(|x| x.value.as_str().to_string())
    }
    let find = |name: &'static str| find_header(&req, name);
    let auth = find("Authorization");
    let login = find("Tailscale-User-Login");
    let origin = find("Origin");
    let gz_ok = find("Accept-Encoding").is_some_and(|v| v.contains("gzip"));
    let if_none = find("If-None-Match");
    // Which version of the page is asking (older pages don't say).
    let page = find("X-Page");
    let method = req.method().as_str().to_string();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();
    // Recordings for speech to text are binary and larger; everything else is small JSON.
    let uploading = upload_chat(&method, &path);
    let limit = if method == "POST" && path == "/api/stt" {
        crate::stt::MAX_WAV
    } else if uploading.is_some() {
        MAX_UPLOAD + 1
    } else {
        MAX_BODY
    };
    let declared = find("Content-Length").and_then(|v| v.trim().parse::<usize>().ok());
    let range = find("Range");
    let mut raw = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(req.as_reader(), limit as u64), &mut raw);
    let body = if path == "/api/stt" || uploading.is_some() { String::new() } else { String::from_utf8_lossy(&raw).into_owned() };
    // The home-screen icon is the one binary answer (and needs no token).
    if method == "GET" && matches!(path.as_str(), "/apple-touch-icon.png" | "/apple-touch-icon-precomposed.png" | "/favicon.ico") {
        let png = s.snapshot.lock().map(|x| x.icon.clone()).unwrap_or_default();
        let mut resp = tiny_http::Response::from_data(png.clone()).with_status_code(if png.is_empty() { 404 } else { 200 });
        resp = resp.with_header(hdr("Content-Type", "image/png")).with_header(hdr("Cache-Control", "max-age=300"));
        let _ = req.respond(resp);
        return;
    }
    // The page's CSS and JS: versioned, so they can be kept for a year.
    let a = assets();
    if method == "GET" && (path == a.css_path || path == a.js_path) && !a.css_path.is_empty() {
        let css = path == a.css_path;
        let kind = if css { "text/css; charset=utf-8" } else { "text/javascript; charset=utf-8" };
        let data = match (gz_ok, css) {
            (true, true) => a.css_gz.clone(),
            (true, false) => a.js_gz.clone(),
            (false, true) => a.css.clone().into_bytes(),
            (false, false) => a.js.clone().into_bytes(),
        };
        let mut resp = tiny_http::Response::from_data(data).with_header(hdr("Content-Type", kind)).with_header(hdr("Cache-Control", "public, max-age=31536000, immutable"));
        if gz_ok {
            resp = resp.with_header(hdr("Content-Encoding", "gzip"));
        }
        let _ = req.respond(resp.with_header(hdr("Vary", "Accept-Encoding")));
        return;
    }
    let remote = req.remote_addr().map(|a| a.ip());
    let trust = s.trust_tailscale.load(std::sync::atomic::Ordering::Relaxed);
    let loopback = remote.is_some_and(|ip| ip.is_loopback());
    let trusted = path.starts_with("/api/") && (trusted_device(remote, s) || (trust && loopback && login.is_some() && served_login_trusted(true, true, login.as_deref(), own_login().as_deref())) || chrome_addon(loopback, origin.as_deref()));
    // Which address the phone page came from, for phone-call.log.
    if method == "GET" && (path == "/" || path == "/index.html") {
        let via = if loopback && login.is_some() { "https (Tailscale Serve)" } else if loopback { "this PC" } else { "http" };
        let from = remote.map(|ip| ip.to_string()).unwrap_or_default();
        if let Ok(mut inbox) = s.inbox.lock() {
            inbox.push(Inbound::Log(format!("call-net: page loaded over {via} from {from}")));
        }
    }
    // A picture or video in a chat, for the phone to show. Sent in parts when
    // asked (an iPhone won't play a video otherwise).
    if let Some(key) = media_request(&method, &path) {
        let found = if trusted || authorized(auth.as_deref(), &s.token) { s.snapshot.lock().ok().and_then(|x| x.files.get(&key).cloned()) } else { None };
        let opened = found.and_then(|p| {
            let len = std::fs::metadata(&p).ok()?.len();
            Some((std::fs::File::open(&p).ok()?, len, p))
        });
        let Some((mut file, len, p)) = opened else {
            let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"not found\"}").with_status_code(404));
            return;
        };
        let (first, last, part) = byte_range(range.as_deref(), len);
        let n = if len == 0 { 0 } else { last - first + 1 };
        let _ = std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(first));
        let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let mut headers = vec![hdr("Content-Type", media_type(&name)), hdr("Accept-Ranges", "bytes"), hdr("Cache-Control", "private, max-age=3600")];
        if part {
            headers.push(hdr("Content-Range", &format!("bytes {first}-{last}/{len}")));
        }
        let resp = tiny_http::Response::new(tiny_http::StatusCode(if part { 206 } else { 200 }), headers, std::io::Read::take(file, n), Some(n as usize), None);
        let _ = req.respond(resp);
        return;
    }
    // A picture, video or file from the phone: saved on this PC, to go with
    // the next message sent to that chat.
    if let Some(chat) = uploading {
        let (code, answer) = if !(trusted || authorized(auth.as_deref(), &s.token)) {
            (401, json!({"error": "unauthorized"}))
        } else if !s.snapshot.lock().map(|x| x.messages.contains_key(&chat)).unwrap_or(false) {
            (404, json!({"error": "no such chat"}))
        } else if raw.len() > MAX_UPLOAD || declared.is_some_and(|n| n > MAX_UPLOAD) {
            (413, json!({"error": "That's too big to send (the limit is 200 MB)."}))
        } else if raw.is_empty() || declared.is_some_and(|n| n != raw.len()) {
            (400, json!({"error": "The file didn't arrive in one piece. Try again."}))
        } else {
            let name = safe_name(query_text(&url, "name").unwrap_or(""));
            match save_upload(&name, &raw) {
                Ok(saved) => {
                    if let Ok(mut inbox) = s.inbox.lock() {
                        inbox.push(Inbound::Log(format!("file from the phone: {} KB", raw.len() / 1024)));
                        inbox.push(Inbound::File { chat, path: saved });
                    }
                    ctx.request_repaint();
                    (201, json!({"ok": true, "name": name}))
                }
                Err(e) => (500, json!({"error": format!("The PC couldn't save it: {e}")})),
            }
        };
        let resp = tiny_http::Response::from_string(answer.to_string()).with_status_code(code).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // A job the manager hands a teammate on a real-time call: done here (the
    // teammate's own AI, Google and skills), and the answer goes back to the call.
    if let Some(chat) = team_request(&method, &path) {
        let (code, answer) = if !trusted && !authorized(auth.as_deref(), &s.token) {
            (401, json!({ "error": "unauthorized" }))
        } else {
            match (s.snapshot.lock().ok().and_then(|x| x.team.get(&chat).cloned()), team_job(&body)) {
                (None, _) => (404, json!({ "error": "no team in this chat" })),
                (_, Err(e)) => (400, json!({ "error": e })),
                (Some(account), Ok(job)) => {
                    if let Ok(mut inbox) = s.inbox.lock() {
                        inbox.push(Inbound::Log(format!("call-rt: team job for {}", job.0)));
                    }
                    let (told, done) = crate::team::run(&[job], &account.team, &account.manager, |m, ask| crate::reply::work(&m.persona, &m.account, ask));
                    crate::team::keep(done);
                    ctx.request_repaint();
                    (200, json!({ "answer": told }))
                }
            }
        };
        let resp = tiny_http::Response::from_string(answer.to_string()).with_status_code(code).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // Something to find out or set up, asked for on a real-time call: the Bot's own abilities
    // (weather, web, homework, timetable, email, calendar, reminders) answer it here.
    if method == "POST" && path.starts_with("/api/chats/") && path.ends_with("/lookup") {
        let chat = path.trim_start_matches("/api/chats/").trim_end_matches("/lookup").parse::<u64>().ok();
        let question = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["question"].as_str().map(|q| q.trim().chars().take(1500).collect::<String>())).filter(|q| !q.is_empty());
        let (code, answer) = if !trusted && !authorized(auth.as_deref(), &s.token) {
            (401, json!({ "error": "unauthorized" }))
        } else {
            match (chat.and_then(|c| s.snapshot.lock().ok().and_then(|x| x.team.get(&c).cloned())), question) {
                (None, _) => (404, json!({ "error": "no such chat" })),
                (_, None) => (400, json!({ "error": "say what to look up" })),
                (Some(account), Some(question)) => {
                    if let Ok(mut inbox) = s.inbox.lock() {
                        inbox.push(Inbound::Log(format!("call-rt: look-up ({} characters)", question.chars().count())));
                    }
                    let told = match crate::reply::call_look_up(&account, &question) {
                        Ok(t) => t,
                        Err(e) => format!("That couldn't be looked up: {}", crate::reply::scrub(&e)),
                    };
                    ctx.request_repaint();
                    (200, json!({ "answer": told }))
                }
            }
        };
        let resp = tiny_http::Response::from_string(answer.to_string()).with_status_code(code).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // A real-time call: a short-lived key so the phone can talk straight to
    // ChatGPT's voice. Made here with the saved key, which never leaves the PC.
    if method == "POST" && path.starts_with("/api/chats/") && path.ends_with("/realtime") {
        if !trusted && !authorized(auth.as_deref(), &s.token) {
            let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"unauthorized\"}").with_status_code(401));
            return;
        }
        // An older page gets no real-time call: it would hear itself. It carries on with the standard call.
        if old_page_refused(&method, &path, page.as_deref()) {
            if let Ok(mut inbox) = s.inbox.lock() {
                inbox.push(Inbound::Log("call-rt: refused for an older page (standard call instead)".into()));
            }
            let resp = tiny_http::Response::from_data(json!({ "error": OLD_PAGE_NOTE }).to_string().into_bytes()).with_status_code(409).with_header(hdr("Content-Type", "application/json"));
            let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
            ctx.request_repaint();
            return;
        }
        let chat = path.trim_start_matches("/api/chats/").trim_end_matches("/realtime").parse::<u64>().ok();
        let brief = chat.and_then(|c| s.snapshot.lock().ok()?.briefs.get(&c).cloned());
        let team = chat.is_some_and(|c| s.snapshot.lock().map(|x| x.team.get(&c).is_some_and(|a| !a.team.is_empty())).unwrap_or(false));
        let names = s.snapshot.lock().map(|n| n.names.clone()).unwrap_or_default();
        let key = crate::keystore::openai::load().filter(|_| crate::tts::realtime_on());
        let started = std::time::Instant::now();
        let (status, text) = match (brief, key) {
            (None, _) => (404, json!({"error": "no such chat"}).to_string()),
            (_, None) => (409, json!({"error": "Real-time calls need the ChatGPT key saved on the PC and Voice model set to ChatGPT."}).to_string()),
            (Some((instructions, voice)), Some(key)) => match crate::reply::realtime_secret(&key, &instructions, &voice, &names, team) {
                Ok(k) => (200, json!({ "key": k, "url": crate::reply::REALTIME_CALLS, "model": crate::reply::REALTIME_MODEL, "voice": voice }).to_string()),
                Err(e) => (502, json!({ "error": crate::reply::scrub(&e) }).to_string()),
            },
        };
        if let Ok(mut inbox) = s.inbox.lock() {
            inbox.push(Inbound::Log(format!("call-rt: session asked for, answered {status} in {} ms", started.elapsed().as_millis())));
        }
        let resp = tiny_http::Response::from_data(text.into_bytes()).with_status_code(status).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        ctx.request_repaint();
        return;
    }
    // A live call with Grok Voice: the phone asks what this Bot is like (its instructions and voice); the PC's helper holds the key and the live connection.
    if method == "POST" && path.starts_with("/api/chats/") && path.ends_with("/grokvoice") {
        if !trusted && !authorized(auth.as_deref(), &s.token) {
            let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"unauthorized\"}").with_status_code(401));
            return;
        }
        let chat = path.trim_start_matches("/api/chats/").trim_end_matches("/grokvoice").parse::<u64>().ok();
        let brief = chat.and_then(|c| s.snapshot.lock().ok()?.briefs.get(&c).cloned());
        let (status, text) = match brief {
            None => (404, json!({"error": "no such chat"}).to_string()),
            Some((instructions, voice)) => {
                let v = voice.strip_prefix("openai:").filter(|v| crate::tts::OPENAI_VOICES.contains(v)).unwrap_or("eve");
                (200, json!({ "instructions": format!("{instructions}\n\n{}", crate::reply::CALL_MANNERS), "voice": v }).to_string())
            }
        };
        let resp = tiny_http::Response::from_data(text.into_bytes()).with_status_code(status).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // A reply read aloud by this PC (Windows voices), as WAV for the phone.
    if method == "POST" && path == "/api/tts" {
        if !trusted && !authorized(auth.as_deref(), &s.token) {
            let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"unauthorized\"}").with_status_code(401));
            return;
        }
        let asked = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["voice"].as_str().map(str::to_string)).filter(|v| crate::tts::voice_id_ok(v)).unwrap_or_else(|| "auto".into());
        let resp = match tts_request(&body).and_then(|(text, rate)| crate::tts::speak(&text, &asked, rate)) {
            Ok((wav, used)) => tiny_http::Response::from_data((*wav).clone()).with_header(hdr("Content-Type", "audio/wav")).with_header(hdr("X-Voice", &used)),
            Err(e) => tiny_http::Response::from_data(json!({ "error": e }).to_string().into_bytes()).with_status_code(400).with_header(hdr("Content-Type", "application/json")),
        };
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // Something said on a call, recorded by the phone: turned into text here, offline (whisper.cpp).
    if method == "POST" && path == "/api/stt" {
        if !trusted && !authorized(auth.as_deref(), &s.token) {
            let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"unauthorized\"}").with_status_code(401));
            return;
        }
        let (status, text) = match crate::stt::transcribe_best(&raw) {
            Ok((text, ms, audio_ms, by)) => {
                if let Ok(mut inbox) = s.inbox.lock() {
                    inbox.push(Inbound::Log(format!("call-stt: {audio_ms} ms of speech ({} bytes) turned into {} characters in {ms} ms by {by}", raw.len(), text.chars().count())));
                }
                (200, json!({ "text": text, "ms": ms, "audio_ms": audio_ms }).to_string())
            }
            Err(e) => {
                if let Ok(mut inbox) = s.inbox.lock() {
                    inbox.push(Inbound::Log(format!("call-stt: failed for {} bytes: {e}", raw.len())));
                }
                (if crate::stt::model().is_none() { 503 } else { 400 }, json!({ "error": e }).to_string())
            }
        };
        let resp = tiny_http::Response::from_data(text.into_bytes()).with_status_code(status).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    // The restart note's Retry button on an older page does nothing.
    if old_page_refused(&method, &path, page.as_deref()) {
        let resp = tiny_http::Response::from_data(json!({"ok": true}).to_string().into_bytes()).with_status_code(202).with_header(hdr("Content-Type", "application/json"));
        let _ = req.respond(resp.with_header(hdr("Cache-Control", "no-store")));
        return;
    }
    let (status, kind, text) = route_from(&method, &url, auth.as_deref(), &body, s, trusted);
    // An older page is shown how to restart, in its chat.
    let text = for_old_page(&method, &url, status, &text, page.as_deref()).unwrap_or(text);
    if method == "POST" {
        ctx.request_repaint();
    }
    // Unchanged API answers are a bodiless 304, so polling costs next to nothing.
    let tag = (method == "GET" && status == 200 && path.starts_with("/api/")).then(|| format!("\"{}\"", fingerprint(text.as_bytes())));
    if let (Some(t), Some(given)) = (&tag, &if_none) {
        if given.trim() == t {
            let resp = tiny_http::Response::empty(304).with_header(hdr("ETag", t)).with_header(hdr("Cache-Control", "no-store"));
            let _ = req.respond(resp);
            return;
        }
    }
    let bytes = text.into_bytes();
    let zip = gz_ok && bytes.len() > 1024;
    let data = if zip { gzip(&bytes) } else { bytes };
    let mut resp = tiny_http::Response::from_data(data).with_status_code(status);
    if let Some(h) = header("Content-Type", kind) {
        resp = resp.with_header(h);
    }
    // Never let Safari keep an old copy of the page or the chats.
    resp = resp.with_header(hdr("Cache-Control", "no-store"));
    if zip {
        resp = resp.with_header(hdr("Content-Encoding", "gzip")).with_header(hdr("Vary", "Accept-Encoding"));
    }
    if let Some(t) = tag {
        resp = resp.with_header(hdr("ETag", &t));
    }
    let _ = req.respond(resp);
}

/// Checks a read-aloud request: text (1–4000 characters) and speed (0.5–2,
/// as the phone's call settings use) → the text and a Windows voice rate (−10..10).
pub fn tts_request(body: &str) -> Result<(String, i32), String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "not JSON".to_string())?;
    let text: String = v["text"].as_str().unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text = text.trim().to_string();
    if text.is_empty() || text.chars().count() > 4000 {
        return Err("text must be 1 to 4000 characters".into());
    }
    let speed = v["rate"].as_f64().unwrap_or(1.0).clamp(0.5, 2.0);
    Ok((text, ((speed - 1.0) * 10.0).round().clamp(-10.0, 10.0) as i32))
}

/// Reads `text` aloud with Windows' own voice (English UK when installed) into
/// a WAV file. The text goes in through a file, never the command line. The
/// last few results are kept for ten minutes.
pub fn tts_wav(text: &str, rate: i32) -> Result<Arc<Vec<u8>>, String> {
    type Cache = Vec<(String, std::time::Instant, Arc<Vec<u8>>)>;
    static CACHE: Mutex<Cache> = Mutex::new(Vec::new());
    let key = format!("{rate}|{}", fingerprint(text.as_bytes()));
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|(_, at, _)| at.elapsed() < std::time::Duration::from_secs(600));
        if let Some((_, _, wav)) = c.iter().find(|(k, _, _)| *k == key) {
            return Ok(wav.clone());
        }
    }
    let dir = std::env::temp_dir();
    let stem = format!("botchat-tts-{}", new_token().unwrap_or_else(|_| fingerprint(key.as_bytes())));
    let (input, output) = (dir.join(format!("{stem}.txt")), dir.join(format!("{stem}.wav")));
    std::fs::write(&input, text).map_err(|e| e.to_string())?;
    const SCRIPT: &str = "$ErrorActionPreference='Stop';Add-Type -AssemblyName System.Speech;$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;$all=$s.GetInstalledVoices()|Where-Object{$_.Enabled}|ForEach-Object{$_.VoiceInfo};$v=$all|Where-Object{$_.Culture.Name -eq 'en-GB'}|Select-Object -First 1;if(-not $v){$v=$all|Where-Object{$_.Culture.Name -like 'en-*'}|Select-Object -First 1};if($v){$s.SelectVoice($v.Name)};$s.Rate=[int]$env:BOTCHAT_TTS_RATE;$f=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000,([System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen),([System.Speech.AudioFormat.AudioChannel]::Mono);$s.SetOutputToWaveFile($env:BOTCHAT_TTS_OUT,$f);$s.Speak([IO.File]::ReadAllText($env:BOTCHAT_TTS_IN,[Text.Encoding]::UTF8));$s.Dispose()";
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
        .env("BOTCHAT_TTS_IN", &input)
        .env("BOTCHAT_TTS_OUT", &output)
        .env("BOTCHAT_TTS_RATE", rate.to_string());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let ran = cmd.output();
    let wav = std::fs::read(&output);
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let ran = ran.map_err(|e| format!("couldn't start Windows speech ({e})"))?;
    let wav = wav.map_err(|_| format!("Windows speech made no audio ({})", String::from_utf8_lossy(&ran.stderr).lines().next().unwrap_or("").trim()))?;
    if wav.len() < 100 {
        return Err("Windows speech made no audio".into());
    }
    let wav = Arc::new(wav);
    if let Ok(mut c) = CACHE.lock() {
        c.push((key, std::time::Instant::now(), wav.clone()));
        let n = c.len();
        if n > 6 {
            c.drain(..n - 6);
        }
    }
    Ok(wav)
}

/// The running server; it stops when dropped.
pub struct Server {
    pub shared: Arc<Shared>,
    http: Arc<tiny_http::Server>,
}

impl Server {
    pub fn start(token: String, ctx: egui::Context) -> Result<Self, String> {
        let http = Arc::new(tiny_http::Server::http(("0.0.0.0", PORT)).map_err(|e| format!("Port {PORT} is busy or blocked ({e})."))?);
        let shared = Arc::new(Shared {
            token,
            trust_tailscale: std::sync::atomic::AtomicBool::new(true),
            whois: Mutex::new(HashMap::new()),
            snapshot: Mutex::new(Snapshot::default()),
            inbox: Mutex::new(Vec::new()),
            live: Mutex::new(Live::default()),
        });
        // The secure (https) address for calls: Tailscale Serve in front of this port.
        std::thread::spawn(setup_serve);
        // Load the natural call voice now, so the first spoken reply is quick.
        crate::tts::warm();
        // And the speech-to-text model, so the first thing said on a call is quick.
        crate::stt::warm();
        let (h, s) = (http.clone(), shared.clone());
        std::thread::spawn(move || {
            // Each request on its own thread, so one slow answer never holds up the rest.
            for req in h.incoming_requests() {
                let (s, ctx) = (s.clone(), ctx.clone());
                std::thread::spawn(move || handle(req, &s, &ctx));
            }
        });
        Ok(Self { shared, http })
    }

    pub fn take_inbox(&self) -> Vec<Inbound> {
        self.shared.inbox.lock().map(|mut i| std::mem::take(&mut *i)).unwrap_or_default()
    }

    /// A new reply has started in `chat`.
    pub fn live_start(&self, chat: u64, voice: String) {
        if let Ok(mut l) = self.shared.live.lock() {
            let seq = l.seq + 1;
            *l = Live { chat, seq, voice, ..Default::default() };
        }
    }

    /// More of the reply (the whole text so far), or the end of it.
    pub fn live_update(&self, chat: u64, text: &str, done: bool, error: Option<String>) {
        if let Ok(mut l) = self.shared.live.lock() {
            if l.chat == chat && !l.done {
                l.text = text.to_string();
                l.done = done;
                l.error = error;
            }
        }
    }

    pub fn publish(&self, snap: Snapshot) {
        if let Ok(mut s) = self.shared.snapshot.lock() {
            *s = snap;
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.http.unblock();
    }
}

/// Whether the phone can reach this PC over Tailscale.
#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
    /// Signed in: this PC's 100.x address.
    Tailscale(String),
    /// tailscale.exe is there but gives no address (signed out or not running).
    NotSignedIn,
    NotInstalled,
}

/// Where tailscale.exe may be: on PATH, or in Program Files (the installer
/// doesn't always put it on PATH, e.g. for apps started before it was installed).
pub fn tailscale_candidates() -> Vec<String> {
    let mut list = vec!["tailscale".to_string()];
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Ok(dir) = std::env::var(var) {
            list.push(format!("{}\\Tailscale\\tailscale.exe", dir.trim_end_matches('\\')));
        }
    }
    list.push(r"C:\Program Files\Tailscale\tailscale.exe".to_string());
    list.dedup();
    let mut seen = std::collections::HashSet::new();
    list.retain(|p| seen.insert(p.to_lowercase()));
    list
}

/// Asks Tailscale for this PC's address (a few hundred ms; call off the UI thread when repeating).
pub fn reach() -> Reach {
    let mut installed = false;
    for exe in tailscale_candidates() {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(["ip", "-4"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let Ok(o) = cmd.output() else { continue };
        installed = true;
        let ip = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").trim().to_string();
        if ip.starts_with("100.") {
            return Reach::Tailscale(ip);
        }
    }
    if installed {
        Reach::NotSignedIn
    } else {
        Reach::NotInstalled
    }
}

/// The host for the phone link: the Tailscale address, or the computer name.
pub fn host(reach: &Reach) -> String {
    match reach {
        Reach::Tailscale(ip) => ip.clone(),
        _ => std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into()).to_lowercase(),
    }
}

/// What Settings → Phone access says about Tailscale (None when all is well).
pub fn reach_note(reach: &Reach) -> Option<&'static str> {
    match reach {
        Reach::Tailscale(_) => None,
        Reach::NotSignedIn => Some("Tailscale is installed but not signed in (or not running). Open Tailscale from the system tray and sign in with the same account as on your phone. The link updates by itself."),
        Reach::NotInstalled => Some("Your phone can use Bot Chat on the same Wi-Fi as this computer. Tailscale isn't installed on this computer yet: to use it anywhere else, get it free from tailscale.com on this computer and on your phone, and sign in to both with the same account."),
    }
}

/// This PC's name on Tailscale (its 100.x address), or its computer name.
#[allow(dead_code)]
pub fn address() -> String {
    host(&reach())
}

/// The home-screen icon: a character SVG drawn on white at 180×180 (PNG).
pub fn icon_png(svg: &str) -> Vec<u8> {
    let framed = svg.replacen("<svg ", "<svg width=\"124\" height=\"124\" x=\"28\" y=\"30\" ", 1);
    let page = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"180\" height=\"180\"><rect width=\"180\" height=\"180\" fill=\"#fcfcfc\"/>{framed}</svg>");
    let Ok(tree) = resvg::usvg::Tree::from_data(page.as_bytes(), &resvg::usvg::Options::default()) else { return Vec::new() };
    let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(180, 180) else { return Vec::new() };
    resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    let Some(img) = image::RgbaImage::from_raw(180, 180, pixmap.data().to_vec()) else { return Vec::new() };
    let mut out = std::io::Cursor::new(Vec::new());
    if img.write_to(&mut out, image::ImageFormat::Png).is_err() {
        return Vec::new();
    }
    out.into_inner()
}

/// The phone page: one file (phone_page.html), no build step, laid out like
/// the iPhone app. All message text goes in with textContent, never as HTML.
const PAGE: &str = include_str!("phone_page.html");

/// Lets "Add to Home Screen" open the page full screen with its own icon.
/// A Home Screen app on iPhone has its own storage (not Safari's) and opens at
/// start_url, so when the page asks with the right token (?t=, which the page
/// adds), start_url carries it and the Home Screen app opens already paired.
/// A wrong or missing token is never echoed back.
fn manifest(url: &str, token: &str) -> String {
    let given = url.split_once('?').map(|(_, q)| q).unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("t=")).unwrap_or("");
    let paired = !given.is_empty() && authorized(Some(&format!("Bearer {given}")), token);
    // With the secure (https) address up, the Home Screen app opens there, so
    // calls can use the microphone.
    let base = secure_url();
    let start = match (&base, paired) {
        (Some(b), true) => format!("{b}?t={token}"),
        (Some(b), false) => b.clone(),
        (None, true) => format!("/?t={token}"),
        (None, false) => "/".to_string(),
    };
    let scope = base.clone().unwrap_or_else(|| "/".to_string());
    json!({
        "name": "Bot Chat",
        "short_name": "Bot Chat",
        "id": "/",
        "scope": scope,
        "start_url": start,
        "display": "standalone",
        "background_color": "#fcfcfc",
        "theme_color": "#fcfcfc",
        "icons": [{ "src": "/apple-touch-icon.png", "sizes": "180x180", "type": "image/png", "purpose": "any" }],
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Shared {
        let mut messages = HashMap::new();
        messages.insert(2, r#"{"messages":[],"working":null,"error":null}"#.to_string());
        Shared { trust_tailscale: std::sync::atomic::AtomicBool::new(true), whois: Mutex::new(HashMap::new()), token: "a".repeat(48), snapshot: Mutex::new(Snapshot { chats: r#"[{"id":2}]"#.into(), messages, ..Default::default() }), inbox: Mutex::new(Vec::new()), live: Mutex::new(Live::default()) }
    }

    #[test]
    fn only_our_chrome_addon_on_this_pc_links_in() {
        assert!(chrome_addon(true, Some(CHROME_ADDON)));
        assert!(!chrome_addon(false, Some(CHROME_ADDON)), "not from another device");
        assert!(!chrome_addon(true, Some("https://example.com")));
        assert!(!chrome_addon(true, Some("chrome-extension://someotheraddonidxxxxxxxxxxxxxxxx")));
        assert!(!chrome_addon(true, None));
    }

    #[test]
    fn token_check_needs_the_exact_bearer_token() {
        let t = "a".repeat(48);
        assert!(authorized(Some(&format!("Bearer {t}")), &t));
        assert!(!authorized(Some(&format!("Bearer {}", "b".repeat(48))), &t));
        assert!(!authorized(Some(&t), &t), "missing the Bearer prefix");
        assert!(!authorized(None, &t));
        assert!(!authorized(Some("Bearer "), ""));
    }

    #[test]
    fn api_calls_without_the_token_get_401() {
        let s = shared();
        assert_eq!(route("GET", "/api/chats", None, "", &s).0, 401);
        assert_eq!(route("GET", "/api/chats/2/messages", Some("Bearer nope"), "", &s).0, 401);
        assert_eq!(route("POST", "/api/chats/2/messages", None, r#"{"text":"hi"}"#, &s).0, 401);
        assert!(s.inbox.lock().unwrap().is_empty());
    }

    #[test]
    fn endpoints_answer_with_the_token() {
        let s = shared();
        let auth = format!("Bearer {}", "a".repeat(48));
        assert_eq!(route("GET", "/", None, "", &s).0, 200);
        assert_eq!(route("GET", "/api/chats", Some(&auth), "", &s).2, r#"[{"id":2}]"#);
        assert_eq!(route("GET", "/api/chats/2/messages", Some(&auth), "", &s).0, 200);
        assert_eq!(route("GET", "/api/chats/9/messages", Some(&auth), "", &s).0, 404);
        assert_eq!(route("POST", "/api/chats/2/messages", Some(&auth), r#"{"text":"  hello "}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/messages", Some(&auth), r#"{"text":"   "}"#, &s).0, 400);
        assert_eq!(route("POST", "/api/chats/2/messages", Some(&auth), r#"{"text":"hi","call":true}"#, &s).0, 202);
        *s.live.lock().unwrap() = Live { chat: 2, seq: 7, text: "Sure, one sec.".into(), done: false, error: None, voice: "kokoro:bm_george".into() };
        assert_eq!(route("GET", "/api/chats/2/live", Some(&auth), "", &s).2, r#"{"chat":2,"done":false,"error":null,"seq":7,"text":"Sure, one sec.","voice":"kokoro:bm_george"}"#);
        assert_eq!(route("GET", "/api/chats/3/live", Some(&auth), "", &s).2, r#"{"chat":2,"done":true,"error":null,"seq":7,"text":""}"#);
        assert_eq!(route("GET", "/api/chats/2/live", None, "", &s).0, 401);
        assert_eq!(route("POST", "/api/chats/2/retry", Some(&auth), "", &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/read", Some(&auth), "", &s).0, 202);
        assert_eq!(route("POST", "/api/chats/9/read", Some(&auth), "", &s).0, 404);
        assert_eq!(route("POST", "/api/chats/2/read", None, "", &s).0, 401);
        assert_eq!(route("DELETE", "/api/chats/2", Some(&auth), "", &s).0, 404);
        assert_eq!(route("GET", "/etc/passwd", Some(&auth), "", &s).0, 404);
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(inbox[0], Inbound::Send { chat: 2, text: "hello".into(), call: false });
        assert_eq!(inbox[1], Inbound::Send { chat: 2, text: "hi".into(), call: true });
        assert_eq!(inbox[2], Inbound::Retry { chat: 2 });
    }

    /// Starts the real server on port 8787 and calls it over HTTP (run with --ignored).
    #[test]
    #[ignore]
    fn real_server_checks_the_token() {
        let token = "c".repeat(48);
        let server = Server::start(token.clone(), egui::Context::default()).expect("port 8787 free");
        server.publish(Snapshot { chats: "[]".into(), ..Default::default() });
        let code = |auth: &str| {
            let mut args = vec!["-s".to_string(), "-o".into(), "NUL".into(), "-w".into(), "%{http_code}".into(), format!("http://127.0.0.1:{PORT}/api/chats")];
            if !auth.is_empty() {
                args.push("-H".into());
                args.push(format!("Authorization: Bearer {auth}"));
            }
            String::from_utf8_lossy(&std::process::Command::new(crate::CURL).args(&args).output().unwrap().stdout).to_string()
        };
        assert_eq!(code(""), "401");
        assert_eq!(code("wrong"), "401");
        assert_eq!(code(&token), "200");
        drop(server);
    }

    #[test]
    fn the_page_never_puts_text_in_as_html() {
        assert!(!PAGE.contains("innerHTML"));
        assert!(!PAGE.contains("insertAdjacentHTML"));
    }

    #[test]
    fn the_page_is_ready_for_the_home_screen() {
        for needle in ["viewport-fit=cover", "apple-mobile-web-app-capable", "theme-color", "apple-touch-icon", "manifest.webmanifest", "safe-area-inset-bottom", "prefers-color-scheme: dark", "font-size:17px"] {
            assert!(PAGE.contains(needle), "{needle}");
        }
        let s = shared();
        let (code, kind, body) = route("GET", "/manifest.webmanifest", None, "", &s);
        assert_eq!((code, kind), (200, "application/manifest+json"));
        assert!(serde_json::from_str::<serde_json::Value>(&body).is_ok());
        assert_eq!(route("GET", "/api/me", None, "", &s).0, 401);
    }

    #[test]
    fn a_bad_header_value_never_crashes_the_phone_server() {
        // A stray line break or non-text byte in a value used to be an unwrap on None.
        let h = hdr("ETag", "bad
value");
        assert!(!h.field.as_str().as_str().is_empty());
        assert_eq!(hdr("Content-Type", "text/plain").value.as_str(), "text/plain");
    }

    #[test]
    fn the_phone_is_told_which_page_is_newest() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        let (code, _, body) = route("GET", "/api/me", Some(&auth), "", &s);
        assert_eq!(code, 200);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["page"].as_str().unwrap().len(), 16);
        assert_eq!(v["page"], page_id());
    }

    #[test]
    fn slack_needs_the_pairing_and_a_real_looking_token() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        for (m, p) in [("GET", "/api/slack"), ("POST", "/api/slack/connect"), ("POST", "/api/slack/disconnect")] {
            assert_eq!(route(m, p, None, "{}", &s).0, 401, "{p}");
        }
        // A wrong-looking token is refused before anything is sent to Slack or saved.
        assert_eq!(route("POST", "/api/slack/connect", Some(&auth), r#"{"bot":"nope"}"#, &s).0, 400);
    }

    #[test]
    fn the_phone_lists_apps_and_only_connects_listed_ones() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("GET", "/api/apps", None, "", &s).0, 401);
        assert_eq!(route("POST", "/api/apps/connect", None, r#"{"name":"Notion"}"#, &s).0, 401);
        let (code, _, body) = route("GET", "/api/apps", Some(&auth), "", &s);
        assert_eq!(code, 200);
        let list: serde_json::Value = serde_json::from_str(&body).unwrap();
        let names: Vec<&str> = list.as_array().unwrap().iter().filter_map(|a| a["name"].as_str()).collect();
        assert!(names.contains(&"Notion") && names.contains(&"Gmail"));
        assert!(list.as_array().unwrap().iter().all(|a| a["logo"].as_str().is_some_and(|l| l.starts_with("https://"))));
        // Anything not in the list is refused (nothing is added to the PC's tool list).
        for bad in [r#"{"name":"Evil"}"#, r#"{"name":"Gmail"}"#, "nonsense", r#"{}"#] {
            assert_eq!(route("POST", "/api/apps/connect", Some(&auth), bad, &s).0, 400, "{bad}");
        }
    }

    #[test]
    fn the_phone_can_change_only_a_few_settings() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("GET", "/api/settings", None, "", &s).0, 401);
        assert_eq!(route("POST", "/api/settings", None, r#"{"key":"theme","value":"dark"}"#, &s).0, 401);
        assert_eq!(route("GET", "/api/settings", Some(&auth), "", &s).0, 200);
        assert_eq!(route("POST", "/api/settings", Some(&auth), r#"{"key":"theme","value":"dark"}"#, &s).0, 202);
        for bad in [r#"{"key":"theme","value":"pink"}"#, r#"{"key":"phone_access","value":"false"}"#, r#"{"key":"api_key","value":"x"}"#, "nonsense"] {
            assert_eq!(route("POST", "/api/settings", Some(&auth), bad, &s).0, 400, "{bad}");
        }
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(*inbox, vec![Inbound::Setting { key: "theme".into(), value: "dark".into() }]);
        assert!(PAGE.contains("id=\"sheet\"") && PAGE.contains("Sign out on this phone"));
    }

    #[test]
    fn the_home_screen_app_opens_paired() {
        let s = shared();
        let start = |url: &str| serde_json::from_str::<serde_json::Value>(&route("GET", url, None, "", &s).2).unwrap()["start_url"].as_str().unwrap().to_string();
        assert_eq!(start("/manifest.webmanifest"), "/");
        assert_eq!(start("/manifest.webmanifest?t=wrong"), "/");
        assert_eq!(start(&format!("/manifest.webmanifest?t={}x", s.token)), "/");
        assert_eq!(start(&format!("/manifest.webmanifest?t={}", s.token)), format!("/?t={}", s.token));
        // The page keeps the token in the address and points the manifest link at it.
        assert!(PAGE.contains("manifest.webmanifest?t=") && PAGE.contains("Pair this Home Screen app"));
        assert!(!PAGE.contains("history.replaceState(null,'','/')"));
    }

    #[test]
    fn phone_problems_are_logged_without_the_token() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("POST", "/api/log", None, r#"{"text":"x"}"#, &s).0, 401);
        let body = json!({"text": format!("boom {}\nline", s.token), "ua": "iPhone"}).to_string();
        assert_eq!(route("POST", "/api/log", Some(&auth), &body, &s).0, 202);
        let inbox = s.inbox.lock().unwrap();
        let Inbound::Log(line) = &inbox[0] else { panic!() };
        assert!(line.contains("boom [token]") && !line.contains(&s.token) && !line.contains('\n'));
        // Taps go through one handler keyed by data-chat, and the list isn't redrawn needlessly.
        assert!(PAGE.contains("closest('[data-chat]')") && PAGE.contains("k===listKey"));
    }

    #[test]
    fn only_tailscale_addresses_count_as_tailscale() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        for yes in ["100.64.0.1", "100.114.58.42", "100.127.255.255", "fd7a:115c:a1e0::1", "fd7a:115c:a1e0:ab12::42", "::ffff:100.100.1.2"] {
            assert!(in_tailscale_range(ip(yes)), "{yes}");
        }
        for no in ["100.63.255.255", "100.128.0.0", "10.0.0.5", "192.168.1.20", "127.0.0.1", "8.8.8.8", "::1", "fd7a:115c:a1e1::1", "fe80::1", "::ffff:192.168.1.2"] {
            assert!(!in_tailscale_range(ip(no)), "{no}");
        }
    }

    #[test]
    fn trusted_devices_skip_the_token_and_nobody_else_does() {
        let s = shared();
        assert_eq!(route_from("GET", "/api/chats", None, "", &s, false).0, 401);
        assert_eq!(route_from("GET", "/api/chats", None, "", &s, true).0, 200);
        // Outside Tailscale, or with the setting off, nothing is trusted (no whois needed).
        assert!(!trusted_device(Some("192.168.1.20".parse().unwrap()), &s));
        assert!(!trusted_device(Some("127.0.0.1".parse().unwrap()), &s));
        assert!(!trusted_device(None, &s));
        s.trust_tailscale.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(!trusted_device(Some("100.100.1.2".parse().unwrap()), &s));
        // A cached whois answer is used as given.
        s.trust_tailscale.store(true, std::sync::atomic::Ordering::Relaxed);
        let ip: std::net::IpAddr = "100.100.1.3".parse().unwrap();
        s.whois.lock().unwrap().insert(ip, (std::time::Instant::now(), false));
        assert!(!trusted_device(Some(ip), &s));
        s.whois.lock().unwrap().insert(ip, (std::time::Instant::now(), true));
        assert!(trusted_device(Some(ip), &s));
    }

    #[test]
    fn whois_users_are_compared_by_id() {
        assert_eq!(tailscale_user(r#"{"Self":{"UserID":123456}}"#, true).as_deref(), Some("123456"));
        assert_eq!(tailscale_user(r#"{"UserProfile":{"ID":123456,"LoginName":"max@example.com"}}"#, false).as_deref(), Some("123456"));
        assert_eq!(tailscale_user(r#"{"UserProfile":{}}"#, false), None);
        assert_eq!(tailscale_user("not json", true), None);
    }

    #[test]
    fn new_bots_are_checked_before_the_window_sees_them() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("POST", "/api/bots", None, r#"{"name":"Ann","tint":1,"shape":2}"#, &s).0, 401);
        assert_eq!(route_from("POST", "/api/bots", None, r#"{"name":"  Ann  ","tint":1,"shape":2}"#, &s, true).0, 202);
        let long = "x".repeat(41);
        for bad in [
            r#"{"tint":1,"shape":2}"#.to_string(),
            r#"{"name":"   ","tint":1,"shape":2}"#.to_string(),
            format!(r#"{{"name":"{long}","tint":1,"shape":2}}"#),
            r#"{"name":"A\nB","tint":1,"shape":2}"#.to_string(),
            r#"{"name":"Ann","tint":11,"shape":2}"#.to_string(),
            r#"{"name":"Ann","tint":1,"shape":13}"#.to_string(),
            r#"{"name":"Ann","tint":-1,"shape":2}"#.to_string(),
            r#"{"name":"Ann","tint":1,"shape":2,"picture":"C:/x.png"}"#.to_string(),
            format!(r#"{{"name":"Ann","description":"{}","tint":1,"shape":2}}"#, "d".repeat(141)),
            format!(r#"{{"name":"Ann","instructions":"{}","tint":1,"shape":2}}"#, "i".repeat(4001)),
            "[]".to_string(),
            "nope".to_string(),
        ] {
            assert_eq!(route("POST", "/api/bots", Some(&auth), &bad, &s).0, 400, "{bad}");
        }
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0], Inbound::NewBot { name: "Ann".into(), about: String::new(), instructions: String::new(), tint: 1, shape: 2 });
        let ok = new_bot_request(&format!(r#"{{"name":"{}","description":"{}","instructions":"Be kind.\nShort.","tint":10,"shape":12}}"#, "n".repeat(40), "d".repeat(140)));
        assert!(matches!(ok, Ok(Inbound::NewBot { tint: 10, shape: 12, .. })));
    }

    #[test]
    fn bot_info_changes_are_checked() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("POST", "/api/bots/5", None, r#"{"name":"Ann"}"#, &s).0, 401);
        assert_eq!(route("POST", "/api/bots/5/delete", None, "", &s).0, 401);
        assert_eq!(route("POST", "/api/bots/5", Some(&auth), r#"{"name":" Ann ","tint":2,"shape":3}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/bots/5", Some(&auth), r#"{"notifications":false}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/bots/5/primary", Some(&auth), "", &s).0, 202);
        assert_eq!(route("POST", "/api/bots/5/delete", Some(&auth), "", &s).0, 202);
        for bad in [r#"{}"#, r#"{"name":""}"#, r#"{"name":"A
B"}"#, r#"{"tint":99}"#, r#"{"shape":-1}"#, r#"{"notifications":"yes"}"#, r#"{"picture":"C:/x"}"#, "nope"] {
            assert_eq!(route("POST", "/api/bots/5", Some(&auth), bad, &s).0, 400, "{bad}");
        }
        assert_eq!(route("POST", "/api/bots/x/delete", Some(&auth), "", &s).0, 400);
        assert_eq!(route("POST", "/api/bots/5/explode", Some(&auth), "", &s).0, 404);
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(inbox[0], Inbound::EditBot { bot: 5, name: Some("Ann".into()), tint: Some(2), shape: Some(3), notifications: None, voice: None });
        assert_eq!(inbox[1], Inbound::EditBot { bot: 5, name: None, tint: None, shape: None, notifications: Some(false), voice: None });
        assert_eq!(inbox[2], Inbound::PrimaryBot { bot: 5 });
        assert_eq!(inbox[3], Inbound::DeleteBot { bot: 5 });
        assert_eq!(inbox.len(), 4);
        drop(inbox);
        assert_eq!(edit_bot_request(5, r#"{"voice":"kokoro:bf_emma"}"#), Ok(Inbound::EditBot { bot: 5, name: None, tint: None, shape: None, notifications: None, voice: Some("kokoro:bf_emma".into()) }));
        assert_eq!(edit_bot_request(5, r#"{"voice":""}"#), Ok(Inbound::EditBot { bot: 5, name: None, tint: None, shape: None, notifications: None, voice: Some(String::new()) }));
        for bad in [r#"{"voice":"C:/evil.exe"}"#, r#"{"voice":"kokoro:../x"}"#, r#"{"voice":"nope"}"#, r#"{"voice":3}"#] {
            assert!(edit_bot_request(5, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn looks_list_every_shape_and_colour() {
        let v: serde_json::Value = serde_json::from_str(looks()).unwrap();
        assert_eq!(v["shapes"].as_array().unwrap().len(), crate::character::SHAPES.len());
        assert_eq!(v["colours"].as_array().unwrap().len(), crate::theme::TINTS.len());
        assert!(v["shapes"][5]["q"].as_str().unwrap().contains("#010203"));
        assert!(PAGE.contains("Create New Bot") && PAGE.contains("Name your Bot"));
    }

    #[test]
    fn tailscale_is_found_in_program_files_too() {
        let list = tailscale_candidates();
        assert_eq!(list[0], "tailscale");
        assert!(list.iter().any(|p| p.eq_ignore_ascii_case(r"C:\Program Files\Tailscale\tailscale.exe")));
        assert!(reach_note(&Reach::NotInstalled).unwrap().contains("isn't installed"));
        assert!(reach_note(&Reach::NotSignedIn).unwrap().contains("not signed in"));
        assert_eq!(reach_note(&Reach::Tailscale("100.1.2.3".into())), None);
        assert_eq!(host(&Reach::Tailscale("100.1.2.3".into())), "100.1.2.3");
    }

    #[test]
    fn served_requests_are_trusted_only_for_your_own_login() {
        let me = Some("max@example.com");
        assert!(served_login_trusted(true, true, Some("Max@Example.com"), me));
        assert!(!served_login_trusted(true, false, Some("max@example.com"), me), "not from this PC");
        assert!(!served_login_trusted(false, true, Some("max@example.com"), me), "setting off");
        assert!(!served_login_trusted(true, true, Some("eve@example.com"), me));
        assert!(!served_login_trusted(true, true, None, me));
        assert!(!served_login_trusted(true, true, Some(""), Some("")));
        assert!(!served_login_trusted(true, true, Some("max@example.com"), None));
        let status = r#"{"Self":{"UserID":42,"DNSName":"maxlaptop.tail1.ts.net."},"User":{"42":{"LoginName":"max@example.com"}}}"#;
        assert_eq!(tailscale_login(status).as_deref(), Some("max@example.com"));
        assert_eq!(secure_link(status).as_deref(), Some("https://maxlaptop.tail1.ts.net/"));
        assert_eq!(secure_link(r#"{"Self":{"DNSName":""}}"#), None);
    }

    #[test]
    fn serve_is_set_up_only_when_nothing_else_is_served() {
        assert_eq!(serve_state(""), Some(false));
        assert_eq!(serve_state("{}"), Some(false));
        assert_eq!(serve_state(r#"{"TCP":{"443":{"HTTPS":true}},"Web":{"m.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:8787"}}}}}"#), Some(true));
        assert_eq!(serve_state(r#"{"TCP":{"443":{"HTTPS":true}},"Web":{"m.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}}}"#), None);
        assert_eq!(serve_state("garbage"), None);
        // The page offers calls, a secure address and Connect apps.
        for needle in ["upgradeToHttps", "service-not-allowed", "Enable Dictation", "getUserMedia", "clog('call button tapped')", "id=\"call\"", "startCall", "Connect apps", "Search across apps", "Coming soon"] {
            assert!(PAGE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn the_page_is_small_and_its_parts_are_cached() {
        let a = assets();
        // (Bot info and the Grok-style call screen added about 8 KB; it is gzipped on the way.)
        assert!(a.html.len() < 24_000, "shell is {} bytes", a.html.len());
        assert!(a.html.contains(&a.css_path) && a.html.contains(&a.js_path) && !a.html.contains("function start("));
        assert!(a.js.contains("function start(") && a.css.contains(".composer"));
        assert!(a.js_gz.len() < a.js.len() / 2);
        let mut d = flate2::read::GzDecoder::new(&a.js_gz[..]);
        let mut back = String::new();
        std::io::Read::read_to_string(&mut d, &mut back).unwrap();
        assert_eq!(back, a.js);
        assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
    }

    #[test]
    fn old_messages_are_left_out_when_asked() {
        let m = r#"{"messages":[{"text":"1"},{"text":"2"},{"text":"3"}],"working":null}"#;
        let v: serde_json::Value = serde_json::from_str(&last_messages(m, 2)).unwrap();
        assert_eq!(v["messages"].as_array().unwrap().len(), 2);
        assert_eq!(v["messages"][0]["text"], "2");
        assert_eq!((v["total"].as_u64(), v["more"].as_bool()), (Some(3), Some(true)));
        let v: serde_json::Value = serde_json::from_str(&last_messages(m, 10)).unwrap();
        assert_eq!(v["more"].as_bool(), Some(false));
        assert_eq!(query_number("/api/chats/2/messages?limit=60", "limit"), Some(60));
        assert_eq!(query_number("/api/chats/2/messages?xlimit=6", "limit"), None);
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("GET", "/api/chats/2/messages?limit=5", Some(&auth), "", &s).0, 200);
    }

    #[test]
    fn a_phone_on_an_old_page_is_told_to_restart_and_kept_off_real_time() {
        // The page says which version it is with every request (X-Page). A Home
        // Screen app can sit on the page it first loaded for hours, so fixes
        // never reach it: Max's phone ran three fixes behind all afternoon.
        assert!(PAGE.contains(&format!("'X-Page':'{PAGE_VERSION}'")), "the page sends its version");
        let current = Some(PAGE_VERSION);
        let chat = r#"{"error":null,"messages":[{"from":"bot","text":"Hi"}],"working":null}"#;
        // An up-to-date page gets everything untouched.
        assert_eq!(for_old_page("GET", "/api/chats/2/messages", 200, chat, current), None);
        assert!(!old_page_refused("POST", "/api/chats/2/realtime", current));
        assert!(!old_page_refused("POST", "/api/chats/2/retry", current));
        // An old page (no version, or another one): its chat shows how to restart ...
        for old in [None, Some("1")] {
            let shown = for_old_page("GET", "/api/chats/2/messages", 200, chat, old).expect("a note");
            let v: serde_json::Value = serde_json::from_str(&shown).unwrap();
            assert_eq!(v["error"], OLD_PAGE_NOTE);
            assert_eq!(v["messages"][0]["text"], "Hi", "the chat itself is untouched");
            // ... real-time calls are refused (it falls back to the standard call, which can't hear itself) ...
            assert!(old_page_refused("POST", "/api/chats/2/realtime", old));
            // ... and the note's Retry button does nothing.
            assert!(old_page_refused("POST", "/api/chats/2/retry", old));
            assert!(!old_page_refused("POST", "/api/chats/2/messages", old), "sending still works");
            assert!(!old_page_refused("GET", "/api/chats", old));
        }
        // A real error already showing isn't replaced; other answers are left alone.
        let failing = r#"{"error":"No connection to Claude","messages":[],"working":null}"#;
        assert_eq!(for_old_page("GET", "/api/chats/2/messages", 200, failing, None), None);
        assert_eq!(for_old_page("GET", "/api/chats", 200, "[]", None), None);
        assert_eq!(for_old_page("GET", "/api/chats/2/messages", 404, chat, None), None);
        assert_eq!(for_old_page("GET", "/api/chats/2/messages?limit=60", 200, chat, None).is_some(), true);
        assert!(OLD_PAGE_NOTE.contains("swipe") && OLD_PAGE_NOTE.is_ascii());
    }

    #[test]
    fn the_phone_can_pick_a_skill_and_switch_the_ai() {
        let s = shared();
        s.snapshot.lock().unwrap().skills = r#"[{"name":"brainstorming","on":true,"about":"Use when exploring ideas"}]"#.into();
        let auth = format!("Bearer {}", s.token);
        let (code, _, text) = route("GET", "/api/skills", Some(&auth), "", &s);
        assert_eq!(code, 200);
        assert!(text.contains("brainstorming"));
        assert_eq!(route("GET", "/api/skills", None, "", &s).0, 401);
        assert_eq!(route("POST", "/api/chats/2/skill", Some(&auth), r#"{"name":"brainstorming"}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/skill", Some(&auth), r#"{"name":""}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/skill", Some(&auth), r#"{"name":"made-up"}"#, &s).0, 400);
        assert_eq!(route("POST", "/api/chats/2/brain", Some(&auth), r#"{"to":"gemini"}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/brain", Some(&auth), r#"{"to":""}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/brain", Some(&auth), r#"{"to":"skynet"}"#, &s).0, 400);
        assert_eq!(route("POST", "/api/chats/9/brain", Some(&auth), r#"{"to":"gemini"}"#, &s).0, 404);
        assert_eq!(route("POST", "/api/chats/2/brain", None, r#"{"to":"gemini"}"#, &s).0, 401);
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(*inbox, vec![
            Inbound::UseSkill { chat: 2, name: "brainstorming".into() },
            Inbound::UseSkill { chat: 2, name: String::new() },
            Inbound::Brain { chat: 2, to: "gemini".into() },
            Inbound::Brain { chat: 2, to: String::new() },
        ]);
        assert!(PAGE.contains("function openSkillSheet") && !PAGE.contains("'Switch to '"));
    }

    #[test]
    fn a_message_can_be_reacted_to_and_a_chat_marked_unread_from_the_phone() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("POST", "/api/chats/2/react", Some(&auth), r#"{"i":3,"emoji":"\ud83d\udc4d"}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/unread", Some(&auth), "", &s).0, 202);
        // Not an emoji, no message number, no such chat, or no token: refused.
        for body in [r#"{"i":3,"emoji":"hello"}"#, r#"{"i":3,"emoji":""}"#, r#"{"emoji":"\u2764"}"#, r#"{"i":3,"emoji":"<b>"}"#] {
            assert_eq!(route("POST", "/api/chats/2/react", Some(&auth), body, &s).0, 400, "{body}");
        }
        assert_eq!(route("POST", "/api/chats/9/react", Some(&auth), r#"{"i":0,"emoji":"\u2764"}"#, &s).0, 404);
        assert_eq!(route("POST", "/api/chats/9/unread", Some(&auth), "", &s).0, 404);
        assert_eq!(route("POST", "/api/chats/2/react", None, r#"{"i":0,"emoji":"\u2764"}"#, &s).0, 401);
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(inbox[0], Inbound::React { chat: 2, index: 3, emoji: "\u{1f44d}".into() });
        assert_eq!(inbox[1], Inbound::Unread { chat: 2 });
        assert_eq!(inbox.len(), 2);
        assert!(reaction_ok("\u{2764}\u{fe0f}") && reaction_ok("\u{1f4af}") && !reaction_ok("ok") && !reaction_ok("\u{1f44d} hi"));
        assert!(PAGE.contains("function openMsgSheet") && PAGE.contains("Mark as unread"));
    }

    #[test]
    fn a_team_job_from_a_call_is_checked() {
        assert_eq!(team_request("POST", "/api/chats/12/team"), Some(12));
        assert_eq!(team_request("GET", "/api/chats/12/team"), None);
        assert_eq!(team_request("POST", "/api/chats//team"), None);
        assert_eq!(team_request("POST", "/api/chats/1x/team"), None);
        assert_eq!(team_job(r#"{"name":" George ","job":" Find X "}"#), Ok(("George".to_string(), "Find X".to_string())));
        assert!(team_job(r#"{"name":"George"}"#).is_err());
        assert!(team_job("nope").is_err());
        assert!(team_job(&format!(r#"{{"name":"G","job":"{}"}}"#, "j".repeat(2001))).is_err());
    }

    #[test]
    fn routines_from_the_phone_are_checked() {
        use crate::model::Repeat;
        assert_eq!(
            routine_request(3, r#"{"what":" Tell me the news ","time":"9:00","repeat":"weekdays"}"#),
            Ok(Inbound::NewRoutine { bot: 3, what: "Tell me the news".into(), time: "09:00".into(), repeat: Repeat::Weekdays })
        );
        assert_eq!(
            routine_request(3, r#"{"what":"x","time":"18:30","repeat":"weekly","day":4}"#),
            Ok(Inbound::NewRoutine { bot: 3, what: "x".into(), time: "18:30".into(), repeat: Repeat::Weekly(4) })
        );
        assert!(matches!(routine_request(3, r#"{"what":"x","time":"12:00","repeat":"once","date":"2026-12-24"}"#), Ok(Inbound::NewRoutine { repeat: Repeat::Once(_), .. })));
        assert!(routine_request(3, r#"{"what":"","time":"09:00"}"#).is_err(), "nothing to do");
        assert!(routine_request(3, r#"{"what":"x","time":"25:00"}"#).is_err(), "no such time");
        assert!(routine_request(3, r#"{"what":"x","time":"09:00","repeat":"weekly","day":7}"#).is_err());
        assert!(routine_request(3, r#"{"what":"x","time":"09:00","repeat":"once","date":"soon"}"#).is_err());
        assert!(routine_request(3, r#"{"what":"x","time":"09:00","repeat":"yearly"}"#).is_err());
        assert!(routine_request(3, &format!(r#"{{"what":"{}","time":"09:00"}}"#, "a".repeat(601))).is_err());
        assert_eq!(routine_change(8, r#"{"on":false}"#), Ok(Inbound::SwitchRoutine { id: 8, on: false }));
        assert_eq!(routine_change(8, r#"{"delete":true}"#), Ok(Inbound::DeleteRoutine { id: 8 }));
        assert!(routine_change(8, "{}").is_err());
        assert!(PAGE.contains("function routinePage"));
    }

    #[test]
    fn pictures_and_videos_in_a_chat_can_be_shown_on_the_phone() {
        assert_eq!(media_request("GET", "/api/att/2/14/0"), Some("2/14/0".to_string()));
        for bad in ["/api/att/2/14", "/api/att/2/14/0/1", "/api/att/2/x/0", "/api/att/../../0", "/api/att/2//0", "/api/chats/2/messages"] {
            assert_eq!(media_request("GET", bad), None, "{bad}");
        }
        assert_eq!(media_request("POST", "/api/att/2/14/0"), None);
        // An iPhone asks for a video in parts.
        assert_eq!(byte_range(None, 1000), (0, 999, false));
        assert_eq!(byte_range(Some("bytes=0-1"), 1000), (0, 1, true));
        assert_eq!(byte_range(Some("bytes=500-"), 1000), (500, 999, true));
        assert_eq!(byte_range(Some("bytes=900-5000"), 1000), (900, 999, true));
        assert_eq!(byte_range(Some("bytes=-100"), 1000), (900, 999, true));
        // Nonsense, or past the end: the whole file rather than an error.
        assert_eq!(byte_range(Some("bytes=2000-"), 1000), (0, 999, false));
        assert_eq!(byte_range(Some("bytes=5-2"), 1000), (0, 999, false));
        assert_eq!(byte_range(Some("bytes=0-1,5-9"), 1000), (0, 999, false));
        assert_eq!(byte_range(Some("lines=1-2"), 1000), (0, 999, false));
        assert_eq!(byte_range(Some("bytes=0-"), 0), (0, 0, false));
        assert_eq!((media_kind("IMG_1.MOV"), media_type("IMG_1.MOV")), ("video", "video/quicktime"));
        assert_eq!((media_kind("a.JPG"), media_type("a.JPG")), ("image", "image/jpeg"));
        assert_eq!((media_kind("notes.pdf"), media_type("notes.pdf")), ("file", "application/octet-stream"));
        assert!(PAGE.contains("function mediaTile"));
    }

    #[test]
    fn the_phone_can_send_pictures_videos_and_files() {
        // Where they go.
        assert_eq!(upload_chat("POST", "/api/chats/2/files"), Some(2));
        assert_eq!(upload_chat("GET", "/api/chats/2/files"), None);
        assert_eq!(upload_chat("POST", "/api/chats/2/files/clear"), None);
        assert_eq!(upload_chat("POST", "/api/chats/x/files"), None);
        assert_eq!(upload_chat("POST", "/api/chats/2/messages"), None);
        // Their names are made safe to save under: no folders, nothing Windows refuses.
        assert_eq!(safe_name("IMG_1234.MOV"), "IMG_1234.MOV");
        assert_eq!(safe_name("Screen%20Recording%207-09%E2%80%AFpm.mp4"), "Screen Recording 7-09\u{202f}pm.mp4");
        assert_eq!(safe_name("..%2F..%2FWindows%2Fsystem32%2Fevil.exe"), "evil.exe");
        assert_eq!(safe_name("C:\\Users\\x\\a<b>:c?.txt"), "abc.txt");
        assert_eq!(safe_name(""), "file");
        assert_eq!(safe_name("%2E%2E"), "file");
        let long = safe_name(&format!("{}.mov", "a".repeat(200)));
        assert_eq!(long.chars().count(), 80);
        assert!(long.ends_with(".mov"));
        assert_eq!(query_text("/api/chats/2/files?x=1&name=a%20b.jpg", "name"), Some("a%20b.jpg"));
        assert_eq!(query_text("/api/chats/2/files", "name"), None);
        // A message may be just files; with neither words nor files it is refused.
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        assert_eq!(route("POST", "/api/chats/2/messages", Some(&auth), r#"{"text":"","files":2}"#, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/messages", Some(&auth), r#"{"text":""}"#, &s).0, 400);
        assert_eq!(route("POST", "/api/chats/2/files/clear", Some(&auth), "", &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/files/clear", None, "", &s).0, 401);
        let inbox = s.inbox.lock().unwrap();
        assert_eq!(inbox[0], Inbound::Send { chat: 2, text: String::new(), call: false });
        assert_eq!(inbox[1], Inbound::ClearFiles { chat: 2, name: None });
        drop(inbox);
        // One file can be taken back by name, leaving the others.
        assert_eq!(route("POST", "/api/chats/2/files/clear?name=IMG%201.MOV", Some(&auth), "", &s).0, 202);
        assert_eq!(s.inbox.lock().unwrap()[2], Inbound::ClearFiles { chat: 2, name: Some("IMG 1.MOV".into()) });
        assert!(taken_back("IMG 1.MOV", "IMG 1.MOV") && taken_back("IMG 1.MOV - frame 2 of 6.jpg", "IMG 1.MOV"), "a video goes with its still pictures");
        assert!(!taken_back("IMG 12.MOV", "IMG 1.MOV") && !taken_back("photo.jpg", "IMG 1.MOV"));
        // The page offers it, and no longer says it isn't ready.
        assert!(PAGE.contains("/files?name=") && !PAGE.contains("isn\u{2019}t ready yet"));
    }

    #[test]
    fn finished_real_time_calls_are_checked() {
        let s = shared();
        let auth = format!("Bearer {}", s.token);
        let good = r#"{"secs":42,"turns":[{"who":"user","text":" Hi "},{"who":"bot","text":"Hello Max"},{"who":"user","text":"  "}]}"#;
        assert_eq!(call_done_request(2, good), Ok(Inbound::CallDone { chat: 2, secs: 42, turns: vec![(true, "Hi".into()), (false, "Hello Max".into())] }));
        assert_eq!(route("POST", "/api/chats/2/call", Some(&auth), good, &s).0, 202);
        assert_eq!(route("POST", "/api/chats/2/call", None, good, &s).0, 401);
        assert_eq!(route("POST", "/api/chats/9/call", Some(&auth), good, &s).0, 404);
        // A Bot brought onto a call.
        assert_eq!(route("POST", "/api/chats/2/call/add", Some(&auth), r#"{"name":" George "}"#, &s).0, 202);
        assert!(s.inbox.lock().unwrap().contains(&Inbound::CallAdd { chat: 2, name: "George".into() }));
        assert_eq!(route("POST", "/api/chats/2/call/add", Some(&auth), r#"{"name":""}"#, &s).0, 400);
        assert_eq!(route("POST", "/api/chats/2/call/add", None, r#"{"name":"George"}"#, &s).0, 401);
        for bad in [r#"{"secs":1,"turns":[]}"#, r#"{"turns":[{"who":"system","text":"x"}]}"#, "nonsense", r#"{"secs":1}"#] {
            assert_eq!(route("POST", "/api/chats/2/call", Some(&auth), bad, &s).0, 400, "{bad}");
        }
        assert!(PAGE.contains("rtListen") && PAGE.contains("oai-events") && PAGE.contains("/realtime"));
        assert!(PAGE.contains("function pcDown(") && PAGE.contains("rt pc not answering"));
        assert!(PAGE.contains("function rtMicOpen(") && PAGE.contains("rtSpeaking(c,true)") && PAGE.contains("rtSpeaking(c,false)"));
    }

    #[test]
    fn read_aloud_requests_are_checked() {
        assert_eq!(tts_request(r#"{"text":" Hello there. ","rate":1}"#), Ok(("Hello there.".to_string(), 0)));
        assert_eq!(tts_request(r#"{"text":"Hi","rate":1.5}"#).unwrap().1, 5);
        assert_eq!(tts_request(r#"{"text":"Hi","rate":9}"#).unwrap().1, 10);
        assert_eq!(tts_request(r#"{"text":"Hi"}"#).unwrap().1, 0);
        assert_eq!(tts_request(r#"{"text":"a\u0000b"}"#).unwrap().0, "a b");
        assert!(tts_request(r#"{"text":"   "}"#).is_err());
        assert!(tts_request(&json!({"text": "x".repeat(4001)}).to_string()).is_err());
        assert!(tts_request("nope").is_err());
        assert!(PAGE.contains("/api/tts") && PAGE.contains("speakOnPhone") && PAGE.contains("play-and-record"));
        assert!(PAGE.contains("/api/stt") && PAGE.contains("getUserMedia") && PAGE.contains("toWav16k"));
        assert!(PAGE.contains("openBotInfo") && PAGE.contains("/api/bots/"));
    }

    /// Makes real audio with Windows speech (run with --ignored on Windows).
    #[test]
    #[ignore]
    fn windows_reads_aloud_to_wav() {
        let wav = tts_wav("Hello Max, this is Dottie.", 0).expect("audio");
        assert!(wav.starts_with(b"RIFF") && wav.len() > 10_000);
    }

    #[test]
    fn the_icon_is_a_png() {
        let png = icon_png(&crate::character::svg(1, "#f93498", false));
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
