//! "Control this PC": Claude's computer-use toolset (computer_toolset_20260801)
//! driving this PC's screen, mouse and keyboard. It is off by default, is turned
//! on only from the composer's + menu (with a confirm dialog) for this session,
//! never runs on its own and never on a schedule. While it's on, the window
//! gets a coloured border and a banner with a big Stop button; Esc also stops.
//!
//! Windows layer: GDI screen capture (BitBlt) of the display showing the opened app (primary by default) in
//! physical pixels (Bot Chat is per-monitor DPI aware, so display scaling is
//! handled), shrunk to at most 1280 px on the long edge for Claude; Claude's
//! coordinates are scaled back up before SetCursorPos/SendInput.
//!
//! What it may do is decided in `control_policy`: it can open only the apps
//! you switched on in Settings > Computer, works freely inside those (in "Ask
//! before risky actions"), and asks you to Approve or Deny anything else:
//! other apps, closing windows, password boxes, command windows, Enter in a
//! browser, and any button that says send, delete, buy and the like. It can
//! never click or type in Bot Chat itself.

use crate::control_policy::{self as policy, App, Kind, Target, Verdict};
pub use crate::control_policy::Mode;
use crate::model::Account;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

/// The API version the computer-use toolset is documented with.
const CONTROL_API_VERSION: &str = "2026-10-21";
/// The model Control this PC uses. Max chose Haiku 5.5 here too (15 Nov 2026);
/// it was Sonnet 5.5, which reads screenshots more carefully.
pub const CONTROL_MODEL: &str = "claude-haiku-5-5";
pub const MAX_STEPS: usize = 30;

/// Screenshots the model still sees. Every older one is swapped for a short note, so a long job doesn't re-send (and re-pay for)
/// every picture it has ever taken on each step.
const KEEP_IMAGES: usize = 3;

fn trim_images(messages: &mut [Value]) {
    let mut seen = 0;
    for m in messages.iter_mut().rev() {
        let Some(blocks) = m["content"].as_array_mut() else { continue };
        for b in blocks.iter_mut() {
            if b["type"] != "tool_result" {
                continue;
            }
            let Some(inner) = b["content"].as_array_mut() else { continue };
            for x in inner.iter_mut() {
                if x["type"] == "image" {
                    seen += 1;
                    if seen > KEEP_IMAGES {
                        *x = json!({ "type": "text", "text": "(older screenshot left out)" });
                    }
                }
            }
        }
    }
}
const LONG_EDGE: f32 = 1280.0;
const HALT: &str = "Not executed: an earlier computer action in this turn failed.";

pub enum Event {
    /// One action, logged in the chat.
    Log(String),
    /// Something Claude said.
    Say(String),
    /// Needs Approve or Deny.
    Ask { text: String, reply: Sender<bool> },
    /// Which step of MAX_STEPS it is on.
    Step(usize),
    Done(Result<(), String>),
}

/// Control mode for this session (None in the app = off).
pub struct Session {
    pub mode: Mode,
    /// The apps you switched on (Settings > Computer) when it was turned on.
    pub apps: Vec<App>,
    pub step: usize,
    pub stop: Arc<AtomicBool>,
    pub rx: Option<Receiver<Event>>,
    pub asking: Option<(String, Sender<bool>)>,
    pub chat_id: u64,
    /// A Bot switched this on for one task: it goes off again when the task ends.
    pub auto: bool,
    /// The last thing it said. Only that is put in the chat, when the task ends: not the running
    /// commentary ("The prompt was sent", "I'll scroll down").
    pub last_say: Option<String>,
    /// Nothing it says is put in the chat (a picture being fetched: the picture is the answer).
    pub quiet: bool,
    /// What it is doing right now ("Scrolled down in Chrome"), shown in the banner while it works.
    pub doing: String,
    /// Works in the Bot's own computer (its hidden browser, shown on the Computer screen) instead of on this PC.
    pub virtual_pc: bool,
}

impl Session {
    pub fn new(mode: Mode, apps: Vec<App>) -> Self {
        Session { mode, apps, step: 0, stop: Arc::new(AtomicBool::new(false)), rx: None, asking: None, chat_id: 0, auto: false, last_say: None, quiet: false, doing: String::new(), virtual_pc: false }
    }

    pub fn running(&self) -> bool {
        self.rx.is_some()
    }

    /// Starts one task (what you typed) on a background thread.
    pub fn start(&mut self, account: &Account, task: String, chat_id: u64, ctx: egui::Context) {
        let (tx, rx) = channel();
        self.stop = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.chat_id = chat_id;
        self.step = 0;
        self.last_say = None;
        self.doing = "Starting\u{2026}".to_string();
        let (account, mode, apps, stop, virtual_pc) = (account.clone(), self.mode, self.apps.clone(), self.stop.clone(), self.virtual_pc);
        std::thread::spawn(move || {
            let result = if virtual_pc { vagent(&account, mode, &task, &stop, &tx, &ctx) } else { agent(&account, mode, apps, &task, &stop, &tx, &ctx) };
            let _ = tx.send(Event::Done(result));
            ctx.request_repaint();
        });
    }

    pub fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some((_, reply)) = self.asking.take() {
            let _ = reply.send(false);
        }
    }
}

