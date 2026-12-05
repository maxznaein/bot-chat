//! Bots, chats and messages, plus saving them between runs.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Saved files older than this (with the old made-up sample Bots) start fresh.
const DATA_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sender {
    User,
    Bot,
}

/// A picture or file sent with a message (kept where it is on disk).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub path: String,
    pub name: String,
    pub image: bool,
    #[serde(default)]
    pub bytes: u64,
}

const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

impl Attachment {
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let name = path.file_name()?.to_string_lossy().to_string();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        Some(Self {
            path: path.to_string_lossy().to_string(),
            name,
            image: IMAGE_EXTS.contains(&ext.as_str()),
            bytes: meta.len(),
        })
    }

    pub fn kind_label(&self) -> String {
        let ext = self.name.rsplit_once('.').map(|(_, e)| e.to_uppercase()).unwrap_or_else(|| "FILE".into());
        format!("{ext} · {}", human_size(self.bytes))
    }
}

pub fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} B"),
    }
}

/// One spoken turn of a voice call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub who: Sender,
    pub text: String,
    /// "HH:MM:SS" local time.
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum MsgKind {
    #[default]
    Text,
    /// A spoken audio message (a WAV file) with its length in seconds.
    Memo { path: String, secs: f32 },
    /// A voice chat that happened: its length, what was said, a short title and
    /// your rating (Good / Bad).
    Call {
        secs: u32,
        turns: Vec<Turn>,
        #[serde(default)]
        title: String,
        #[serde(default)]
        rating: Option<bool>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub from: Sender,
    pub text: String,
    /// Tap-to-answer options in the question card under a Bot message.
    #[serde(default)]
    pub choices: Vec<String>,
    /// The card's heading ("What would you like a hand with first?").
    #[serde(default)]
    pub question: String,
    /// Several options may be picked ("Choose all that apply").
    #[serde(default)]
    pub multi: bool,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub kind: MsgKind,
    /// When it was sent, "YYYY-MM-DD HH:MM" local time.
    #[serde(default)]
    pub at: String,
    /// Reactions you added (emoji).
    #[serde(default)]
    pub reactions: Vec<String>,
    /// What the Bot really looked up (Google) or heard from its team for this
    /// answer. Never shown; sent back to it with the chat so it stands by what
    /// it found instead of later doubting it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub looked_up: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bot {
    pub id: u64,
    pub name: String,
    /// Index into theme::TINTS.
    #[serde(default)]
    pub tint: usize,
    /// Index into character::SHAPES.
    #[serde(default)]
    pub shape: usize,
    /// A short line under the name (the Bot's title).
    #[serde(default)]
    pub title: String,
    /// What the Bot is for (its description).
    #[serde(default)]
    pub about: String,
    /// A picture used as the Bot's face instead of the coloured blob.
    #[serde(default)]
    pub picture: Option<String>,
    /// What this Bot remembers about you (its own memory).
    #[serde(default)]
    pub memory: String,
    #[serde(default = "yes")]
    pub notifications: bool,
    /// The voice this Bot speaks with on phone calls ("kokoro:bf_emma"); empty = the best available.
    #[serde(default)]
    pub voice: String,
    /// Which AI writes this Bot's typed replies: "" (Claude) or "chatgpt".
    /// It can be changed in the middle of a chat; the chat carries on.
    #[serde(default)]
    pub brain: String,
    /// The side-panel section it sits in, if any.
    #[serde(default)]
    pub section: Option<u64>,
    /// How the Bot should behave (its personality), from Create New Bot on the phone.
    #[serde(default)]
    pub instructions: String,
    /// Its current (or latest) task: a job a teammate gave it, or one you set.
    #[serde(default)]
    pub task: String,
    /// "working", "done", "stuck", or "" (a task you set, not started by a teammate).
    #[serde(default)]
    pub task_state: String,
    /// Works on its own: not on the team (nobody hands it jobs, it hands none out).
    #[serde(default)]
    pub solo: bool,
    /// Kept out of the side panel (still found with search).
    #[serde(default)]
    pub hidden: bool,
}

fn yes() -> bool {
    true
}

/// A group of Bots in the side panel that the person made.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Section {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

/// When a routine runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Repeat {
    #[default]
    Daily,
    Weekdays,
    /// Every week on this day (0 = Monday).
    Weekly(u8),
    /// Once, on this date ("YYYY-MM-DD").
    Once(String),
    /// Every hour, at `time`'s minutes.
    Hourly,
    /// Not on the clock: when something new shows up in what it watches,
    /// "page <web address>", "email <Gmail search>" or "tool <server.tool> {args}".
    Watch(String),
}

