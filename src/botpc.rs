//! The Bot's own computer, built into Bot Chat: a hidden Chrome (or Edge, if Chrome isn't
//! installed) that the Bot looks at and clicks in, driven over Chrome's DevTools connection.
//! It never touches the real screen, mouse or keyboard, and it needs no helper programs.
//! The page is 1024 x 576, which keeps every screenshot small (and cheap to send).

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const W: u32 = 1024;
pub const H: u32 = 576;

struct Session {
    ws: Conn,
    next_id: u64,
    addr_mode: bool,
    addr_text: String,
    child: Option<std::process::Child>,
    /// On someone's own Bot computer: the tab Bot Chat opened there (its DevTools session and id).
    remote_tab: Option<(String, String)>,
}

/// The connection to the browser: plain on this PC, or secure (wss://) to a Bot
/// computer people set up themselves, using Windows' own security.
enum Conn {
    Plain(TcpStream),
    #[cfg(windows)]
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl Read for Conn {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(b),
            #[cfg(windows)]
            Conn::Tls(s) => s.read(b),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(b),
            #[cfg(windows)]
            Conn::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            #[cfg(windows)]
            Conn::Tls(s) => s.flush(),
        }
    }
}

// ---------- Your own Bot computer ----------
// Instead of the hidden browser on this PC, people can use a browser they set up and pay
// for themselves: a cloud browser service (it gives an address starting wss://), or another
// computer of theirs running Chrome with remote debugging (ws:// or http://name:9222).
// The address often holds their private key, so it's kept in Windows Credential Manager.

const REMOTE_TARGET: &str = "BotChat/bot-computer";
static REMOTE: Mutex<Option<Option<String>>> = Mutex::new(None);
/// The last "Connect" check: Ok(what answered) or Err(why not).
static CHECK: Mutex<Option<Result<String, String>>> = Mutex::new(None);

fn remote_entry() -> Option<keyring::Entry> {
    keyring::Entry::new_with_target(REMOTE_TARGET, "BotChat", "bot-computer").ok()
}

/// The address of the person's own Bot computer, if they set one.
pub fn remote() -> Option<String> {
    let mut g = REMOTE.lock().ok()?;
    if g.is_none() {
        *g = Some(remote_entry().and_then(|e| e.get_password().ok()).filter(|a| !a.trim().is_empty()));
    }
    g.clone().flatten()
}

/// Is this an address Bot Chat can use for a Bot computer?
pub fn usable_address(a: &str) -> Result<(), &'static str> {
    let a = a.trim();
    if a.is_empty() {
        return Err("Paste the address of your Bot computer.");
    }
    if !(a.starts_with("wss://") || a.starts_with("ws://") || a.starts_with("http://")) {
        return Err("The address should start with wss://, ws:// or http://");
    }
    if a.chars().any(char::is_whitespace) {
        return Err("The address can't have spaces in it.");
    }
    Ok(())
}

/// Uses the person's own Bot computer from now on (None: back to the one built in).
pub fn set_remote(addr: Option<&str>) -> Result<(), String> {
    let entry = remote_entry().ok_or("Windows Credential Manager isn't available.")?;
    match addr.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => {
            usable_address(a)?;
            entry.set_password(a).map_err(|_| "Couldn't save the address on this PC.".to_string())?;
        }
        None => {
            let _ = entry.delete_credential();
        }
    }
    if let Ok(mut g) = REMOTE.lock() {
        *g = Some(addr.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
    }
    if let Ok(mut c) = CHECK.lock() {
        *c = None;
    }
    shut();
    Ok(())
}

/// Tries the saved Bot computer in the background; `check_result` has the answer.
pub fn check_remote() {
    if let Ok(mut c) = CHECK.lock() {
        *c = Some(Err("Connecting\u{2026}".into()));
    }
    std::thread::spawn(|| {
        let r = act("screenshot", &json!({})).map(|_| "Connected. Your Bots will use this computer.".to_string());
        if let Ok(mut c) = CHECK.lock() {
            *c = Some(r);
        }
    });
}