/// "Notepad, Paint and Google Chrome" (or "none").
pub fn app_list(apps: &[App]) -> String {
    let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
    match names.len() {
        0 => "none".into(),
        1 => names[0].into(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

/// The same for showing to a person: the first few names and how many more,
/// so a long list can't push a dialog's buttons off the screen.
pub fn app_list_short(apps: &[App], show: usize) -> String {
    if apps.len() <= show {
        return app_list(apps);
    }
    let names: Vec<&str> = apps.iter().take(show).map(|a| a.name.as_str()).collect();
    format!("{} and {} more", names.join(", "), apps.len() - show)
}
fn system_prompt(mode: Mode, apps: &[App]) -> String {
    let list = app_list(apps);
    let rules = match mode {
        Mode::LookOnly => format!("Mode: Look only. You may open these apps with open_app: {list}. You may take screenshots, zoom, move the mouse and scroll inside them to look. Never click, type or press keys: those are blocked."),
        Mode::AskRisky => format!("Mode: Ask before risky actions. You may open these apps with open_app: {list}. Inside an app you opened you may look, click, type and press keys. The user is asked to approve, and may deny: anything in another app or on the desktop or taskbar, closing a window, typing a password, typing in a command window, pressing Enter in a browser, and any button that sends, deletes, buys, pays, posts or confirms something."),
        Mode::DontAsk => format!("Mode: Don't ask. You may open these apps with open_app: {list}. Inside an app you opened you may look, click, type and press keys without the user being asked, so be careful and do only what the task needs: you alone are checking your work. Anything outside those apps (other apps, the desktop, the taskbar, the Windows key, Alt+Tab) is refused. Nothing is put to the user for approval, so before anything that spends money or can't be undone, be sure it is exactly what the task asked for; if it isn't clearly asked for, stop and say so instead."),
        Mode::AskAll => format!("Mode: Ask before every action. You may open these apps with open_app: {list}. Looking (screenshots, zoom, scrolling in an app you opened) is free; the user is asked to approve every click, key press and piece of typing, so take as few steps as you can."),
    };
    format!(
        "You are a Bot in the Bot Chat desktop app, controlling the user's Windows PC because they turned on Control this PC. {rules} \
         Always open an app with open_app before working in it; you can't click or type in Bot Chat itself. If the app you need isn't in the list, \
         say which app it is and that the user can switch it on in Settings, Computer, Apps your Bots may use; then stop. \
         Work like a careful person: look at the screen first, do one small group of actions, then take a screenshot to check the result before going on. Be quick about it, like a confident person who knows the PC: start with a few plain words on what you're about to do, put several obvious actions in one step instead of one at a time, skip a screenshot when the result is certain, and don't re-check things that already worked. \
         Prefer keyboard shortcuts and typing over hunting for small buttons: type numbers and words with the keyboard instead of clicking on-screen keys (in Calculator, type 12*12 and press Enter), and before clicking a small button, zoom in to be sure it's the right one. \
         In a browser: use the window that's already open and the tab it's showing. Never open a new window, a new tab, a different profile or a private window unless the task says to; if a tab already shows the site you need, use that one. When you open the browser for a particular site, give open_app a word from that site's name as `window`, so the window already showing it comes forward. Press ctrl+l, type the address and press Enter to go somewhere; wait for the page to finish loading before reading it; scroll through the whole page when asked to look at it; use ctrl+f to find something. Close cookie banners by choosing only the necessary cookies, and answer \"No thanks\" or \"Never\" to offers to save a password. \
         If a website shows a sign-in page: never type or submit a password, even one that's already filled in. If the page has a button to sign in with an account this PC is already signed in to (for example \"Staff/Pupil Login\", \"Sign in with Microsoft\" or \"Sign in with Google\") and it needs no typing, click it once and pick the user's own account if asked. If it then wants a password or a code, stop and ask the user to sign in themselves once in that window, then to ask again. \
         If something doesn't work twice, say what you see and stop rather than trying other ways round. \
         If an action is blocked or denied, don't try to get around it; say so and stop. Never enter passwords, card numbers or other secrets: ask the user to do that part. \
         You have at most {MAX_STEPS} steps. When you finish, say plainly what you did and give what the user asked for: if they asked you to look at or find something, give the actual details you found (names, dates, numbers), not just that you looked. Say anything that's left for them to do. \
         Only talk about the task: don't describe other windows, files or tabs you happened to see, and never repeat anything that looks like a password, login or key. Don't list the clicks and keys you used, and don't list things you didn't do. While working, say a line only when something changes your plan. Keep what you say short and plain: two or three sentences, plus the details you were asked to find."
    )
}

fn tools(apps: &[App]) -> Value {
    let mut list = vec![json!({ "type": "computer_toolset_20260801" })];
    if !apps.is_empty() {
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        list.push(json!({
            "name": "open_app",
            "description": "Open one of the apps the user allowed. If it's already open, its existing window is brought to the front (no new window is made). Do this before clicking or typing in it.",
            "input_schema": { "type": "object", "properties": { "app": { "type": "string", "enum": names }, "window": { "type": "string", "description": "Optional. When the app may have several windows open (a browser), a word from the title of the one you want, such as the site's name: that window is brought to the front instead of the most recent one." } }, "required": ["app"] }
        }));
    }
    Value::Array(list)
}

enum Out {
    Text(String),
    Image(String),
}

struct Ctx<'a> {
    mode: Mode,
    stop: &'a AtomicBool,
    tx: &'a Sender<Event>,
    /// Physical screen size and the factor screenshots are shrunk by.
    screen: (i32, i32),
    scale: f32,
    /// Top-left of that display on the virtual desktop (non-zero when the
    /// opened app sits on a second monitor).
    origin: (i32, i32),
    /// The apps the user switched on.
    apps: Vec<App>,
    /// Those of them opened in this task: (name, lowercase process name).
    opened: Vec<(String, String)>,
    /// The process names in `opened`, for the policy.
    allowed: Vec<String>,
}

fn agent(account: &Account, mode: Mode, apps: Vec<App>, task: &str, stop: &AtomicBool, tx: &Sender<Event>, ctx: &egui::Context) -> Result<(), String> {
    if account.api_key.trim().is_empty() {
        return Err(crate::reply::NEED_KEY.into());
    }
    let screen = win::screen_size();
    let scale = (LONG_EDGE / screen.0.max(screen.1) as f32).min(1.0);
    let system = system_prompt(mode, &apps);
    let tools = tools(&apps);
    let mut c = Ctx { mode, stop, tx, screen, scale, origin: (0, 0), apps, opened: Vec::new(), allowed: Vec::new() };
    let mut messages = vec![json!({ "role": "user", "content": [{ "type": "text", "text": task }] })];
    for step in 1..=MAX_STEPS {
        if stop.load(Ordering::SeqCst) {
            return Err("Stopped.".into());
        }
        let _ = tx.send(Event::Step(step));
        ctx.request_repaint();
        trim_images(&mut messages);
        let mut body = json!({ "model": CONTROL_MODEL, "max_tokens": 4096, "system": system, "tools": tools, "messages": messages });
        // The classic computer tool works with every provider (and with no helper on this PC).
        to_classic(&mut body, (screen.0 as f32 * scale).round() as u32, (screen.1 as f32 * scale).round() as u32);
        let mut resp = crate::reply::call_messages(account, &body.to_string(), "2023-06-01|computer-use-2025-11-24")?;
        from_classic(&mut resp);
        let content = resp["content"].as_array().cloned().unwrap_or_default();
        for b in &content {
            if b["type"] == "text" {
                if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
                    let _ = tx.send(Event::Say(t.trim().to_string()));
                    ctx.request_repaint();
                }
            }
        }
        messages.push(json!({ "role": "assistant", "content": content }));
        let uses: Vec<&Value> = content.iter().filter(|b| b["type"] == "tool_use").collect();
        if uses.is_empty() {
            return Ok(());
        }
        let mut results = Vec::new();
        let mut failed = false;
        for u in uses {
            let id = u["id"].as_str().unwrap_or_default();
            let name = u["name"].as_str().unwrap_or_default();
            let toolset = u["toolset_name"].as_str();
            let outcome = if failed {
                Err(HALT.to_string())
            } else if stop.load(Ordering::SeqCst) {
                Err("Stopped by the user.".into())
            } else if toolset == Some("computer") {
                act(&mut c, name, &u["input"])
            } else if name == "open_app" {
                open_app_titled(&mut c, u["input"]["app"].as_str().unwrap_or_default(), u["input"]["window"].as_str().unwrap_or_default())
            } else {
                Err(format!("Unknown tool {name}."))
            };
            ctx.request_repaint();
            let mut r = match outcome {
                Ok(Out::Text(t)) => json!({ "type": "tool_result", "tool_use_id": id, "content": [{ "type": "text", "text": t }] }),
                Ok(Out::Image(b64)) => json!({ "type": "tool_result", "tool_use_id": id, "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": b64 } }] }),
                Err(e) => {
                    failed = true;
                    json!({ "type": "tool_result", "tool_use_id": id, "is_error": true, "content": [{ "type": "text", "text": e }] })
                }
            };
            if let Some(ts) = toolset {
                r["toolset_name"] = json!(ts);
            }
            results.push(r);
        }
        messages.push(json!({ "role": "user", "content": results }));
    }
    Err(format!("Stopped after {MAX_STEPS} steps. Tell me to carry on if you'd like me to continue."))
}


// ---------- The Bot's own computer ----------
// The same screenshot-click-type loop, but on the Bot's own hidden browser (a 1280 x 720 page that the Computer
// screen shows live), through the helper on this PC (port 6080). Nothing touches the real screen, mouse or keyboard.

/// Sends one action to the Bot's computer and returns what came back ("image" or "text").
fn vpost(action: &str, extra: Value) -> Result<Value, String> {
    // No helper on this PC: the Bot's computer built into Bot Chat (a hidden Chrome or Edge).
    if crate::botpc::remote().is_some() || !helper_up() {
        let v = crate::botpc::act(action, &extra)?;
        return Ok(v);
    }
    vpost_helper(action, extra)
}

/// The helper on this PC (port 6080) that runs the Bot's signed-in computer, if it's running.
fn helper_up() -> bool {
    std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], 6080)), Duration::from_millis(300)).is_ok()
}

/// The Bot's computer's size: the helper's 1280 x 720 page, or the built-in 1024 x 576 one.
fn vscreen() -> (u32, u32) {
    if crate::botpc::remote().is_none() && helper_up() { (1280, 720) } else { (crate::botpc::W, crate::botpc::H) }
}

/// The computer toolset rewritten as the classic computer tool, which every provider knows.
fn to_classic(body: &mut Value, w: u32, h: u32) {
    if let Some(tools) = body["tools"].as_array_mut() {
        for t in tools.iter_mut() {
            if t["type"].as_str().is_some_and(|x| x.starts_with("computer_toolset")) {
                *t = json!({ "type": "computer_20251124", "name": "computer", "display_width_px": w, "display_height_px": h, "enable_zoom": true });
            }
        }
    }
    if let Some(ms) = body["messages"].as_array_mut() {
        for m in ms.iter_mut() {
            let Some(blocks) = m["content"].as_array_mut() else { continue };
            for b in blocks.iter_mut() {
                if b["type"] == "tool_use" && b["toolset_name"] == "computer" {
                    let name = b["name"].clone();
                    if !b["input"].is_object() {
                        b["input"] = json!({});
                    }
                    b["input"]["action"] = name;
                    b["name"] = json!("computer");
                    b.as_object_mut().map(|o| o.remove("toolset_name"));
                } else if b["type"] == "tool_result" {
                    b.as_object_mut().map(|o| o.remove("toolset_name"));
                }
            }
        }
    }
}

/// And back: the classic tool's answer in the toolset's shape the loop understands.
fn from_classic(resp: &mut Value) {
    if let Some(blocks) = resp["content"].as_array_mut() {
        for b in blocks.iter_mut() {
            if b["type"] == "tool_use" && b["name"] == "computer" {
                let action = b["input"]["action"].as_str().unwrap_or("screenshot").to_string();
                b["input"].as_object_mut().map(|o| o.remove("action"));
                b["name"] = json!(action);
                b["toolset_name"] = json!("computer");
            }
        }
    }
}

fn vpost_helper(action: &str, extra: Value) -> Result<Value, String> {
    use std::io::Write;
    let token = crate::phone::load_or_create_token()?;
    let mut body = extra;
    body["action"] = json!(action);
    let esc = body.to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let cfg = format!(
        "url = \"http://127.0.0.1:6080/api/virtual/act\"\nrequest = \"POST\"\nsilent\nmax-time = 70\nheader = \"Content-Type: application/json\"\nheader = \"Authorization: Bearer {token}\"\ndata = \"{esc}\"\n"
    );
    let mut cmd = std::process::Command::new(crate::CURL);
    cmd.args(["-K", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|_| "The Bot's computer couldn't be reached.".to_string())?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "The Bot's computer isn't running. Start the helper (tools\\start-helpers.ps1) and try again.".to_string())?;
    if v["ok"] == json!(true) {
        if let Some(img) = v["image"].as_str() {
            crate::botpc::set_last_b64(img);
        }
        Ok(v)
    } else {
        Err(v["error"].as_str().unwrap_or("The Bot's computer couldn't do that.").to_string())
    }
}