/// A plain-English job the Bot does on a schedule while the app is open.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Routine {
    pub id: u64,
    pub bot_id: u64,
    pub what: String,
    /// "HH:MM", 24-hour, local time.
    pub time: String,
    pub enabled: bool,
    #[serde(default)]
    pub repeat: Repeat,
    /// When it last ran, "YYYY-MM-DD HH" (the hour matters for hourly ones).
    #[serde(default)]
    pub last_run: String,
    /// How the last run went, in words ("" = hasn't run since this was added).
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chat {
    pub id: u64,
    pub bot_id: u64,
    pub title: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub unread: bool,
    /// The skill in use in this chat ("" = none). Once a skill is picked (by
    /// you from the + menu, or by the Bot), its instructions go with every
    /// reply here until you stop it or another is picked, as in Claude.
    #[serde(default)]
    pub skill: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UpdateTrack {
    #[default]
    Stable,
    Nightly,
}

/// Settings shown in the Settings window (rows named as in the real app).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// Settings > General: Ctrl+Enter sends and Enter starts a new line.
    #[serde(default)]
    pub send_with_ctrl_enter: bool,
    /// Settings > General > Gemini: teammates do their jobs with the Gemini key.
    #[serde(default)]
    pub team_on_gemini: bool,
    /// None = "Bot color"; otherwise a tint index.
    pub accent: Option<usize>,
    /// "Follow System" or a language name; also the language Bots answer in.
    pub language: String,
    pub spell_check: bool,
    /// Settings → General → Reduce motion: characters stop wandering and
    /// following the pointer (working turns still show). Off by default.
    #[serde(default)]
    pub reduce_motion: bool,
    /// "" = System Default, otherwise a microphone's name.
    pub microphone: String,
    pub hardware_acceleration: bool,
    /// "" = Auto-detect (the computer's own time zone).
    pub time_zone: String,
    pub security_keys: bool,
    pub data_sharing: bool,
    pub execution: String,
    pub route_traffic: bool,
    pub approvals: String,
    pub always_ask: Vec<String>,
    pub allow_without_asking: Vec<String>,
    pub auto_updates: bool,
    pub update_track: UpdateTrack,
    pub account_name: String,
    /// Settings > General > Phone access (off until switched on).
    pub phone_access: bool,
    /// Settings > General > Phone access > Trust my Tailscale devices: your own
    /// devices on Tailscale get in without the pairing link (on unless turned off).
    #[serde(default = "yes")]
    pub trust_tailscale: bool,
    /// Settings > Computer > Apps your Bots may use: the Start menu names of
    /// the apps Control this PC may open. Empty until you switch some on.
    #[serde(default)]
    pub control_apps: Vec<String>,
    /// How careful Control this PC was last time ("look", "ask-risky",
    /// "ask-all", "dont-ask"); the dialog opens on it. "" = ask before risky.
    #[serde(default)]
    pub control_mode: String,
    /// An older version kept the AI key here; it's moved to the sign-in file on load.
    #[serde(rename = "api_key", skip_serializing)]
    pub legacy_api_key: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            send_with_ctrl_enter: false,
            team_on_gemini: false,
            accent: None,
            language: "Follow System".into(),
            spell_check: true,
            reduce_motion: false,
            microphone: String::new(),
            hardware_acceleration: true,
            time_zone: String::new(),
            security_keys: false,
            data_sharing: false,
            execution: "Always allow".into(),
            route_traffic: false,
            approvals: "Auto-review".into(),
            always_ask: Vec::new(),
            allow_without_asking: Vec::new(),
            auto_updates: true,
            update_track: UpdateTrack::Stable,
            account_name: default_account_name(),
            phone_access: false,
            trust_tailscale: true,
            control_apps: Vec::new(),
            control_mode: String::new(),
            legacy_api_key: String::new(),
        }
    }
}

/// How the side panel is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PanelMode {
    #[default]
    Hidden,
    Compact,
    Open,
}

impl PanelMode {
    /// What the panel button and Ctrl+B do, as in the original: the strip of
    /// faces opens into the full panel and back. (A panel hidden by an older
    /// version opens.)
    pub fn toggled(self) -> Self {
        match self {
            PanelMode::Open => PanelMode::Compact,
            PanelMode::Compact | PanelMode::Hidden => PanelMode::Open,
        }
    }
}

/// Window and panel layout remembered between launches.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Outer position and size: [x, y, w, h].
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub panel: PanelMode,
    pub panel_width: f32,
}

impl Default for Layout {
    fn default() -> Self {
        // The real app opens with the compact Bot rail.
        Self { window: None, maximized: false, panel: PanelMode::Compact, panel_width: 288.0 }
    }
}

/// The Bot's voice in calls and voice messages (info pane → Voice chat).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceChoice {
    /// An installed Windows voice; "" = the system's default.
    pub voice: String,
    pub speed: f32,
    /// "Auto-detect" or a language name.
    pub language: String,
}

impl Default for VoiceChoice {
    fn default() -> Self {
        Self { voice: String::new(), speed: 1.0, language: "Auto-detect".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VaultKind {
    Login,
    Payment,
    Contact,
}

/// A saved login, card or contact. Secrets are encrypted with Windows' own
/// per-user protection (DPAPI) and never shown in full.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VaultItem {
    pub id: u64,
    pub kind: VaultKind,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub secret: String,
}

fn default_account_name() -> String {
    std::env::var("USERNAME").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "You".into())
}

/// Counts shown in Settings → Usage & Billing (this week's).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub messages_sent: u64,
    pub replies: u64,
    pub files_sent: u64,
    pub call_seconds: u64,
    /// The week the counts are for, "YYYY-Www".
    pub month: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub version: u32,
    pub bots: Vec<Bot>,
    #[serde(default)]
    pub sections: Vec<Section>,
    pub chats: Vec<Chat>,
    pub current_chat: u64,
    #[serde(default)]
    pub settings: Settings,
    /// Memory shared by all your Bots.
    #[serde(default)]
    pub shared_memory: String,
    #[serde(default)]
    pub routines: Vec<Routine>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub layout: Layout,
    #[serde(default)]
    pub voice: VoiceChoice,
    #[serde(default)]
    pub vault: Vec<VaultItem>,
    #[serde(default)]
    pub suggestions_hidden: bool,
}