pub fn check_result() -> Option<Result<String, String>> {
    CHECK.lock().ok()?.clone()
}

/// The browser-wide DevTools address behind an http:// one (another computer running Chrome).
fn browser_ws_from_http(addr: &str) -> Result<String, String> {
    let rest = addr.trim_end_matches('/').strip_prefix("http://").ok_or("bad address")?;
    let host = rest.split('/').next().unwrap_or(rest);
    let mut s = TcpStream::connect(host).map_err(|_| format!("Couldn't reach {host}. Is that computer on, with Chrome open for remote use?"))?;
    s.set_read_timeout(Some(Duration::from_secs(8))).ok();
    write!(s, "GET /json/version HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let t = String::from_utf8_lossy(&out).to_string();
    let body = t.split_once("\r\n\r\n").map(|x| x.1).unwrap_or_default();
    let v: Value = serde_json::from_str(body).map_err(|_| format!("{host} answered, but not like Chrome does."))?;
    let ws = v["webSocketDebuggerUrl"].as_str().ok_or("Chrome didn't give its address.")?;
    // Chrome names itself "localhost" or 127.0.0.1; reach it by the name we were given.
    let path = ws.splitn(4, '/').nth(3).unwrap_or("");
    Ok(format!("ws://{host}/{path}"))
}

/// Opens a tab on the person's own Bot computer and talks to it.
fn start_remote(addr: &str) -> Result<Session, String> {
    let url = if addr.starts_with("http://") { browser_ws_from_http(addr)? } else { addr.to_string() };
    let ws = ws_connect(&url)?;
    let mut s = Session { ws, next_id: 0, addr_mode: false, addr_text: String::new(), child: None, remote_tab: None };
    // A browser-wide address: open our own tab there and talk to it alone.
    if !url.contains("/devtools/page/") {
        let t = s.cmd("Target.createTarget", json!({ "url": "about:blank" }))?;
        let target = t["targetId"].as_str().ok_or("Your Bot computer didn't open a tab.")?.to_string();
        let a = s.cmd("Target.attachToTarget", json!({ "targetId": target, "flatten": true }))?;
        let sid = a["sessionId"].as_str().ok_or("Your Bot computer didn't let Bot Chat in.")?.to_string();
        s.remote_tab = Some((sid, target));
    }
    s.cmd("Emulation.setDeviceMetricsOverride", json!({ "width": W, "height": H, "deviceScaleFactor": 1, "mobile": false }))?;
    let _ = s.cmd("Page.enable", json!({}));
    Ok(s)
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// The newest picture of the Bot's computer (PNG) and when it was taken, for the side panel.
static LAST: Mutex<Option<(Instant, Vec<u8>)>> = Mutex::new(None);
/// When the Bot last did something on its computer.
static LAST_USED: Mutex<Option<Instant>> = Mutex::new(None);

/// The newest picture (when, PNG bytes), if there is one.
pub fn last_picture() -> Option<(Instant, Vec<u8>)> {
    LAST.lock().ok()?.clone()
}

/// Keeps a picture of the Bot's computer for the side panel (base64 PNG, as the AI gets it).
pub fn set_last_b64(b64: &str) {
    if let Some(bytes) = b64_decode(b64) {
        if let Ok(mut l) = LAST.lock() {
            *l = Some((Instant::now(), bytes));
        }
    }
}

/// Awake = it did something in the last two minutes.
pub fn awake() -> bool {
    LAST_USED.lock().ok().and_then(|l| *l).is_some_and(|t| t.elapsed() < Duration::from_secs(120))
}

pub fn running() -> bool {
    SESSION.lock().map(|s| s.is_some()).unwrap_or(false)
}

fn browser() -> Option<std::path::PathBuf> {
    let mut c = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            c.push(std::path::PathBuf::from(&base).join("Google").join("Chrome").join("Application").join("chrome.exe"));
        }
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(var) {
            c.push(std::path::PathBuf::from(&base).join("Microsoft").join("Edge").join("Application").join("msedge.exe"));
        }
    }
    c.into_iter().find(|p| p.exists())
}

