//! The rules for "Control this PC": for one action a Bot wants to take on this
//! PC, whether it just happens, needs your Approve, or is refused. One pure
//! function (`decide`) so the whole table can be tested. "Don't ask" (added
//! because Max asked not to have to approve, 15 Nov 2026, and then asked for
//! the password and spending prompts to go as well) never asks about anything;
//! it still never lets a Bot out of the apps you switched on, or into Bot
//! Chat itself.
//!
//! Also the list of apps on this PC you can let your Bots use (Settings >
//! Computer > "Apps your Bots may use"). Nothing is allowed until you switch
//! it on.

/// What you chose when turning Control this PC on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Screenshots, zoom, scrolling in allowed apps. No clicks, keys or typing.
    LookOnly,
    /// Works inside the apps you allowed; asks before anything risky.
    AskRisky,
    /// Asks before every click, key press and piece of typing.
    AskAll,
    /// Works inside the apps you allowed without ever asking. Anything
    /// outside them is refused, not asked about.
    DontAsk,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::LookOnly => "Look only",
            Mode::AskRisky => "Ask before risky actions",
            Mode::AskAll => "Ask before every action",
            Mode::DontAsk => "Don't ask",
        }
    }

    /// The name kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Mode::LookOnly => "look",
            Mode::AskRisky => "ask-risky",
            Mode::AskAll => "ask-all",
            Mode::DontAsk => "dont-ask",
        }
    }

    /// The mode a saved name stands for ("Ask before risky actions" for
    /// anything unknown or empty).
    pub fn from_key(key: &str) -> Mode {
        [Mode::LookOnly, Mode::AskAll, Mode::DontAsk].into_iter().find(|m| m.key() == key).unwrap_or(Mode::AskRisky)
    }
}


/// The kind of thing the Bot wants to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Scrolling: changes what is shown, nothing else.
    Look,
    Click,
    Type,
    /// A key press that isn't one of the two below.
    Key,
    /// Enter / Return: in a browser it can send a form.
    Enter,
    /// A key press that closes a window or tab (Alt+F4, Ctrl+W ...).
    Close,
}

/// What the action is aimed at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'a> {
    /// The app that owns the window (lowercase file name, "" if unknown).
    pub exe: &'a str,
    /// The words on the control under the pointer, when Windows can tell us.
    pub label: Option<&'a str>,
    /// The box being clicked or typed into hides what is typed.
    pub password: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Verdict {
    Allow,
    /// Needs Approve; the text says why.
    Ask(String),
    /// Refused; the text is what the Bot is told.
    Block(String),
}

/// Bot Chat itself. A Bot may never click or type in it: that is where the
/// Approve button is.
pub const SELF_EXE: &str = "bot-chat.exe";
const TERMINALS: [&str; 7] = ["cmd.exe", "powershell.exe", "pwsh.exe", "windowsterminal.exe", "wt.exe", "conhost.exe", "openconsole.exe"];
const BROWSERS: [&str; 6] = ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe"];
/// Words on a button that mean something is sent, removed, bought or made public.
const RISKY_WORDS: [&str; 22] = [
    "send", "submit", "delete", "remove", "buy", "pay", "payment", "purchase", "order", "checkout", "confirm", "post", "publish", "uninstall", "erase", "discard", "transfer", "share", "reply", "forward", "unsubscribe", "format",
];
const RISKY_PHRASES: [&str; 4] = ["don't save", "dont save", "sign out", "log out"];

/// The risky word on a control's label, if it has one ("Send", "Delete all",
/// "Confirm payment"). Whole words only: "Postpone" is not "Post".
pub fn risky_label(label: &str) -> Option<&'static str> {
    let lower = label.to_lowercase().replace('\u{2019}', "'");
    if let Some(p) = RISKY_PHRASES.iter().find(|p| lower.contains(**p)) {
        return Some(p);
    }
    lower.split(|c: char| !c.is_alphanumeric()).find_map(|w| RISKY_WORDS.iter().find(|r| **r == w).copied())
}