fn vsystem_prompt(w: u32, h: u32, signed_in: bool) -> String {
    let google = if signed_in {
        "It is already signed in to the user's Google account (Gmail, Google Docs, Drive, NotebookLM) so you never need to log in to Google."
    } else {
        "If a site needs signing in, stop and ask the user to sign in themselves (they can open your computer from the side panel); never type a password."
    };
    format!(
        "You are a Bot in the Bot Chat app, working on your own computer: a Chrome browser in a hidden window, {w} by {h}, that the user can watch on the Computer screen. \
         {google} It is not the user's own PC: you can't open other apps, only use this browser. \
         Work like a careful person: take a screenshot first, do one small group of actions, then take a screenshot to check the result before going on. Be quick about it, like a confident person: start with a few plain words on what you're about to do, put several obvious actions in one step, and don't re-check things that already worked. Do exactly what the task says, in order: if it says to click a link, button or tab, you must really click it and then take a screenshot to prove the page changed; never say you did something you did not do, and never describe the page you started on as the result. Every click needs a coordinate taken from the latest screenshot (x across, y down, in the {w} by {h} picture): look at the picture, find the exact thing, and click the middle of it. Never call a tool without its arguments. After typing into a box press Enter or click the search button. If a click changed nothing, take a screenshot, work out why, and try once more in a different spot or with the keyboard (Tab then Enter). Your final answer must say what you actually saw on the last screenshot: the page title or heading, the address, and the details asked for. \
         Prefer keyboard shortcuts and typing over hunting for small buttons, and zoom in before clicking something small. \
         This browser shows only the page (no tab strip or address bar), but to go to a site you can still press ctrl+l, type the address and press Enter, and then wait for the page to finish loading before reading it; there is just this one page, so there is no need to open tabs; scroll through the whole page when asked to look at it; use ctrl+f to find something. \
         Close cookie banners by choosing only the necessary cookies, and answer \"No thanks\" or \"Never\" to offers to save a password. \
         If a website shows a sign-in page that isn't Google: never type or submit a password, a code or card details; stop and tell the user which site wants them to sign in. \
         If something doesn't work twice, say what you see and stop rather than trying other ways round. Never buy, pay, send messages or delete anything unless the task clearly asks for exactly that. \
         You have at most {MAX_STEPS} steps. When you finish, say plainly what you did and give what the user asked for: if they asked you to look at or find something, give the actual details you found (names, dates, numbers), not just that you looked. Say anything that's left for them to do. \
         Only talk about the task, and never repeat anything that looks like a password, login or key. Don't list the clicks and keys you used. Keep what you say short and plain: two or three sentences, plus the details you were asked to find."
    )
}

fn vagent(account: &Account, mode: Mode, task: &str, stop: &AtomicBool, tx: &Sender<Event>, ctx: &egui::Context) -> Result<(), String> {
    if account.api_key.trim().is_empty() {
        return Err(crate::reply::NEED_KEY.into());
    }
    let (vw, vh) = vscreen();
    let system = vsystem_prompt(vw, vh, crate::botpc::remote().is_none() && helper_up());
    let tools = json!([{ "type": "computer_toolset_20260801" }]);
    let mut messages = vec![json!({ "role": "user", "content": [{ "type": "text", "text": task }] })];
    for step in 1..=MAX_STEPS {
        if stop.load(Ordering::SeqCst) {
            return Err("Stopped.".into());
        }
        let _ = tx.send(Event::Step(step));
        ctx.request_repaint();
        trim_images(&mut messages);
        let mut body = json!({ "model": CONTROL_MODEL, "max_tokens": 4096, "system": system, "tools": tools, "messages": messages });
        to_classic(&mut body, vw, vh);
        let mut resp = crate::reply::call_messages(account, &body.to_string(), "2023-06-01|computer-use-2025-11-24")?;
        from_classic(&mut resp);
        let content = resp["content"].as_array().cloned().unwrap_or_default();
        for b in &content {
            if b["type"] == "text" {
                if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
                    let _ = tx.send(Event::Say(t.trim().to_string()));
                    ctx.request_repaint();
                }
            }
        }
        messages.push(json!({ "role": "assistant", "content": content }));
        let uses: Vec<&Value> = content.iter().filter(|b| b["type"] == "tool_use").collect();
        if uses.is_empty() {
            return Ok(());
        }
        let mut results = Vec::new();
        let mut failed = false;
        for u in uses {
            let id = u["id"].as_str().unwrap_or_default();
            let name = u["name"].as_str().unwrap_or_default();
            let toolset = u["toolset_name"].as_str();
            let outcome = if failed {
                Err(HALT.to_string())
            } else if stop.load(Ordering::SeqCst) {
                Err("Stopped by the user.".into())
            } else if toolset == Some("computer") {
                vcheck(tx, mode, stop, name, &u["input"]).and_then(|_| vact(tx, name, &u["input"]))
            } else {
                Err(format!("Unknown tool {name}."))
            };
            ctx.request_repaint();
            let mut r = match outcome {
                Ok(Out::Text(t)) => json!({ "type": "tool_result", "tool_use_id": id, "content": [{ "type": "text", "text": t }] }),
                Ok(Out::Image(b64)) => json!({ "type": "tool_result", "tool_use_id": id, "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": b64 } }] }),
                Err(e) => {
                    failed = true;
                    json!({ "type": "tool_result", "tool_use_id": id, "is_error": true, "content": [{ "type": "text", "text": e }] })
                }
            };
            if let Some(ts) = toolset {
                r["toolset_name"] = json!(ts);
            }
            results.push(r);
        }
        messages.push(json!({ "role": "user", "content": results }));
    }
    Err(format!("Stopped after {MAX_STEPS} steps. Tell me to carry on if you'd like me to continue."))
}

/// On the Bot's own browser: a click on a button that sends, buys, deletes or
/// posts, or typing into a password box, waits for your Approve (in "Ask before
/// risky actions" and "Ask before every action"; "Don't ask" never asks, as
/// you chose). Look only lets it look, and nothing else.
fn vcheck(tx: &Sender<Event>, mode: Mode, stop: &AtomicBool, name: &str, input: &Value) -> Result<(), String> {
    let clicks = matches!(name, "left_click" | "right_click" | "middle_click" | "double_click" | "triple_click");
    let acts = clicks || matches!(name, "type" | "key" | "hold_key" | "left_click_drag");
    if !acts || mode == Mode::DontAsk {
        return Ok(());
    }
    if mode == Mode::LookOnly {
        return Err("Blocked: Control this PC is in Look only mode, so it can only look.".into());
    }
    let what = if clicks { vpost("what_at", json!({ "coordinate": input["coordinate"] })) } else { vpost("what_focused", json!({})) };
    let (label, password) = what.map(|v| (v["label"].as_str().unwrap_or_default().trim().to_string(), v["password"].as_bool().unwrap_or(false))).unwrap_or_default();
    let why = if name == "type" && password {
        Some("it types into a password box".to_string())
    } else if clicks {
        policy::risky_label(&label).map(|w| format!("the button says \"{label}\" ({w})"))
    } else {
        None
    };
    let why = why.or_else(|| (mode == Mode::AskAll).then(|| "you asked to approve every action".to_string()));
    let Some(why) = why else { return Ok(()) };
    let doing = if clicks { format!("Click \"{}\"", if label.is_empty() { "here" } else { &label }) } else { "Type".to_string() };
    let (rtx, rx) = channel();
    if tx.send(Event::Ask { text: format!("{doing} on the Bot's computer. Asking because {why}."), reply: rtx }).is_err() {
        return Err("The user denied this action.".into());
    }
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(true) => return Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !stop.load(Ordering::SeqCst) => continue,
            _ => {
                let _ = tx.send(Event::Log(format!("Denied: {doing}")));
                return Err("The user denied this action.".into());
            }
        }
    }
}

fn vact(tx: &Sender<Event>, name: &str, input: &Value) -> Result<Out, String> {
    let say = |t: &str| {
        let _ = tx.send(Event::Log(t.to_string()));
    };
    let coord = |v: &Value| v.get("coordinate").filter(|c| !c.is_null()).cloned();
    let text_of = |v: Value| Ok(Out::Text(v["text"].as_str().unwrap_or("OK").to_string()));
    match name {
        "screenshot" => {
            say("Took a screenshot");
            let v = vpost("screenshot", json!({}))?;
            Ok(Out::Image(v["image"].as_str().unwrap_or_default().to_string()))
        }
        "zoom" => {
            say("Zoomed in to look closer");
            let v = vpost("zoom", json!({ "region": input["region"] }))?;
            Ok(Out::Image(v["image"].as_str().unwrap_or_default().to_string()))
        }
        "cursor_position" => Ok(Out::Text("X=640, Y=360".into())),
        "wait" => {
            let s = input["duration"].as_f64().unwrap_or(1.0).clamp(0.0, 10.0);
            say(&format!("Waited {s:.0} s"));
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok(Out::Text("OK".into()))
        }
        "mouse_move" => text_of(vpost("move", json!({ "coordinate": coord(input) }))?),
        "scroll" => {
            say("Scrolled");
            text_of(vpost("scroll", json!({ "coordinate": coord(input), "direction": input["scroll_direction"], "amount": input["scroll_amount"] }))?)
        }
        "left_click" | "right_click" | "middle_click" | "double_click" | "triple_click" => {
            say("Clicked");
            let a = match name {
                "right_click" => "right_click",
                "middle_click" => "middle_click",
                "double_click" => "double_click",
                "triple_click" => "triple_click",
                _ => "click",
            };
            text_of(vpost(a, json!({ "coordinate": coord(input) }))?)
        }
        "left_click_drag" => {
            say("Dragged");
            text_of(vpost("drag", json!({ "start_coordinate": input["start_coordinate"], "coordinate": coord(input) }))?)
        }
        "type" => {
            let t = input["text"].as_str().unwrap_or_default();
            say(&format!("Typed {} characters", t.chars().count()));
            text_of(vpost("type", json!({ "text": t }))?)
        }
        "key" | "hold_key" => {
            let k = input["text"].as_str().unwrap_or_default();
            say(&format!("Pressed {k}"));
            text_of(vpost("key", json!({ "text": k, "repeat": input["repeat"] }))?)
        }
        other => Err(format!("{other} isn't available here.")),
    }
}