fn http_get(port: u16, path: &str, method: &str) -> Result<String, String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let t = String::from_utf8_lossy(&out).to_string();
    Ok(t.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default())
}

fn page_ws(port: u16) -> Result<String, String> {
    let list: Value = serde_json::from_str(&http_get(port, "/json/list", "GET")?).map_err(|_| "The Bot's browser didn't answer.".to_string())?;
    if let Some(u) = list.as_array().and_then(|a| a.iter().find(|t| t["type"] == "page")).and_then(|t| t["webSocketDebuggerUrl"].as_str()) {
        return Ok(u.to_string());
    }
    let t: Value = serde_json::from_str(&http_get(port, "/json/new?about:blank", "PUT")?).map_err(|_| "The Bot's browser didn't open a page.".to_string())?;
    t["webSocketDebuggerUrl"].as_str().map(String::from).ok_or_else(|| "The Bot's browser didn't open a page.".into())
}

fn ws_connect(url: &str) -> Result<Conn, String> {
    let (secure, rest) = match url.strip_prefix("wss://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("ws://").ok_or("bad browser address")?),
    };
    // "host[:port]" then "/path?query" (the path may be missing: wss://host?token=...).
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(cut);
    let path = if path.starts_with('?') { format!("/{path}") } else if path.is_empty() { "/".to_string() } else { path.to_string() };
    let name = host.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map(|(h, _)| h).unwrap_or(host);
    let dial = if host.contains(':') && name != host { host.to_string() } else { format!("{host}:{}", if secure { 443 } else { 80 }) };
    let tcp = TcpStream::connect(&dial).map_err(|_| format!("Couldn't reach {name}."))?;
    tcp.set_read_timeout(Some(Duration::from_secs(40))).ok();
    let mut s = if secure {
        #[cfg(windows)]
        {
            let tls = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
            Conn::Tls(Box::new(tls.connect(name, tcp).map_err(|_| format!("Couldn't make a secure connection to {name}."))?))
        }
        #[cfg(not(windows))]
        {
            let _ = tcp;
            return Err("Secure (wss://) Bot computers work on Windows.".into());
        }
    } else {
        Conn::Plain(tcp)
    };
    write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").map_err(|e| e.to_string())?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).map_err(|e| e.to_string())?;
        head.push(b[0]);
        if head.len() > 8192 {
            return Err("The Bot's browser answered strangely.".into());
        }
    }
    if !head.starts_with(b"HTTP/1.1 101") {
        let code = String::from_utf8_lossy(&head).split_whitespace().nth(1).unwrap_or("").to_string();
        return Err(match code.as_str() {
            "401" | "403" => "The Bot computer turned Bot Chat away: check the key in its address.".into(),
            "429" => "The Bot computer is busy or out of free time. Try again later.".into(),
            _ => "The Bot's browser refused the connection.".into(),
        });
    }
    Ok(s)
}

fn ws_send(s: &mut Conn, text: &str) -> Result<(), String> {
    let data = text.as_bytes();
    let mut f = vec![0x81u8];
    let n = data.len();
    if n < 126 {
        f.push(0x80 | n as u8);
    } else if n < 65536 {
        f.push(0x80 | 126);
        f.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        f.push(0x80 | 127);
        f.extend_from_slice(&(n as u64).to_be_bytes());
    }
    let mask = [0x37u8, 0xfa, 0x21, 0x3d];
    f.extend_from_slice(&mask);
    f.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&f).map_err(|e| e.to_string())
}