/// The mark each Control this PC step starts with in the chat.
pub const STEP_MARK: &str = "\u{203a} ";

/// A line Control this PC wrote about itself (its steps, on/off, approvals):
/// not something said, so not a preview in the side panel or search.
pub fn is_control_note(text: &str) -> bool {
    text.starts_with(STEP_MARK) || text.starts_with("Control this PC is ") || text.starts_with("Approved: ") || text.starts_with("Denied: ") || text.ends_with(" now uses ChatGPT.") || text.ends_with(" now uses Claude.") || text.ends_with(" now uses Gemini.") || (text.starts_with("Using the ") && text.ends_with(" skill in this chat.")) || (text.starts_with("Stopped using the ") && text.ends_with(" skill."))
}

/// Adds one Control this PC step to a chat. Steps in a row share one bubble
/// (a line each) instead of filling the chat with a bubble per click.
/// The most the shared memory holds (older facts go first when it's full).
const MEMORY_MAX: usize = 4000;

/// Adds a fact to the memory all Bots share, one a line; true if it was new.
pub fn remember(memory: &mut String, fact: &str) -> bool {
    let fact = fact.trim().trim_start_matches(['-', '\u{2022}', '*']).trim();
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>();
    if fact.is_empty() || memory.lines().any(|l| plain(l).contains(&plain(fact))) {
        return false;
    }
    if !memory.is_empty() && !memory.ends_with('\n') {
        memory.push('\n');
    }
    memory.push_str(&format!("- {fact}"));
    // Full: the oldest lines make room.
    while memory.len() > MEMORY_MAX {
        match memory.find('\n') {
            Some(i) => memory.replace_range(..=i, ""),
            None => break,
        }
    }
    true
}

/// Where a Bot's own lessons start inside what it's told it knows (see `App::persona`).
pub const LESSONS_MARK: &str = "\u{1}lessons\u{1}";

/// Adds a lesson to a Bot's own list (one a line, newest last, the oldest dropped past 3000 characters); true if new.
pub fn learn(lessons: &mut String, rule: &str) -> bool {
    let mut kept = std::mem::take(lessons);
    let new = remember(&mut kept, rule);
    while kept.len() > 3000 {
        match kept.find('\n') {
            Some(i) => kept.replace_range(..=i, ""),
            None => break,
        }
    }
    *lessons = kept;
    new
}

/// Takes out the facts that have these words in them; how many went.
pub fn forget(memory: &mut String, words: &str) -> usize {
    let w = words.trim().to_lowercase();
    if w.chars().count() < 3 {
        return 0;
    }
    let before = memory.lines().count();
    let kept: Vec<&str> = memory.lines().filter(|l| !l.to_lowercase().contains(&w)).collect();
    let gone = before - kept.len();
    if gone > 0 {
        *memory = kept.join("\n");
    }
    gone
}

/// True for a message that is only a list of computer steps ("› Scrolled down", "› Waited 1 s").
pub fn is_steps(m: &Message) -> bool {
    m.from == Sender::Bot && m.kind == MsgKind::Text && !m.text.is_empty() && m.text.lines().all(|l| l.starts_with(STEP_MARK))
}

/// Takes the old lists of computer steps out of every chat (they're no longer
/// put in); gives back how many were removed.
pub fn drop_steps(chats: &mut [Chat]) -> usize {
    let mut gone = 0;
    for c in chats {
        let before = c.messages.len();
        c.messages.retain(|m| !is_steps(m));
        gone += before - c.messages.len();
    }
    gone
}

pub fn msg(from: Sender, text: &str) -> Message {
    let at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    Message { from, text: text.to_string(), choices: Vec::new(), question: String::new(), multi: false, attachments: Vec::new(), kind: MsgKind::Text, at, reactions: Vec::new(), looked_up: String::new() }
}

/// Google Docs, Sheets and Slides named in a Bot's message, as (name, link), so Files can list them.
pub fn doc_links(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("https://docs.google.com/") {
        let url: String = text[at..].chars().take_while(|c| !c.is_whitespace() && !")]>\"'".contains(*c)).collect();
        let url = url.trim_end_matches(['.', ',', ';', ':', '!', '?']).to_string();
        let kind = match url.split('/').nth(3) {
            Some("document") => "Google Doc",
            Some("spreadsheets") => "Google Sheet",
            Some("presentation") => "Google Slides",
            _ => continue,
        };
        // Its title, when the words just before the link give it in bold.
        let before = &text[..at];
        let title = before.rfind("**").and_then(|end| before[..end].rfind("**").map(|start| (start, end))).filter(|(_, end)| before.len() - end < 40).map(|(start, end)| before[start + 2..end].trim());
        let name = match title {
            Some(t) if !t.is_empty() && !found.iter().any(|(n, _): &(String, String)| n.starts_with(t)) => format!("{t} ({kind})"),
            _ => kind.to_string(),
        };
        found.push((name, url));
    }
    found
}