fn point(c: &Ctx, v: &Value) -> Option<(i32, i32)> {
    let a = v.as_array()?;
    let (x, y) = (a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32);
    let (px, py) = ((x / c.scale).round() as i32, (y / c.scale).round() as i32);
    (px >= 0 && py >= 0 && px < c.screen.0 && py < c.screen.1).then_some((px + c.origin.0, py + c.origin.1))
}

fn log(c: &Ctx, text: String) {
    let _ = c.tx.send(Event::Log(text));
}

/// Waits for Approve or Deny (Stop counts as Deny).
fn ask(c: &Ctx, text: String) -> bool {
    let (tx, rx) = channel();
    if c.tx.send(Event::Ask { text, reply: tx }).is_err() {
        return false;
    }
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(v) => return v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !c.stop.load(Ordering::SeqCst) => continue,
            _ => return false,
        }
    }
}

/// Applies the policy to one action aimed at the window owned by `target` (a
/// lowercase process name): goes ahead, asks you, or refuses.
fn check(c: &Ctx, what: String, kind: Kind, target: &str, el: Option<&win::Element>) -> Result<(), String> {
    let t = Target { exe: target, label: el.map(|e| e.name.as_str()).filter(|n| !n.trim().is_empty()), password: el.is_some_and(|e| e.password) };
    match policy::decide(kind, t, c.mode, &c.allowed) {
        Verdict::Allow => Ok(()),
        Verdict::Block(why) => {
            log(c, format!("Blocked: {what}"));
            Err(why)
        }
        Verdict::Ask(why) => {
            if ask(c, format!("{what} in {}. Asking because {why}.", app_name(c, target))) {
                // Clicking Approve brought Bot Chat to the front. Keys and
                // typing go to whatever is in front, so put the app back
                // there first, and don't go on if that fails.
                if needs_front(kind, target) {
                    win::focus_app(target);
                    std::thread::sleep(Duration::from_millis(400));
                    if win::exe_foreground() != target {
                        log(c, format!("Not done: {what}"));
                        return Err(format!("Approved, but {} couldn't be brought back to the front, so nothing was typed or pressed.", app_name(c, target)));
                    }
                }
                Ok(())
            } else {
                log(c, format!("Denied: {what}"));
                Err("The user denied this action.".into())
            }
        }
    }
}

/// After an Approve, does the app have to be put back in front? Yes for keys
/// and typing aimed at a known app (they go to whatever is in front); no for
/// clicks and scrolling (they go to a place on the screen) and for keys that
/// aren't aimed at one app (the Windows key).
fn needs_front(kind: Kind, target: &str) -> bool {
    matches!(kind, Kind::Type | Kind::Key | Kind::Enter | Kind::Close) && !target.is_empty() && target != policy::SELF_EXE
}

/// The app's own name if it's one the Bot opened, else its file name.
fn app_name(c: &Ctx, exe: &str) -> String {
    if let Some((name, _)) = c.opened.iter().find(|(_, e)| e == exe) {
        return name.clone();
    }
    match exe {
        "" => "another window".into(),
        policy::SELF_EXE => "Bot Chat".into(),
        "explorer.exe" => "Windows (desktop, taskbar or a folder)".into(),
        e => e.trim_end_matches(".exe").to_string(),
    }
}

fn shot(c: &Ctx, region: Option<(i32, i32, i32, i32)>) -> Result<Out, String> {
    let (x, y, w, h) = region.unwrap_or((0, 0, c.screen.0, c.screen.1));
    let img = win::capture(x + c.origin.0, y + c.origin.1, w, h).ok_or("Failed to capture the screen. It may be locked.")?;
    let (tw, th) = if region.is_some() {
        let f = (LONG_EDGE / w.max(h) as f32).min(4.0);
        ((w as f32 * f) as u32, (h as f32 * f) as u32)
    } else {
        ((w as f32 * c.scale).round() as u32, (h as f32 * c.scale).round() as u32)
    };
    let img = image::imageops::resize(&img, tw.max(1), th.max(1), image::imageops::FilterType::Triangle);
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(Out::Image(b64(&png)))
}

const CLOSING_KEYS: [&str; 4] = ["alt+f4", "ctrl+w", "ctrl+q", "ctrl+shift+w"];
const ENTER_KEYS: [&str; 5] = ["return", "enter", "kp_enter", "ctrl+return", "ctrl+enter"];

/// What a key press is to the policy, and whether it reaches past the app in
/// front (the Windows key, Alt+Tab): those count as outside every app.
pub fn key_kind(combo: &str) -> (Kind, bool) {
    let combo = combo.to_lowercase();
    let leaves = combo == "alt+tab" || combo == "alt+shift+tab" || combo.split('+').any(|k| matches!(k.trim(), "super" | "win" | "cmd" | "meta" | "super_l"));
    let kind = if CLOSING_KEYS.contains(&combo.as_str()) {
        Kind::Close
    } else if ENTER_KEYS.contains(&combo.as_str()) {
        Kind::Enter
    } else {
        Kind::Key
    };
    (kind, leaves)
}

fn act(c: &mut Ctx, name: &str, input: &Value) -> Result<Out, String> {
    let mods = input["text"].as_str().unwrap_or_default().to_string();
    match name {
        "screenshot" => {
            log(c, "Took a screenshot".into());
            shot(c, None)
        }
        "zoom" => {
            let r = input["region"].as_array().ok_or("zoom needs a region")?;
            let n: Vec<f32> = r.iter().filter_map(|v| v.as_f64()).map(|v| v as f32 / c.scale).collect();
            if n.len() != 4 || n[2] <= n[0] || n[3] <= n[1] {
                return Err("The zoom region should be [x0, y0, x1, y1].".into());
            }
            log(c, "Zoomed in to look closer".into());
            shot(c, Some((n[0] as i32, n[1] as i32, (n[2] - n[0]) as i32, (n[3] - n[1]) as i32)))
        }
        "cursor_position" => {
            let (x, y) = win::cursor();
            let (x, y) = (x - c.origin.0, y - c.origin.1);
            Ok(Out::Text(format!("X={}, Y={}", (x as f32 * c.scale).round(), (y as f32 * c.scale).round())))
        }
        "wait" => {
            let s = input["duration"].as_f64().unwrap_or(1.0).clamp(0.0, 10.0);
            log(c, format!("Waited {s:.0} s"));
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok(Out::Text("OK".into()))
        }
        "mouse_move" => {
            let (x, y) = point(c, &input["coordinate"]).ok_or("Coordinates are outside the screen.")?;
            win::move_to(x, y);
            log(c, "Moved the mouse".into());
            Ok(Out::Text("OK".into()))
        }
        "scroll" => {
            let at = match input.get("coordinate") {
                Some(v) if !v.is_null() => point(c, v).ok_or("Coordinates are outside the screen.")?,
                _ => win::cursor(),
            };
            let target = win::exe_at(at.0, at.1);
            check(c, "Scroll".into(), Kind::Look, &target, None)?;
            let dir = input["scroll_direction"].as_str().unwrap_or("down");
            let n = input["scroll_amount"].as_i64().unwrap_or(3).clamp(1, 20) as i32;
            win::move_to(at.0, at.1);
            win::scroll(dir, n);
            log(c, format!("Scrolled {dir} in {}", app_name(c, &target)));
            Ok(Out::Text("OK".into()))
        }
        "left_click" | "right_click" | "middle_click" | "double_click" | "triple_click" | "left_click_drag" | "left_mouse_down" | "left_mouse_up" => {
            let at = match input.get("coordinate") {
                Some(v) if !v.is_null() => point(c, v).ok_or("Coordinates are outside the screen.")?,
                _ => win::cursor(),
            };
            let from = if name == "left_click_drag" { Some(point(c, &input["start_coordinate"]).ok_or("start_coordinate is outside the screen.")?) } else { None };
            let target = win::exe_at(from.unwrap_or(at).0, from.unwrap_or(at).1);
            // What Windows says is under the pointer (a button's words, a password box).
            let el = win::element_at(at.0, at.1);
            let label = el.as_ref().map(|e| e.name.trim().to_string()).filter(|n| !n.is_empty());
            let what = match &label {
                Some(l) => format!("{} on \"{}\"", name.replace('_', " "), l.chars().take(50).collect::<String>()),
                None => format!("{} at {}, {}", name.replace('_', " "), at.0, at.1),
            };
            check(c, capitalise(&what), Kind::Click, &target, el.as_ref())?;
            win::with_mods(&mods, || match name {
                "left_click_drag" => {
                    let f = from.unwrap_or(at);
                    win::move_to(f.0, f.1);
                    win::button(0, true);
                    std::thread::sleep(Duration::from_millis(80));
                    win::move_to(at.0, at.1);
                    std::thread::sleep(Duration::from_millis(80));
                    win::button(0, false);
                }
                "left_mouse_down" => win::button(0, true),
                "left_mouse_up" => win::button(0, false),
                _ => {
                    win::move_to(at.0, at.1);
                    let (b, times) = match name {
                        "right_click" => (1, 1),
                        "middle_click" => (2, 1),
                        "double_click" => (0, 2),
                        "triple_click" => (0, 3),
                        _ => (0, 1),
                    };
                    for _ in 0..times {
                        win::button(b, true);
                        win::button(b, false);
                    }
                }
            });
            std::thread::sleep(Duration::from_millis(300));
            log(c, format!("{} in {}", capitalise(&what), app_name(c, &target)));
            // Saying what was hit lets the Bot notice a miss at once.
            Ok(Out::Text(click_result(label.as_deref())))
        }
        "type" => {
            let text = input["text"].as_str().unwrap_or_default();
            let target = win::exe_foreground();
            let el = win::element_focused();
            let secret = el.as_ref().is_some_and(|e| e.password);
            // What is typed into a password box is never shown or logged.
            let what = if secret {
                "Type into a password box".to_string()
            } else {
                let short: String = text.chars().take(40).collect();
                format!("Type \"{short}{}\"", if text.chars().count() > 40 { "â€¦" } else { "" })
            };
            check(c, what, Kind::Type, &target, el.as_ref())?;
            win::type_text(text);
            log(c, format!("Typed {} characters in {}", text.chars().count(), app_name(c, &target)));
            Ok(Out::Text("OK".into()))
        }
        "key" | "hold_key" => {
            let combo = input["text"].as_str().unwrap_or_default().to_lowercase();
            let (kind, leaves) = key_kind(&combo);
            // The Windows key and Alt+Tab reach outside whatever app is in front.
            let target = if leaves { String::new() } else { win::exe_foreground() };
            let el = win::element_focused();
            check(c, format!("Press {combo}"), kind, &target, el.as_ref())?;
            let keys = win::parse_combo(&combo).ok_or_else(|| format!("Unknown key {combo}."))?;
            if name == "hold_key" {
                let s = input["duration"].as_f64().unwrap_or(0.5).clamp(0.0, 10.0);
                win::keys(&keys, true);
                std::thread::sleep(Duration::from_secs_f64(s));
                win::keys(&keys, false);
            } else {
                for _ in 0..input["repeat"].as_u64().unwrap_or(1).clamp(1, 100) {
                    win::keys(&keys, true);
                    win::keys(&keys, false);
                }
            }
            log(c, format!("Pressed {combo} in {}", app_name(c, &target)));
            Ok(Out::Text("OK".into()))
        }
        other => Err(format!("{other} isn't available here.")),
    }
}