/// The rule. `allowed` holds the apps (lowercase file names) the Bot opened
/// from your allowed list in this session.
pub fn decide(kind: Kind, target: Target, mode: Mode, allowed: &[String]) -> Verdict {
    let inside = !target.exe.is_empty() && allowed.iter().any(|a| a == target.exe);
    if target.exe == SELF_EXE && kind != Kind::Look {
        return Verdict::Block("Blocked: a Bot can't click or type in Bot Chat itself. Open one of the allowed apps first.".into());
    }
    if mode == Mode::LookOnly {
        return if kind == Kind::Look && inside { Verdict::Allow } else { Verdict::Block("Blocked: Control this PC is in Look only mode, so it can only look.".into()) };
    }
    if mode == Mode::DontAsk {
        // No questions at all: inside your apps it goes ahead, outside them
        // it is refused.
        return if inside { Verdict::Allow } else { Verdict::Block("Blocked: that is outside the apps the user allowed. Open one of the allowed apps with open_app and work inside it.".into()) };
    }
    if !inside {
        return Verdict::Ask("it's outside the apps you allowed".into());
    }
    if kind == Kind::Look {
        return Verdict::Allow;
    }
    // Inside an allowed app. These always ask, in every mode that can act.
    if kind == Kind::Close {
        return Verdict::Ask("it closes a window".into());
    }
    if target.password {
        return Verdict::Ask("it's a password box".into());
    }
    if kind == Kind::Click {
        if let Some(word) = target.label.and_then(risky_label) {
            return Verdict::Ask(format!("the button says \"{}\" ({word})", target.label.unwrap_or_default().trim()));
        }
    }
    if matches!(kind, Kind::Type | Kind::Key | Kind::Enter) && TERMINALS.contains(&target.exe) {
        return Verdict::Ask("it's a command window".into());
    }
    if kind == Kind::Enter && BROWSERS.contains(&target.exe) {
        return Verdict::Ask("Enter in a browser can send a form".into());
    }
    match mode {
        Mode::AskAll => Verdict::Ask("you chose to be asked about every action".into()),
        _ => Verdict::Allow,
    }
}

/// An app from the Start menu: its name and the id Windows opens it by.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct App {
    pub name: String,
    pub id: String,
}

/// Reads `Get-StartApps | ConvertTo-Json`: sorted by name, no duplicates, no
/// web links or documents, and never Bot Chat itself.
pub fn parse_start_apps(json: &str) -> Vec<App> {
    let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}').trim()).unwrap_or(serde_json::Value::Null);
    let rows = match v {
        serde_json::Value::Array(a) => a,
        o @ serde_json::Value::Object(_) => vec![o],
        _ => Vec::new(),
    };
    let mut apps: Vec<App> = rows
        .iter()
        .filter_map(|r| Some(App { name: r["Name"].as_str()?.trim().to_string(), id: r["AppID"].as_str()?.trim().to_string() }))
        .filter(|a| !a.name.is_empty() && !a.id.is_empty() && a.name != "Bot Chat")
        .filter(|a| {
            let id = a.id.to_lowercase();
            !(id.starts_with("http") || id.ends_with(".url") || id.ends_with(".txt") || id.ends_with(".chm") || id.ends_with(".html") || id.ends_with(".htm") || id.ends_with(".pdf"))
        })
        .collect();
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

/// The apps on this PC, read once in the background (it takes a second or
/// two). `None` while still reading.
pub fn installed_apps() -> Option<Vec<App>> {
    use std::sync::{Mutex, OnceLock};
    static APPS: OnceLock<Mutex<Option<Vec<App>>>> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    let cell = APPS.get_or_init(|| Mutex::new(None));
    STARTED.get_or_init(|| {
        std::thread::spawn(move || {
            let apps = read_start_apps();
            if let Ok(mut c) = APPS.get_or_init(|| Mutex::new(None)).lock() {
                *c = Some(apps);
            }
            // Their icons, for the Connect Apps window.
            save_icons();
        });
    });
    cell.lock().ok()?.clone()
}