fn ws_read(s: &mut Conn) -> Result<String, String> {
    let mut msg = Vec::new();
    loop {
        let mut h = [0u8; 2];
        s.read_exact(&mut h).map_err(|e| e.to_string())?;
        let (fin, op) = (h[0] & 0x80 != 0, h[0] & 0x0f);
        let mut len = (h[1] & 0x7f) as u64;
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).map_err(|e| e.to_string())?;
            len = u16::from_be_bytes(b) as u64;
        } else if len == 127 {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).map_err(|e| e.to_string())?;
            len = u64::from_be_bytes(b);
        }
        let mut mask = [0u8; 4];
        if h[1] & 0x80 != 0 {
            s.read_exact(&mut mask).map_err(|e| e.to_string())?;
        }
        let mut p = vec![0u8; len as usize];
        s.read_exact(&mut p).map_err(|e| e.to_string())?;
        if h[1] & 0x80 != 0 {
            for (i, b) in p.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        match op {
            0x8 => return Err("The Bot's browser closed.".into()),
            0x9 | 0xA => continue,
            _ => msg.extend_from_slice(&p),
        }
        if fin {
            return Ok(String::from_utf8_lossy(&msg).to_string());
        }
    }
}

impl Session {
    fn cmd(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut m = json!({ "id": id, "method": method, "params": params });
        // On someone's own Bot computer, page commands go to the tab Bot Chat opened there.
        if let Some((sid, _)) = &self.remote_tab {
            if !method.starts_with("Target.") && !method.starts_with("Browser.") {
                m["sessionId"] = json!(sid);
            }
        }
        ws_send(&mut self.ws, &m.to_string())?;
        loop {
            let v: Value = serde_json::from_str(&ws_read(&mut self.ws)?).unwrap_or(Value::Null);
            if v["id"].as_u64() == Some(id) {
                if let Some(e) = v.get("error") {
                    return Err(e["message"].as_str().unwrap_or("the browser refused").to_string());
                }
                return Ok(v["result"].clone());
            }
        }
    }
}

fn start() -> Result<Session, String> {
    if let Some(addr) = remote() {
        return start_remote(&addr);
    }
    let dir = crate::model::app_dir().ok_or("no folder for the Bot's browser")?.join("bot-browser");
    let _ = std::fs::create_dir_all(&dir);
    let port_file = dir.join("DevToolsActivePort");
    // A browser left running from before is used again.
    let reuse = std::fs::read_to_string(&port_file).ok().and_then(|t| t.lines().next()?.trim().parse::<u16>().ok()).filter(|p| http_get(*p, "/json/version", "GET").is_ok_and(|b| !b.is_empty()));
    let (port, child) = match reuse {
        Some(p) => (p, None),
        None => {
            let exe = browser().ok_or("The Bot's computer needs Google Chrome or Microsoft Edge on this PC.")?;
            let _ = std::fs::remove_file(&port_file);
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--headless=new").arg("--remote-debugging-port=0").arg(format!("--user-data-dir={}", dir.display())).arg(format!("--window-size={W},{H}"))
                .args(["--no-first-run", "--no-default-browser-check", "--disable-extensions", "--mute-audio", "--hide-scrollbars", "--remote-allow-origins=*", "about:blank"]);
            cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let child = cmd.spawn().map_err(|e| format!("The Bot's browser couldn't start ({e})."))?;
            let until = Instant::now() + Duration::from_secs(20);
            let port = loop {
                if let Some(p) = std::fs::read_to_string(&port_file).ok().and_then(|t| t.lines().next()?.trim().parse::<u16>().ok()) {
                    break p;
                }
                if Instant::now() > until {
                    return Err("The Bot's browser took too long to start.".into());
                }
                std::thread::sleep(Duration::from_millis(150));
            };
            (port, Some(child))
        }
    };
    let ws = ws_connect(&page_ws(port)?)?;
    let mut s = Session { ws, next_id: 0, addr_mode: false, addr_text: String::new(), child, remote_tab: None };
    s.cmd("Emulation.setDeviceMetricsOverride", json!({ "width": W, "height": H, "deviceScaleFactor": 1, "mobile": false }))?;
    let _ = s.cmd("Page.enable", json!({}));
    Ok(s)
}

/// Closes the Bot's browser (its sign-ins stay saved for next time).
pub fn shut() {
    if let Ok(mut g) = SESSION.lock() {
        if let Some(mut s) = g.take() {
            // On someone's own Bot computer only our tab is closed, never their browser.
            if let Some((_, target)) = s.remote_tab.clone() {
                let _ = s.cmd("Target.closeTarget", json!({ "targetId": target }));
                return;
            }
            if remote().is_some() {
                return;
            }
            let _ = s.cmd("Browser.close", json!({}));
            if let Some(mut c) = s.child.take() {
                let _ = c.kill();
            }
        }
    }
}