/// What a click reports back: the words on the control it landed on, if any.
fn click_result(label: Option<&str>) -> String {
    match label {
        Some(l) => format!("OK. The click landed on \"{}\".", l.chars().take(60).collect::<String>()),
        None => "OK".into(),
    }
}

fn capitalise(s: &str) -> String {
    let mut ch = s.chars();
    ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
}

/// Opens one of the apps you switched on (through the Start menu's own entry
/// for it), or brings it forward if this task already opened it.
fn open_app(c: &mut Ctx, app: &str) -> Result<Out, String> {
    open_app_titled(c, app, "")
}

/// The program behind a well-known app, so a window it already has open is
/// used instead of starting it again.
pub fn exe_hint(name: &str, id: &str) -> Option<String> {
    let known = match name.to_ascii_lowercase().as_str() {
        "google chrome" => "chrome.exe",
        "microsoft edge" => "msedge.exe",
        "notepad" => "notepad.exe",
        "paint" => "mspaint.exe",
        "file explorer" => "explorer.exe",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.to_string());
    }
    // Other apps are listed by their program's path.
    let l = id.to_ascii_lowercase();
    l.ends_with(".exe").then(|| l.rsplit(['\\', '/']).next().unwrap_or("").to_string()).filter(|e| !e.is_empty())
}

/// As `open_app`, bringing forward the window with `window` in its title when
/// the app has several open (the browser window showing a site, say).
fn open_app_titled(c: &mut Ctx, app: &str, window: &str) -> Result<Out, String> {
    let Some(found) = c.apps.iter().find(|a| a.name.eq_ignore_ascii_case(app)).cloned() else {
        return Err(format!("{app} isn't one of the apps the user allowed ({}). They can switch apps on in Settings, Computer, Apps your Bots may use.", app_list(&c.apps)));
    };
    let hint = exe_hint(&found.name, &found.id);
    let known = c.opened.iter().find(|(n, _)| *n == found.name).map(|(_, e)| e.clone()).or(hint.clone());
    // A window it already has open is used as it is: the one asked for by title, else its most recent one.
    let front = |e: &String| (!window.trim().is_empty() && win::focus_window(e, window)) || win::focus_app(e);
    let mut reused = false;
    let exe = match known.filter(front) {
        Some(e) => {
            reused = true;
            // Give Windows a moment to switch, then make sure it really is in front.
            std::thread::sleep(Duration::from_millis(400));
            if win::exe_foreground() != e {
                front(&e);
                std::thread::sleep(Duration::from_millis(400));
            }
            if win::exe_foreground() != e {
                return Err(format!("{} is open but Windows wouldn't bring it to the front. Ask the user to click on its window, then try again.", found.name));
            }
            e
        }
        None => {
            let before = win::exe_foreground();
            std::process::Command::new("explorer.exe").arg(format!("shell:AppsFolder\\{}", found.id)).spawn().map_err(|_| format!("Couldn't open {}.", found.name))?;
            // The app that comes to the front is the one that was opened.
            let is_explorer = found.name == "File Explorer";
            let mut exe = String::new();
            for k in 0..32 {
                std::thread::sleep(Duration::from_millis(250));
                if c.stop.load(Ordering::SeqCst) {
                    return Err("Stopped by the user.".into());
                }
                let fg = win::exe_foreground();
                let other = !fg.is_empty() && fg != policy::SELF_EXE && (is_explorer || fg != "explorer.exe");
                // When the app's program is known, only that program counts (never whatever else is in front).
                let right = match &hint {
                    Some(h) => fg == *h || (k >= 8 && win::focus_app(h) && win::exe_foreground() == *h),
                    None => fg != before || k >= 6,
                };
                if other && right {
                    exe = win::exe_foreground();
                    break;
                }
            }
            if exe.is_empty() {
                return Err(format!("{} didn't come to the front. It may be slow to start, or need the user's attention.", found.name));
            }
            exe
        }
    };
    // Let the window finish appearing, so the first screenshot shows it where it will stay.
    std::thread::sleep(Duration::from_millis(1000));
    // Look at (and act on) the display the app is on, primary or not.
    if let Some((x, y, w, h)) = win::monitor_of(&exe) {
        c.origin = (x, y);
        c.screen = (w, h);
        c.scale = (LONG_EDGE / w.max(h) as f32).min(1.0);
    }
    if !c.opened.iter().any(|(n, _)| *n == found.name) {
        c.opened.push((found.name.clone(), exe.clone()));
    }
    if !c.allowed.contains(&exe) {
        c.allowed.push(exe);
    }
    log(c, format!("{} {}", if reused { "Switched to" } else { "Opened" }, found.name));
    Ok(Out::Text(if reused { format!("{} was already open: its existing window is now in front. Use it as it is.", found.name) } else { format!("{} is open and in front.", found.name) }))
}