/// What a Bot did (computer steps, approvals, failed routines) from its messages, newest first, as (when, what).
pub fn activity(messages: &[Message]) -> Vec<(String, String)> {
    let mut log: Vec<(String, String)> = Vec::new();
    for m in messages.iter().filter(|m| m.from == Sender::Bot) {
        if let Some(why) = m.text.strip_prefix("Sorry, my scheduled routine didn't run") {
            log.push((m.at.clone(), format!("Routine failed: {}", why.rsplit_once(": ").map_or(why, |(_, e)| e).trim())));
        } else if m.text.starts_with("Approved: ") || m.text.starts_with("Denied: ") {
            log.push((m.at.clone(), m.text.chars().take(200).collect()));
        } else {
            log.extend(m.text.lines().filter_map(|l| l.strip_prefix(STEP_MARK)).map(|l| (m.at.clone(), l.chars().take(200).collect())));
        }
    }
    log.reverse();
    log.sort_by(|a, b| b.0.cmp(&a.0));
    log
}

/// A voice call's words as (who, what they said), for reading back.
pub fn call_turns(m: &Message, bot: &str) -> Vec<(String, String)> {
    let MsgKind::Call { turns, .. } = &m.kind else { return Vec::new() };
    turns.iter().filter(|t| !t.text.trim().is_empty()).map(|t| (if t.who == Sender::User { "You".to_string() } else { bot.to_string() }, t.text.trim().to_string())).collect()
}

/// The Bot `by` places along the list from the current one, going round at the ends.
pub fn bot_step(ids: &[u64], current: u64, by: i64) -> Option<u64> {
    let n = ids.len() as i64;
    let at = ids.iter().position(|i| *i == current).map(|i| (i as i64 + by).rem_euclid(n.max(1))).unwrap_or(0);
    ids.get(at as usize).copied()
}

pub fn new_bot_value(id: u64, name: &str, tint: usize, about: &str) -> Bot {
    Bot {
        id,
        name: name.into(),
        tint,
        shape: 0,
        title: String::new(),
        about: about.into(),
        picture: None,
        memory: String::new(),
        notifications: true,
        section: None,
        instructions: String::new(),
        voice: String::new(),
        brain: String::new(),
        task: String::new(),
        task_state: String::new(),
        solo: false,
        hidden: false,
    }
}

impl Data {
    /// A fresh install: one Bot with an empty chat.
    pub fn fresh() -> Self {
        Self {
            version: DATA_VERSION,
            // The real main Bot, Dottie, is a magenta cloud.
            bots: vec![Bot { shape: 1, title: "Team manager".into(), ..new_bot_value(1, "Dottie", crate::theme::MAGENTA, "") }],
            sections: Vec::new(),
            chats: vec![Chat { id: 2, bot_id: 1, title: "New chat".into(), messages: Vec::new(), unread: false, skill: String::new() }],
            current_chat: 2,
            settings: Settings::default(),
            shared_memory: String::new(),
            routines: Vec::new(),
            usage: Usage::default(),
            layout: Layout::default(),
            voice: VoiceChoice::default(),
            vault: Vec::new(),
            suggestions_hidden: false,
        }
    }

    pub fn chat(&self, id: u64) -> Option<&Chat> {
        self.chats.iter().find(|c| c.id == id)
    }

    pub fn chat_mut(&mut self, id: u64) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|c| c.id == id)
    }

    pub fn bot(&self, id: u64) -> Option<&Bot> {
        self.bots.iter().find(|b| b.id == id)
    }

    pub fn bot_mut(&mut self, id: u64) -> Option<&mut Bot> {
        self.bots.iter_mut().find(|b| b.id == id)
    }

    pub fn current_bot(&self) -> Bot {
        self.chat(self.current_chat)
            .and_then(|c| self.bot(c.bot_id))
            .or_else(|| self.bots.first())
            .cloned()
            .unwrap_or_else(|| new_bot_value(0, "Bot", 0, ""))
    }

    pub fn next_id(&self) -> u64 {
        let ids = self
            .chats
            .iter()
            .map(|c| c.id)
            .chain(self.bots.iter().map(|b| b.id))
            .chain(self.routines.iter().map(|r| r.id))
            .chain(self.sections.iter().map(|s| s.id))
            .chain(self.vault.iter().map(|v| v.id));
        ids.max().unwrap_or(0) + 1
    }

    /// Starts an empty chat with a Bot and makes it the current one.
    pub fn new_chat(&mut self, bot_id: u64) -> u64 {
        let id = self.next_id();
        self.chats.insert(0, Chat { id, bot_id, title: "New chat".into(), messages: Vec::new(), unread: false, skill: String::new() });
        self.current_chat = id;
        id
    }

    pub fn new_bot(&mut self, name: &str, about: &str, tint: usize) -> u64 {
        let id = self.next_id();
        self.bots.push(new_bot_value(id, name, tint, about));
        self.new_chat(id);
        id
    }

    pub fn open_chat(&mut self, id: u64) {
        if let Some(c) = self.chat_mut(id) {
            c.unread = false;
            self.current_chat = id;
        }
    }

    pub fn bot_unread(&self, bot_id: u64) -> bool {
        self.chats.iter().any(|c| c.bot_id == bot_id && c.unread)
    }

    /// The last thing said in a Bot's newest chat, on one line (the grey line
    /// under a Bot's name in the side panel and in search). Empty if nothing yet.
    pub fn last_said(&self, bot_id: u64) -> String {
        let said = self.chats.iter().filter(|c| c.bot_id == bot_id).filter_map(|c| c.messages.iter().rev().find(|m| !m.text.trim().is_empty() && m.kind == MsgKind::Text && !is_control_note(&m.text))).next_back();
        said.map(|m| crate::markdown::plain(&m.text).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()).unwrap_or_default()
    }

    /// Removes a Bot with its chats and routines. The last Bot can't be deleted.
    pub fn delete_bot(&mut self, id: u64) -> bool {
        if self.bots.len() <= 1 {
            return false;
        }
        self.bots.retain(|b| b.id != id);
        self.chats.retain(|c| c.bot_id != id);
        self.routines.retain(|r| r.bot_id != id);
        if self.chat(self.current_chat).is_none() {
            let first = self.bots[0].id;
            match self.chats.iter().find(|c| c.bot_id == first).map(|c| c.id) {
                Some(c) => self.current_chat = c,
                None => {
                    self.new_chat(first);
                }
            }
        }
        true
    }

    pub fn add_section(&mut self, name: &str) -> u64 {
        let id = self.next_id();
        self.sections.push(Section { id, name: name.to_string(), collapsed: false });
        id
    }

    /// Deletes a section; its Bots go back to the top of the list.
    pub fn delete_section(&mut self, id: u64) {
        self.sections.retain(|s| s.id != id);
        for b in self.bots.iter_mut().filter(|b| b.section == Some(id)) {
            b.section = None;
        }
    }

    /// Counts for this week; a new week starts again from zero.
    pub fn count(&mut self, month: &str, f: impl FnOnce(&mut Usage)) {
        if self.usage.month != month {
            self.usage = Usage { month: month.to_string(), ..Default::default() };
        }
        f(&mut self.usage);
    }
}