fn wait_loaded(s: &mut Session) {
    let until = Instant::now() + Duration::from_secs(12);
    std::thread::sleep(Duration::from_millis(500));
    while Instant::now() < until {
        let r = s.cmd("Runtime.evaluate", json!({ "expression": "document.readyState", "returnByValue": true }));
        if r.ok().and_then(|v| v["result"]["value"].as_str().map(String::from)).is_some_and(|v| v == "complete" || v == "interactive") {
            std::thread::sleep(Duration::from_millis(400));
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn shot(s: &mut Session, clip: Option<Value>) -> Result<String, String> {
    let mut p = json!({ "format": "png" });
    if let Some(c) = clip {
        p["clip"] = c;
    }
    let v = s.cmd("Page.captureScreenshot", p)?;
    let b64 = v["data"].as_str().ok_or("no picture came back")?.to_string();
    set_last_b64(&b64);
    Ok(b64)
}

fn xy(body: &Value) -> (f64, f64) {
    let c = &body["coordinate"];
    (c[0].as_f64().unwrap_or(W as f64 / 2.0), c[1].as_f64().unwrap_or(H as f64 / 2.0))
}

fn mouse(s: &mut Session, kind: &str, x: f64, y: f64, button: &str, count: u32) -> Result<(), String> {
    s.cmd("Input.dispatchMouseEvent", json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count })).map(|_| ())
}

/// (key, code, Windows key code, text typed) for a key name.
fn key_info(k: &str) -> (String, String, u32, String) {
    let named: &[(&str, &str, u32, &str)] = &[
        ("enter", "Enter", 13, "\r"), ("return", "Enter", 13, "\r"), ("tab", "Tab", 9, ""), ("escape", "Escape", 27, ""), ("esc", "Escape", 27, ""),
        ("backspace", "Backspace", 8, ""), ("delete", "Delete", 46, ""), ("space", " ", 32, " "), ("up", "ArrowUp", 38, ""), ("down", "ArrowDown", 40, ""),
        ("left", "ArrowLeft", 37, ""), ("right", "ArrowRight", 39, ""), ("pageup", "PageUp", 33, ""), ("page_up", "PageUp", 33, ""), ("pagedown", "PageDown", 34, ""),
        ("page_down", "PageDown", 34, ""), ("home", "Home", 36, ""), ("end", "End", 35, ""),
    ];
    let l = k.to_lowercase();
    if let Some((_, key, code, text)) = named.iter().find(|n| n.0 == l) {
        let c = if *key == " " { "Space".to_string() } else { key.to_string() };
        return (key.to_string(), c, *code, text.to_string());
    }
    if let Some(n) = l.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n)) {
        return (format!("F{n}"), format!("F{n}"), 111 + n, String::new());
    }
    let ch = k.chars().next().unwrap_or(' ');
    if ch.is_ascii_alphabetic() {
        let up = ch.to_ascii_uppercase();
        return (ch.to_string(), format!("Key{up}"), up as u32, ch.to_string());
    }
    if ch.is_ascii_digit() {
        return (ch.to_string(), format!("Digit{ch}"), ch as u32, ch.to_string());
    }
    (k.to_string(), String::new(), 0, k.to_string())
}

fn press(s: &mut Session, combo: &str) -> Result<(), String> {
    let parts: Vec<&str> = combo.split(['+', ' ']).filter(|p| !p.is_empty()).collect();
    let mut mods = 0;
    let mut main = "";
    for p in &parts {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= 2,
            "alt" => mods |= 1,
            "shift" => mods |= 8,
            "cmd" | "meta" | "super" | "win" => mods |= 4,
            _ => main = p,
        }
    }
    let (key, code, vk, mut text) = key_info(main);
    if mods & (1 | 2 | 4) != 0 {
        text.clear();
    }
    let mut down = json!({ "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": key, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods });
    if !text.is_empty() {
        down["text"] = json!(text);
    }
    s.cmd("Input.dispatchKeyEvent", down)?;
    s.cmd("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": key, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods }))?;
    Ok(())
}