pub fn b64(bytes: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= chunk.len() { B64[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A test of the Windows layer only (no AI, no clicks, no typing): opens an
/// app by its Start menu name, saves one screenshot, and reports what Windows
/// says is in the middle of the screen and what the rules would do with a
/// click there. `bot-chat --control-selftest Notepad out.png`.
pub fn selftest(which: &str, out: &std::path::Path) -> Result<String, String> {
    let (tx, _rx) = channel();
    let stop = AtomicBool::new(false);
    let screen = win::screen_size();
    let scale = (LONG_EDGE / screen.0.max(screen.1) as f32).min(1.0);
    let installed = policy::installed_apps_wait();
    let which = match which {
        "notepad" => "Notepad",
        "grok" => "Grok Bot",
        w => w,
    };
    let apps = policy::switched_on(&[which.to_string()], &installed);
    let mut c = Ctx { mode: Mode::LookOnly, stop: &stop, tx: &tx, screen, scale, origin: (0, 0), apps, opened: Vec::new(), allowed: Vec::new() };
    open_app(&mut c, which)?;
    let fg = win::exe_foreground();
    let Out::Image(sent) = shot(&c, None)? else { return Err("no image".into()) };
    let (screen, scale) = (c.screen, c.scale);
    let img = win::capture(c.origin.0, c.origin.1, screen.0, screen.1).ok_or("capture failed")?;
    let small = image::imageops::resize(&img, (screen.0 as f32 * scale) as u32, (screen.1 as f32 * scale) as u32, image::imageops::FilterType::Triangle);
    small.save(out).map_err(|e| e.to_string())?;
    let mid = (c.origin.0 + screen.0 / 2, c.origin.1 + screen.1 / 2);
    let under = win::exe_at(mid.0, mid.1);
    let el = win::element_at(mid.0, mid.1);
    let seen = el.as_ref().map(|e| format!("\"{}\"{}", e.name.chars().take(40).collect::<String>(), if e.password { " (password box)" } else { "" })).unwrap_or_else(|| "nothing readable".into());
    let start = win::element_at(c.origin.0 + 4, c.origin.1 + screen.1 - 4).map(|e| e.name).unwrap_or_default();
    let verdict = |mode| policy::decide(Kind::Click, Target { exe: &under, label: None, password: false }, mode, &c.allowed);
    Ok(format!(
        "{} of {} apps found; display at {},{} size {}x{} physical, sent to Claude as {}x{} PNG ({} KB base64); front app: {fg}; middle of screen: {under} {seen}; bottom-left corner reads \"{start}\"; a click there: Look only = {:?}, Ask risky = {:?}, Ask all = {:?}",
        c.apps.len(),
        installed.len(),
        c.origin.0,
        c.origin.1,
        screen.0,
        screen.1,
        small.width(),
        small.height(),
        sent.len() / 1024,
        verdict(Mode::LookOnly),
        verdict(Mode::AskRisky),
        verdict(Mode::AskAll)
    ))
}

#[cfg(windows)]
pub mod win {
    use std::ffi::c_void;
    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        xppm: i32,
        yppm: i32,
        clr_used: u32,
        clr_important: u32,
    }
    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [u32; 1],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        data: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        vk: u16,
        scan: u16,
        flags: u32,
        time: u32,
        extra: usize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        kind: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(i: i32) -> i32;
        fn GetDC(h: Handle) -> Handle;
        fn ReleaseDC(h: Handle, dc: Handle) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn GetCursorPos(p: *mut Point) -> i32;
        fn SendInput(n: u32, inputs: *const Input, size: i32) -> u32;
        fn WindowFromPoint(p: Point) -> Handle;
        fn GetAncestor(h: Handle, flags: u32) -> Handle;
        fn GetForegroundWindow() -> Handle;
        fn GetWindowThreadProcessId(h: Handle, pid: *mut u32) -> u32;
        fn SetForegroundWindow(h: Handle) -> i32;
        fn ShowWindow(h: Handle, cmd: i32) -> i32;
        fn IsIconic(h: Handle) -> i32;
        fn MonitorFromWindow(h: Handle, flags: u32) -> Handle;
        fn GetMonitorInfoW(m: Handle, info: *mut MonitorInfo) -> i32;
        fn AttachThreadInput(a: u32, b: u32, attach: i32) -> i32;
        fn BringWindowToTop(h: Handle) -> i32;
        fn EnumWindows(cb: extern "system" fn(Handle, isize) -> i32, l: isize) -> i32;
        fn IsWindowVisible(h: Handle) -> i32;
        fn GetWindowTextLengthW(h: Handle) -> i32;
        fn GetWindowTextW(h: Handle, text: *mut u16, max: i32) -> i32;
        fn GetClassNameW(h: Handle, text: *mut u16, max: i32) -> i32;
        fn PostMessageW(h: Handle, msg: u32, w: usize, l: isize) -> i32;
        fn GetAsyncKeyState(vk: i32) -> i16;
        fn OpenClipboard(h: Handle) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> Handle;
        fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(dc: Handle) -> Handle;
        fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
        fn SelectObject(dc: Handle, o: Handle) -> Handle;
        fn BitBlt(d: Handle, x: i32, y: i32, w: i32, h: i32, s: Handle, sx: i32, sy: i32, rop: u32) -> i32;
        fn GetDIBits(dc: Handle, bm: Handle, start: u32, lines: u32, bits: *mut c_void, bi: *mut BitmapInfo, usage: u32) -> i32;
        fn DeleteObject(o: Handle) -> i32;
        fn DeleteDC(dc: Handle) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn QueryFullProcessImageNameW(h: Handle, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn DragQueryFileW(h: Handle, i: u32, name: *mut u16, size: u32) -> u32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut Handle) -> i32;
    }
    #[link(name = "oleaut32")]
    extern "system" {
        fn SysFreeString(b: *mut u16);
        fn SysStringLen(b: *mut u16) -> u32;
    }

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    // Windows UI Automation (UIAutomationClient.h, SDK 10.0.26100): the class
    // and interface ids, and the places in each interface's method table of
    // the few methods used here (checked against the header's Vtbl structs).
    const CLSID_UIA: Guid = Guid(0xff48dba4, 0x60ef, 0x4201, [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e]);
    const IID_UIA: Guid = Guid(0x30cbe57d, 0xd9d0, 0x452a, [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee]);
    const RELEASE: usize = 2;
    const ELEMENT_FROM_POINT: usize = 7;
    const GET_FOCUSED_ELEMENT: usize = 8;
    const GET_CURRENT_NAME: usize = 23;
    const GET_CURRENT_IS_PASSWORD: usize = 35;

    /// What Windows says a control is: its words, and whether it hides typing.
    pub struct Element {
        pub name: String,
        pub password: bool,
    }

    /// The address of method `index` of a COM object.
    unsafe fn method(obj: Handle, index: usize) -> *const c_void {
        // SAFETY (caller): `obj` is a live COM interface pointer, whose first
        // word points at its table of method addresses.
        let table = *(obj as *const *const *const c_void);
        *table.add(index)
    }

    unsafe fn release(obj: Handle) {
        // SAFETY (caller): `obj` is a live COM pointer we own one reference to.
        let f: extern "system" fn(Handle) -> u32 = std::mem::transmute(method(obj, RELEASE));
        f(obj);
    }

    fn automation() -> Option<Handle> {
        let mut out: Handle = std::ptr::null_mut();
        // SAFETY: COM is started on this thread (harmless if it already is),
        // and the object is created with the ids above; `out` is checked.
        let ok = unsafe {
            CoInitializeEx(std::ptr::null_mut(), 0);
            CoCreateInstance(&CLSID_UIA, std::ptr::null_mut(), 1, &IID_UIA, &mut out) >= 0
        };
        (ok && !out.is_null()).then_some(out)
    }

    unsafe fn describe(el: Handle) -> Element {
        // SAFETY (caller): `el` is a live IUIAutomationElement. The name comes
        // back as a BSTR we free; the flag is a BOOL written into a local.
        let mut b: *mut u16 = std::ptr::null_mut();
        let get_name: extern "system" fn(Handle, *mut *mut u16) -> i32 = std::mem::transmute(method(el, GET_CURRENT_NAME));
        let mut name = String::new();
        if get_name(el, &mut b) >= 0 && !b.is_null() {
            name = String::from_utf16_lossy(std::slice::from_raw_parts(b, SysStringLen(b) as usize));
            SysFreeString(b);
        }
        let get_pw: extern "system" fn(Handle, *mut i32) -> i32 = std::mem::transmute(method(el, GET_CURRENT_IS_PASSWORD));
        let mut pw = 0i32;
        let password = get_pw(el, &mut pw) >= 0 && pw != 0;
        Element { name: name.chars().take(120).collect(), password }
    }

    /// The control under a screen point (a button's words, a password box).
    pub fn element_at(x: i32, y: i32) -> Option<Element> {
        let a = automation()?;
        // SAFETY: `a` is a live IUIAutomation; the element it returns is
        // checked, read and released, then `a` is released.
        unsafe {
            let from_point: extern "system" fn(Handle, Point, *mut Handle) -> i32 = std::mem::transmute(method(a, ELEMENT_FROM_POINT));
            let mut el: Handle = std::ptr::null_mut();
            let found = from_point(a, Point { x, y }, &mut el) >= 0 && !el.is_null();
            let out = found.then(|| describe(el));
            if found {
                release(el);
            }
            release(a);
            out
        }
    }

    /// The control that has the keyboard (where typing would go).
    pub fn element_focused() -> Option<Element> {
        let a = automation()?;
        // SAFETY: as element_at.
        unsafe {
            let focused: extern "system" fn(Handle, *mut Handle) -> i32 = std::mem::transmute(method(a, GET_FOCUSED_ELEMENT));
            let mut el: Handle = std::ptr::null_mut();
            let found = focused(a, &mut el) >= 0 && !el.is_null();
            let out = found.then(|| describe(el));
            if found {
                release(el);
            }
            release(a);
            out
        }
    }

    /// Per-monitor DPI awareness (the app gets it from winit; the self-test
    /// sets it here) so sizes and positions are physical pixels.
    pub fn dpi_aware() {
        // SAFETY: sets a process flag; -4 = PER_MONITOR_AWARE_V2.
        unsafe { SetProcessDpiAwarenessContext(-4) };
    }

    pub fn screen_size() -> (i32, i32) {
        // SAFETY: plain metric queries.
        unsafe { (GetSystemMetrics(0).max(1), GetSystemMetrics(1).max(1)) }
    }

    /// Copies part of the primary screen (physical pixels) as RGBA.
    pub fn capture(x: i32, y: i32, w: i32, h: i32) -> Option<image::RgbaImage> {
        if w <= 0 || h <= 0 {
            return None;
        }
        // SAFETY: standard GDI capture; every handle created here is released
        // before returning, and the buffer is sized for w*h 32-bit pixels.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp);
            let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, 0x00CC_0020 | 0x4000_0000) != 0;
            let mut info = BitmapInfo {
                header: BitmapInfoHeader { size: std::mem::size_of::<BitmapInfoHeader>() as u32, width: w, height: -h, planes: 1, bit_count: 32, compression: 0, size_image: 0, xppm: 0, yppm: 0, clr_used: 0, clr_important: 0 },
                colors: [0],
            };
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, buf.as_mut_ptr().cast(), &mut info, 0) } else { 0 };
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            if lines == 0 {
                return None;
            }
            for px in buf.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            image::RgbaImage::from_raw(w as u32, h as u32, buf)
        }
    }

    pub fn cursor() -> (i32, i32) {
        let mut p = Point::default();
        // SAFETY: writes into a local POINT.
        unsafe { GetCursorPos(&mut p) };
        (p.x, p.y)
    }

    pub fn move_to(x: i32, y: i32) {
        // SAFETY: moves the cursor.
        unsafe { SetCursorPos(x, y) };
    }

    fn send(inputs: &[Input]) {
        // SAFETY: the slice is valid for the call and sized as INPUT.
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<Input>() as i32) };
    }

    fn mouse(flags: u32, data: u32) -> Input {
        Input { kind: 0, u: InputUnion { mi: MouseInput { dx: 0, dy: 0, data, flags, time: 0, extra: 0 } } }
    }

    fn key(vk: u16, scan: u16, flags: u32) -> Input {
        Input { kind: 1, u: InputUnion { ki: KeybdInput { vk, scan, flags, time: 0, extra: 0 } } }
    }

    /// 0 = left, 1 = right, 2 = middle.
    pub fn button(b: u8, down: bool) {
        let flags = match (b, down) {
            (1, true) => 0x0008,
            (1, false) => 0x0010,
            (2, true) => 0x0020,
            (2, false) => 0x0040,
            (_, true) => 0x0002,
            (_, false) => 0x0004,
        };
        send(&[mouse(flags, 0)]);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    pub fn scroll(dir: &str, n: i32) {
        let (flags, amount) = match dir {
            "up" => (0x0800, 120 * n),
            "left" => (0x1000, -120 * n),
            "right" => (0x1000, 120 * n),
            _ => (0x0800, -120 * n),
        };
        send(&[mouse(flags, amount as u32)]);
    }

    pub fn type_text(text: &str) {
        for unit in text.encode_utf16() {
            if unit == '\n' as u16 {
                send(&[key(0x0D, 0, 0), key(0x0D, 0, 2)]);
            } else if unit != '\r' as u16 {
                send(&[key(0, unit, 4), key(0, unit, 4 | 2)]);
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }

    /// Virtual-key codes for "ctrl+shift+s"-style combos (xdotool names too).
    pub fn parse_combo(combo: &str) -> Option<Vec<u16>> {
        combo.split('+').map(|k| vk(k.trim())).collect()
    }

    fn vk(name: &str) -> Option<u16> {
        let n = name.to_lowercase();
        Some(match n.as_str() {
            "ctrl" | "control" | "control_l" | "control_r" => 0x11,
            "shift" | "shift_l" | "shift_r" => 0x10,
            "alt" | "alt_l" | "alt_r" => 0x12,
            "super" | "win" | "cmd" | "meta" | "super_l" => 0x5B,
            "return" | "enter" | "kp_enter" => 0x0D,
            "tab" => 0x09,
            "escape" | "esc" => 0x1B,
            "backspace" | "back_space" => 0x08,
            "delete" | "del" => 0x2E,
            "insert" => 0x2D,
            "space" => 0x20,
            "up" => 0x26,
            "down" => 0x28,
            "left" => 0x25,
            "right" => 0x27,
            "home" => 0x24,
            "end" => 0x23,
            "page_up" | "pageup" | "prior" => 0x21,
            "page_down" | "pagedown" | "next" => 0x22,
            _ if n.len() > 1 && n.starts_with('f') && n[1..].parse::<u16>().is_ok_and(|f| (1..=12).contains(&f)) => 0x6F + n[1..].parse::<u16>().ok()?,
            _ if n.chars().count() == 1 => {
                let c = n.chars().next()?.to_ascii_uppercase();
                if c.is_ascii_alphanumeric() {
                    c as u16
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    fn extended(vk: u16) -> u32 {
        if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B) {
            1
        } else {
            0
        }
    }

    pub fn keys(keys: &[u16], down: bool) {
        let list: Vec<Input> = if down { keys.iter().map(|&k| key(k, 0, extended(k))).collect() } else { keys.iter().rev().map(|&k| key(k, 0, extended(k) | 2)).collect() };
        send(&list);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    /// Runs `f` with modifier keys ("shift", "ctrl+shift") held.
    pub fn with_mods(mods: &str, f: impl FnOnce()) {
        let held: Vec<u16> = if mods.trim().is_empty() { Vec::new() } else { parse_combo(mods).unwrap_or_default() };
        if !held.is_empty() {
            keys(&held, true);
        }
        f();
        if !held.is_empty() {
            keys(&held, false);
        }
    }

    fn exe_of(hwnd: Handle) -> String {
        if hwnd.is_null() {
            return String::new();
        }
        let mut pid = 0u32;
        // SAFETY: queries the owning process; the handle is closed after use.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            let h = OpenProcess(0x1000, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(h);
            if !ok {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit('\\').next().unwrap_or_default().to_lowercase()
        }
    }

    /// The app that owns the window under a screen point.
    pub fn exe_at(x: i32, y: i32) -> String {
        // SAFETY: plain window queries.
        unsafe { exe_of(GetAncestor(WindowFromPoint(Point { x, y }), 2)) }
    }

    pub fn exe_foreground() -> String {
        // SAFETY: plain window query.
        unsafe { exe_of(GetForegroundWindow()) }
    }

    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: [i32; 4],
        work: [i32; 4],
        flags: u32,
    }

    /// The display (x, y, w, h in physical pixels) showing an app's window.
    pub fn monitor_of(exe: &str) -> Option<(i32, i32, i32, i32)> {
        let mut find = Find { exe: exe.to_string(), title: String::new(), found: std::ptr::null_mut() };
        // SAFETY: as in focus_app; MonitorInfo is sized before the call.
        unsafe {
            EnumWindows(each, &mut find as *mut Find as isize);
            if find.found.is_null() {
                return None;
            }
            let m = MonitorFromWindow(find.found, 2);
            let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
            if m.is_null() || GetMonitorInfoW(m, &mut info) == 0 {
                return None;
            }
            let r = info.monitor;
            Some((r[0], r[1], r[2] - r[0], r[3] - r[1]))
        }
    }

    struct Find {
        exe: String,
        /// Lowercase words the window's title must contain ("" = any window).
        title: String,
        found: Handle,
    }

    fn title_of(h: Handle) -> String {
        let mut buf = [0u16; 512];
        // SAFETY: the buffer is as long as the length passed.
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
        String::from_utf16_lossy(&buf[..n.min(buf.len())])
    }

    extern "system" fn each(h: Handle, l: isize) -> i32 {
        // SAFETY: `l` is the &mut Find passed to EnumWindows below, alive for the call.
        let find = unsafe { &mut *(l as *mut Find) };
        // SAFETY: plain window queries.
        let visible = unsafe { IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 };
        if visible && exe_of(h) == find.exe && (find.title.is_empty() || title_of(h).to_lowercase().contains(&find.title)) {
            find.found = h;
            return 0;
        }
        1
    }

    extern "system" fn close_save(h: Handle, l: isize) -> i32 {
        // SAFETY: `l` is the &mut usize passed to EnumWindows below, alive for the call.
        let closed = unsafe { &mut *(l as *mut usize) };
        let mut class = [0u16; 64];
        // SAFETY: plain window queries, with buffers as long as the lengths passed.
        let n = unsafe { GetClassNameW(h, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
        let is_dialog = String::from_utf16_lossy(&class[..n.min(class.len())]) == "#32770";
        // Only visible dialog windows of those other programs are ever asked for their title.
        // (Asking one of Bot Chat's own hidden windows for its title, from this thread, froze the app.)
        // SAFETY: plain window query.
        if !is_dialog || unsafe { IsWindowVisible(h) } == 0 {
            return 1;
        }
        let exe = exe_of(h);
        if !["gemini.exe", "chrome.exe", "msedge.exe"].contains(&exe.as_str()) {
            return 1;
        }
        // The Gemini app's own save window (its title is the picture's internal "blob:" name), or a
        // browser's "Save as" when Gemini is used in the browser.
        let title = title_of(h).to_lowercase();
        let waiting = (exe == "gemini.exe" && (title.starts_with("blob:") || title.starts_with("save"))) || (exe != "gemini.exe" && title.starts_with("save as"));
        if waiting {
            // SAFETY: asks the window to close, as its own Cancel does (WM_CLOSE).
            unsafe { PostMessageW(h, 0x0010, 0, 0) };
            *closed += 1;
        }
        1
    }

    /// Closes a browser's "Save as" windows that are waiting for an answer (as
    /// pressing Cancel would); gives back how many. The Gemini app opens one
    /// when a picture is downloaded, and the next picture can't be asked for
    /// while it's open.
    pub fn close_save_dialogs() -> usize {
        let mut closed = 0usize;
        // SAFETY: the callback only writes through the pointer while EnumWindows runs.
        unsafe { EnumWindows(close_save, &mut closed as *mut usize as isize) };
        closed
    }

    extern "system" fn meeting_window(h: Handle, l: isize) -> i32 {
        // SAFETY: `l` is the &mut String passed to EnumWindows below, alive for the call.
        let found = unsafe { &mut *(l as *mut String) };
        // SAFETY: plain window query.
        if unsafe { IsWindowVisible(h) } == 0 {
            return 1;
        }
        // Only browsers and the meeting apps are asked for their titles (never Bot Chat's own windows).
        let exe = exe_of(h);
        let title = title_of_if(&exe, h);
        if let Some(kind) = crate::meeting::kind_of_window(&exe, &title) {
            *found = kind.to_string();
            return 0;
        }
        1
    }

    fn title_of_if(exe: &str, h: Handle) -> String {
        if ["chrome.exe", "msedge.exe", "firefox.exe", "zoom.exe", "ms-teams.exe", "teams.exe"].contains(&exe) { title_of(h) } else { String::new() }
    }

    /// The meeting showing in a window on this PC right now ("Google Meet", "Teams", "Zoom"), if any.
    pub fn meeting_open() -> Option<String> {
        let mut found = String::new();
        // SAFETY: the callback only writes through the pointer while EnumWindows runs.
        unsafe { EnumWindows(meeting_window, &mut found as *mut String as isize) };
        (!found.is_empty()).then_some(found)
    }

    /// Brings an open app's main window to the front; false if it isn't open.
    pub fn focus_app(exe: &str) -> bool {
        focus_window(exe, "")
    }

    /// Brings forward the app's window whose title has 	itle in it (any of its windows when ""); false if there's none.
    pub fn focus_window(exe: &str, title: &str) -> bool {
        let mut find = Find { exe: exe.to_string(), title: title.trim().to_lowercase(), found: std::ptr::null_mut() };
        // SAFETY: the callback only reads through the pointer while EnumWindows runs.
        unsafe {
            EnumWindows(each, &mut find as *mut Find as isize);
            if find.found.is_null() {
                return false;
            }
            if IsIconic(find.found) != 0 {
                ShowWindow(find.found, 9);
            }
            // Windows only lets the foreground app hand over focus, so join
            // the current foreground thread's input for the switch (no keys sent).
            let me = GetCurrentThreadId();
            let front = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            let joined = front != 0 && front != me && AttachThreadInput(me, front, 1) != 0;
            BringWindowToTop(find.found);
            SetForegroundWindow(find.found);
            if joined {
                AttachThreadInput(me, front, 0);
            }
        }
        true
    }

    /// True while Ctrl+V is held (checked when Bot Chat has focus).
    pub fn ctrl_v_down() -> bool {
        // SAFETY: key state queries.
        unsafe { GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(0x56) < 0 }
    }

    /// Files copied in Explorer (CF_HDROP), if any.
    pub fn clipboard_files() -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        // SAFETY: the clipboard is opened and closed here; the HDROP is only
        // read while it's open.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return out;
            }
            let h = GetClipboardData(15);
            if !h.is_null() {
                let n = DragQueryFileW(h, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
                for i in 0..n {
                    let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                    out.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
                }
            }
            CloseClipboard();
        }
        out
    }

    /// Presses Ctrl+V in Bot Chat itself (the composer's right-click Paste).
    pub fn press_paste() {
        keys(&[0x11, 0x56], true);
        keys(&[0x11, 0x56], false);
    }
}

#[cfg(not(windows))]
pub mod win {
    pub fn screen_size() -> (i32, i32) { (1, 1) }
    pub fn capture(_: i32, _: i32, _: i32, _: i32) -> Option<image::RgbaImage> { None }
    pub fn monitor_of(_: &str) -> Option<(i32, i32, i32, i32)> { None }
    pub fn cursor() -> (i32, i32) { (0, 0) }
    pub fn move_to(_: i32, _: i32) {}
    pub fn button(_: u8, _: bool) {}
    pub fn scroll(_: &str, _: i32) {}
    pub fn type_text(_: &str) {}
    pub fn parse_combo(_: &str) -> Option<Vec<u16>> { None }
    pub fn keys(_: &[u16], _: bool) {}
    pub fn with_mods(_: &str, f: impl FnOnce()) { f() }
    pub fn exe_at(_: i32, _: i32) -> String { String::new() }
    pub fn exe_foreground() -> String { String::new() }
    pub fn focus_app(_: &str) -> bool { false }
    pub fn focus_window(_: &str, _: &str) -> bool { false }
    pub fn close_save_dialogs() -> usize { 0 }
    pub fn meeting_open() -> Option<String> { None }
    pub fn ctrl_v_down() -> bool { false }
    pub fn clipboard_files() -> Vec<std::path::PathBuf> { Vec::new() }
    pub fn press_paste() {}
    pub fn dpi_aware() {}
    pub struct Element {
        pub name: String,
        pub password: bool,
    }
    pub fn element_at(_: i32, _: i32) -> Option<Element> { None }
    pub fn element_focused() -> Option<Element> { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(mode: Mode, stop: &'a AtomicBool, tx: &'a Sender<Event>) -> Ctx<'a> {
        Ctx { mode, stop, tx, screen: (1920, 1080), scale: 1280.0 / 1920.0, origin: (0, 0), apps: Vec::new(), opened: vec![("Notepad".into(), "notepad.exe".into())], allowed: vec!["notepad.exe".into()] }
    }

    #[test]
    fn an_app_that_is_already_open_is_found_by_its_program() {
        assert_eq!(exe_hint("Google Chrome", "Chrome").as_deref(), Some("chrome.exe"));
        assert_eq!(exe_hint("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App").as_deref(), Some("notepad.exe"));
        assert_eq!(exe_hint("Grok Bot", "C:\\Users\\x\\AppData\\Local\\Programs\\Grok Bot\\Grok Bot.exe").as_deref(), Some("grok bot.exe"));
        assert_eq!(exe_hint("Weather", "Microsoft.BingWeather_8wekyb3d8bbwe!App"), None);
    }

    #[test]
    fn look_only_blocks_every_change_and_denied_actions_do_not_happen() {
        let (tx, rx) = channel();
        let stop = AtomicBool::new(false);
        let c = ctx(Mode::LookOnly, &stop, &tx);
        assert!(check(&c, "Left click".into(), Kind::Click, "notepad.exe", None).is_err());
        assert!(check(&c, "Scroll".into(), Kind::Look, "notepad.exe", None).is_ok());
        // Ask before risky actions: free in the opened app; outside it the
        // user is asked, and Stop counts as Deny.
        let c = ctx(Mode::AskRisky, &stop, &tx);
        assert!(check(&c, "Left click".into(), Kind::Click, "notepad.exe", None).is_ok());
        stop.store(true, Ordering::SeqCst);
        assert_eq!(check(&c, "Left click".into(), Kind::Click, "explorer.exe", None), Err("The user denied this action.".to_string()));
        let asked = rx.try_iter().any(|e| matches!(e, Event::Ask { text, .. } if text.contains("outside the apps you allowed")));
        assert!(asked, "the user is told why they are being asked");
        // A button that says Send asks even inside the opened app.
        let send = win::Element { name: "Send".into(), password: false };
        assert!(check(&c, "Left click on \"Send\"".into(), Kind::Click, "notepad.exe", Some(&send)).is_err());
    }

    #[test]
    fn keys_that_close_send_or_leave_the_app_are_told_apart() {
        assert_eq!(key_kind("alt+f4"), (Kind::Close, false));
        assert_eq!(key_kind("Return"), (Kind::Enter, false));
        assert_eq!(key_kind("ctrl+s"), (Kind::Key, false));
        assert_eq!(key_kind("alt+tab"), (Kind::Key, true));
        assert_eq!(key_kind("super+r"), (Kind::Key, true));
        assert_eq!(key_kind("win"), (Kind::Key, true));
    }

    #[test]
    fn a_bot_is_only_offered_the_apps_switched_on() {
        let apps = vec![App { name: "Notepad".into(), id: "n".into() }, App { name: "Paint".into(), id: "p".into() }];
        let t = tools(&apps);
        assert_eq!(t[1]["input_schema"]["properties"]["app"]["enum"], json!(["Notepad", "Paint"]));
        assert!(system_prompt(Mode::AskRisky, &apps).contains("Notepad and Paint"));
        // Nothing switched on: there is no open_app tool at all.
        assert_eq!(tools(&[]).as_array().map(Vec::len), Some(1));
        assert_eq!(app_list(&[]), "none");
        // Shown to a person, a long list is cut short (51 names pushed the dialog's buttons off the window).
        let many: Vec<App> = (0..51).map(|i| App { name: format!("App {i}"), id: String::new() }).collect();
        assert_eq!(app_list_short(&many, 3), "App 0, App 1, App 2 and 48 more");
        assert_eq!(app_list_short(&many[..2], 3), "App 0 and App 1");
        assert_eq!(app_list_short(&[], 3), "none");
        // An app that isn't switched on can't be opened.
        let (tx, _rx) = channel();
        let stop = AtomicBool::new(false);
        let mut c = ctx(Mode::AskRisky, &stop, &tx);
        c.apps = apps;
        assert!(matches!(open_app(&mut c, "Registry Editor"), Err(e) if e.contains("isn't one of the apps")));
        assert_eq!(MAX_STEPS, 30);
        // Approved keys and typing must go to the app, not to Bot Chat
        // (which is in front after Approve is clicked).
        assert!(needs_front(Kind::Type, "notepad.exe") && needs_front(Kind::Close, "notepad.exe") && needs_front(Kind::Enter, "chrome.exe"));
        assert!(!needs_front(Kind::Click, "notepad.exe") && !needs_front(Kind::Look, "notepad.exe"));
        assert!(!needs_front(Kind::Key, "") && !needs_front(Kind::Type, policy::SELF_EXE));
        // A click says what it landed on, so a miss is noticed at once.
        assert_eq!(click_result(Some("Seven")), "OK. The click landed on \"Seven\".");
        assert_eq!(click_result(None), "OK");
    }

    #[test]
    fn coordinates_scale_back_to_the_real_screen() {
        let (tx, _rx) = channel();
        let stop = AtomicBool::new(false);
        let mut c = ctx(Mode::LookOnly, &stop, &tx);
        c.screen = (2560, 1440);
        c.scale = 0.5;
        assert_eq!(point(&c, &json!([640, 360])), Some((1280, 720)));
        assert_eq!(point(&c, &json!([5000, 10])), None);
    }

    #[test]
    fn keys_parse() {
        assert_eq!(win::parse_combo("ctrl+s"), Some(vec![0x11, 0x53]));
        assert_eq!(win::parse_combo("Return"), Some(vec![0x0D]));
        assert_eq!(win::parse_combo("f5"), Some(vec![0x74]));
    }

    #[test]
    fn base64_is_standard() {
        assert_eq!(b64(b"Man"), "TWFu");
        assert_eq!(b64(b"Ma"), "TWE=");
    }
}