/// How Bot Chat reaches its AI (Claude). Kept in account.json beside the
/// chats, except the Claude API key: that lives only in Windows Credential
/// Manager (keystore.rs) and is never written to this file.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Read once from an older account.json (then moved to Credential Manager);
    /// never written back.
    #[serde(skip_serializing)]
    pub api_key: String,
    pub endpoint: String,
    pub model: String,
    pub email: String,
    /// Who answers on voice calls: "chatgpt" (OpenAI) or "claude".
    pub voice_provider: String,
    /// The ChatGPT model for voice replies (Settings → General → ChatGPT (OpenAI)).
    pub voice_model: String,
    /// The OpenAI key, loaded from Credential Manager; never in this file.
    #[serde(skip)]
    pub openai_key: String,
    /// Which AI answers this one request (the Bot's `brain`); set just before asking.
    #[serde(skip)]
    pub chat_provider: String,
    /// Gmail is connected (Google sign-in), so the Bot may look things up; set just before asking.
    #[serde(skip)]
    pub gmail_on: bool,
    /// The skill in use in the chat being answered; set just before asking.
    #[serde(skip)]
    pub chat_skill: String,
    /// The Gemini key, loaded from Credential Manager; never in this file.
    #[serde(skip)]
    pub gemini_key: String,
    /// The Gemini model for Bots switched to Gemini (Settings > General > Gemini (Google)).
    #[serde(default = "gemini_model_default")]
    pub gemini_model: String,
    /// The Bots this one manages (only the primary Bot has a team); set just before asking.
    #[serde(skip)]
    pub team: Vec<crate::team::Mate>,
    /// This Bot's own name, for what its teammates are told; set just before asking.
    #[serde(skip)]
    pub manager: String,
    /// It manages the team (the primary Bot); the others can still ask each other for help.
    #[serde(skip)]
    pub leads: bool,
    /// Firefly (school homework) is connected, so the Bot may look at homework; set just before asking.
    #[serde(skip)]
    pub firefly_on: bool,
    /// The Bot may use Control this PC for a task (a chat reply, not on calls); set just before asking.
    #[serde(skip)]
    pub computer_on: bool,
    /// The reminders and routines set right now, one a line, for the Bot to know about; set just before asking.
    #[serde(skip)]
    pub reminders: String,
    /// How much has been used this week, for a Bot to answer "how much have I used?" (set just before asking).
    #[serde(skip)]
    pub usage_note: String,
}

/// The Gemini model used unless another is typed in Settings (the one in
/// Google's own example for this way of calling it, checked 15 Nov 2026).
pub const GEMINI_MODEL: &str = "gemini-4-hydrogen";
/// Gemini's address for requests written the Chat Completions way.
pub const GEMINI_API: &str = "https://generativelanguage.googleapis.com/v1beta/openai";

fn gemini_model_default() -> String {
    GEMINI_MODEL.into()
}

impl Default for Account {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            endpoint: CLAUDE_API.into(),
            model: DEFAULT_MODEL.into(),
            email: String::new(),
            voice_provider: VOICE_CHATGPT.into(),
            voice_model: OPENAI_VOICE_MODEL.into(),
            openai_key: String::new(),
            chat_provider: String::new(),
            gmail_on: false,
            chat_skill: String::new(),
            gemini_key: String::new(),
            gemini_model: GEMINI_MODEL.into(),
            team: Vec::new(),
            manager: String::new(),
            leads: false,
            firefly_on: false,
            computer_on: false,
            reminders: String::new(),
            usage_note: String::new(),
        }
    }
}