fn go(s: &mut Session, typed: &str) -> Result<String, String> {
    let t = typed.trim();
    let url = if t.contains(' ') || (!t.contains('.') && !t.starts_with("http") && !t.starts_with("about:") && !t.starts_with("data:")) {
        let q: String = t.chars().take(200).map(|c| if c.is_ascii_alphanumeric() { c.to_string() } else if c == ' ' { "+".into() } else { format!("%{:02X}", c as u32 & 0xff) }).collect();
        format!("https://www.google.com/search?q={q}")
    } else if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("about:") || t.starts_with("data:") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    s.cmd("Page.navigate", json!({ "url": url }))?;
    wait_loaded(s);
    let title = s.cmd("Runtime.evaluate", json!({ "expression": "location.href + ' (title: ' + document.title + ')'", "returnByValue": true })).ok().and_then(|v| v["result"]["value"].as_str().map(String::from)).unwrap_or(url);
    Ok(format!("OK. Opened {title}"))
}

fn act_on(s: &mut Session, action: &str, body: &Value) -> Result<Value, String> {
    let ok = |t: &str| Ok(json!({ "ok": true, "text": t }));
    match action {
        "screenshot" => Ok(json!({ "ok": true, "image": shot(s, None)? })),
        "zoom" => {
            let r = &body["region"];
            let v = |i: usize, d: f64| r[i].as_f64().unwrap_or(d);
            let (x0, y0, x1, y1) = (v(0, 0.0).max(0.0), v(1, 0.0).max(0.0), v(2, W as f64).min(W as f64), v(3, H as f64).min(H as f64));
            let clip = json!({ "x": x0, "y": y0, "width": (x1 - x0).max(2.0), "height": (y1 - y0).max(2.0), "scale": 1 });
            Ok(json!({ "ok": true, "image": shot(s, Some(clip))? }))
        }
        "click" | "double_click" | "triple_click" | "right_click" | "middle_click" => {
            s.addr_mode = false;
            let (x, y) = xy(body);
            let button = match action { "right_click" => "right", "middle_click" => "middle", _ => "left" };
            let count = match action { "triple_click" => 3, "double_click" => 2, _ => 1 };
            mouse(s, "mouseMoved", x, y, "none", 0)?;
            for n in 1..=count {
                mouse(s, "mousePressed", x, y, button, n)?;
                mouse(s, "mouseReleased", x, y, button, n)?;
            }
            std::thread::sleep(Duration::from_millis(400));
            ok("OK")
        }
        // What's under a point, or what has the typing focus: its words and whether it's a password box.
        "what_at" | "what_focused" => {
            let target = if action == "what_at" {
                let (x, y) = xy(body);
                format!("document.elementFromPoint({x},{y})")
            } else {
                "document.activeElement".to_string()
            };
            let js = format!("(()=>{{let e={target};if(!e)return['',false];let b=e.closest('button,a,input,[role=button],label')||e;let t=(b.getAttribute('aria-label')||b.value||b.innerText||b.title||'').toString().slice(0,80);return[t,e.type==='password'];}})()");
            let v = s.cmd("Runtime.evaluate", json!({ "expression": js, "returnByValue": true }))?;
            let r = &v["result"]["value"];
            Ok(json!({ "ok": true, "label": r[0].as_str().unwrap_or_default(), "password": r[1].as_bool().unwrap_or(false) }))
        }
        "move" => {
            let (x, y) = xy(body);
            mouse(s, "mouseMoved", x, y, "none", 0)?;
            ok("OK")
        }
        "drag" => {
            let st = &body["start_coordinate"];
            let (sx, sy) = (st[0].as_f64().unwrap_or(0.0), st[1].as_f64().unwrap_or(0.0));
            let (x, y) = xy(body);
            mouse(s, "mouseMoved", sx, sy, "none", 0)?;
            mouse(s, "mousePressed", sx, sy, "left", 1)?;
            for i in 1..=8 {
                let f = i as f64 / 8.0;
                s.cmd("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": sx + (x - sx) * f, "y": sy + (y - sy) * f, "button": "left", "buttons": 1 }))?;
            }
            mouse(s, "mouseReleased", x, y, "left", 1)?;
            ok("OK")
        }
        "scroll" => {
            let (x, y) = if body["coordinate"].is_array() { xy(body) } else { (W as f64 / 2.0, H as f64 / 2.0) };
            let n = body["amount"].as_f64().unwrap_or(3.0).clamp(1.0, 30.0);
            let (dx, dy) = match body["direction"].as_str().unwrap_or("down") { "up" => (0.0, -1.0), "left" => (-1.0, 0.0), "right" => (1.0, 0.0), _ => (0.0, 1.0) };
            s.cmd("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx * 120.0 * n, "deltaY": dy * 120.0 * n }))?;
            std::thread::sleep(Duration::from_millis(300));
            ok("OK")
        }
        "type" => {
            let t = body["text"].as_str().unwrap_or_default();
            if s.addr_mode {
                // There's no address bar in a hidden browser: ctrl+l, the address and Enter are handled here.
                s.addr_text.push_str(&t.replace(['\r', '\n'], ""));
                if t.contains('\n') || t.contains('\r') {
                    s.addr_mode = false;
                    let a = std::mem::take(&mut s.addr_text);
                    return ok(&go(s, &a)?);
                }
                return ok("OK");
            }
            let lines: Vec<&str> = t.split('\n').collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.is_empty() {
                    s.cmd("Input.insertText", json!({ "text": line.trim_end_matches('\r') }))?;
                }
                if i + 1 < lines.len() {
                    press(s, "Enter")?;
                }
            }
            ok("OK")
        }
        "key" => {
            let k = body["text"].as_str().unwrap_or_default().to_string();
            let low = k.to_lowercase().replace(' ', "");
            if ["ctrl+l", "control+l", "ctrl+k", "alt+d", "f6", "ctrl+t", "control+t"].contains(&low.as_str()) {
                s.addr_mode = true;
                s.addr_text.clear();
                return ok("OK. The address bar is ready: type the address and press Enter.");
            }
            if (low == "enter" || low == "return") && s.addr_mode {
                s.addr_mode = false;
                let a = std::mem::take(&mut s.addr_text);
                return if a.trim().is_empty() { ok("OK") } else { ok(&go(s, &a)?) };
            }
            if low == "ctrl+w" || low == "control+w" {
                return ok("OK");
            }
            if low == "alt+left" {
                let _ = s.cmd("Runtime.evaluate", json!({ "expression": "history.back()" }));
                wait_loaded(s);
                return ok("OK");
            }
            let times = body["repeat"].as_u64().unwrap_or(1).clamp(1, 100);
            for _ in 0..times {
                press(s, &k)?;
            }
            std::thread::sleep(Duration::from_millis(250));
            ok("OK")
        }
        other => Err(format!("{other} isn't available on the Bot's computer.")),
    }
}