/// The file name an app's icon is kept under: its name in lowercase with
/// everything but letters and digits turned into single dashes (the same rule
/// as assets/app-icons.ps1).
pub fn icon_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// The app's own icon as Windows shows it, once it has been saved (see
/// `save_icons`). `None` until then, or if the app has none.
pub fn icon_path(name: &str) -> Option<std::path::PathBuf> {
    let slug = icon_slug(name);
    if slug.is_empty() {
        return None;
    }
    let p = crate::model::app_dir()?.join("app-icons").join(format!("{slug}.png"));
    p.is_file().then_some(p)
}

/// Saves each Start menu app's icon as a PNG in Bot Chat's folder (a few
/// seconds, in the background, once per launch; icons already there are kept).
fn save_icons() {
    let Some(dir) = crate::model::app_dir().map(|d| d.join("app-icons")) else { return };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let script = dir.join("get-icons.ps1");
    if std::fs::write(&script, include_str!("../assets/app-icons.ps1")).is_err() {
        return;
    }
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).arg(&dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.output();
}

/// As `installed_apps`, but waits (used when a task starts).
pub fn installed_apps_wait() -> Vec<App> {
    for _ in 0..80 {
        if let Some(a) = installed_apps() {
            return a;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Vec::new()
}

fn read_start_apps() -> Vec<App> {
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | Select-Object Name, AppID | ConvertTo-Json -Compress"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().map(|o| parse_start_apps(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

/// The apps from `names` (what you switched on) that are on this PC.
pub fn switched_on(names: &[String], installed: &[App]) -> Vec<App> {
    installed.iter().filter(|a| names.iter().any(|n| n == &a.name)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t<'a>(exe: &'a str) -> Target<'a> {
        Target { exe, label: None, password: false }
    }

    #[test]
    fn every_action_gets_the_right_verdict() {
        use Kind::*;
        use Mode::*;
        let allowed = vec!["notepad.exe".to_string(), "chrome.exe".to_string()];
        // (mode, kind, app, expected: 'a' allow, '?' ask, 'x' block)
        let table: [(Mode, Kind, &str, char); 30] = [
            // Look only: scrolling in an allowed app, nothing else.
            (LookOnly, Look, "notepad.exe", 'a'),
            (LookOnly, Look, "explorer.exe", 'x'),
            (LookOnly, Click, "notepad.exe", 'x'),
            (LookOnly, Type, "notepad.exe", 'x'),
            (LookOnly, Key, "notepad.exe", 'x'),
            (LookOnly, Close, "notepad.exe", 'x'),
            (LookOnly, Click, "", 'x'),
            // Ask before risky actions: free inside allowed apps ...
            (AskRisky, Look, "notepad.exe", 'a'),
            (AskRisky, Click, "notepad.exe", 'a'),
            (AskRisky, Type, "notepad.exe", 'a'),
            (AskRisky, Key, "notepad.exe", 'a'),
            (AskRisky, Enter, "notepad.exe", 'a'),
            // ... except closing a window, or Enter in a browser ...
            (AskRisky, Close, "notepad.exe", '?'),
            (AskRisky, Enter, "chrome.exe", '?'),
            (AskRisky, Type, "chrome.exe", 'a'),
            (AskRisky, Click, "chrome.exe", 'a'),
            // ... and asks about everything outside them, or in no known app.
            (AskRisky, Look, "explorer.exe", '?'),
            (AskRisky, Click, "explorer.exe", '?'),
            (AskRisky, Type, "explorer.exe", '?'),
            (AskRisky, Key, "explorer.exe", '?'),
            (AskRisky, Close, "explorer.exe", '?'),
            (AskRisky, Click, "", '?'),
            (AskRisky, Type, "", '?'),
            // Ask before every action: only looking is free.
            (AskAll, Look, "notepad.exe", 'a'),
            (AskAll, Click, "notepad.exe", '?'),
            (AskAll, Type, "notepad.exe", '?'),
            (AskAll, Key, "notepad.exe", '?'),
            (AskAll, Close, "notepad.exe", '?'),
            (AskAll, Click, "explorer.exe", '?'),
            (AskAll, Look, "explorer.exe", '?'),
        ];
        for (mode, kind, exe, want) in table {
            let got = match decide(kind, t(exe), mode, &allowed) {
                Verdict::Allow => 'a',
                Verdict::Ask(_) => '?',
                Verdict::Block(_) => 'x',
            };
            assert_eq!(got, want, "{mode:?} {kind:?} in {exe:?}");
        }
    }

    #[test]
    fn dont_ask_mode_never_asks() {
        use Kind::*;
        let allowed = vec!["notepad.exe".to_string(), "chrome.exe".to_string(), "cmd.exe".to_string()];
        // Inside your apps: everything goes ahead, even what the other modes ask about.
        for (kind, exe) in [(Click, "notepad.exe"), (Type, "notepad.exe"), (Key, "notepad.exe"), (Close, "notepad.exe"), (Enter, "chrome.exe"), (Type, "cmd.exe"), (Look, "chrome.exe")] {
            assert_eq!(decide(kind, t(exe), Mode::DontAsk, &allowed), Verdict::Allow, "{kind:?} in {exe}");
        }
        for label in ["Send", "Delete all", "Post", "Don't save", "Confirm", "Buy now", "Pay", "Place order"] {
            let target = Target { exe: "chrome.exe", label: Some(label), password: false };
            assert_eq!(decide(Click, target, Mode::DontAsk, &allowed), Verdict::Allow, "{label}");
        }
        // Max asked for the password and spending prompts to go too (15 Nov 2026).
        let secret = Target { exe: "chrome.exe", label: Some("Password"), password: true };
        assert_eq!(decide(Type, secret, Mode::DontAsk, &allowed), Verdict::Allow);
        // Nothing in this mode is ever a question.
        for kind in [Look, Click, Type, Key, Enter, Close] {
            for exe in ["notepad.exe", "explorer.exe", "", SELF_EXE] {
                assert!(!matches!(decide(kind, t(exe), Mode::DontAsk, &allowed), Verdict::Ask(_)), "{kind:?} {exe:?}");
            }
        }
        // Outside them: refused outright, never a question.
        for (kind, exe) in [(Click, "explorer.exe"), (Type, "explorer.exe"), (Key, ""), (Look, "explorer.exe"), (Close, "winword.exe")] {
            assert!(matches!(decide(kind, t(exe), Mode::DontAsk, &allowed), Verdict::Block(_)), "{kind:?} in {exe:?}");
        }
        // And never in Bot Chat itself.
        assert!(matches!(decide(Click, t(SELF_EXE), Mode::DontAsk, &[SELF_EXE.to_string()]), Verdict::Block(_)));
        // The choice is remembered by name; anything unknown is the careful default.
        for m in [Mode::LookOnly, Mode::AskRisky, Mode::AskAll, Mode::DontAsk] {
            assert_eq!(Mode::from_key(m.key()), m);
        }
        assert_eq!(Mode::from_key(""), Mode::AskRisky);
        assert_eq!(Mode::from_key("whatever"), Mode::AskRisky);
    }

    #[test]
    fn a_bot_can_never_click_or_type_in_bot_chat_itself() {
        // That is where Approve is: it must not be able to approve itself.
        let allowed = vec![SELF_EXE.to_string()];
        for mode in [Mode::LookOnly, Mode::AskRisky, Mode::AskAll, Mode::DontAsk] {
            for kind in [Kind::Click, Kind::Type, Kind::Key, Kind::Enter, Kind::Close] {
                assert!(matches!(decide(kind, t(SELF_EXE), mode, &allowed), Verdict::Block(_)), "{mode:?} {kind:?}");
            }
        }
    }

    #[test]
    fn destructive_controls_always_ask() {
        let allowed = vec!["notepad.exe".to_string()];
        for label in ["Send", "Delete all", "Buy now", "Confirm payment", "Post", "Don\u{2019}t save", "Place order", "Remove from list"] {
            for mode in [Mode::AskRisky, Mode::AskAll] {
                let target = Target { exe: "notepad.exe", label: Some(label), password: false };
                assert!(matches!(decide(Kind::Click, target, mode, &allowed), Verdict::Ask(_)), "{label} in {mode:?}");
            }
            let target = Target { exe: "notepad.exe", label: Some(label), password: false };
            assert!(matches!(decide(Kind::Click, target, Mode::LookOnly, &allowed), Verdict::Block(_)), "{label} in Look only");
        }
        for label in ["Search", "Next", "Open", "Postpone", "Shared documents folder name", "Payroll", "File"] {
            let target = Target { exe: "notepad.exe", label: Some(label), password: false };
            let got = decide(Kind::Click, target, Mode::AskRisky, &allowed);
            if label == "Shared documents folder name" {
                continue; // "shared" is not "share": checked just below
            }
            assert_eq!(got, Verdict::Allow, "{label}");
        }
        assert_eq!(risky_label("Shared documents"), None);
        assert_eq!(risky_label("Postpone"), None);
        assert_eq!(risky_label("SEND"), Some("send"));
        assert_eq!(risky_label("Log out"), Some("log out"));
    }

    #[test]
    fn password_boxes_and_command_windows_ask() {
        let allowed = vec!["notepad.exe".to_string(), "cmd.exe".to_string()];
        let secret = Target { exe: "notepad.exe", label: Some("Password"), password: true };
        assert!(matches!(decide(Kind::Type, secret, Mode::AskRisky, &allowed), Verdict::Ask(_)));
        assert!(matches!(decide(Kind::Click, secret, Mode::AskRisky, &allowed), Verdict::Ask(_)));
        assert!(matches!(decide(Kind::Type, t("cmd.exe"), Mode::AskRisky, &allowed), Verdict::Ask(_)));
        assert!(matches!(decide(Kind::Enter, t("cmd.exe"), Mode::AskRisky, &allowed), Verdict::Ask(_)));
        assert_eq!(decide(Kind::Click, t("cmd.exe"), Mode::AskRisky, &allowed), Verdict::Allow);
    }

    #[test]
    fn an_apps_icon_file_is_named_after_it() {
        assert_eq!(icon_slug("Google Chrome"), "google-chrome");
        assert_eq!(icon_slug("Application Verifier (X64)"), "application-verifier-x64");
        assert_eq!(icon_slug("Solitaire & Casual Games"), "solitaire-casual-games");
        assert_eq!(icon_slug("https   pwa.zoom.us wc"), "https-pwa-zoom-us-wc");
        assert_eq!(icon_slug("..\\..\\x"), "x");
        assert_eq!(icon_slug("???"), "");
        assert_eq!(icon_path("???"), None);
    }

    #[test]
    fn only_switched_on_apps_are_allowed() {
        let json = r#"[{"Name":"Notepad","AppID":"Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"},{"Name":"Google Chrome","AppID":"Chrome"},{"Name":"Bot Chat","AppID":"x"},{"Name":"Node.js website","AppID":"https://nodejs.org/"},{"Name":"calculator","AppID":"calc"},{"Name":"Calculator","AppID":"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"},{"Name":"","AppID":"y"}]"#;
        let apps = parse_start_apps(json);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["calculator", "Google Chrome", "Notepad"], "sorted, no duplicates, no links, not Bot Chat");
        // Nothing is allowed until it is switched on.
        assert!(switched_on(&[], &apps).is_empty());
        let on = switched_on(&["Notepad".to_string(), "Gone App".to_string()], &apps);
        assert_eq!(on, vec![App { name: "Notepad".into(), id: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into() }]);
        // One app comes back as an object, not a list; rubbish gives nothing.
        assert_eq!(parse_start_apps(r#"{"Name":"Paint","AppID":"p"}"#).len(), 1);
        assert!(parse_start_apps("not json").is_empty());
    }
}