/// The Anthropic API (the Messages endpoint is `{this}/messages`).
pub const CLAUDE_API: &str = "https://api.oneprovider.dev/v1";
/// The account's main AI speaks the Chat Completions way at this address ("compat:https://…"): OpenAI,
/// xAI, OpenRouter, Groq, Mistral, DeepSeek and the like, with the key saved in Credential Manager.
pub const COMPAT_PREFIX: &str = "compat:";
/// Companies whose keys work this way: (name, address, words that pick a good chat model).
pub const COMPAT_PROVIDERS: [(&str, &str, &[&str]); 6] = [
    ("OpenAI (ChatGPT API)", "https://api.openai.com/v1", &["gpt-5-mini", "mini", "gpt-4o", "gpt"]),
    ("xAI (Grok API)", "https://api.x.ai/v1", &["fast", "mini", "grok"]),
    ("OpenRouter", "https://openrouter.ai/api/v1", &["openrouter/auto", "auto"]),
    ("Groq", "https://api.groq.com/openai/v1", &["llama-3.3-70b", "70b", "llama"]),
    ("Mistral", "https://api.mistral.ai/v1", &["mistral-small-latest", "small", "mistral"]),
    ("DeepSeek", "https://api.deepseek.com/v1", &["deepseek-chat", "chat"]),
];
/// The account's main AI is Gemini (a Google AI Studio key), marked in place of an address.
pub const GEMINI_MAIN: &str = "gemini";
/// Ollama on this PC, which answers the same Messages API.
pub const LOCAL_API: &str = "http://localhost:11434/v1";
/// A current Claude model (fast, good for chat); change it in account.json.
pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";

/// OpenAI, for voice: Chat Completions for the replies, the speech endpoint for
/// the spoken voice. Model names checked on OpenAI's models pages (Nov 2026).
pub const OPENAI_API: &str = "http://127.0.0.1:8899/openai/v1";
/// GPT-6 Luna: OpenAI's fast, low-cost model (supports v1/chat/completions).
pub const OPENAI_VOICE_MODEL: &str = "grok-4.7";
/// Text to speech (v1/audio/speech).
pub const OPENAI_SPEECH_MODEL: &str = "grok-tts";
/// Speech to text (v1/audio/transcriptions). OpenAI recommends gpt-transcribe;
/// whisper-1 and the gpt-4o transcribe models shut down on 26 Feb 2027.
pub const OPENAI_STT_MODEL: &str = "grok-stt";
/// One of the built-in voices OpenAI recommends for quality.
pub const OPENAI_SPEECH_VOICE: &str = "eve";
pub const VOICE_CHATGPT: &str = "chatgpt";
pub const VOICE_CLAUDE: &str = "claude";

impl Account {
    /// Signed in = an account name or email was given.
    pub fn signed_in(&self) -> bool {
        !self.email.trim().is_empty()
    }

    /// Voice calls go to ChatGPT unless Settings says Claude.
    pub fn voice_uses_chatgpt(&self) -> bool {
        self.voice_provider != VOICE_CLAUDE
    }

    pub fn is_local(&self) -> bool {
        self.endpoint.contains("localhost") || self.endpoint.contains("127.0.0.1")
    }

    /// Points older settings (local AI, or another provider such as api.x.ai)\r
    /// at Claude: replies only speak the Anthropic Messages API.
    pub fn use_claude(&mut self) {
        // A local AI (Ollama) keeps its own address and model.
        if self.is_local() || self.endpoint == GEMINI_MAIN || self.endpoint.starts_with(COMPAT_PREFIX) {
            return;
        }
        if self.endpoint.trim_end_matches('/') == "https://api.anthropic.com/v1" || (!self.endpoint.contains("anthropic.com") && !self.endpoint.contains("oneprovider.dev")) {
            self.endpoint = CLAUDE_API.into();
        }
        if !self.model.starts_with("claude") {
            self.model = DEFAULT_MODEL.into();
        }
    }
}

pub fn app_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("BotChat"))
}