/// Does one action on the Bot's computer, starting the hidden browser if needed. Same answers as
/// the helper gave: {"ok":true,"image":base64} or {"ok":true,"text":...}.
pub fn act(action: &str, body: &Value) -> Result<Value, String> {
    let mut g = SESSION.lock().map_err(|_| "The Bot's computer is busy.")?;
    if let Ok(mut l) = LAST_USED.lock() {
        *l = Some(Instant::now());
    }
    for attempt in 0..2 {
        if g.is_none() {
            *g = Some(start()?);
        }
        let s = g.as_mut().expect("session");
        match act_on(s, action, body) {
            Ok(v) => return Ok(v),
            // The browser went away (closed, crashed): start it again once.
            Err(e) if attempt == 0 && (e.contains("closed") || e.contains("os error") || e.contains("broken") || e.contains("reset") || e.contains("aborted")) => {
                *g = None;
            }
            Err(e) => return Err(e),
        }
    }
    Err("The Bot's computer couldn't do that.".into())
}

/// A fresh picture for the side panel while someone is looking at it (only if the browser is open).
pub fn refresh_picture() {
    if let Ok(mut g) = SESSION.try_lock() {
        if let Some(s) = g.as_mut() {
            let _ = shot(s, None);
        }
    }
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in s.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_base64() {
        assert_eq!(super::b64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(super::b64_decode("aGk").unwrap(), b"hi");
    }

    #[test]
    fn key_names() {
        assert_eq!(super::key_info("Return").2, 13);
        assert_eq!(super::key_info("a").1, "KeyA");
        assert_eq!(super::key_info("F5").0, "F5");
    }
}

#[cfg(test)]
mod live {
    use serde_json::json;
    /// Drives the real hidden browser: cargo test --release botpc::live -- --ignored
    #[test]
    #[ignore]
    fn opens_a_page_and_takes_a_picture() {
        let r = super::act("key", &json!({ "text": "ctrl+l" })).unwrap();
        assert!(r["text"].as_str().unwrap().contains("address bar"));
        super::act("type", &json!({ "text": "example.com\n" })).unwrap();
        let shot = super::act("screenshot", &json!({})).unwrap();
        let png = super::b64_decode(shot["image"].as_str().unwrap()).unwrap();
        std::fs::write(r"C:\tmp\s\botpc_shot.png", &png).unwrap();
        super::act("click", &json!({ "coordinate": [200, 300] })).unwrap();
        super::shut();
    }

    #[test]
    #[ignore]
    fn tells_what_button_is_under_a_point() {
        super::act("key", &json!({ "text": "ctrl+l" })).unwrap();
        super::act("type", &json!({ "text": "data:text/html,<button%20style='position:fixed;left:0;top:0;width:300px;height:100px'>Buy%20now</button><input%20type=password%20style='position:fixed;left:0;top:200px'>\n" })).unwrap();
        let r = super::act("what_at", &json!({ "coordinate": [100, 50] })).unwrap();
        assert_eq!(r["label"], "Buy now");
        assert_eq!(crate::control_policy::risky_label("Buy now"), Some("buy"));
        super::act("click", &json!({ "coordinate": [20, 210] })).unwrap();
        let f = super::act("what_focused", &json!({})).unwrap();
        assert_eq!(f["password"], true);
        super::shut();
    }
}

#[cfg(test)]
mod own_computer {
    use serde_json::json;
    /// Another "computer" running Chrome for remote use (here a second Chrome on this PC):
    /// cargo test own_computer -- --ignored --test-threads=1
    #[test]
    #[ignore]
    fn uses_a_chrome_on_another_computer() {
        let exe = super::browser().expect("chrome or edge");
        let dir = std::env::temp_dir().join("botchat-own-pc-test");
        let mut child = std::process::Command::new(exe).args(["--headless=new", "--remote-debugging-port=9339", "--no-first-run", "--remote-allow-origins=*"]).arg(format!("--user-data-dir={}", dir.display())).arg("about:blank").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut s = super::start_remote("http://127.0.0.1:9339").expect("connects");
        assert!(s.remote_tab.is_some(), "opened its own tab");
        let r = super::act_on(&mut s, "screenshot", &json!({})).unwrap();
        assert!(r["image"].as_str().unwrap().len() > 1000);
        let _ = s.cmd("Target.closeTarget", json!({ "targetId": s.remote_tab.clone().unwrap().1 }));
        let _ = child.kill();
    }

    /// A secure (wss://) connection through Windows' own security, to a public test server.
    #[test]
    #[ignore]
    fn connects_securely() {
        let mut c = super::ws_connect("wss://echo.websocket.org").expect("secure connection");
        super::ws_send(&mut c, "hello bot chat").unwrap();
        // The test server greets first, then echoes.
        let mut got = Vec::new();
        for _ in 0..3 {
            if let Ok(m) = super::ws_read(&mut c) {
                got.push(m);
                if got.iter().any(|m| m == "hello bot chat") {
                    break;
                }
            }
        }
        assert!(got.iter().any(|m| m == "hello bot chat"), "{got:?}");
    }
}