pub fn load_account() -> Account {
    app_dir()
        .and_then(|d| std::fs::read_to_string(d.join("account.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_account(a: &Account) -> Result<(), String> {
    let dir = app_dir().ok_or("no folder to save in")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(a).map_err(|e| e.to_string())?;
    write_safely(&dir.join("account.json"), &text)
}

/// Saves without ever leaving a half-written file: the new copy is written
/// next to it first, the last good copy is kept as `<name>.bak`, then the new
/// one takes its place. A crash or power cut mid-save loses nothing.
pub fn write_safely(path: &std::path::Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension("json.new");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let _ = std::fs::rename(path, path.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn data_path() -> Option<PathBuf> {
    Some(app_dir()?.join("data.json"))
}

/// The Bots this download came with (instructions and memory, no chat history).
const BOT_BUNDLE: &str = include_str!("bots_bundle.json");

pub fn load() -> Data {
    let d = match data_path() {
        Some(path) => load_from(&path),
        None => Data::fresh(),
    };
    // A PC that has only the starter Bots gets the whole set on its first start.
    if d.bots.len() <= 3 {
        if let Ok(bundle) = serde_json::from_str::<Data>(BOT_BUNDLE) {
            if bundle.bots.len() > d.bots.len() {
                return bundle;
            }
        }
    }
    d
}

/// Loads the saved Bots, chats and memory. If the file is damaged, the last
/// good copy (`data.json.bak`) is used; if that's damaged too, the bad file is
/// kept aside (`data.damaged-<time>.json`) so the next save can't wipe it.
pub fn load_from(path: &std::path::Path) -> Data {
    if let Some(d) = parse_data(path) {
        return d;
    }
    let bak = path.with_extension("json.bak");
    if let Some(d) = parse_data(&bak) {
        eprintln!("The saved chats were damaged; using the last good copy.");
        return d;
    }
    if path.exists() {
        let aside = path.with_extension(format!("damaged-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let _ = std::fs::copy(path, aside);
    }
    Data::fresh()
}

fn parse_data(path: &std::path::Path) -> Option<Data> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(match serde_json::from_str::<Data>(&text) {
        Ok(mut d) if d.version == 2 && !d.bots.is_empty() && !d.chats.is_empty() => {
            // Version 2 used the old 9-colour list.
            for b in d.bots.iter_mut() {
                b.tint = crate::theme::OLD_TINT_TO_NEW[b.tint % 9];
            }
            d.version = DATA_VERSION;
            d.layout.panel = PanelMode::Compact;
            d
        }
        Ok(mut d) if d.version >= DATA_VERSION && !d.bots.is_empty() && !d.chats.is_empty() => {
            // The side panel's width before it was measured on the original.
            if d.layout.panel_width == 280.0 {
                d.layout.panel_width = 288.0;
            }
            d
        }
        Ok(_) => Data::fresh(),
        Err(e) => {
            eprintln!("Couldn't read saved chats ({e}).");
            return None;
        }
    })
}

pub fn save(data: &Data) -> Result<(), String> {
    let path = data_path().ok_or("no folder to save in")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    write_safely(&path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_saves_never_wipe_memory() {
        let dir = std::env::temp_dir().join(format!("botchat-save-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.json");
        let mut d = Data::fresh();
        d.bots[0].memory = "Max likes short answers".into();
        let text = serde_json::to_string_pretty(&d).unwrap();
        write_safely(&path, &text).unwrap();
        write_safely(&path, &text).unwrap(); // second save keeps the first as .bak
        assert!(path.with_extension("json.bak").exists());
        // Main copy damaged: the last good copy is used.
        std::fs::write(&path, "{ half wri").unwrap();
        assert_eq!(load_from(&path).bots[0].memory, "Max likes short answers");
        // Both damaged: starts fresh, but the damaged file is kept aside.
        std::fs::write(path.with_extension("json.bak"), "nope").unwrap();
        let _ = load_from(&path);
        let kept = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().contains("damaged-"));
        assert!(kept);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_panel_button_swaps_the_strip_and_the_full_panel() {
        // As in the original: Ctrl+B never hides the Bots altogether.
        assert_eq!(PanelMode::Compact.toggled(), PanelMode::Open);
        assert_eq!(PanelMode::Open.toggled(), PanelMode::Compact);
        assert_eq!(PanelMode::Hidden.toggled(), PanelMode::Open);
    }

    #[test]
    fn a_bots_row_shows_the_last_thing_said() {
        let mut d = Data::fresh();
        let bot = d.bots[0].id;
        assert_eq!(d.last_said(bot), "", "nothing said yet");
        let chat = d.current_chat;
        d.chat_mut(chat).unwrap().messages.push(msg(Sender::User, "Hello"));
        d.chat_mut(chat).unwrap().messages.push(msg(Sender::Bot, "Hi **Max**,\ngood to meet you."));
        d.chat_mut(chat).unwrap().messages.push(msg(Sender::Bot, "  "));
        assert_eq!(d.last_said(bot), "Hi Max, good to meet you.");
        // What Control this PC writes about itself isn't something said.
        let ms = &mut d.chat_mut(chat).unwrap().messages;
        ms.push(msg(Sender::Bot, "Control this PC is on (Don't ask)."));
        ms.push(msg(Sender::Bot, "\u{203a} Opened Calculator\n\u{203a} Took a screenshot"));
        ms.push(msg(Sender::Bot, "Control this PC is off."));
        assert_eq!(d.last_said(bot), "Hi Max, good to meet you.");
        assert_eq!(d.last_said(bot + 999), "");
    }

    #[test]
    fn old_lists_of_computer_steps_are_taken_out_of_chats() {
        let mut d = Data::fresh();
        let chat = d.current_chat;
        let ms = &mut d.chat_mut(chat).unwrap().messages;
        ms.push(msg(Sender::User, "\u{203a} looks like a step, but I typed it"));
        ms.push(msg(Sender::Bot, "\u{203a} Scrolled down in Google Chrome\n\u{203a} Waited 1 s\n\u{203a} Took a screenshot"));
        ms.push(msg(Sender::Bot, "I read the dashboard.\n\u{203a} not only steps"));
        ms.push(msg(Sender::Bot, "\u{203a} Took a screenshot"));
        let n = d.chat_mut(chat).unwrap().messages.len();
        assert_eq!(drop_steps(&mut d.chats), 2);
        let left = &d.chat_mut(chat).unwrap().messages;
        assert_eq!(left.len(), n - 2);
        assert!(left.iter().any(|m| m.text.starts_with("I read the dashboard.")) && left.iter().any(|m| m.from == Sender::User));
        assert_eq!(drop_steps(&mut d.chats), 0);
    }

    #[test]
    fn fresh_start_has_one_empty_bot() {
        let d = Data::fresh();
        assert_eq!(d.bots.len(), 1);
        assert!(d.chat(d.current_chat).unwrap().messages.is_empty());
    }

    #[test]
    fn deleting_a_bot_removes_its_chats_but_keeps_the_last_bot() {
        let mut d = Data::fresh();
        let b = d.new_bot("Two", "", 1);
        assert!(d.delete_bot(b));
        assert!(d.chats.iter().all(|c| c.bot_id != b));
        assert!(d.chat(d.current_chat).is_some());
        assert!(!d.delete_bot(d.bots[0].id));
    }

    #[test]
    fn deleting_a_section_frees_its_bots() {
        let mut d = Data::fresh();
        let s = d.add_section("Work");
        d.bots[0].section = Some(s);
        d.delete_section(s);
        assert_eq!(d.bots[0].section, None);
    }

    #[test]
    fn old_saves_without_version_start_fresh() {
        let json = r#"{"bots":[{"id":1,"name":"Scout","color":[1,2,3]}],"chats":[{"id":2,"bot_id":1,"title":"x","messages":[]}],"current_chat":2}"#;
        let d: Data = serde_json::from_str(json).unwrap();
        assert!(d.version < DATA_VERSION);
    }
}

#[cfg(test)]
mod voice_account_tests {
    use super::*;

    #[test]
    fn keys_move_between_bots() {
        let ids = [10, 20, 30];
        assert_eq!(bot_step(&ids, 10, 1), Some(20));
        assert_eq!(bot_step(&ids, 30, 1), Some(10), "round to the start");
        assert_eq!(bot_step(&ids, 10, -1), Some(30));
        assert_eq!(bot_step(&ids, 99, 1), Some(10), "not in the list: the first");
        assert_eq!(bot_step(&[], 10, 1), None);
        assert!(!Settings::default().send_with_ctrl_enter, "Enter sends unless you change it");
    }

    #[test]
    fn the_activity_log_lists_what_a_bot_did_newest_first() {
        let at = |t: &str, text: &str| Message { at: t.into(), ..msg(Sender::Bot, text) };
        let messages = vec![
            at("2026-12-01 08:00", &format!("{STEP_MARK}Opened the Firefly page\n{STEP_MARK}Read the homework list")),
            at("2026-12-01 08:01", "Here's your homework."),
            at("2026-12-02 09:00", "Approved: Press return in Google Chrome."),
            at("2026-12-03 16:30", "Sorry, my scheduled routine didn't run: no internet"),
        ];
        let log = activity(&messages);
        assert_eq!(log[0], ("2026-12-03 16:30".to_string(), "Routine failed: no internet".to_string()));
        assert_eq!(log[1].1, "Approved: Press return in Google Chrome.");
        assert_eq!(log[2].1, "Read the homework list");
        assert_eq!(log[3], ("2026-12-01 08:00".to_string(), "Opened the Firefly page".to_string()));
        assert_eq!(log.len(), 4, "ordinary replies aren't activity");
    }

    #[test]
    fn google_documents_a_bot_made_are_listed_as_files() {
        let said = "I've updated your document **Homework To Do** (same link): https://docs.google.com/document/d/abc123/edit and the sheet https://docs.google.com/spreadsheets/d/xyz9/edit. Not this: https://docs.google.com.evil.test/document/d/q";
        assert_eq!(doc_links(said), vec![("Homework To Do (Google Doc)".to_string(), "https://docs.google.com/document/d/abc123/edit".to_string()), ("Google Sheet".to_string(), "https://docs.google.com/spreadsheets/d/xyz9/edit".to_string())]);
        assert!(doc_links("no links here").is_empty());
    }

    #[test]
    fn a_calls_transcript_has_both_sides() {
        let turns = vec![Turn { who: Sender::User, text: "Hey Dottie.".into(), at: "19:09:00".into() }, Turn { who: Sender::Bot, text: "Hey, how's it going?".into(), at: "19:09:02".into() }, Turn { who: Sender::Bot, text: "  ".into(), at: "19:09:03".into() }];
        let m = Message { kind: MsgKind::Call { secs: 11, turns, title: String::new(), rating: None }, ..msg(Sender::User, "Hey Dottie. 00:11") };
        assert_eq!(call_turns(&m, "Dottie"), vec![("You".to_string(), "Hey Dottie.".to_string()), ("Dottie".to_string(), "Hey, how's it going?".to_string())]);
        assert!(call_turns(&msg(Sender::User, "hi"), "Dottie").is_empty());
    }

    #[test]
    fn older_account_files_load_with_voice_defaults_and_keys_stay_out() {
        let a: Account = serde_json::from_str(r#"{"endpoint":"https://api.anthropic.com/v1","model":"claude-sonnet-5-5","email":""}"#).unwrap();
        assert_eq!(a.voice_provider, VOICE_CHATGPT);
        assert_eq!(a.voice_model, OPENAI_VOICE_MODEL);
        assert!(a.voice_uses_chatgpt());
        let mut b = a.clone();
        b.openai_key = "sk-placeholder-not-a-key".into();
        b.api_key = "sk-ant-placeholder-not-a-key".into();
        let text = serde_json::to_string(&b).unwrap();
        assert!(!text.contains("placeholder"), "no key in account.json");
        assert!(text.contains("voice_provider") && text.contains("voice_model"));
    }
}
