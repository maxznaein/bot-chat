//! The app's state and what happens when you click, send, talk or get a reply.

use crate::images::{Images, PickFor, Picker};
use crate::model::{self, Account, Attachment, Data, MsgKind, PanelMode, Repeat, Routine, Sender, ThemeChoice, Turn};
use crate::reply::{self, Event, Pending, Persona};
use crate::voice::{self, Helper, Player, VoiceEvent};
use crate::{chat_view, control, info_pane, keystore, overlays, routines, search, settings_view, sidebar, theme};
use egui::{Key, KeyboardShortcut, Modifiers, Rect, Ui};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCREENSHOT_AFTER_FRAMES: u32 = 120;
const NOTICE_SECONDS: f64 = 5.0;
const ROUTINE_CHECK_SECONDS: f64 = 20.0;
/// How often a routine's watch looks at what it watches.
/// A routine being done: waiting for the Bot's answer, or (no `rx`) for its next try.
struct RoutineJob {
    chat_id: u64,
    routine_id: u64,
    bot_id: u64,
    said: String,
    tries: u32,
    retry_at: f64,
    rx: Option<Receiver<Result<String, String>>>,
}

/// A Bot's files for the phone, newest first: what was attached (pictures and videos with
/// an address to show them from) and the Google documents it linked to.
fn files_of(data: &model::Data, bot_id: u64) -> Vec<serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for chat in data.chats.iter().filter(|x| x.bot_id == bot_id) {
        for (mi, m) in chat.messages.iter().enumerate() {
            for (ai, a) in m.attachments.iter().enumerate() {
                if reply::is_video_frame(&a.name) {
                    continue;
                }
                let url = (crate::phone::media_kind(&a.name) != "file").then(|| format!("/api/att/{}/{mi}/{ai}", chat.id));
                out.push(serde_json::json!({ "name": a.name, "image": a.image, "bytes": a.bytes, "at": m.at, "url": url }));
            }
            if m.from == Sender::Bot {
                for (name, link) in model::doc_links(&m.text) {
                    out.push(serde_json::json!({ "name": name, "bytes": 0, "at": m.at, "link": link }));
                }
            }
        }
    }
    out.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    out.retain(|f| f["link"].as_str().is_none_or(|l| seen.insert(l.to_string())));
    out.truncate(60);
    out
}

const WATCH_SECONDS: f64 = 600.0;
static PROF_CHAT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROF_SIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const LAYOUT_SAVE_SECONDS: f64 = 2.0;
/// How long to wait before asking the AI again after it couldn't be reached.
const RETRY_SECONDS: f64 = 8.0;
/// How loud the microphone must be to count as the person talking over the Bot.
const BARGE_IN_LEVEL: f32 = 0.3;
/// The compact side panel: a strip of large Bot faces (real app, viewed 2026-11-14).
pub const COMPACT_WIDTH: f32 = 96.0;

// The real app's shortcuts (index.eager-app.js hotkeys), plus Ctrl+Shift+I for the info pane.
/// Every keyboard shortcut, for Ctrl+/ and the account menu.
pub const SHORTCUT_LIST: &str = "Ctrl+K search · Ctrl+N new Bot · Ctrl+1 to 9 go to a Bot · Alt+Up/Down or Ctrl+Tab switch Bots · Ctrl+B side panel · Ctrl+I message box · Ctrl+D dictate · Ctrl+Shift+U unread · Ctrl+Shift+M apps and skills · Ctrl+Shift+I Bot info · Ctrl+, Settings · F11 full screen";
const SHORTCUT_SETTINGS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
const SHORTCUT_INFO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::I);
const SHORTCUT_SIDEBAR: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::B);
/// Search (Bots, chats, settings), as on the original.
const SHORTCUT_SEARCH: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);
const SHORTCUT_NEW_BOT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const SHORTCUT_FOCUS_INPUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::I);
const SHORTCUT_DICTATE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);

pub struct ScreenshotJob {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<Mutex<Option<Result<(), String>>>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    General,
    Computer,
    Permissions,
    Vault,
    Usage,
    Updates,
}

/// The Settings window's state; settings themselves save as you change them.
pub struct SettingsWin {
    pub tab: SettingsTab,
    /// A row to scroll to and briefly highlight, and when that started.
    pub highlight: Option<(&'static str, f64)>,
    pub confirm_update: bool,
    pub checking_since: Option<f64>,
    pub update_note: Option<String>,
    pub new_rule: Option<(bool, String)>,
    pub vault_tab: usize,
    pub vault_search: String,
}

impl SettingsWin {
    pub fn at(tab: SettingsTab, row: Option<&'static str>, now: f64) -> Self {
        Self {
            tab,
            highlight: row.map(|r| (r, now)),
            confirm_update: false,
            checking_since: None,
            update_note: None,
            new_rule: None,
            vault_tab: 0,
            vault_search: String::new(),
        }
    }
}

/// The Create New Bot dialog, or the same editor for an existing Bot
/// ("Edit Bot avatar"): name, character shape, colour and picture.
/// A Bot's suggestion card is marked in its question, and answered with these.
const SUGGEST_MARK: &str = "\u{2}suggest\u{2}";
const SUGGEST_YES: &str = "Update";
/// How a card for a drafted Slack or Teams message starts.
const DRAFT_FOR: &str = "Draft for ";
const TOOL_CARD: &str = "Tool: ";
const TOOL_RUNNING: &str = "Running it\u{2026}";
const SUGGEST_NO: &str = "Not now";

pub struct NewBotDraft {
    pub name: String,
    /// Its role in the team ("Researcher"), shown under its name.
    pub title: String,
    /// Its current task.
    pub task: String,
    pub about: String,
    pub tint: usize,
    pub shape: usize,
    pub picture: Option<String>,
    pub notifications: bool,
    /// Some(id) when editing that Bot.
    pub editing: Option<u64>,
}

pub struct RoutineDraft {
    pub what: String,
    pub time: String,
    pub repeat: Repeat,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct SignInDraft {
    pub email: String,
    pub error: Option<String>,
    /// The first-run welcome (create your account and choose your AI), not just "Sign in".
    pub welcome: bool,
    pub name: String,
    pub key: String,
    /// Local AI on this PC (Ollama) instead of an API key.
    pub local: bool,
    /// A free Google AI Studio (Gemini) key instead.
    pub google: bool,
    /// Another company's key (index into COMPAT_PROVIDERS), instead.
    pub other: Option<usize>,
    /// Chat models found in Ollama (None = not looked yet).
    pub models: Option<Vec<String>>,
    pub model: String,
}

pub struct VaultDraft {
    pub kind: model::VaultKind,
    pub title: String,
    pub detail: String,
    pub secret: String,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Confirm {
    DeleteBots(Vec<u64>),
    DeleteSection(u64),
    ResetComputer,
    SignOut,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InfoPage {
    Activity,
    Library,
}

pub struct SearchState {
    pub query: String,
    pub selected: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    None,
    Plus,
    Account,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoticeGo {
    Settings(SettingsTab, &'static str),
    Retry,
}

/// A short message above the message box, optionally with a link or Retry.
pub struct Notice {
    pub text: String,
    pub action: Option<(String, NoticeGo)>,
    pub until: f64,
}

pub struct Dictation {
    pub helper: Helper,
    pub level: f32,
    pub partial: String,
    pub ready: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallPhase {
    Connecting,
    Listening,
    Thinking,
    Speaking,
}

/// One line in %APPDATA%\BotChat\desk-call.log about a call on this PC:
/// steps and timings only, never the words said.
/// Failed replies, for looking into (reply-errors.log in Bot Chat's folder; kept small).
pub fn reply_log(line: &str) {
    let Some(dir) = model::app_dir() else { return };
    let path = dir.join("reply-errors.log");
    if std::fs::metadata(&path).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = std::io::Write::write_all(&mut f, format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), line).as_bytes());
    }
}

fn desk_log(line: &str) {
    let Some(dir) = model::app_dir() else { return };
    let path = dir.join("desk-call.log");
    if std::fs::metadata(&path).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = std::io::Write::write_all(&mut f, format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), line).as_bytes());
    }
}

pub struct Call {
    pub bot_id: u64,
    pub chat_id: u64,
    pub started: f64,
    pub helper: Helper,
    pub muted: bool,
    pub phase: CallPhase,
    pub level: f32,
    pub heard: String,
    pub turns: Vec<Turn>,
    answer: Option<Receiver<Result<String, String>>>,
    /// OpenAI's spoken voice for the last answer, on its way (a WAV path).
    speech: Option<Receiver<Result<String, String>>>,
    /// That voice playing.
    speaker: Option<Player>,
    /// OpenAI listening: the microphone recorder (None = Windows speech listens).
    recorder: Option<crate::listen::Recorder>,
    /// An utterance being turned into text.
    transcribing: Option<Receiver<Result<String, String>>>,
    /// Said once at the start of the call (e.g. which listening is in use).
    pub note: String,
    /// The reply is being read aloud as it's written (`speech` already has its parts).
    live: bool,
    /// Who is answering now (the Bot you called, or one brought onto the call).
    pub answering: u64,
}

impl Call {
    pub fn seconds(&self, now: f64) -> u32 {
        (now - self.started).max(0.0) as u32
    }
}

/// A reply streaming into a chat: which message it's filling.
/// How much of what a Bot looked up is kept with its answer.
const LOOKED_UP_MAX: usize = 3000;

struct Streaming {
    pending: Pending,
    msg_index: Option<usize>,
    text: String,
    /// What the Bot really looked up for this answer (kept with it, unseen).
    looked_up: String,
    /// Teammates doing jobs for this answer.
    asking: Vec<u64>,
    /// On a call: (the Bot you called, the Bot answering).
    on_call: Option<(u64, u64)>,
    /// A task the Bot handed to Control this PC, started once its reply is in.
    computer: Option<String>,
    /// What the Bot is doing right now ("Checking the forecast"), for its working line.
    status: Option<&'static str>,
    /// Pictures to show with the answer (a weather card).
    pictures: Vec<PathBuf>,
    /// A picture to make in Gemini on this PC once the reply is in (what to draw).
    picture_job: Option<String>,
}

/// A plan a Bot left a call to carry out, being worked on.
struct PlanJob {
    bot: u64,
    host: u64,
    host_chat: u64,
    plan: String,
    rx: Receiver<Result<String, String>>,
}

pub struct BotApp {
    pub data: Data,
    pub account: Account,
    pub draft: String,
    pub draft_files: Vec<Attachment>,
    pub info_open: bool,
    pub info_page: InfoPage,
    pub settings: Option<SettingsWin>,
    pub new_bot: Option<NewBotDraft>,
    pub confirm: Option<Confirm>,
    pub new_section_name: Option<String>,
    pub search: Option<SearchState>,
    pub new_routine: Option<RoutineDraft>,
    pub sign_in: Option<SignInDraft>,
    /// The one-time "Claude API key" dialog.
    pub key_prompt: Option<keystore::KeyDraft>,
    /// A chat waiting for a reply until a key is saved.
    pub key_retry: Option<u64>,
    /// The ChatGPT (OpenAI) key being pasted in Settings (masked; never shown).
    pub openai_draft: Option<String>,
    /// A problem with the pasted ChatGPT key, shown on its card.
    pub openai_note: Option<String>,
    /// Settings > Gemini (Google): the key being pasted, and a note under the card.
    /// Settings > Gmail: the Client ID and secret being typed, a sign-in in
    /// progress (waiting for the browser), and a note under the card.
    pub google_draft: Option<(String, String)>,
    pub google_job: Option<Receiver<Result<crate::google::Saved, String>>>,
    pub google_note: Option<String>,
    /// Firefly (school homework): the address typed, the sign-in under way, and what it last said.
    pub firefly_draft: Option<String>,
    pub firefly_job: Option<Receiver<Result<crate::firefly::Saved, String>>>,
    pub firefly_note: Option<String>,
    /// What Upload skill last did, shown under the Skills card in Settings.
    pub skill_notice: Option<String>,
    /// Skills being fetched from GitHub: (chat, what to say when done).
    skill_jobs: Vec<(u64, Receiver<String>)>,
    pub gemini_draft: Option<String>,
    pub gemini_note: Option<String>,
    /// Voice messages being spoken by OpenAI: (WAV path, result).
    openai_memos: Vec<(String, Receiver<Result<String, String>>)>,
    /// Control this PC (None = off, the default every session).
    pub control: Option<control::Session>,
    /// The live screen of a Bot's own computer while it works on it.
    pub vview: Option<crate::vview::VView>,
    /// The "Control this PC" confirm dialog, with the chosen allowlist.
    pub control_confirm: Option<control::Mode>,
    /// A picture being made in Gemini on this PC: (the chat it's for, when it started). When
    /// the computer task ends, the picture it downloaded is put in that chat.
    /// Once the task has ended, the third part is how long to keep waiting for the download.
    pub picture_watch: Option<(u64, std::time::SystemTime, Option<std::time::Instant>)>,
    /// Where the info pane's face and the New Bot preview were last drawn
    /// (drop a picture there to use it as the Bot's face).
    pub face_drop: Option<Rect>,
    pub preview_drop: Option<Rect>,
    paste_held: bool,
    paste_after: u8,
    pasted_image_at: f64,
    pub import_memory: Option<String>,
    pub vault_draft: Option<VaultDraft>,
    pub computer_view: bool,
    /// The Connect Apps window (the grid button), when open.
    pub connect: Option<crate::connect::State>,
    pub menu: Menu,
    pub menu_anchor: Rect,
    pub picker: Option<Picker>,
    pub images: Images,
    pub notice: Option<Notice>,
    pub selected_bots: BTreeSet<u64>,
    pub anchor_bot: Option<u64>,
    pub dictation: Option<Dictation>,
    pub call: Option<Call>,
    pub player: Option<Player>,
    pub devices: Option<(Vec<String>, Vec<String>)>,
    devices_rx: Option<Receiver<(Vec<String>, Vec<String>)>>,
    pub share_copied_until: f64,
    pub focus_composer: bool,
    pub screenshot: Option<ScreenshotJob>,
    pub frames: u32,
    pub scroll_to_bottom: bool,
    pub persist: bool,
    streaming: Option<Streaming>,
    pub phone: Option<crate::phone::Server>,
    pub phone_link: String,
    pub phone_error: Option<String>,
    /// Tailscale trouble shown under the phone link (None when signed in).
    pub phone_note: Option<String>,
    phone_token: String,
    phone_reach: Option<Receiver<crate::phone::Reach>>,
    phone_reach_at: f64,
    phone_icon: (String, Vec<u8>),
    phone_queue: std::collections::VecDeque<(u64, String, bool)>,
    /// Pictures and files the phone sent ahead, waiting for its next message to that chat.
    phone_files: std::collections::HashMap<u64, Vec<PathBuf>>,
    /// The next message sent was said on a live call from the phone.
    next_is_call: bool,
    phone_published: f64,
    /// What the phone was last sent, in brief, and when everything was last sent in full.
    phone_fp: u64,
    phone_full_at: f64,
    ai_rx: Option<Receiver<Result<String, String>>>,
    retry_chat: Option<u64>,
    /// Why the last reply failed (chat id, plain line with the HTTP status),
    /// shown in grey under the message with a Retry.
    pub reply_error: Option<(u64, String)>,
    retry_at: f64,
    memo_maker: Option<Helper>,
    memo_jobs: HashMap<String, (u64, String)>,
    notifier: Option<Helper>,
    routine_jobs: Vec<RoutineJob>,
    /// The last computer job a call asked for: (chat, job, when).
    recent_computer: Option<(u64, String, std::time::Instant)>,
    /// When the window last had your attention, and when updates are next looked at (egui seconds).
    last_here: f64,
    next_update_look: f64,
    /// Watches looking right now (routine id), and when each last looked.
    watch_jobs: Vec<(u64, Receiver<Result<String, String>>)>,
    watch_checked: std::collections::HashMap<u64, f64>,
    /// Calls with Bots brought onto them, by chat.
    groups: std::collections::HashMap<u64, crate::group::Group>,
    /// Plans Bots left a call to carry out.
    plan_jobs: Vec<PlanJob>,
    /// A meeting being listened to, when "stop" was said, and the notes being written.
    meeting: Option<crate::meeting::Meeting>,
    meeting_stop: Option<std::time::Instant>,
    meeting_summary: Option<(u64, u64, String, Receiver<Result<String, String>>)>,
    /// Watching for a meeting on this PC: when last looked, whether the note-taker has offered to
    /// listen to this one, whether the meeting being listened to had its window seen, and since
    /// when no meeting window has been open.
    /// A question asked while a meeting is being listened to, waiting for the newest words.
    meeting_question: Option<(u64, String, std::time::Instant)>,
    meeting_answering: bool,
    /// "Stop" said while a question was still waiting to be answered (chat, their words).
    meeting_stop_wanted: Option<(u64, String)>,
    meet_checked: std::time::Instant,
    meet_offered: bool,
    meet_window_seen: bool,
    meet_gone: Option<std::time::Instant>,
    applied_dark: Option<bool>,
    last_routine_check: f64,
    layout_dirty_since: Option<f64>,
}

fn week_now() -> String {
    routines::now_local().format("%G-W%V").to_string()
}

fn clock_now() -> String {
    routines::now_local().format("%H:%M:%S").to_string()
}

impl BotApp {
    pub fn new(cc: &eframe::CreationContext<'_>, data: Data, screenshot: Option<PathBuf>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let persist = screenshot.is_none();
        let mut account = if persist { model::load_account() } else { Account::default() };
        let mut data = data;
        // One-off reminders whose day has gone, and that have run, are finished with.
        {
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            data.routines.retain(|r| !matches!(&r.repeat, model::Repeat::Once(day) if day.as_str() < today.as_str() && !r.last_run.is_empty()));
        }
        // Lists of computer steps from before they were hidden are cleared out once.
        model::drop_steps(&mut data.chats);
        account.use_claude();
        if persist {
            // Keys kept in files by older versions move to Credential Manager
            // (Claude keys only) and are dropped from the files.
            let old = [std::mem::take(&mut account.api_key), std::mem::take(&mut data.settings.legacy_api_key)];
            // Speech-to-text (whisper) shipped in a folder beside the app is set up once, for the meeting note-taker.
            if crate::stt::model().is_none() {
                if let (Some(src), Some(dst)) = (std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("whisper"))), model::app_dir().map(|d| d.join("whisper"))) {
                    if src.is_dir() {
                        let _ = copy_dir(&src, &dst);
                    }
                }
            }
            // A shared copy built with the owner's key uses it, so nobody has to paste a key.
            if let Some(k) = option_env!("BOTCHAT_SHARED_KEY").map(str::trim).filter(|k| keystore::check(k).is_ok()) {
                if keystore::load().as_deref() != Some(k) {
                    let _ = keystore::save(k);
                }
            }
            // A key file left beside the app (from the person who shared it) is saved once, then deleted.
            if keystore::load().is_none() {
                if let Some(f) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("botchat-key.txt"))) {
                    if let Ok(t) = std::fs::read_to_string(&f) {
                        if keystore::check(&t).is_ok() && keystore::save(&t).is_ok() {
                            let _ = std::fs::remove_file(&f);
                        }
                    }
                }
            }
            if keystore::load().is_none() {
                if let Some(k) = old.iter().find(|k| keystore::check(k).is_ok()) {
                    let _ = keystore::save(k);
                }
            }
            let _ = model::save_account(&account);
            keystore::ensure_backup();
            account.api_key = keystore::load().unwrap_or_default();
            // The ChatGPT key for voice has its own entry (BotChat/openai-key).
            account.openai_key = keystore::openai::load().unwrap_or_default();
            // Gemini is used only when it's the account's main AI (a Google AI Studio key from the welcome).
            account.gemini_key = if account.endpoint == model::GEMINI_MAIN || data.settings.team_on_gemini { keystore::gemini::load().unwrap_or_default() } else { String::new() };
        }
        let env = |k: &str| std::env::var_os(k).is_some();
        if env("BOTCHAT_SIDEBAR") {
            data.layout.panel = PanelMode::Open;
        }
        if env("BOTCHAT_COMPACT") {
            data.layout.panel = PanelMode::Compact;
        }
        let now = 0.0;
        Self {
            data,
            account,
            draft: String::new(),
            draft_files: Vec::new(),
            // BOTCHAT_INFO / _SETTINGS / _SEARCH open those at start (for pictures of them).
            info_open: env("BOTCHAT_INFO"),
            info_page: InfoPage::Activity,
            settings: std::env::var("BOTCHAT_SETTINGS").ok().map(|t| SettingsWin::at(tab_from_name(&t), None, now)),
            new_bot: None,
            confirm: None,
            new_section_name: None,
            search: env("BOTCHAT_SEARCH").then(|| SearchState { query: String::new(), selected: 0 }),
            new_routine: None,
            sign_in: None,
            key_prompt: None,
            key_retry: None,
            openai_draft: None,
            openai_note: None,
            google_draft: None,
            google_job: None,
            google_note: None,
            firefly_draft: None,
            firefly_job: None,
            firefly_note: None,
            skill_notice: None,
            skill_jobs: Vec::new(),
            gemini_draft: None,
            gemini_note: None,
            openai_memos: Vec::new(),
            vview: None,
            control: (screenshot.is_some() && env("BOTCHAT_CONTROL")).then(|| control::Session::new(control::Mode::LookOnly, Vec::new())),
            control_confirm: None,
            picture_watch: None,
            face_drop: None,
            preview_drop: None,
            paste_held: false,
            paste_after: 0,
            pasted_image_at: f64::NEG_INFINITY,
            import_memory: None,
            vault_draft: None,
            computer_view: false,
            connect: None,
            menu: Menu::None,
            menu_anchor: Rect::NOTHING,
            picker: None,
            images: Images::default(),
            notice: None,
            selected_bots: BTreeSet::new(),
            anchor_bot: None,
            dictation: None,
            call: None,
            player: None,
            devices: None,
            devices_rx: None,
            share_copied_until: 0.0,
            focus_composer: persist,
            screenshot: screenshot.map(|path| ScreenshotJob { path, requested: false, done: Arc::new(Mutex::new(None)) }),
            frames: 0,
            scroll_to_bottom: true,
            persist,
            streaming: None,
            phone: None,
            phone_link: String::new(),
            phone_error: None,
            phone_note: None,
            phone_token: String::new(),
            phone_reach: None,
            phone_reach_at: 0.0,
            phone_icon: (String::new(), Vec::new()),
            phone_queue: std::collections::VecDeque::new(),
            phone_files: std::collections::HashMap::new(),
            next_is_call: false,
            phone_published: f64::NEG_INFINITY,
            phone_fp: 0,
            phone_full_at: f64::NEG_INFINITY,
            ai_rx: None,
            retry_chat: None,
            reply_error: None,
            retry_at: 0.0,
            memo_maker: None,
            memo_jobs: HashMap::new(),
            notifier: None,
            routine_jobs: Vec::new(),
            recent_computer: None,
            last_here: 0.0,
            next_update_look: 0.0,
            watch_jobs: Vec::new(),
            watch_checked: Default::default(),
            groups: std::collections::HashMap::new(),
            plan_jobs: Vec::new(),
            meeting: None,
            meeting_stop: None,
            meeting_summary: None,
            meeting_question: None,
            meeting_answering: false,
            meeting_stop_wanted: None,
            meet_checked: std::time::Instant::now(),
            meet_offered: false,
            meet_window_seen: false,
            meet_gone: None,
            applied_dark: None,
            last_routine_check: f64::NEG_INFINITY,
            layout_dirty_since: None,
        }
    }

    pub fn notify_inline(&mut self, ui: &Ui, text: &str, action: Option<(&str, SettingsTab, &'static str)>) {
        let now = ui.input(|i| i.time);
        if text == reply::NEED_KEY || text == reply::KEY_REJECTED {
            let d = self.key_prompt.get_or_insert_with(Default::default);
            d.rejected = text == reply::KEY_REJECTED;
            return;
        }
        self.notice = Some(Notice { text: text.to_string(), action: action.map(|(l, t, r)| (l.to_string(), NoticeGo::Settings(t, r))), until: now + NOTICE_SECONDS });
    }

    /// "Can't reach the AI right now, trying again." with a Retry link.
    fn notify_retry(&mut self, ui: &Ui, chat_id: u64) {
        let now = ui.input(|i| i.time);
        self.retry_chat = Some(chat_id);
        self.retry_at = now + RETRY_SECONDS;
        self.notice = Some(Notice { text: reply::CANT_REACH.into(), action: Some(("Retry".into(), NoticeGo::Retry)), until: now + RETRY_SECONDS + 1.0 });
    }

    /// The Retry on the grey error line.
    pub fn retry_now(&mut self, ui: &Ui, chat_id: u64) {
        self.retry_chat = Some(chat_id);
        self.retry(ui);
    }

    /// Asks again for a reply to the last message in `chat_id`.
    pub fn retry(&mut self, ui: &Ui) {
        let Some(chat_id) = self.retry_chat.take() else { return };
        if self.busy() {
            return;
        }
        if self.account.model.is_empty() {
            self.start_ai(ui);
            self.notify_inline(ui, reply::NOT_READY, None);
            return;
        }
        let Some(chat) = self.data.chat(chat_id) else { return };
        let history = chat.messages.clone();
        let bot_id = chat.bot_id;
        let pending = reply::request(chat_id, self.persona(bot_id), &history, &self.account_for(bot_id), false, false, ui.ctx().clone());
        if let Some(server) = &self.phone {
            server.live_start(chat_id, String::new());
        }
        self.streaming = Some(Streaming { pending, msg_index: None, text: String::new(), looked_up: String::new(), asking: Vec::new(), on_call: None, computer: None, status: None, pictures: Vec::new(), picture_job: None });
        self.notice = None;
        self.reply_error = None;
    }

    /// Starts (or restarts) the local AI behind the scenes.
    pub fn start_ai(&mut self, ui: &Ui) {
        if self.ai_rx.is_some() || !self.account.is_local() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(reply::prepare_local_ai());
            ctx.request_repaint();
        });
        self.ai_rx = Some(rx);
    }

    fn poll_ai(&mut self, ui: &Ui, now: f64) {
        if let Some(rx) = &self.ai_rx {
            if let Ok(result) = rx.try_recv() {
                self.ai_rx = None;
                match result {
                    Ok(model) => {
                        if self.account.model.is_empty() {
                            self.account.model = model;
                        }
                    }
                    Err(e) => eprintln!("Local AI isn't ready: {e}"),
                }
            }
        }
        if self.retry_chat.is_some() && now > self.retry_at && !self.busy() {
            self.retry(ui);
        }
    }

    /// What a Bot is doing right now, for its working line and rail face.
    pub fn working(&self, bot_id: u64) -> Option<&'static str> {
        let chat_of = |id: u64| self.data.chat(id).map(|c| c.bot_id);
        // On the computer for a task: said here, in one line, instead of a running commentary in the chat.
        if let Some(c) = self.control.as_ref().filter(|c| c.auto && c.running() && chat_of(c.chat_id) == Some(bot_id)) {
            return Some(if c.quiet { "Making your picture" } else if c.virtual_pc { "Using its own computer" } else { "Using your computer" });
        }
        if self.picture_watch.is_some_and(|(chat, _, _)| chat_of(chat) == Some(bot_id)) {
            return Some("Getting your picture");
        }
        if let Some(st) = &self.streaming {
            if st.asking.contains(&bot_id) {
                return Some("Doing a job for the team");
            }
            if chat_of(st.pending.chat_id) == Some(bot_id) {
                // What it's looking up, while it's looking; then writing.
                if let Some(doing) = st.status.filter(|_| !st.pending.as_memo) {
                    return Some(doing);
                }
                return Some(if st.pending.as_memo { "Recording a voice message" } else if st.text.is_empty() { "Thinking" } else { "Writing a reply" });
            }
        }
        if self.memo_jobs.values().any(|(c, _)| chat_of(*c) == Some(bot_id)) {
            return Some("Recording a voice message");
        }
        if self.meeting.as_ref().is_some_and(|m| m.bot == bot_id) {
            return Some(if self.meeting_stop.is_some() { "Writing up the meeting" } else { "Listening to a meeting" });
        }
        if self.meeting_summary.as_ref().is_some_and(|s| s.1 == bot_id) {
            return Some("Writing meeting notes");
        }
        if self.plan_jobs.iter().any(|j| j.bot == bot_id) {
            return Some("Working on the plan from your call");
        }
        if self.routine_jobs.iter().any(|j| chat_of(j.chat_id) == Some(bot_id)) {
            return Some("Running a routine");
        }
        None
    }

    pub fn save(&mut self) {
        if self.persist {
            if let Err(e) = model::save(&self.data) {
                eprintln!("Couldn't save chats: {e}");
            }
        }
    }

    pub fn save_account(&mut self) {
        if self.persist {
            if let Err(e) = model::save_account(&self.account) {
                eprintln!("Couldn't save the sign-in: {e}");
            }
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.streaming.as_ref().is_some_and(|s| s.pending.chat_id == self.data.current_chat && s.msg_index.is_none())
    }

    pub fn busy(&self) -> bool {
        self.streaming.is_some()
    }

    /// Anything open on top of the chat that should take the keyboard.
    pub fn modal_open(&self) -> bool {
        self.settings.is_some()
            || self.new_bot.is_some()
            || self.confirm.is_some()
            || self.new_section_name.is_some()
            || self.search.is_some()
            || self.connect.is_some()
            || self.sign_in.is_some()
            || self.import_memory.is_some()
            || self.vault_draft.is_some()
            || self.computer_view
            || self.key_prompt.is_some()
            || self.control_confirm.is_some()
    }

    pub fn panel_mode(&self) -> PanelMode {
        self.data.layout.panel
    }

    /// The panel button (and Ctrl+B): the strip of faces opens into the side
    /// panel and back, as in the original.
    pub fn toggle_panel(&mut self) {
        self.data.layout.panel = self.data.layout.panel.toggled();
        self.layout_dirty_since.get_or_insert(0.0);
    }

    pub fn open_settings(&mut self, ui: &Ui, tab: SettingsTab, row: Option<&'static str>) {
        let now = ui.input(|i| i.time);
        self.settings = Some(SettingsWin::at(tab, row, now));
        self.menu = Menu::None;
        self.search = None;
        if self.devices.is_none() && self.devices_rx.is_none() {
            self.devices_rx = Some(voice::list_devices(ui.ctx()));
        }
    }

    pub fn ensure_devices(&mut self, ui: &Ui) {
        if self.devices.is_none() && self.devices_rx.is_none() {
            self.devices_rx = Some(voice::list_devices(ui.ctx()));
        }
    }

    fn persona(&self, bot_id: u64) -> Persona {
        let bot = self.data.bot(bot_id).cloned().unwrap_or_else(|| self.data.current_bot());
        Persona {
            name: bot.name,
            title: bot.title,
            about: bot.about,
            memory: if bot.memory.trim().is_empty() { self.data.shared_memory.clone() } else { format!("{}{}\n{}", self.data.shared_memory, model::LESSONS_MARK, bot.memory.trim()) },
            language: self.data.settings.language.clone(),
            // The Bot's own instructions and its task, then the skills that are switched on.
            instructions: {
                let own = crate::team::with_task(&bot.instructions, &bot.task, &bot.task_state);
                match crate::skills::prompt(&crate::skills::load()) {
                    skills if skills.is_empty() => own,
                    skills => format!("{own}{}{skills}", crate::skills::MARK),
                }
            },
        }
    }

    // ---------- sending and replies ----------

    pub fn send(&mut self, ui: &Ui) {
        let text = self.draft.trim().to_string();
        // Only when you switched Control this PC on yourself: a task a Bot started
        // never takes over what you type (that goes to your Bots as usual).
        if self.control.as_ref().is_some_and(|c| !c.auto) {
            self.send_to_control(ui, text);
            return;
        }
        if (text.is_empty() && self.draft_files.is_empty()) || self.busy() {
            return;
        }
        // Asked about a meeting that's being listened to: what's been heard so far is written
        // down first (a few seconds), then the question is answered (from `poll_meeting`).
        // "Stop" while a question is still waiting: the question is answered first, then it stops.
        if self.meeting_question.is_some() && crate::meeting::wants_stop(&text) && self.meeting.as_ref().is_some_and(|m| m.chat == self.data.current_chat) {
            self.meeting_stop_wanted = Some((self.data.current_chat, text));
            self.draft.clear();
            return;
        }
        if !self.meeting_answering && self.meeting_stop.is_none() && !crate::meeting::wants_stop(&text) {
            if let Some(m) = self.meeting.as_ref().filter(|m| m.chat == self.data.current_chat) {
                m.flush();
                self.meeting_question = Some((m.chat, text, std::time::Instant::now()));
                self.draft.clear();
                return;
            }
        }
        // A shared Bot (.botchat file) dropped in: that Bot is added, nothing is sent.
        if !self.draft_files.is_empty() && self.draft_files.iter().all(|a| crate::botshare::is_template(std::path::Path::new(&a.path))) {
            let files = std::mem::take(&mut self.draft_files);
            let here = self.data.current_chat;
            self.draft.clear();
            let mut said = Vec::new();
            for a in files {
                match crate::botshare::read(std::path::Path::new(&a.path)) {
                    Ok(s) => {
                        let id = self.data.new_bot(&s.name, &s.about, s.tint);
                        if let Some(b) = self.data.bot_mut(id) {
                            b.title = s.title.clone();
                            b.instructions = s.instructions.clone();
                            b.task = s.task.clone();
                            b.shape = s.shape;
                        }
                        said.push(format!("Added {} from the shared template. It's in your side panel.", s.name));
                    }
                    Err(e) => said.push(e),
                }
            }
            self.data.current_chat = here;
            if let Some(chat) = self.data.chat_mut(here) {
                chat.messages.push(model::msg(Sender::Bot, &said.join("\n")));
            }
            self.scroll_to_bottom = true;
            self.save();
            return;
        }
        // "Add the skills from https://github.com/..." : fetched and added, not sent to the Bot.
        if self.draft_files.is_empty() && text.to_lowercase().contains("skill") {
            if let Some((owner, repo, sub)) = crate::skills::github_source(&text) {
                self.add_skills_from_github(ui, text, owner, repo, sub);
                return;
            }
        }
        // A skill dropped into the chat ("put this skill on"): added, not sent to the Bot.
        if wants_skill_added(&text, &self.draft_files.iter().map(|a| crate::skills::looks_like_skill(std::path::Path::new(&a.path))).collect::<Vec<_>>()) {
            self.add_skills_from_chat(text);
            return;
        }
        self.draft.clear();
        self.reply_error = None;
        let files = std::mem::take(&mut self.draft_files);
        let chat_id = self.data.current_chat;
        // Card numbers and API keys never go to the AI or into the chat: hidden, with a word why.
        let hidden = crate::secrets::redact(&text);
        if hidden != text {
            self.reply_error = Some((chat_id, crate::secrets::WARNING.to_string()));
        }
        let text = hidden;
        // "Use the brainstorming skill: ..." or "/brainstorming ...": that skill is in use here from now on.
        if let Some(name) = crate::skills::named(&text, &crate::skills::load()) {
            if let Some(chat) = self.data.chat_mut(chat_id) {
                chat.skill = name;
            }
        }
        let bot_id = self.data.current_bot().id;
        let n_files = files.len() as u64;
        self.data.count(&week_now(), |u| {
            u.messages_sent += 1;
            u.files_sent += n_files;
        });
        let call = std::mem::take(&mut self.next_is_call);
        let as_memo = !call && reply::wants_voice_memo(&text);
        let Some(chat) = self.data.chat_mut(chat_id) else { return };
        if chat.messages.is_empty() {
            let title = if text.is_empty() { files.first().map(|f| f.name.clone()).unwrap_or_default() } else { text.clone() };
            chat.title = title.chars().take(40).collect();
        }
        chat.messages.push(model::Message { attachments: files, ..model::msg(Sender::User, &text) });
        let history = chat.messages.clone();
        // The meeting note-taker: "take notes" starts listening, "stop" writes the notes up.
        if !call && self.data.bot(bot_id).is_some_and(|b| b.title.to_lowercase().contains("meeting")) {
            if self.meeting.as_ref().is_some_and(|m| m.chat == chat_id) && crate::meeting::wants_stop(&text) {
                self.stop_meeting(chat_id);
                return;
            }
            if self.meeting.is_none() && self.meeting_summary.is_none() && crate::meeting::wants_start(&text) {
                self.start_meeting(ui, chat_id, bot_id);
                return;
            }
        }
        // On a call, whoever is spoken to answers (Bots can be brought onto it), in their own voice.
        let (speaker, persona) = if call { self.call_turn(chat_id, bot_id, &text) } else { (bot_id, self.persona(bot_id)) };
        // Asked something during a meeting: it answers from what's been said so far.
        let mut meeting_note: Option<String> = None;
        let persona = match self.meeting.as_ref().filter(|m| m.chat == chat_id) {
            Some(m) => {
                // What's been heard since the last pause is written down now, ready for the next question.
                m.flush();
                let said = m.transcript();
                reply_log(&format!("chat {chat_id}: asked during a meeting; {} lines written down so far ({} characters)", said.lines().count(), said.len()));
                let catching_up = if said.trim().is_empty() { " Nothing has been written down yet (it may have only just started, or nobody has spoken): say that in one line." } else { " Answer from what's written below, quoting the time. If the exact thing they ask about isn't there, tell them in one line what HAS been said about it so far (or the last thing that was said) and that the newest few seconds may not be written down yet; never say nothing has been written down when there are lines below." };
                // What's been written down goes right beside their question (in a long set of
                // instructions it was missed), and only to the AI: the chat keeps their own words.
                meeting_note = Some(format!("[From the Bot Chat app, not the person: you are listening to a meeting right now and writing it down ({} min so far).{catching_up} What's been written down so far (\"You\" is the person, \"Others\" everyone else; written down automatically, so some words may be off):\n{}\n(end of what's been written down so far)]", m.minutes(), if said.trim().is_empty() { "(nothing yet)" } else { said.as_str() }));
                reply::told_more(&persona, "A meeting is going on right now and you are listening and writing it down. What's been written down so far comes with each of their messages: answer from that, not from earlier replies in this chat.")
            }
            None => {
                // Not in a meeting: the note-taker looks back through every earlier meeting it wrote down.
                if self.data.bot(bot_id).is_some_and(|b| b.title.to_lowercase().contains("meeting")) {
                    if let Some(past) = crate::meeting::recall(&text) {
                        reply_log(&format!("chat {chat_id}: earlier meetings looked up ({} characters)", past.len()));
                        meeting_note = Some(format!("[From the Bot Chat app, not the person: what you wrote down in earlier meetings, for answering this. Answer from it, saying which meeting (its date) and quoting times when you can. If it isn't there, say you don't have it from any meeting rather than guessing.\n{past}\n(end of earlier meetings)]"));
                    }
                }
                persona
            }
        };
        let mut history = history;
        if let (Some(note), Some(last)) = (meeting_note, history.last_mut()) {
            last.text = format!("{}\n\n{note}", last.text);
        }
        let mut account = self.account_for(speaker);
        account.chat_provider = reply::pick_brain(&history, false).to_string();
        if account.chat_provider == reply::GEMINI { account.chat_provider = String::new(); }
        if account.endpoint == model::GEMINI_MAIN { account.chat_provider = reply::GEMINI.to_string(); }
        if account.endpoint.starts_with(model::COMPAT_PREFIX) { account.chat_provider = reply::COMPAT.to_string(); }
        // A chat or a call (not a voice memo) may hand a task to Control this PC.
        account.computer_on = !as_memo && cfg!(windows);
        // Starts reading which apps are on this PC, so it's ready if the Bot uses the computer.
        let _ = crate::control_policy::installed_apps();
        reply_log(&format!("chat {chat_id}: reply started (bot {speaker}, {} messages, provider \"{}\")", history.len(), account.chat_provider));
        let pending = reply::request(chat_id, persona, &history, &account, as_memo, call, ui.ctx().clone());
        if let Some(server) = &self.phone {
            server.live_start(chat_id, if speaker == bot_id { String::new() } else { self.voice_of(speaker) });
        }
        self.streaming = Some(Streaming { pending, msg_index: None, text: String::new(), looked_up: String::new(), asking: Vec::new(), on_call: call.then_some((bot_id, speaker)), computer: None, status: None, pictures: Vec::new(), picture_job: None });
        self.scroll_to_bottom = true;
        self.save();
    }

    /// The sign-in details for a reply from this Bot, saying which AI it runs on.
    fn account_for(&self, bot_id: u64) -> Account {
        let mut a = self.solo_account(bot_id);
        // The skill in use in that Bot's chat being answered goes with the request.
        a.chat_skill = self.data.chats.iter().find(|c| c.id == self.data.current_chat && c.bot_id == bot_id).map(|c| c.skill.clone()).unwrap_or_default();
        // Every Bot can call on the others; the primary Bot manages them.
        a.manager = self.data.bot(bot_id).map(|b| b.name.clone()).unwrap_or_default();
        a.leads = self.data.bots.first().map(|b| b.id) == Some(bot_id);
        // Any Bot may be asked to do something on the computer.
        a.computer_on = cfg!(windows);
        // A Bot that works on its own has no team.
        if !self.data.bot(bot_id).is_some_and(|b| b.solo) {
            a.team = self.team_of(bot_id);
        }
        a
    }

    /// The Bots one Bot can hand jobs to: every Bot but itself, each as
    /// itself. A teammate doing a job can call on one more teammate (not the
    /// one who asked it), who works alone, so jobs never go round in circles.
    fn team_of(&self, asker: u64) -> Vec<crate::team::Mate> {
        let mate = |b: &model::Bot, team: Vec<crate::team::Mate>| {
            let mut account = self.solo_account(b.id);
            account.manager = b.name.clone();
            account.team = team;
            account.chat_provider = crate::team::helper_provider(self.data.settings.team_on_gemini, &account.gemini_key).to_string();
            crate::team::Mate { id: b.id, name: b.name.clone(), role: crate::team::role_of(&b.title, &b.about), persona: self.persona(b.id), account }
        };
        self.data
            .bots
            .iter()
            .filter(|b| b.id != asker && !b.solo)
            .map(|b| mate(b, self.data.bots.iter().filter(|o| o.id != asker && o.id != b.id && !o.solo).map(|o| mate(o, Vec::new())).collect()))
            .collect()
    }

    /// How a Bot answers on its own: its AI, and Google if connected.
    fn solo_account(&self, bot_id: u64) -> Account {
        let mut a = self.account.clone();
        // Typed work is Claude's (or Gemini's, picked per task in `send`); ChatGPT only talks on calls.
        let _ = bot_id;
        a.chat_provider = String::new();
        a.gmail_on = crate::google::connected();
        a.firefly_on = crate::firefly::connected();
        // What's set to happen later, so a Bot can say which reminders and routines there are.
        a.reminders = self
            .data
            .routines
            .iter()
            .filter(|r| r.enabled)
            .map(|r| format!("- {}: {} ({})", routines::schedule_text(r), r.what.chars().take(160).collect::<String>(), self.data.bot(r.bot_id).map(|b| b.name.as_str()).unwrap_or("a Bot")))
            .collect::<Vec<_>>()
            .join("\n");
        a.usage_note = crate::settings_view::usage_summary(self);
        a
    }

    /// A Bot was given a job: that's its task now (shown under its name).
    fn task_started(&mut self, bot_id: u64, job: &str) {
        if let Some(b) = self.data.bot_mut(bot_id) {
            b.task = crate::team::task_line(job);
            b.task_state = "working".into();
        }
    }

    /// A job a teammate did, kept in that teammate's own chat; its task is done.
    fn keep_team_job(&mut self, d: crate::team::Done) {
        let said = match &d.answer {
            Ok(a) => a.trim().to_string(),
            Err(e) => format!("I couldn't do it: {}", reply::scrub(e)),
        };
        if let Some(b) = self.data.bot_mut(d.mate_id) {
            b.task = crate::team::task_line(&d.job);
            b.task_state = if d.answer.is_ok() { "done" } else { "stuck" }.into();
        }
        let current = self.data.current_chat;
        let Some(chat) = self.data.chats.iter_mut().find(|c| c.bot_id == d.mate_id) else { return };
        chat.messages.push(model::msg(Sender::Bot, &format!("**Job from {}:** {}\n\n{said}", d.by, d.job)));
        if chat.id != current {
            chat.unread = true;
        }
    }

    /// Starts or stops a skill in this chat (the + menu's Skills list).
    pub fn use_skill(&mut self, name: &str) {
        let chat_id = self.data.current_chat;
        let Some(chat) = self.data.chat_mut(chat_id) else { return };
        let note = if name.is_empty() { format!("Stopped using the {} skill.", chat.skill) } else { format!("Using the {name} skill in this chat.") };
        chat.skill = name.to_string();
        chat.messages.push(model::msg(Sender::Bot, &note));
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Switches the Bot in this chat to Claude (""), ChatGPT or Gemini. The
    /// chat carries on: the next reply comes from that AI, with the same
    /// history, instructions, memory and skills.
    pub fn switch_brain(&mut self, to: &str) {
        let bot_id = self.data.current_bot().id;
        let chat_id = self.data.current_chat;
        let Some(bot) = self.data.bot_mut(bot_id) else { return };
        bot.brain = if reply::BRAINS.contains(&to) { to.to_string() } else { String::new() };
        let note = format!("{} now uses {}.", bot.name, reply::brain_name(&bot.brain));
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::msg(Sender::Bot, &note));
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Fetches skills from a GitHub repository in the background and says in
    /// the chat what was added.
    fn add_skills_from_github(&mut self, ui: &Ui, text: String, owner: String, repo: String, sub: String) {
        self.draft.clear();
        let chat_id = self.data.current_chat;
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::msg(Sender::User, &text));
            chat.messages.push(model::msg(Sender::Bot, &format!("Getting the skills from github.com/{owner}/{repo}\u{2026}")));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let said = match crate::skills::install_from_github(&owner, &repo, &sub) {
                Ok(names) => skills_added_note(&names),
                Err(e) => e,
            };
            let _ = tx.send(said);
            ctx.request_repaint();
        });
        self.skill_jobs.push((chat_id, rx));
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Finished GitHub fetches: their result replaces the "Getting the skills" line.
    fn poll_skill_jobs(&mut self) {
        let mut done = Vec::new();
        self.skill_jobs.retain(|(chat, rx)| match rx.try_recv() {
            Ok(said) => {
                done.push((*chat, said));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for (chat_id, said) in done {
            if let Some(chat) = self.data.chat_mut(chat_id) {
                match chat.messages.iter_mut().rev().find(|m| m.from == Sender::Bot && (m.text.starts_with("Getting the skills from github.com/") || m.text == TOOL_RUNNING)) {
                    Some(m) => m.text = said,
                    None => chat.messages.push(model::msg(Sender::Bot, &said)),
                }
            }
            self.scroll_to_bottom = true;
            self.save();
        }
    }

    /// Adds the skill files attached to this message and says so in the chat.
    fn add_skills_from_chat(&mut self, text: String) {
        self.draft.clear();
        let files = std::mem::take(&mut self.draft_files);
        let mut lines = Vec::new();
        for f in &files {
            lines.push(match crate::skills::install_from(std::path::Path::new(&f.path)) {
                Ok(name) => format!("Added the skill \u{201c}{name}\u{201d}. It's switched on, and all your Bots can use it from the next message. You'll find it under + > Skills."),
                Err(e) => format!("I couldn't add \u{201c}{}\u{201d} as a skill. {e}", f.name),
            });
        }
        let chat_id = self.data.current_chat;
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::Message { attachments: files, ..model::msg(Sender::User, &text) });
            chat.messages.push(model::msg(Sender::Bot, &lines.join("\n\n")));
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Saves a Bot's template (its job and look, never its memory) to Downloads and shows it.
    pub fn share_bot(&mut self, id: u64) {
        let Some(bot) = self.data.bot(id).cloned() else { return };
        match crate::botshare::export(&bot) {
            Ok(path) => {
                let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
                if let Some(chat) = self.data.chat_mut(self.data.current_chat) {
                    chat.messages.push(model::msg(Sender::Bot, &format!("Saved {}'s template to Downloads ({}). Send that file to anyone with Bot Chat: they drop it into a chat to get the same kind of Bot. It holds the job and look only, never memory or chats.", bot.name, path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())));
                }
                self.scroll_to_bottom = true;
                self.save();
            }
            Err(e) => eprintln!("Couldn't save the template: {e}"),
        }
    }

    pub fn answer_choice(&mut self, ui: &Ui, choice: &str) {
        // Send it / Not now on a drafted Slack or Teams message: only now is it sent.
        let chat_id = self.data.current_chat;
        let drafted = self.data.chat(chat_id).and_then(|c| c.messages.last()).filter(|m| m.text.starts_with(DRAFT_FOR) && m.choices == [crate::chatapps::SEND, crate::chatapps::DONT]).map(|m| (m.text.clone(), m.question.clone()));
        if let Some((head, text)) = drafted.filter(|_| choice == crate::chatapps::SEND || choice == crate::chatapps::DONT) {
            let place = head.trim_start_matches(DRAFT_FOR).to_string();
            let to = match (place.strip_prefix("Slack "), place.strip_prefix(crate::chatapps::MAIL_TO)) {
                (Some(c), _) => format!("slack:{c}"),
                (_, Some(a)) => format!("mail:{a}"),
                _ => "teams".to_string(),
            };
            let said = if choice == crate::chatapps::SEND {
                match crate::chatapps::send(&crate::chatapps::Draft { to, text: text.clone() }) {
                    Ok(t) => t,
                    Err(e) => format!("It wasn't sent: {e}"),
                }
            } else {
                "OK, I haven't sent it.".to_string()
            };
            if let Some(c) = self.data.chat_mut(chat_id) {
                if let Some(m) = c.messages.last_mut() {
                    m.choices.clear();
                    m.question.clear();
                    m.text = format!("{head}:\n{text}");
                }
                c.messages.push(model::msg(Sender::User, choice));
                c.messages.push(model::msg(Sender::Bot, &said));
            }
            self.scroll_to_bottom = true;
            self.save();
            return;
        }
        // Run it / Not now on a plug-in tool call: only now does it run.
        let held = self.data.chat(chat_id).and_then(|c| c.messages.last()).filter(|m| m.text.starts_with(TOOL_CARD) && m.choices == [crate::mcp::RUN, crate::mcp::DONT])// The exact details are kept unseen in looked_up (older cards had them in question).
            .map(|m| (m.text.clone(), m.question.clone(), if m.looked_up.is_empty() { m.question.clone() } else { m.looked_up.clone() }));
        if let Some((head, plain, args)) = held.filter(|_| choice == crate::mcp::RUN || choice == crate::mcp::DONT) {
            let name = head.trim_start_matches(TOOL_CARD).to_string();
            let said = if choice == crate::mcp::RUN {
                let (server, tool) = name.split_once('.').unwrap_or((&name, ""));
                let p = crate::mcp::Pending { server: server.into(), tool: tool.into(), args: serde_json::from_str(&args).unwrap_or_default() };
                // Runs on its own thread so a slow tool can't freeze the window; the answer replaces TOOL_RUNNING.
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let said = match crate::mcp::run(&p) {
                        Ok(t) if t.trim().is_empty() => "Done.".to_string(),
                        Ok(t) => t,
                        Err(e) => format!("It didn't work: {e}"),
                    };
                    let _ = tx.send(said);
                    ctx.request_repaint();
                });
                self.skill_jobs.push((chat_id, rx));
                TOOL_RUNNING.to_string()
            } else {
                "OK, I didn't run it.".to_string()
            };
            if let Some(c) = self.data.chat_mut(chat_id) {
                if let Some(m) = c.messages.last_mut() {
                    m.choices.clear();
                    m.question.clear();
                    m.text = format!("{head}
{plain}");
                }
                c.messages.push(model::msg(Sender::User, choice));
                c.messages.push(model::msg(Sender::Bot, &said));
            }
            self.scroll_to_bottom = true;
            self.save();
            return;
        }
        // Update / Not now on a Bot's suggestion is handled here, without asking the AI.
        let chat_id = self.data.current_chat;
        let pending = self.data.chat(chat_id).and_then(|c| c.messages.last()).filter(|m| m.text.starts_with("Suggestion from") && m.choices == [SUGGEST_YES, SUGGEST_NO]).map(|m| m.question.clone());
        if let Some(s) = pending.filter(|_| choice == SUGGEST_YES || choice == SUGGEST_NO) {
            let bot_id = self.data.chat(chat_id).map(|c| c.bot_id).unwrap_or(0);
            let reply = if choice == SUGGEST_YES {
                if let Some(b) = self.data.bot_mut(bot_id) {
                    b.about = format!("{}\n{}", b.about.trim_end(), s).trim().to_string();
                }
                "Done, I've updated my instructions."
            } else {
                "OK, I'll leave things as they are."
            };
            if let Some(c) = self.data.chat_mut(chat_id) {
                if let Some(m) = c.messages.last_mut() {
                    m.choices.clear();
                    m.question.clear();
                    m.text = format!("{}: {}", m.text, s);
                }
                c.messages.push(model::msg(Sender::User, choice));
                c.messages.push(model::msg(Sender::Bot, reply));
            }
            self.scroll_to_bottom = true;
            self.save();
            return;
        }
        self.draft = choice.to_string();
        self.send(ui);
    }

    pub fn attach(&mut self, paths: &[PathBuf]) {
        for path in paths {
            if let Some(a) = Attachment::from_path(path) {
                if !self.draft_files.contains(&a) {
                    self.draft_files.push(a);
                }
            }
        }
    }

    /// A picture pasted with Ctrl+V is saved beside the chats and attached.
    fn attach_pasted_image(&mut self, img: &egui::ColorImage) {
        let Some(dir) = model::app_dir().map(|d| d.join("pasted")) else { return };
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let path = dir.join(format!("Pasted image {}.png", routines::now_local().format("%Y-%m-%d %H.%M.%S")));
        let [w, h] = img.size;
        let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        match image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
            Ok(()) => self.attach(&[path]),
            Err(e) => eprintln!("Couldn't keep the pasted picture: {e}"),
        }
    }

    pub fn pick_files(&mut self, ui: &Ui, purpose: PickFor) {
        if self.picker.is_none() {
            self.picker = Some(Picker::open(purpose, ui.ctx()));
        }
        self.menu = Menu::None;
    }

    fn collect_picked(&mut self) {
        let Some(picker) = &self.picker else { return };
        let Some(files) = picker.poll() else { return };
        let purpose = picker.purpose;
        self.picker = None;
        match purpose {
            PickFor::Message => self.attach(&files),
            PickFor::Skill => {
                // Settings > Skills > Upload skill: added and switched on.
                let mut said = Vec::new();
                for f in &files {
                    said.push(match crate::skills::install_from(f) {
                        Ok(name) => format!("Added the skill \u{201c}{name}\u{201d}."),
                        Err(e) => format!("Couldn't add {}: {e}", f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                    });
                }
                if !said.is_empty() {
                    self.skill_notice = Some(said.join(" "));
                }
            }
            PickFor::BotPicture => {
                if let Some(f) = files.first() {
                    let kept = self.keep_picture(f);
                    if let (Some(d), Some(p)) = (self.new_bot.as_mut(), kept) {
                        d.picture = Some(p);
                    }
                }
            }
        }
    }

    fn take_dropped_and_pasted(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            // A picture dropped on the New Bot preview or the info pane's face
            // becomes that Bot's face (clipped to its character shape).
            let at = ui.input(|i| i.pointer.latest_pos());
            let on = |r: Option<Rect>| matches!((r, at), (Some(r), Some(p)) if r.expand(24.0).contains(p));
            let picture = dropped.iter().find(|p| is_picture(p)).cloned();
            if let (Some(pic), true) = (picture.clone(), self.new_bot.is_some()) {
                if let Some(kept) = self.keep_picture(&pic) {
                    if let Some(d) = self.new_bot.as_mut() {
                        d.picture = Some(kept);
                    }
                }
            } else if let (Some(pic), true) = (picture, self.info_open && on(self.face_drop)) {
                if let Some(kept) = self.keep_picture(&pic) {
                    let id = self.data.current_bot().id;
                    if let Some(b) = self.data.bot_mut(id) {
                        b.picture = Some(kept);
                    }
                    self.save();
                }
            } else if !self.modal_open() {
                self.attach(&dropped);
            }
        }
        let now = ui.input(|i| i.time);
        let pasted: Vec<Arc<egui::ColorImage>> = ui.input(|i| {
            i.events.iter().filter_map(|e| if let egui::Event::PasteImage(img) = e { Some(img.clone()) } else { None }).collect()
        });
        if !self.modal_open() {
            for img in pasted {
                self.attach_pasted_image(&img);
                self.pasted_image_at = now;
            }
            // Long pastes become a "Pasted text" attachment instead of filling the box.
            let long: Vec<String> = ui.input_mut(|i| {
                let mut out = Vec::new();
                i.events.retain(|e| match e {
                    egui::Event::Paste(t) if t.chars().count() > LONG_PASTE => {
                        out.push(t.clone());
                        false
                    }
                    _ => true,
                });
                out
            });
            for t in long {
                self.attach_pasted_text(&t);
            }
        }
        // Files copied in Explorer (CF_HDROP): egui doesn't see them, so look
        // at the clipboard when Ctrl+V goes down while Bot Chat has focus.
        let focused = ui.input(|i| i.focused);
        let held = focused && control::win::ctrl_v_down();
        if held && !self.paste_held && !self.modal_open() {
            let files = control::win::clipboard_files();
            if !files.is_empty() {
                self.attach(&files);
            }
        }
        self.paste_held = held;
        // Right-click Paste in the composer: focus it, then press Ctrl+V.
        if self.paste_after > 0 {
            self.paste_after -= 1;
            if self.paste_after == 0 {
                control::win::press_paste();
            }
            ui.ctx().request_repaint();
        }
    }

    /// The composer's right-click Paste (same as Ctrl+V).
    pub fn paste_into_composer(&mut self) {
        self.focus_composer = true;
        self.paste_after = 3;
    }

    /// Saves a long paste as "Pasted text …txt" and attaches it.
    fn attach_pasted_text(&mut self, text: &str) {
        let dir = if self.persist { model::app_dir().map(|d| d.join("pasted")) } else { Some(std::env::temp_dir().join("botchat-pasted")) };
        let Some(dir) = dir else { return };
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let lines = text.lines().count();
        let path = dir.join(format!("Pasted text {} lines {}.txt", lines, routines::now_local().format("%Y-%m-%d %H.%M.%S")));
        if std::fs::write(&path, text).is_ok() {
            self.attach(&[path]);
        }
    }

    /// Copies a picture (PNG, JPG, SVG and the like) beside the chats as a PNG
    /// of at most 512 px, so the Bot keeps its face even if the original moves.
    pub fn keep_picture(&mut self, path: &std::path::Path) -> Option<String> {
        let dir = if self.persist { model::app_dir()?.join("faces") } else { std::env::temp_dir().join("botchat-faces") };
        std::fs::create_dir_all(&dir).ok()?;
        let out = dir.join(format!("face-{}.png", nanos()));
        let img = crate::images::load_any(path)?;
        let img = if img.width().max(img.height()) > 512 { img.resize(512, 512, image::imageops::FilterType::Triangle) } else { img };
        img.save(&out).ok()?;
        Some(out.to_string_lossy().to_string())
    }

    /// Sends what you typed to Control this PC (it runs one task at a time).
    fn send_to_control(&mut self, ui: &Ui, text: String) {
        let Some(c) = self.control.as_ref() else { return };
        if text.is_empty() || c.running() {
            return;
        }
        if self.account.api_key.trim().is_empty() {
            self.key_prompt.get_or_insert_with(Default::default);
            return;
        }
        self.draft.clear();
        let chat_id = self.data.current_chat;
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::msg(Sender::User, &text));
        }
        let account = self.account.clone();
        if let Some(c) = self.control.as_mut() {
            c.start(&account, text, chat_id, ui.ctx().clone());
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    fn control_note(&mut self, chat_id: u64, text: &str) {
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::msg(Sender::Bot, text));
        }
        self.scroll_to_bottom = true;
    }

    /// Turns Control this PC on for this session (after the confirm dialog).
    pub fn control_on(&mut self, mode: control::Mode) {
        let apps = self.control_apps();
        let list = control::app_list_short(&apps, 6);
        // The choice is remembered for next time.
        self.data.settings.control_mode = mode.key().to_string();
        self.control = Some(control::Session::new(mode, apps));
        self.control_confirm = None;
        let chat_id = self.data.current_chat;
        self.control_note(chat_id, &format!("Control this PC is on ({}). Apps I may use: {list}. Tell me what to do; press Stop or Esc to end it.", mode.label()));
        self.save();
    }

    /// A Bot handed a task to the computer in its reply: Control this PC is
    /// switched on (the way it was last chosen) and the task starts, with each
    /// step shown in that chat.
    fn computer_task(&mut self, ui: &Ui, chat_id: u64, task: String) {
        self.computer_task_in(ui, chat_id, task, true);
    }

    /// `virtual_pc`: on the Bot's own computer (its hidden browser, shown on the Computer screen), not on this PC.
    fn computer_task_in(&mut self, ui: &Ui, chat_id: u64, task: String, virtual_pc: bool) {
        if self.control.as_ref().is_some_and(|c| c.running()) {
            self.control_note(chat_id, "I'm already doing something on the computer, so that will have to wait until it's finished.");
            return;
        }
        if self.control.is_none() {
            let mode = control::Mode::from_key(&self.data.settings.control_mode);
            // The list of apps on this PC loads in the background: wait for it rather than start with none.
            let apps = crate::control_policy::switched_on(&self.data.settings.control_apps, &crate::control_policy::installed_apps_wait());
            let mut session = control::Session::new(mode, apps);
            // Only for this task: afterwards what you type goes to your Bots again.
            session.auto = true;
            self.control = Some(session);
        }
        if let Some(c) = self.control.as_mut() {
            c.virtual_pc = virtual_pc;
        }
        reply_log(&format!("chat {chat_id}: computer task started ({} characters)", task.chars().count()));
        let account = self.account.clone();
        if let Some(c) = self.control.as_mut() {
            c.start(&account, task, chat_id, ui.ctx().clone());
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Puts the picture Gemini made (the newest picture in Downloads since the task began) into the chat.
    /// True once it's there; when last_try it says so if it never came.
    fn picture_arrived(&mut self, ui: &Ui, chat_id: u64, since: std::time::SystemTime, last_try: bool) -> bool {
        let found = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).and_then(|d| crate::pictures::newest_picture(&d, since));
        // Still being saved (it was written to within the last two seconds): look again shortly.
        let settled = |p: &PathBuf| std::fs::metadata(p).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= Duration::from_secs(2));
        if !last_try && !found.as_ref().is_some_and(|(p, _)| settled(p)) {
            return false;
        }
        let kept = found.and_then(|(from, kind)| {
            let dir = model::app_dir()?.join("pictures");
            std::fs::create_dir_all(&dir).ok()?;
            let to = dir.join(format!("Picture {}.{kind}", chrono::Local::now().format("%Y-%m-%d %H%M%S")));
            std::fs::copy(&from, &to).ok()?;
            // Saved to the person's Google Drive too, when Google is connected.
            let name = to.file_name()?.to_string_lossy().to_string();
            let drive = crate::google::connected().then(|| crate::google::save_picture(&to, &name, kind));
            model::Attachment::from_path(&to).map(|a| (a, drive))
        });
        let said = match kept {
            Some((a, drive)) => {
                let words = match drive {
                    Some(Ok(link)) => format!("Here's your picture. I've saved it to your Google Drive too, in \"Bot Chat pictures\": {link}"),
                    Some(Err(e)) => {
                        reply_log(&format!("chat {chat_id}: saving the picture to Drive failed: {}", reply::scrub(&e)));
                        format!("Here's your picture. I couldn't save it to your Google Drive: {}", reply::scrub(&e))
                    }
                    None => "Here's your picture. (Connect Google in Settings to have pictures saved to your Drive too.)".to_string(),
                };
                let mut m = model::msg(Sender::Bot, &words);
                m.attachments.push(a);
                m
            }
            None => model::msg(Sender::Bot, "I couldn't get the picture from Gemini: nothing was downloaded. Check the Gemini window, or ask me to try again."),
        };
        let text = said.text.clone();
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(said);
        }
        // The picture is safely copied: Gemini's "Save as" window is closed so the next one can be made.
        control::win::close_save_dialogs();
        self.after_reply(ui, chat_id, &text);
        self.save();
        true
    }

    /// The apps switched on in Settings > Computer that are on this PC.
    pub fn control_apps(&self) -> Vec<crate::control_policy::App> {
        crate::control_policy::switched_on(&self.data.settings.control_apps, &crate::control_policy::installed_apps().unwrap_or_default())
    }

    /// Stop: ends any running task and turns control off.
    pub fn control_off(&mut self) {
        if let Some(mut c) = self.control.take() {
            c.halt();
            let chat_id = self.data.current_chat;
            self.control_note(chat_id, "Control this PC is off.");
            self.save();
        }
    }

    /// Approve or Deny on the current request.
    pub fn control_answer(&mut self, approve: bool) {
        if let Some((what, reply)) = self.control.as_mut().and_then(|c| c.asking.take()) {
            let _ = reply.send(approve);
            let chat_id = self.control.as_ref().map(|c| c.chat_id).unwrap_or(self.data.current_chat);
            self.control_note(chat_id, &format!("{}: {what}", if approve { "Approved" } else { "Denied" }));
        }
    }

    fn poll_control(&mut self, ui: &Ui) {
        let Some(c) = self.control.as_mut() else { return };
        let Some(rx) = &c.rx else { return };
        let chat_id = c.chat_id;
        let events: Vec<control::Event> = rx.try_iter().collect();
        let mut done = None;
        for ev in events {
            match ev {
                // Each small step (scrolled, waited, took a screenshot) isn't put in the
                // chat: only what the Bot says about what it's doing and what it found.
                // It does show in the banner while it works, so the person can see what's happening.
                control::Event::Log(t) => {
                    if let Some(c) = self.control.as_mut() {
                        c.doing = t;
                    }
                }
                // Kept until the task ends: only the last thing it says goes in the chat.
                control::Event::Say(t) => {
                    if let Some(c) = self.control.as_mut() {
                        c.doing = t.split_whitespace().collect::<Vec<_>>().join(" ");
                        c.last_say = Some(t);
                    }
                }
                control::Event::Step(n) => {
                    if let Some(c) = self.control.as_mut() {
                        c.step = n;
                    }
                }
                control::Event::Ask { text, reply } => {
                    if let Some(c) = self.control.as_mut() {
                        c.asking = Some((text, reply));
                    }
                }
                control::Event::Done(r) => done = Some(r),
            }
        }
        if let Some(r) = done {
            if let Some(c) = self.control.as_mut() {
                c.rx = None;
                c.asking = None;
            }
            // What it said last is its answer (unless it was fetching a picture, which is the answer itself).
            let said = self.control.as_mut().and_then(|c| {
                let quiet = c.quiet;
                c.last_say.take().filter(|_| !quiet)
            });
            if let Some(t) = said.filter(|t| !t.trim().is_empty()) {
                self.control_note(chat_id, &t);
            }
            match r {
                Ok(()) => {}
                Err(e) if e == reply::NEED_KEY || e == reply::KEY_REJECTED => self.notify_inline(ui, &e, None),
                Err(e) => self.control_note(chat_id, &e),
            }
            // A picture made in Gemini: the file it downloaded goes into the chat.
            // (The browser can finish saving it a little after the task says it's done, so it's waited for.)
            if let Some(w) = self.picture_watch.as_mut() {
                w.2 = Some(std::time::Instant::now() + Duration::from_secs(45));
            }
            // A Bot switched it on for that one task: off again, so messages reach the Bots.
            if self.control.as_ref().is_some_and(|c| c.auto) {
                self.control = None;
            }
            self.save();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    /// Saves the Claude API key typed in the key dialog.
    pub fn save_key(&mut self, ui: &Ui) -> Result<(), String> {
        let Some(d) = self.key_prompt.as_mut() else { return Ok(()) };
        keystore::check(&d.key).map_err(str::to_string)?;
        let key = std::mem::take(&mut d.key).trim().to_string();
        if self.persist {
            keystore::save(&key)?;
        }
        self.account.api_key = key;
        self.key_prompt = None;
        self.notify_inline(ui, "Key saved", None);
        if let Some(chat) = self.key_retry.take() {
            self.retry_chat = Some(chat);
            self.retry_at = 0.0;
        }
        Ok(())
    }

    /// Settings → ChatGPT (OpenAI) → Save: checks the pasted key's shape and
    /// keeps it in Credential Manager (BotChat/openai-key).
    pub fn save_openai_key(&mut self, ui: &Ui) {
        let Some(d) = self.openai_draft.as_mut() else { return };
        if let Err(e) = keystore::openai::check(d) {
            self.openai_note = Some(e.to_string());
            return;
        }
        let key = std::mem::take(d).trim().to_string();
        if self.persist {
            if let Err(e) = keystore::openai::save(&key) {
                self.openai_note = Some(e);
                return;
            }
        }
        self.account.openai_key = key;
        self.openai_draft = None;
        self.openai_note = None;
        self.notify_inline(ui, "ChatGPT key saved", None);
    }

    /// Settings > Gemini (Google) > Save: checks the pasted key's shape and
    /// keeps it in Credential Manager (BotChat/gemini-key).
    pub fn save_gemini_key(&mut self, ui: &Ui) {
        let Some(d) = self.gemini_draft.as_mut() else { return };
        if let Err(e) = keystore::gemini::check(d) {
            self.gemini_note = Some(e.to_string());
            return;
        }
        let key = std::mem::take(d).trim().to_string();
        if self.persist {
            if let Err(e) = keystore::gemini::save(&key) {
                self.gemini_note = Some(e);
                return;
            }
        }
        self.account.gemini_key = key;
        self.gemini_draft = None;
        self.gemini_note = None;
        self.notify_inline(ui, "Gemini key saved", None);
    }

    /// Settings > Gemini (Google) > Remove key (the other keys are untouched).
    pub fn remove_gemini_key(&mut self, ui: &Ui) {
        if self.persist {
            if let Err(e) = keystore::gemini::remove() {
                self.notify_inline(ui, &e, None);
                return;
            }
        }
        self.account.gemini_key.clear();
        self.gemini_draft = None;
        self.notify_inline(ui, "Gemini key removed", None);
    }

    /// Settings → ChatGPT (OpenAI) → Remove key (the Claude key is untouched).
    pub fn remove_openai_key(&mut self, ui: &Ui) {
        if self.persist {
            if let Err(e) = keystore::openai::remove() {
                self.notify_inline(ui, &e, None);
                return;
            }
        }
        self.account.openai_key.clear();
        self.openai_draft = None;
        self.notify_inline(ui, "ChatGPT key removed", None);
    }

    /// The message (with a way to the card) when voice needs the ChatGPT key.
    fn need_openai_key(&mut self, ui: &Ui, text: &str) {
        self.notify_inline(ui, text, Some(("Add key", SettingsTab::General, "Voice model")));
    }

    /// Settings → Remove key.
    pub fn remove_key(&mut self, ui: &Ui) {
        if self.persist {
            if let Err(e) = keystore::remove() {
                self.notify_inline(ui, &e, None);
                return;
            }
        }
        self.account.api_key.clear();
        self.notify_inline(ui, "Key removed", None);
    }

    fn collect_reply(&mut self, ui: &Ui) {
        let Some(st) = self.streaming.as_mut() else { return };
        let chat_id = st.pending.chat_id;
        let mut finished = None;
        let mut jobs = Vec::new();
        let mut started = Vec::new();
        let mut new_routines: Vec<Routine> = Vec::new();
        let mut remembered: Vec<(bool, String)> = Vec::new();
        let mut suggested: Option<String> = None;
        let mut to_send: Option<crate::chatapps::Draft> = None;
        let mut to_run: Option<crate::mcp::Pending> = None;
        let mut learned: Vec<String> = Vec::new();
        for ev in st.pending.poll() {
            match ev {
                Event::Team(d) => {
                    st.asking.retain(|id| *id != d.mate_id);
                    // The teammate's answer shows in this chat too, as its own message (like a group chat).
                    if !st.pending.as_memo {
                        if let Some(chat) = self.data.chats.iter_mut().find(|c| c.id == chat_id) {
                            let said = match &d.answer {
                                Ok(a) => reply::visible(a),
                                Err(_) => "I couldn't do that one.".to_string(),
                            };
                            let short: String = if said.chars().count() > 700 { said.chars().take(700).collect::<String>() + "\u{2026}" } else { said };
                            chat.messages.push(model::msg(Sender::Bot, &format!("**{}:** {}", d.name, short.trim())));
                            st.msg_index = None;
                        }
                    }
                    jobs.push(d);
                }
                Event::Asking(given) => {
                    st.asking = given.iter().map(|(id, _)| *id).collect();
                    // Bots talking to each other: the hand-over shows in the chat ("-> @George: the job").
                    if !st.pending.as_memo {
                        let handed: Vec<(String, String)> = given.iter().map(|(id, job)| (self.data.bots.iter().find(|b| b.id == *id).map(|b| b.name.clone()).unwrap_or_default(), job.clone())).collect();
                        if let Some(chat) = self.data.chats.iter_mut().find(|c| c.id == chat_id) {
                            // A reply that so far only handed jobs out leaves no empty bubble behind.
                            if let Some(i) = st.msg_index.filter(|i| *i < chat.messages.len() && chat.messages[*i].text.trim().is_empty()) {
                                chat.messages.remove(i);
                            }
                            for (name, job) in handed.iter().filter(|(n, _)| !n.is_empty()) {
                                let job: String = if job.chars().count() > 240 { job.chars().take(240).collect::<String>() + "\u{2026}" } else { job.clone() };
                                chat.messages.push(model::msg(Sender::Bot, &format!("\u{2192} **@{name}** {job}")));
                            }
                            st.msg_index = None;
                            st.text.clear();
                        }
                    }
                    started.extend(given);
                }
                Event::Computer(task) => st.computer = Some(task),
                Event::Status(doing) => st.status = Some(doing),
                Event::Routine(r) => new_routines.push(r),
                Event::Picture(path) => st.pictures.push(path),
                Event::PictureByComputer(what) => st.picture_job = Some(what),
                Event::Remember(fact) => remembered.push((true, fact)),
                Event::Forget(words) => remembered.push((false, words)),
                Event::Learned(rule) => learned.push(rule),
                Event::Suggest(s) => suggested = Some(s),
                Event::Post(d) => to_send = Some(d),
                Event::RunTool(p) => to_run = Some(p),
                Event::Note(n) => {
                    if st.looked_up.chars().count() < LOOKED_UP_MAX {
                        st.looked_up.push_str(&format!("{}\n", n.trim()));
                    }
                }
                Event::Delta(piece) => {
                    st.text.push_str(&piece);
                    if st.pending.as_memo {
                        continue;
                    }
                    let Some(chat) = self.data.chats.iter_mut().find(|c| c.id == chat_id) else { continue };
                    let shown = reply::visible(&st.text);
                    match st.msg_index {
                        Some(i) if i < chat.messages.len() => chat.messages[i].text = shown,
                        _ => {
                            chat.messages.push(model::msg(Sender::Bot, &shown));
                            st.msg_index = Some(chat.messages.len() - 1);
                        }
                    }
                }
                Event::Done(result) => {
                    if let Ok(t) = &result {
                        reply_log(&format!("chat {chat_id}: reply finished, {} characters", t.chars().count()));
                    }
                    finished = Some(result)
                }
            }
        }
        if let Some(server) = &self.phone {
            match &finished {
                None => server.live_update(chat_id, &st.text, false, None),
                Some(Ok(full)) => server.live_update(chat_id, full, true, None),
                Some(Err(e)) => server.live_update(chat_id, &st.text, true, Some(reply::scrub(e))),
            }
        }
        for (id, job) in &started {
            self.task_started(*id, job);
        }
        // Lasting facts the Bot learned (or was asked to forget) go in the memory all Bots share.
        if !remembered.is_empty() {
            for (add, text) in remembered {
                if add {
                    if model::remember(&mut self.data.shared_memory, &text) {
                        reply_log(&format!("chat {chat_id}: remembered a fact ({} characters)", text.chars().count()));
                    }
                } else {
                    let gone = model::forget(&mut self.data.shared_memory, &text);
                    reply_log(&format!("chat {chat_id}: forgot {gone} fact(s)"));
                }
            }
            self.save();
        }
        // A Slack or Teams message the Bot drafted: a card, sent only when Send it is pressed.
        if let Some(d) = to_send.take() {
            if let Some(chat) = self.data.chat_mut(chat_id) {
                let mut card = model::msg(Sender::Bot, &format!("{}{}", DRAFT_FOR, crate::chatapps::draft_place(&d)));
                card.question = d.text.clone();
                card.choices = vec![crate::chatapps::SEND.to_string(), crate::chatapps::DONT.to_string()];
                chat.messages.push(card);
            }
            self.save();
        }
        // A plug-in tool call that changes something: a card, run only when Run it is pressed.
        if let Some(p) = to_run.take() {
            if let Some(chat) = self.data.chat_mut(chat_id) {
                let mut card = model::msg(Sender::Bot, &format!("{TOOL_CARD}{}.{}", p.server, p.tool));
                card.question = crate::mcp::plain_args(&p.args);
                card.looked_up = p.args.to_string();
                card.choices = vec![crate::mcp::RUN.to_string(), crate::mcp::DONT.to_string()];
                chat.messages.push(card);
            }
            self.save();
        }
        // A change the Bot suggests to its own instructions: asked as a card (Update / Not now).
        if let Some(s) = suggested.take() {
            let name = self.data.chat(chat_id).and_then(|c| self.data.bot(c.bot_id)).map(|b| b.name.clone()).unwrap_or_default();
            if let Some(chat) = self.data.chat_mut(chat_id) {
                let mut card = model::msg(Sender::Bot, &format!("Suggestion from {name}"));
                card.question = s.clone();
                card.choices = vec![SUGGEST_YES.to_string(), SUGGEST_NO.to_string()];
                chat.messages.push(card);
            }
            self.save();
        }
        // Lessons the Bot learned about its own job go on that Bot's own list.
        if !learned.is_empty() {
            let bot_id = self.data.chat(chat_id).map(|c| c.bot_id).unwrap_or_else(|| self.data.current_bot().id);
            if let Some(bot) = self.data.bots.iter_mut().find(|b| b.id == bot_id) {
                for rule in learned {
                    if model::learn(&mut bot.memory, &rule) {
                        reply_log(&format!("chat {chat_id}: learned a lesson ({} characters)", rule.chars().count()));
                    }
                }
            }
            self.save();
        }
        // A reminder or routine the Bot set: saved for the Bot whose chat this is.
        if !new_routines.is_empty() {
            let bot_id = self.data.chat(chat_id).map(|c| c.bot_id).unwrap_or_else(|| self.data.current_bot().id);
            for mut r in new_routines {
                r.id = self.data.next_id();
                r.bot_id = bot_id;
                reply_log(&format!("chat {chat_id}: routine set ({})", crate::routines::schedule_text(&r)));
                self.data.routines.push(r);
            }
            self.phone_published = f64::NEG_INFINITY;
            self.save();
        }
        if !jobs.is_empty() || !started.is_empty() {
            for d in jobs {
                self.keep_team_job(d);
            }
            self.save();
        }
        let Some(result) = finished else { return };
        let Some(st) = self.streaming.take() else { return };
        // A skill the Bot picked for itself stays in use in this chat too.
        if let Some(name) = crate::skills::wanted(&st.text).filter(|n| crate::skills::load().iter().any(|s| s.on && s.name.eq_ignore_ascii_case(n))) {
            if let Some(chat) = self.data.chat_mut(chat_id) {
                chat.skill = name;
            }
        }
        match result {
            Ok(full) if st.pending.as_memo => self.make_memo(ui, chat_id, &full),
            Ok(full) => {
                // A question the Bot ended with becomes a card of options under the message.
                let (shown, ask) = reply::split_ask(&full);
                // On a call: Bots brought on, a plan to go and do, and whose line it was.
                let shown = match st.on_call {
                    Some((host, speaker)) => self.after_call_line(ui, chat_id, host, speaker, &full, &shown),
                    None => shown,
                };
                if let Some(chat) = self.data.chat_mut(chat_id) {
                    let i = match st.msg_index {
                        Some(i) if i < chat.messages.len() => {
                            chat.messages[i].text = shown.clone();
                            i
                        }
                        _ => {
                            chat.messages.push(model::msg(Sender::Bot, &shown));
                            chat.messages.len() - 1
                        }
                    };
                    chat.messages[i].looked_up = st.looked_up.chars().take(LOOKED_UP_MAX).collect();
                    // A card made for this answer (the forecast) goes with it.
                    for path in &st.pictures {
                        if let Some(a) = model::Attachment::from_path(path) {
                            chat.messages[i].attachments.push(a);
                        }
                    }
                    if let Some(a) = ask {
                        let m = &mut chat.messages[i];
                        m.question = a.question;
                        m.choices = a.choices;
                        m.multi = a.multi;
                    }
                }
                self.reply_error = None;
                self.after_reply(ui, chat_id, &shown);
                if let Some(task) = st.computer {
                    self.computer_task(ui, chat_id, task);
                } else if let Some(what) = st.picture_job {
                    // The picture is made in Gemini on this PC; what it downloads is put in the chat afterwards.
                    // A "Save as" window left open by the last picture would stop this one being asked for.
                    control::win::close_save_dialogs();
                    self.picture_watch = Some((chat_id, std::time::SystemTime::now(), None));
                    self.computer_task_in(ui, chat_id, crate::pictures::computer_task(&what), false);
                    if let Some(c) = self.control.as_mut() {
                        c.quiet = true;
                    }
                }
            }
            Err(e) => {
                // Kept in reply-errors.log too (never the key), so a failed reply can be looked into.
                reply_log(&format!("chat {chat_id}: {}", reply::scrub(&e)));
                let line = if e == reply::CANT_REACH {
                    Some(format!("{} · trying again", reply::last_failure()))
                } else if e == reply::KEY_REJECTED {
                    Some(reply::last_failure())
                } else if e == reply::NEED_KEY {
                    Some("No Claude API key saved yet".to_string())
                } else if e == reply::NOT_READY {
                    None
                } else {
                    Some(reply::scrub(&e))
                };
                if let Some(line) = line {
                    eprintln!("Reply failed: {line}");
                    self.reply_error = Some((chat_id, line));
                }
                if let (Some(i), Some(chat)) = (st.msg_index, self.data.chat_mut(chat_id)) {
                    if i < chat.messages.len() && chat.messages[i].text.trim().is_empty() {
                        chat.messages.remove(i);
                    }
                }
                // Said in the chat too, so it shows on the phone (not only as a line on the PC).
                // Connection problems retry by themselves, so they aren't.
                if e != reply::CANT_REACH && e != reply::NOT_READY {
                    if let Some(chat) = self.data.chat_mut(chat_id) {
                        chat.messages.push(model::msg(Sender::Bot, &format!("Sorry, I couldn't answer that: {}", reply::scrub(&e))));
                    }
                }
                if e == reply::NOT_READY {
                    self.start_ai(ui);
                    self.retry_chat = Some(chat_id);
                    self.retry_at = ui.input(|i| i.time) + 3.0;
                    self.notify_inline(ui, &e, None);
                } else if e == reply::CANT_REACH {
                    self.notify_retry(ui, chat_id);
                } else if e == reply::NEED_KEY || e == reply::KEY_REJECTED {
                    self.key_retry = Some(chat_id);
                    self.notify_inline(ui, &e, None);
                } else {
                    self.notify_inline(ui, &e, None);
                }
            }
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    /// Marks unread, counts it and sends a Windows notification when you're away.
    fn after_reply(&mut self, ui: &Ui, chat_id: u64, text: &str) {
        let current = self.data.current_chat;
        let focused = ui.input(|i| i.focused);
        self.data.count(&week_now(), |u| u.replies += 1);
        let bot_id = self.data.chat(chat_id).map(|c| c.bot_id).unwrap_or(0);
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.unread = chat_id != current || !focused;
        }
        let wants = self.data.bot(bot_id).is_none_or(|b| b.notifications);
        // Your phone gets a message too (Bot Chat closed on it), unless you're
        // looking at this chat right now on the phone or on the PC.
        let on_pc = focused && chat_id == current;
        if wants && self.persist && !on_pc && !crate::push::looking(chat_id) {
            let name = self.data.bot(bot_id).map(|b| b.name.clone()).unwrap_or_default();
            let start: String = crate::markdown::plain(text).replace(['\n', '\t'], " ").chars().take(160).collect();
            crate::push::send(&name, &start, chat_id);
        }
        if wants && !focused && self.persist {
            let name = self.data.bot(bot_id).map(|b| b.name.clone()).unwrap_or_default();
            let start: String = crate::markdown::plain(text).replace(['\n', '\t'], " ").chars().take(120).collect();
            if self.notifier.is_none() {
                self.notifier = Helper::start("notify", ui.ctx()).ok();
            }
            if let Some(n) = self.notifier.as_mut() {
                n.send(&format!("NOTE {chat_id}\t{name}\t{start}"));
            }
        }
    }

    /// Says what an update did (or why it failed), and switches to a downloaded one while you're away.
    fn poll_updates(&mut self, ui: &Ui) {
        if !self.persist || crate::update::BUILD == 0 {
            return;
        }
        let (now, focused) = ui.input(|i| (i.time, i.viewport().focused.unwrap_or(true)));
        if focused || self.last_here <= 0.0 {
            self.last_here = now;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(20));
        if now < self.next_update_look {
            return;
        }
        self.next_update_look = now + 15.0;
        if let Some(said) = crate::update::news() {
            let Some(bot) = self.data.bots.first().map(|b| b.id) else { return };
            let Some(chat) = self.data.chats.iter_mut().find(|c| c.bot_id == bot) else { return };
            chat.messages.push(model::msg(Sender::Bot, &said));
            chat.unread = true;
            let chat_id = chat.id;
            self.save();
            self.phone_published = f64::NEG_INFINITY;
            if self.notifier.is_none() {
                self.notifier = Helper::start("notify", ui.ctx()).ok();
            }
            if let Some(n) = self.notifier.as_mut() {
                n.send(&format!("NOTE {chat_id}\tBot Chat update\t{}", said.chars().take(180).collect::<String>().replace(['\n', '\t'], " ")));
            }
        }
        let ready = crate::update::READY.load(std::sync::atomic::Ordering::SeqCst) > 0;
        let busy = self.busy() || self.call.is_some() || !self.routine_jobs.is_empty() || self.control.as_ref().is_some_and(|c| c.running()) || !self.draft.trim().is_empty() || !self.draft_files.is_empty();
        if ready && self.data.settings.auto_updates && crate::update::away_enough(focused, busy, now - self.last_here) {
            self.save();
            crate::update::restart(ui.ctx());
        }
    }

    fn poll_notifier(&mut self, ui: &Ui) {
        let Some(n) = &self.notifier else { return };
        for ev in n.events() {
            if let VoiceEvent::Clicked(id) = ev {
                if let Ok(id) = id.parse::<u64>() {
                    self.open_chat(id);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }
    }

    // ---------- voice messages ----------

    /// Speaks `text` into a WAV file with the Bot's voice; it's posted when ready.
    fn make_memo(&mut self, ui: &Ui, chat_id: u64, text: &str) {
        let Some(dir) = model::app_dir().map(|d| d.join("voice")) else { return };
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        // Voice on ChatGPT with a key: OpenAI speaks it (Windows' voice otherwise).
        if self.account.voice_uses_chatgpt() && !self.account.openai_key.trim().is_empty() {
            let path = dir.join(format!("{}.wav", routines::now_local().format("%Y%m%d-%H%M%S-%3f")));
            let spoken = crate::markdown::plain(text).replace(['\n', '\t'], " ");
            let key = self.account.openai_key.clone();
            let p = path.to_string_lossy().to_string();
            self.openai_memos.push((p.clone(), reply::speak_async(key, spoken, path, ui.ctx().clone())));
            self.memo_jobs.insert(p, (chat_id, text.to_string()));
            return;
        }
        if self.memo_maker.is_none() {
            match Helper::start("memo", ui.ctx()) {
                Ok(mut h) => {
                    if !self.data.voice.voice.is_empty() {
                        h.send(&format!("VOICE {}", self.data.voice.voice));
                    }
                    h.send(&format!("RATE {}", voice::rate_for(self.data.voice.speed)));
                    self.memo_maker = Some(h);
                }
                Err(e) => {
                    self.notify_inline(ui, &e, None);
                    if let Some(chat) = self.data.chat_mut(chat_id) {
                        chat.messages.push(model::msg(Sender::Bot, text));
                    }
                    return;
                }
            }
        }
        let path = dir.join(format!("{}.wav", routines::now_local().format("%Y%m%d-%H%M%S-%3f"))).to_string_lossy().to_string();
        let spoken = crate::markdown::plain(text).replace(['\n', '\t'], " ");
        if let Some(h) = self.memo_maker.as_mut() {
            h.send(&format!("MEMO {path}\t{spoken}"));
        }
        self.memo_jobs.insert(path, (chat_id, text.to_string()));
    }

    /// Voice messages spoken by OpenAI: post them when the audio is ready.
    fn poll_openai_memos(&mut self, ui: &Ui) {
        for (path, rx) in std::mem::take(&mut self.openai_memos) {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => self.openai_memos.push((path, rx)),
                Ok(Ok(path)) => {
                    let Some((chat_id, text)) = self.memo_jobs.remove(&path) else { continue };
                    let secs = voice::wav_seconds(std::path::Path::new(&path));
                    if let Some(chat) = self.data.chat_mut(chat_id) {
                        chat.messages.push(model::Message { kind: MsgKind::Memo { path, secs }, ..model::msg(Sender::Bot, &text) });
                    }
                    self.after_reply(ui, chat_id, &text);
                    self.scroll_to_bottom = true;
                    self.save();
                }
                Ok(Err(e)) => {
                    let Some((chat_id, text)) = self.memo_jobs.remove(&path) else { continue };
                    // No OpenAI voice: post the answer as text and say why.
                    eprintln!("OpenAI voice message failed: {}", reply::scrub(&e));
                    if let Some(chat) = self.data.chat_mut(chat_id) {
                        chat.messages.push(model::msg(Sender::Bot, &text));
                    }
                    if e == reply::NEED_OPENAI_KEY || e == reply::OPENAI_KEY_REJECTED {
                        self.need_openai_key(ui, &e);
                    } else {
                        self.notify_inline(ui, &format!("Couldn't record the voice message: {e}"), None);
                    }
                    self.after_reply(ui, chat_id, &text);
                    self.save();
                }
                Err(_) => {
                    self.memo_jobs.remove(&path);
                }
            }
        }
    }

    fn poll_memos(&mut self, ui: &Ui) {
        self.poll_openai_memos(ui);
        let Some(h) = &self.memo_maker else { return };
        for ev in h.events() {
            match ev {
                VoiceEvent::Saved(path) => {
                    let Some((chat_id, text)) = self.memo_jobs.remove(&path) else { continue };
                    let secs = voice::wav_seconds(std::path::Path::new(&path));
                    if let Some(chat) = self.data.chat_mut(chat_id) {
                        chat.messages.push(model::Message { kind: MsgKind::Memo { path, secs }, ..model::msg(Sender::Bot, &text) });
                    }
                    self.after_reply(ui, chat_id, &text);
                    self.scroll_to_bottom = true;
                    self.save();
                }
                VoiceEvent::Error(e) => self.notify_inline(ui, &format!("Couldn't record the voice message: {e}"), None),
                _ => {}
            }
        }
    }

    /// Play or pause a voice message (only one plays at a time); `seek` jumps.
    pub fn play_memo(&mut self, path: &str, seek: Option<f32>) {
        let same = self.player.as_ref().is_some_and(|p| p.path == path);
        if !same {
            self.player = Player::open(path).ok();
        }
        let Some(p) = self.player.as_mut() else { return };
        match seek {
            Some(f) => p.play_from(f),
            None if p.playing => p.pause(),
            None => {
                let at = p.progress();
                p.play_from(at);
            }
        }
    }

    // ---------- dictation ----------

    pub fn toggle_dictation(&mut self, ui: &Ui) {
        if self.dictation.take().is_some() {
            return;
        }
        if self.call.is_some() {
            return;
        }
        match Helper::start("dictate", ui.ctx()) {
            Ok(helper) => self.dictation = Some(Dictation { helper, level: 0.0, partial: String::new(), ready: false }),
            Err(e) => self.mic_problem(ui, &e),
        }
    }

    fn mic_problem(&mut self, ui: &Ui, detail: &str) {
        let text = if detail.to_lowercase().contains("audio") || detail.to_lowercase().contains("device") {
            "No microphone is available. Check that one is plugged in and allowed in Windows privacy settings.".to_string()
        } else if detail.to_lowercase().contains("recogni") {
            "Windows speech recognition isn't set up for your language yet.".to_string()
        } else {
            format!("The microphone didn't start: {detail}")
        };
        self.notify_inline(ui, &text, Some(("Microphone", SettingsTab::General, "Microphone")));
    }

    fn poll_dictation(&mut self, ui: &Ui) {
        let Some(d) = self.dictation.as_mut() else { return };
        let mut stop = None;
        for ev in d.helper.events() {
            match ev {
                VoiceEvent::Ready => d.ready = true,
                VoiceEvent::Level(l) => d.level = l,
                VoiceEvent::Partial(t) => d.partial = t,
                VoiceEvent::Final(t) => {
                    d.partial.clear();
                    let sep = if self.draft.is_empty() || self.draft.ends_with([' ', '\n']) { "" } else { " " };
                    self.draft.push_str(sep);
                    self.draft.push_str(&t);
                    self.focus_composer = true;
                }
                VoiceEvent::Error(e) => stop = Some(Some(e)),
                VoiceEvent::End => stop = Some(None),
                _ => {}
            }
        }
        if let Some(problem) = stop {
            self.dictation = None;
            if let Some(e) = problem {
                self.mic_problem(ui, &e);
            }
        }
    }

    // ---------- voice calls ----------

    pub fn start_call(&mut self, ui: &Ui) {
        if self.call.is_some() {
            return;
        }
        desk_log("call button");
        // The quick way first: the live voice (ChatGPT's real-time speech, as on the phone) in a
        // small window of its own. It answers in about a second; the call in the bar below takes
        // four or five, because it listens, thinks and speaks as three separate steps.
        // (BOTCHAT_BAR_CALL=1 keeps the call in the bar.)
        let live = crate::tts::realtime_on() && !self.account.openai_key.trim().is_empty() && self.account.voice_uses_chatgpt() && std::env::var_os("BOTCHAT_BAR_CALL").is_none();
        if live && crate::phone::open_live_call(self.data.current_chat) {
            desk_log("live call opened in its own window");
            return;
        }
        if self.account.model.is_empty() {
            desk_log("no AI model set yet");
            self.start_ai(ui);
            self.notify_inline(ui, reply::NOT_READY, None);
            return;
        }
        self.dictation = None;
        // OpenAI listens when there's a key and a microphone; otherwise Windows
        // speech does, and the call says so once.
        let has_key = !self.account.openai_key.trim().is_empty();
        // No key: the PC's own speech to text (whisper) listens, if it's installed.
        let local = crate::stt::model().is_some();
        let (recorder, note) = if has_key || local {
            match crate::listen::start(ui.ctx()) {
                Ok(r) => (Some(r), String::new()),
                Err(e) => (None, format!("{e} Listening with Windows speech instead.")),
            }
        } else {
            (None, "No ChatGPT key yet: Windows speech listens and Claude answers.".to_string())
        };
        desk_log(&format!("listening: {} (openai key {}, whisper {}) {}", if recorder.is_some() { "recorder" } else { "windows speech" }, has_key, local, note));
        if !has_key && !local && self.account.voice_uses_chatgpt() {
            self.need_openai_key(ui, "Voice uses ChatGPT. Until you add the key in Settings → General → ChatGPT (OpenAI), Windows speech listens and Claude answers.");
        }
        match Helper::start(if recorder.is_some() { "speak" } else { "call" }, ui.ctx()) {
            Ok(mut helper) => {
                if !self.data.voice.voice.is_empty() {
                    helper.send(&format!("VOICE {}", self.data.voice.voice));
                }
                helper.send(&format!("RATE {}", voice::rate_for(self.data.voice.speed)));
                let now = ui.input(|i| i.time);
                let bot_id = self.data.current_bot().id;
                self.call = Some(Call {
                    bot_id,
                    chat_id: self.data.current_chat,
                    started: now,
                    helper,
                    muted: false,
                    phase: CallPhase::Connecting,
                    level: 0.0,
                    heard: String::new(),
                    turns: Vec::new(),
                    answer: None,
                    speech: None,
                    speaker: None,
                    recorder,
                    transcribing: None,
                    note,
                    live: false,
                    answering: bot_id,
                });
            }
            Err(e) => {
                desk_log(&format!("voice helper didn't start: {e}"));
                self.mic_problem(ui, &e)
            }
        }
        desk_log(if self.call.is_some() { "call started" } else { "call not started" });
    }

    pub fn hang_up(&mut self, ui: &Ui) {
        let Some(call) = self.call.take() else { return };
        // Everyone brought onto the call leaves with you.
        self.groups.remove(&call.chat_id);
        let now = ui.input(|i| i.time);
        let secs = call.seconds(now);
        desk_log(&format!("call ended after {secs}s, {} turns", call.turns.len()));
        self.data.count(&week_now(), |u| u.call_seconds += secs as u64);
        // A call that never got going (no microphone, ended at once) leaves no line.
        let empty = secs == 0 && call.turns.is_empty();
        if let Some(chat) = self.data.chat_mut(call.chat_id).filter(|_| !empty) {
            let title = call_title(&call.turns);
            let summary = format!("{title} · {}", crate::chat_view::clock(secs));
            chat.messages.push(model::Message { kind: MsgKind::Call { secs, turns: call.turns, title, rating: None }, ..model::msg(Sender::User, &summary) });
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    fn poll_call(&mut self, ui: &Ui) {
        let Some(call) = self.call.as_mut() else { return };
        let mut ended: Option<Option<String>> = None;
        let mut ask_now = false;
        for ev in call.helper.events() {
            match ev {
                VoiceEvent::Ready => call.phase = CallPhase::Listening,
                VoiceEvent::Level(l) => call.level = l,
                VoiceEvent::Partial(t) if !call.muted => call.heard = t,
                VoiceEvent::SpeechStart => {
                    // Barge-in: talking over the Bot stops it and it listens.
                    if call.phase == CallPhase::Speaking && !call.muted && call.level > BARGE_IN_LEVEL {
                        call.helper.send("HUSH");
                        if let Some(s) = call.speaker.as_mut() {
                            s.pause();
                        }
                        call.speaker = None;
                        call.speech = None;
                        call.phase = CallPhase::Listening;
                    }
                }
                VoiceEvent::Final(t) => {
                    let listening = matches!(call.phase, CallPhase::Listening | CallPhase::Connecting);
                    if !call.muted && listening && !t.trim().is_empty() {
                        // Kept on screen while the Bot thinks, so you see what was heard.
                        call.heard = t.clone();
                        call.turns.push(Turn { who: Sender::User, text: t, at: clock_now() });
                        call.phase = CallPhase::Thinking;
                        ask_now = true;
                    }
                }
                VoiceEvent::SpokeDone => {
                    if call.phase == CallPhase::Speaking {
                        call.phase = CallPhase::Listening;
                    }
                }
                VoiceEvent::Error(e) => {
                    desk_log(&format!("voice helper error: {e}"));
                    ended = Some(Some(e))
                }
                VoiceEvent::End => {
                    desk_log("voice helper ended");
                    ended = Some(None)
                }
                _ => {}
            }
        }
        // OpenAI listening: one utterance at a time, only while listening.
        if call.recorder.is_some() {
            let listening = call.phase == CallPhase::Listening && !call.muted && call.transcribing.is_none();
            let events = call.recorder.as_ref().map(|r| {
                r.pause(!listening);
                r.events()
            });
            for ev in events.unwrap_or_default() {
                match ev {
                    crate::listen::Heard::Level(l) => call.level = l,
                    crate::listen::Heard::Start if listening => call.heard = "…".into(),
                    crate::listen::Heard::Utterance(wav) if listening => {
                        desk_log(&format!("utterance captured {} bytes", wav.len()));
                        call.heard = "…".into();
                        call.transcribing = Some(if self.account.openai_key.trim().is_empty() {
                            crate::stt::transcribe_async(wav, ui.ctx().clone())
                        } else {
                            reply::transcribe_async(self.account.openai_key.clone(), wav, ui.ctx().clone())
                        });
                    }
                    crate::listen::Heard::Error(e) => call.note = e,
                    _ => {}
                }
            }
            if let Some(result) = call.transcribing.as_ref().and_then(|rx| rx.try_recv().ok()) {
                call.transcribing = None;
                desk_log(&match &result {
                    Ok(t) => format!("heard {} characters", t.chars().count()),
                    Err(e) => format!("speech to text failed: {}", reply::scrub(e)),
                });
                match result {
                    Ok(t) if !t.trim().is_empty() => {
                        call.heard = t.clone();
                        call.turns.push(Turn { who: Sender::User, text: t, at: clock_now() });
                        call.phase = CallPhase::Thinking;
                        ask_now = true;
                    }
                    Ok(_) => call.heard.clear(),
                    Err(e) => {
                        call.heard.clear();
                        call.note = e;
                    }
                }
            }
        }
        if ask_now {
            let (bot_id, chat_id) = (call.bot_id, call.chat_id);
            let turns = call.turns.clone();
            let mut history: Vec<model::Message> = self.data.chat(chat_id).map(|c| c.messages.clone()).unwrap_or_default();
            history.extend(turns.iter().map(|t| model::msg(t.who, &t.text)));
            // Whoever is spoken to answers (Bots can be brought onto the call), in their own voice.
            let heard = turns.iter().rev().find(|t| t.who == Sender::User).map(|t| t.text.clone()).unwrap_or_default();
            let (speaker, persona) = self.call_turn(chat_id, bot_id, &heard);
            if let Some(call) = self.call.as_mut() {
                call.answering = speaker;
            }
            let chatgpt = self.account.voice_uses_chatgpt() && !self.account.openai_key.trim().is_empty();
            if chatgpt || crate::tts::natural_ready() {
                // Live: the answer streams in and is read aloud a sentence at a time,
                // in the Bot's own voice (ChatGPT's when calls use ChatGPT).
                let voice = self.voice_of(speaker);
                let stem = std::env::temp_dir().join(format!("botchat-call-{}-{}", std::process::id(), turns.len()));
                desk_log(&format!("asking (live, voice {})", crate::tts::resolve(&voice, chatgpt)));
                let (text_rx, audio_rx) = reply::voice_live(persona, history, &self.account_for(speaker), voice, stem, ui.ctx().clone());
                if let Some(call) = self.call.as_mut() {
                    call.answer = Some(text_rx);
                    call.speech = Some(audio_rx);
                    call.live = true;
                }
            } else {
                let rx = reply::ask_voice(persona, history, &self.account_for(speaker), ui.ctx().clone());
                if let Some(call) = self.call.as_mut() {
                    call.answer = Some(rx);
                    call.live = false;
                }
            }
        }
        let mut call_line = None;
        if let Some(call) = self.call.as_mut() {
            if let Some(result) = call.answer.as_ref().and_then(|rx| rx.try_recv().ok()) {
                call.answer = None;
                desk_log(&match &result {
                    Ok(t) => format!("reply arrived, {} characters", t.chars().count()),
                    Err(e) => format!("reply failed: {}", reply::scrub(e)),
                });
                match result {
                    Ok(raw) => {
                        // Lines that bring Bots on or send one off are dealt with below, never said.
                        let text = crate::group::strip(&raw);
                        call_line = Some((call.chat_id, call.bot_id, call.answering, raw));
                        call.turns.push(Turn { who: Sender::Bot, text: text.clone(), at: clock_now() });
                        call.heard.clear();
                        let spoken = crate::markdown::plain(&text);
                        if call.live {
                            // Already being read aloud, part by part.
                        } else if self.account.voice_uses_chatgpt() && !self.account.openai_key.trim().is_empty() {
                            // OpenAI's voice; Windows' voice if that fails.
                            let path = std::env::temp_dir().join(format!("botchat-call-{}-{}.wav", std::process::id(), call.turns.len()));
                            call.speech = Some(reply::speak_async(self.account.openai_key.clone(), spoken, path, ui.ctx().clone()));
                        } else if crate::tts::natural_ready() {
                            // The Bot's own natural voice (the one it has on the phone), a sentence at a time.
                            let bots: Vec<(u64, &str, &str)> = self.data.bots.iter().map(|b| (b.id, b.name.as_str(), b.voice.as_str())).collect();
                            let picked = bots.iter().find(|b| b.0 == call.answering).map(|b| b.2.to_string()).filter(|v| !v.is_empty());
                            let voice = picked.or_else(|| crate::tts::auto_voices(&bots).remove(&call.answering)).unwrap_or_else(|| "auto".into());
                            let stem = std::env::temp_dir().join(format!("botchat-call-{}-{}", std::process::id(), call.turns.len()));
                            call.speech = Some(crate::tts::speak_parts_async(spoken, voice, stem, ui.ctx().clone()));
                        } else {
                            call.helper.send(&format!("SAY {spoken}"));
                            call.phase = CallPhase::Speaking;
                        }
                    }
                    Err(e) => {
                        call.phase = CallPhase::Listening;
                        if call.live {
                            call.speech = None;
                        }
                        if e == reply::NEED_OPENAI_KEY || e == reply::OPENAI_KEY_REJECTED {
                            self.need_openai_key(ui, &e);
                        } else {
                            self.notify_inline(ui, &e, None);
                        }
                    }
                }
            }
        }
        // A line on the call: Bots it brings on join, a plan it agreed goes off to be done,
        // and a guest's line is kept with its name.
        if let Some((chat_id, host, speaker, raw)) = call_line {
            let kept = self.after_call_line(ui, chat_id, host, speaker, &raw, &crate::group::strip(&raw));
            if let Some(t) = self.call.as_mut().and_then(|c| c.turns.last_mut()) {
                t.text = kept;
            }
        }
        if let Some(call) = self.call.as_mut() {
            // The next part of the reply, once the one before has finished playing.
            let next = if call.speaker.is_none() { call.speech.as_ref().map(|rx| rx.try_recv()) } else { None };
            if let Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) = next {
                // Everything has been said.
                call.speech = None;
                if matches!(call.phase, CallPhase::Speaking | CallPhase::Thinking) {
                    call.phase = CallPhase::Listening;
                }
            }
            if let Some(Ok(result)) = next {
                let played = result.as_ref().ok().and_then(|path| Player::open_as(path, voice::CALL_ALIAS).ok()).map(|mut p| {
                    p.play_from(0.0);
                    p
                });
                desk_log(&match (&played, &result) {
                    (Some(p), _) if p.playing => "speaking a part".to_string(),
                    (_, Err(e)) => format!("natural voice failed, using the Windows voice: {}", reply::scrub(e)),
                    _ => "couldn't play the voice, using the Windows voice".to_string(),
                });
                match played {
                    Some(p) if p.playing => call.speaker = Some(p),
                    _ => {
                        if let Err(e) = &result {
                            eprintln!("OpenAI voice unavailable, using the Windows voice: {}", reply::scrub(e));
                        }
                        call.speech = None;
                        let last = call.turns.iter().rev().find(|t| t.who == Sender::Bot).map(|t| crate::markdown::plain(&t.text)).unwrap_or_default();
                        call.helper.send(&format!("SAY {last}"));
                    }
                }
                call.phase = CallPhase::Speaking;
            }
            if let Some(s) = call.speaker.as_mut() {
                s.progress();
                if !s.playing {
                    let path = s.path.clone();
                    call.speaker = None;
                    let _ = std::fs::remove_file(path);
                    // More of the reply may still be coming; listening starts after the last part.
                    if call.phase == CallPhase::Speaking && call.speech.is_none() {
                        call.phase = CallPhase::Listening;
                    }
                    ui.ctx().request_repaint();
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if let Some(problem) = ended {
            if let Some(e) = &problem {
                self.mic_problem(ui, e);
            }
            self.hang_up(ui);
        }
    }

    pub fn toggle_mute(&mut self) {
        if let Some(c) = self.call.as_mut() {
            c.muted = !c.muted;
            c.heard.clear();
        }
    }

    // ---------- the meeting note-taker ----------

    fn say_in(&mut self, chat_id: u64, text: &str) {
        let current = self.data.current_chat;
        if let Some(chat) = self.data.chat_mut(chat_id) {
            chat.messages.push(model::msg(Sender::Bot, text));
            if chat_id != current {
                chat.unread = true;
            }
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    fn start_meeting(&mut self, ui: &Ui, chat_id: u64, bot_id: u64) {
        match crate::meeting::start(chat_id, bot_id, ui.ctx().clone()) {
            Ok(m) => {
                self.meeting = Some(m);
                self.say_in(chat_id, "I'm listening. Keep your meeting (Google Meet, Teams, Zoom...) going on this PC with its sound coming out of the PC, and I'll write down what everyone says, you included. You can ask me what's been said at any time (\"what did they just say?\", \"what have I got to do so far?\"). Say **stop** when it's over and I'll send you the notes; if you close the meeting I'll stop by myself.");
            }
            Err(e) => self.say_in(chat_id, &format!("I can't listen to the meeting: {e}")),
        }
    }

    fn stop_meeting(&mut self, chat_id: u64) {
        let Some(m) = self.meeting.as_ref() else { return };
        m.stop();
        let mins = m.minutes();
        self.meeting_stop = Some(std::time::Instant::now());
        self.say_in(chat_id, &format!("Stopped listening after {mins} min. Writing up the notes\u{2026}"));
    }

    /// Looks every few seconds for a meeting on this PC (a Google Meet tab, Teams, Zoom).
    /// One starts: the note-taker offers to listen (it never starts by itself, so nobody is
    /// recorded without the person choosing to). The window closes while it's listening:
    /// it stops and writes the notes.
    fn watch_for_meetings(&mut self, ui: &Ui) {
        if self.meet_checked.elapsed().as_secs() < 6 {
            return;
        }
        self.meet_checked = std::time::Instant::now();
        ui.ctx().request_repaint_after(Duration::from_secs(7));
        let Some((chat_id, _)) = self.data.bots.iter().find(|b| b.title.to_lowercase().contains("meeting")).and_then(|b| self.data.chats.iter().find(|c| c.bot_id == b.id).map(|c| (c.id, b.id))) else { return };
        match crate::control::win::meeting_open() {
            Some(kind) => {
                self.meet_gone = None;
                let listening = self.meeting.is_some();
                if listening {
                    self.meet_window_seen = true;
                } else if !self.meet_offered && self.meeting_summary.is_none() {
                    self.meet_offered = true;
                    let text = format!("It looks like you're in a {kind} meeting on this PC. Say **take notes** and I'll listen and write it up for you. Tell the others you're taking notes with a note-taker.");
                    self.say_in(chat_id, &text);
                    self.after_reply(ui, chat_id, &text);
                }
            }
            None => {
                let gone = *self.meet_gone.get_or_insert_with(std::time::Instant::now);
                // Gone for a while (not just a tab switch): the offer can be made again next time.
                if gone.elapsed().as_secs() >= 45 {
                    self.meet_offered = false;
                }
                // Was listening to a meeting whose window has now been closed for 30 s: write it up.
                if self.meet_window_seen && self.meeting.is_some() && self.meeting_stop.is_none() && gone.elapsed().as_secs() >= 30 {
                    self.meet_window_seen = false;
                    if let Some(chat) = self.meeting.as_ref().map(|m| m.chat) {
                        self.say_in(chat, "The meeting window has closed, so I'll stop here.");
                        self.stop_meeting(chat);
                    }
                }
            }
        }
        if self.meeting.is_none() {
            self.meet_window_seen = false;
        }
    }

    /// The meeting: problems said in the chat; once stopped and everything is
    /// written down, the notes are made (by the note-taker, on Claude) and sent.
    fn poll_meeting(&mut self, ui: &Ui) {
        self.watch_for_meetings(ui);
        // A question asked during the meeting: answered once the others' newest words are written
        // down (at least 2.5 s, so the piece being heard is cut and done), or after 12 s whatever.
        if let Some((chat, _, since)) = self.meeting_question.as_ref() {
            let caught_up = self.meeting.as_ref().is_none_or(|m| m.others_pending.load(std::sync::atomic::Ordering::SeqCst) == 0);
            let waited = since.elapsed().as_millis();
            if !self.busy() && ((waited >= 2500 && caught_up) || waited >= 8_000) {
                let chat = *chat;
                let (_, text, _) = self.meeting_question.take().expect("question");
                self.meeting_answering = true;
                self.send_to(ui, chat, &text);
                self.meeting_answering = false;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
        } else if !self.busy() {
            // The "stop" that was kept back while a question was answered.
            if let Some((chat, text)) = self.meeting_stop_wanted.take() {
                if let Some(c) = self.data.chat_mut(chat) {
                    c.messages.push(model::msg(Sender::User, &text));
                }
                if self.meeting.as_ref().is_some_and(|m| m.chat == chat) && self.meeting_stop.is_none() {
                    self.stop_meeting(chat);
                }
            }
        } else if self.meeting_stop_wanted.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        let problems: Vec<String> = self.meeting.as_ref().map(|m| m.problems.try_iter().collect()).unwrap_or_default();
        if let Some(chat) = self.meeting.as_ref().map(|m| m.chat) {
            for p in problems {
                self.say_in(chat, &format!("A problem while listening: {p}"));
            }
        }
        let ready = self.meeting.as_ref().is_some_and(|m| m.pending.load(std::sync::atomic::Ordering::SeqCst) == 0) && self.meeting_stop.is_some_and(|t| t.elapsed().as_secs() >= 2);
        if ready {
            let m = self.meeting.take().expect("meeting");
            self.meeting_stop = None;
            let transcript = m.transcript();
            if transcript.trim().is_empty() {
                self.say_in(m.chat, "I didn't hear anything I could write down. Check the meeting's sound was coming out of this PC (not only headphones plugged into something else) and that the microphone was on.");
                return;
            }
            // Kept as a file too, in Bot Chat's folder (meetings).
            if let Some(dir) = model::app_dir().map(|d| d.join("meetings")) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join(format!("{}.txt", chrono::Local::now().format("%Y-%m-%d %H-%M"))), &transcript);
            }
            let ask = crate::meeting::summary_request(&transcript, m.minutes().max(1), &self.person());
            let (persona, account) = (self.persona(m.bot), self.solo_account(m.bot));
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(reply::work(&persona, &account, &ask));
                ctx.request_repaint();
            });
            self.meeting_summary = Some((m.chat, m.bot, transcript, rx));
        }
        let done = self.meeting_summary.as_ref().and_then(|(_, _, _, rx)| rx.try_recv().ok());
        if let Some(result) = done {
            let (chat, _, transcript, _) = self.meeting_summary.take().expect("summary");
            let notes = match result {
                Ok(n) => format!("**Meeting notes**\n\n{}", n.trim()),
                Err(e) => format!("I wrote the meeting down but couldn't make the notes: {}. The full transcript is saved in Bot Chat's folder (meetings).", reply::scrub(&e)),
            };
            let current = self.data.current_chat;
            if let Some(c) = self.data.chat_mut(chat) {
                // The transcript stays with the notes (unseen) so you can ask about it later.
                c.messages.push(model::Message { looked_up: transcript.chars().take(LOOKED_UP_MAX).collect(), ..model::msg(Sender::Bot, &notes) });
                c.unread = chat != current;
            }
            // The notes are kept beside the transcript, so the note-taker can look back at every meeting later.
            if let Some(dir) = model::app_dir().map(|d| d.join("meetings")) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join(format!("{} notes.md", chrono::Local::now().format("%Y-%m-%d %H-%M"))), &notes);
            }
            self.after_reply(ui, chat, &notes);
            self.save();
        }
        if self.meeting.is_some() || self.meeting_summary.is_some() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    // ---------- group calls: Bots brought onto a call, and the plans they go off to do ----------

    fn bot_name(&self, id: u64) -> String {
        self.data.bot(id).map(|b| b.name.clone()).unwrap_or_default()
    }

    fn person(&self) -> String {
        self.data.settings.account_name.split_whitespace().next().unwrap_or("").to_string()
    }

    /// The call voice a Bot speaks with: the one picked for it, or the one chosen from its name.
    pub fn voice_of(&self, bot_id: u64) -> String {
        let bots: Vec<(u64, &str, &str)> = self.data.bots.iter().map(|b| (b.id, b.name.as_str(), b.voice.as_str())).collect();
        let picked = bots.iter().find(|b| b.0 == bot_id).map(|b| b.2.to_string()).filter(|v| !v.is_empty());
        picked.or_else(|| crate::tts::auto_voices(&bots).remove(&bot_id)).unwrap_or_else(|| "auto".into())
    }

    /// Who is on the call in this chat besides the Bot you called (none once it's gone quiet).
    pub fn call_guests(&self, chat_id: u64) -> Vec<u64> {
        self.groups.get(&chat_id).filter(|g| g.live()).map(|g| g.guests.clone()).unwrap_or_default()
    }

    /// On a call: what was just said may bring a Bot on or send one away;
    /// then who answers it (the Bot named, or whoever spoke last), told
    /// who's on the call and what it can do there.
    fn call_turn(&mut self, chat_id: u64, host: u64, heard: &str) -> (u64, Persona) {
        let bots: Vec<(u64, String)> = self.data.bots.iter().map(|b| (b.id, b.name.clone())).collect();
        let refs: Vec<(u64, &str)> = bots.iter().map(|(i, n)| (*i, n.as_str())).collect();
        let g = self.groups.entry(chat_id).or_insert_with(|| crate::group::Group::new(host));
        if !g.live() {
            *g = crate::group::Group::new(host);
        }
        if let Some(id) = crate::group::join_request(heard, &refs, host, &g.guests) {
            g.add(id);
        }
        let left = crate::group::leave_request(heard, &refs, &g.guests);
        if let Some(id) = left {
            g.remove(id, host);
        }
        let speaker = crate::group::who_answers(heard, &refs, host, &g.guests, g.last);
        g.last = speaker;
        g.at = std::time::Instant::now();
        let guests = g.guests.clone();
        let name = |id: u64| bots.iter().find(|b| b.0 == id).map(|b| b.1.clone()).unwrap_or_default();
        let person = self.person();
        let mut notes = Vec::new();
        if speaker == host {
            let free: Vec<String> = bots.iter().filter(|(id, _)| *id != host && !guests.contains(id)).map(|(_, n)| n.clone()).collect();
            if !free.is_empty() {
                notes.push(crate::group::host_note(&free));
            }
        } else {
            notes.push(crate::group::guest_note(&name(host), &person));
        }
        if !guests.is_empty() {
            let others: Vec<String> = std::iter::once(host).chain(guests.iter().copied()).filter(|id| *id != speaker).map(name).collect();
            notes.push(crate::group::note(&name(speaker), &others, &person));
        }
        if let Some(id) = left {
            notes.push(format!("{} has just left the call.", name(id)));
        }
        (speaker, reply::told_more(&self.persona(speaker), &notes.join("\n\n")))
    }

    /// After a line on a call: Bots it brought on join, a plan it agreed is
    /// started (that Bot leaves the call to do it), and a guest's line is
    /// kept with its name in front. Returns the line as kept.
    fn after_call_line(&mut self, ui: &Ui, chat_id: u64, host: u64, speaker: u64, full: &str, shown: &str) -> String {
        let shown = crate::group::strip(shown);
        for want in crate::group::join_marks(full) {
            let id = self.data.bots.iter().find(|b| b.name.eq_ignore_ascii_case(want.trim()) && b.id != host).map(|b| b.id);
            if let (Some(id), Some(g)) = (id, self.groups.get_mut(&chat_id)) {
                g.add(id);
            }
        }
        if let Some(plan) = crate::group::go_mark(full).filter(|_| speaker != host) {
            if let Some(g) = self.groups.get_mut(&chat_id) {
                g.remove(speaker, host);
            }
            self.start_plan(ui, speaker, host, chat_id, &plan);
        }
        if speaker == host || shown.is_empty() {
            return shown;
        }
        crate::group::labelled(&self.bot_name(speaker), &shown)
    }

    /// A Bot leaves the call to carry out the plan agreed on it.
    fn start_plan(&mut self, ui: &Ui, bot: u64, host: u64, host_chat: u64, plan: &str) {
        self.task_started(bot, plan);
        let (me, boss, person) = (self.bot_name(bot), self.bot_name(host), self.person());
        let who = if person.is_empty() { "the person".to_string() } else { person };
        // What was said on the call, so it has the whole picture.
        let said: Vec<String> = self.data.chat(host_chat).map(|c| c.messages.iter().rev().take(16).rev().map(|m| format!("{}: {}", if m.from == Sender::User { who.as_str() } else { boss.as_str() }, crate::markdown::plain(&m.text).chars().take(500).collect::<String>())).collect()).unwrap_or_default();
        let job = format!("You've just left a call with {who} and {boss}, where you agreed this plan:\n\n{plan}\n\nWhat was said on the call (lines starting with your name were yours):\n{}\n\nDo the plan now, as fully as you can (use Google, your skills and teammates if they help), then write up the result for {who}: what you did, what you found, and anything they need to do. You are {me}.", said.join("\n"));
        let (persona, account) = (self.persona(bot), self.account_for(bot));
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(reply::work(&persona, &account, &job));
            ctx.request_repaint();
        });
        self.plan_jobs.push(PlanJob { bot, host, host_chat, plan: plan.to_string(), rx });
        self.save();
    }

    /// A plan finished: the Bot messages you with the result in its own chat,
    /// and the Bot you called hears back (in its chat, with the full result kept for it).
    fn collect_plans(&mut self, ui: &Ui) {
        for job in std::mem::take(&mut self.plan_jobs) {
            let result = match job.rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.plan_jobs.push(job);
                    continue;
                }
                Err(_) => Err("it stopped unexpectedly".into()),
            };
            let (me, boss) = (self.bot_name(job.bot), self.bot_name(job.host));
            if let Some(b) = self.data.bot_mut(job.bot) {
                b.task = crate::team::task_line(&job.plan);
                b.task_state = if result.is_ok() { "done" } else { "stuck" }.into();
            }
            let current = self.data.current_chat;
            let (to_you, to_boss, kept) = match &result {
                Ok(t) => (format!("**From our call with {boss}:** {}\n\n{}", job.plan, t.trim()), format!("{me} has finished the plan from our call ({}) and sent you the result in their chat.", crate::team::task_line(&job.plan)), t.trim().to_string()),
                Err(e) => (format!("**From our call with {boss}:** {}\n\nI couldn't finish it: {}", job.plan, reply::scrub(e)), format!("{me} couldn't finish the plan from our call: {}", reply::scrub(e)), String::new()),
            };
            // The Bot messages you (its chat goes unread, so you're told).
            let mine = self.data.chats.iter().find(|c| c.bot_id == job.bot).map(|c| c.id).unwrap_or_else(|| {
                let id = self.data.new_chat(job.bot);
                self.data.current_chat = current;
                id
            });
            if let Some(chat) = self.data.chat_mut(mine) {
                chat.messages.push(model::msg(Sender::Bot, &to_you));
                chat.unread = mine != current;
            }
            self.after_reply(ui, mine, &to_you);
            // ...and reports back to the Bot you called, which keeps the full result to talk about.
            if let Some(chat) = self.data.chat_mut(job.host_chat) {
                chat.messages.push(model::Message { looked_up: kept.chars().take(LOOKED_UP_MAX).collect(), ..model::msg(Sender::Bot, &to_boss) });
            }
            self.save();
        }
    }

    // ---------- routines ----------

    fn run_routines(&mut self, ui: &Ui, now: f64) {
        for mut job in std::mem::take(&mut self.routine_jobs) {
            let Some(rx) = &job.rx else {
                if now >= job.retry_at {
                    job.rx = Some(self.ask_for_routine(ui, job.bot_id, job.chat_id, &job.said));
                }
                self.routine_jobs.push(job);
                continue;
            };
            let at = routines::now_local().format("%Y-%m-%d %H:%M").to_string();
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    let message = reply::bot_message(&text);
                    let shown = message.text.clone();
                    if let Some(chat) = self.data.chat_mut(job.chat_id) {
                        chat.messages.push(message);
                    }
                    self.routine_ran(job.routine_id, routines::outcome(&at, None));
                    self.after_reply(ui, job.chat_id, &shown);
                    self.save();
                }
                Ok(Err(e)) => {
                    eprintln!("A routine couldn't run (try {}): {e}", job.tries);
                    self.routine_ran(job.routine_id, routines::outcome(&at, Some(&reply::scrub(&e))));
                    if let Some(wait) = routines::retry_in(job.tries) {
                        job.tries += 1;
                        job.retry_at = now + wait;
                        job.rx = None;
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
                        self.routine_jobs.push(job);
                    } else if let Some(chat) = self.data.chat_mut(job.chat_id) {
                        // Said in the chat (and logged), so a routine that fails is never silent.
                        chat.messages.push(model::msg(Sender::Bot, &format!("Sorry, my scheduled routine didn't run, after {} tries: {}", job.tries, reply::scrub(&e))));
                    }
                    self.save();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.routine_jobs.push(job),
                Err(_) => {}
            }
        }
        if !self.persist || self.account.model.is_empty() || now - self.last_routine_check < ROUTINE_CHECK_SECONDS {
            return;
        }
        self.last_routine_check = now;
        // Watches: what they watch is looked at in code (no AI) every 10 minutes; a Bot runs only when something is new.
        for (id, rx) in std::mem::take(&mut self.watch_jobs) {
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    let Some(r) = self.data.routines.iter_mut().find(|r| r.id == id) else { continue };
                    let (seen, new) = routines::changes(&r.last_run, &text);
                    r.last_run = seen;
                    let r = r.clone();
                    if !new.is_empty() {
                        reply_log(&format!("watch {id}: {} new line(s) ({})", new.len(), routines::schedule_text(&r)));
                        self.run_routine(ui, &r, routines::changed_message(&r, &new));
                    }
                    self.save();
                }
                Ok(Err(e)) => reply_log(&format!("watch {id}: couldn't look ({e})")),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.watch_jobs.push((id, rx)),
                Err(_) => {}
            }
        }
        for r in self.data.routines.iter().filter(|r| r.enabled) {
            let model::Repeat::Watch(spec) = &r.repeat else { continue };
            if self.watch_jobs.iter().any(|(id, _)| *id == r.id) || self.watch_checked.get(&r.id).is_some_and(|t| now - t < WATCH_SECONDS) {
                continue;
            }
            self.watch_checked.insert(r.id, now);
            let (tx, rx) = std::sync::mpsc::channel();
            let (spec, ctx) = (spec.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                let _ = tx.send(routines::look(&spec));
                ctx.request_repaint();
            });
            self.watch_jobs.push((r.id, rx));
        }
        let fired = routines::due(&mut self.data.routines, routines::now_local());
        // A one-off reminder that has now run is finished with: it leaves the list.
        if fired.iter().any(|r| matches!(r.repeat, model::Repeat::Once(_))) {
            self.data.routines.retain(|r| !(matches!(r.repeat, model::Repeat::Once(_)) && !r.last_run.is_empty()));
            self.phone_published = f64::NEG_INFINITY;
        }
        for r in fired {
            let day = routines::now_local().format("%A").to_string();
            self.run_routine(ui, &r, routines::routine_said(&routines::schedule_text(&r), &r.what, &day));
        }
        self.save();
    }

    /// Asks a routine's Bot to do its job now (`said` is what it's told), in that Bot's chat.
    fn run_routine(&mut self, ui: &Ui, r: &Routine, said: String) {
        let chat_id = match self.data.chats.iter().find(|c| c.bot_id == r.bot_id) {
            Some(c) => c.id,
            None => {
                let current = self.data.current_chat;
                let id = self.data.new_chat(r.bot_id);
                self.data.current_chat = current;
                id
            }
        };
        let rx = self.ask_for_routine(ui, r.bot_id, chat_id, &said);
        self.routine_jobs.push(RoutineJob { chat_id, routine_id: r.id, bot_id: r.bot_id, said, tries: 1, retry_at: 0.0, rx: Some(rx) });
    }

    fn ask_for_routine(&mut self, ui: &Ui, bot_id: u64, chat_id: u64, said: &str) -> Receiver<Result<String, String>> {
        let mut history = self.data.chat(chat_id).map(|c| c.messages.clone()).unwrap_or_default();
        history.push(model::msg(Sender::User, said));
        // On the AI that Bot runs on (Claude, ChatGPT or Gemini), as its chats are.
        reply::ask(self.persona(bot_id), history, &self.account_for(bot_id), false, ui.ctx().clone())
    }

    fn routine_ran(&mut self, id: u64, status: String) {
        if let Some(r) = self.data.routines.iter_mut().find(|r| r.id == id) {
            r.status = status;
            self.phone_published = f64::NEG_INFINITY;
        }
    }

    pub fn add_routine(&mut self) {
        let Some(d) = self.new_routine.as_mut() else { return };
        if routines::parse_time(&d.time).is_none() {
            d.error = Some("Times look like 07:45 or 18:30.".into());
            return;
        }
        if d.what.trim().is_empty() {
            d.error = Some("Say what the Bot should do.".into());
            return;
        }
        if let Repeat::Once(date) = &d.repeat {
            if routines::parse_date(date).is_none() {
                d.error = Some("Dates look like 2026-12-24.".into());
                return;
            }
        }
        let Some(d) = self.new_routine.take() else { return };
        let id = self.data.next_id();
        let bot_id = self.data.current_bot().id;
        self.data.routines.push(Routine { id, bot_id, what: d.what.trim().into(), time: d.time.trim().into(), enabled: true, repeat: d.repeat, last_run: String::new(), status: String::new() });
        self.save();
    }

    // ---------- Bots and chats ----------

    pub fn new_chat(&mut self) {
        let bot = self.data.current_bot().id;
        self.data.new_chat(bot);
        self.draft.clear();
        self.draft_files.clear();
        self.scroll_to_bottom = true;
        self.focus_composer = true;
        self.save();
    }

    /// Opens the Bot's latest chat (or a new one).
    /// Settings > Gemini > Helpers use Gemini.
    pub fn set_team_on_gemini(&mut self, on: bool) {
        self.data.settings.team_on_gemini = on;
        if on {
            self.account.gemini_key = keystore::gemini::load().unwrap_or_default();
        } else if self.account.endpoint != model::GEMINI_MAIN {
            self.account.gemini_key.clear();
        }
        self.save();
    }

    /// Shows the dot on these Bots again, to come back to later.
    pub fn mark_unread(&mut self, bots: &[u64]) {
        for id in bots {
            if let Some(c) = self.data.chats.iter_mut().find(|c| c.bot_id == *id) {
                c.unread = true;
            }
        }
        self.save();
    }

    pub fn chat_with(&mut self, bot_id: u64) {
        match self.data.chats.iter().find(|c| c.bot_id == bot_id).map(|c| c.id) {
            Some(id) => self.data.open_chat(id),
            None => {
                self.data.new_chat(bot_id);
            }
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    pub fn open_chat(&mut self, id: u64) {
        self.data.open_chat(id);
        self.scroll_to_bottom = true;
        self.save();
    }

    pub fn delete_bots(&mut self, ui: &Ui, ids: &[u64]) {
        let mut refused = false;
        for id in ids {
            refused |= !self.data.delete_bot(*id);
            self.selected_bots.remove(id);
        }
        if refused {
            self.notify_inline(ui, "You need at least one Bot.", None);
        }
        self.save();
    }

    /// Create New Bot opens with a random shape and colour already picked.
    pub fn start_new_bot(&mut self) {
        let (shape, tint) = crate::character::surprise(nanos(), theme::TINTS.len());
        self.new_bot = Some(NewBotDraft { name: String::new(), title: String::new(), task: String::new(), about: String::new(), tint, shape, picture: None, notifications: true, editing: None });
        self.menu = Menu::None;
    }

    /// "Edit Bot avatar": the same editor, filled in with the current Bot.
    pub fn edit_bot(&mut self) {
        let b = self.data.current_bot();
        self.new_bot = Some(NewBotDraft { name: b.name, title: b.title, task: b.task, about: b.about, tint: b.tint, shape: b.shape, picture: b.picture, notifications: b.notifications, editing: Some(b.id) });
    }

    pub fn create_bot(&mut self, draft: NewBotDraft) {
        let name = draft.name.trim();
        if name.is_empty() {
            return;
        }
        match draft.editing {
            Some(id) => {
                if let Some(b) = self.data.bot_mut(id) {
                    b.name = name.chars().take(40).collect();
                    b.tint = draft.tint;
                    b.shape = draft.shape;
                    b.picture = draft.picture;
                    b.title = draft.title.trim().chars().take(40).collect();
                    // A task you change by hand is yours (not one a teammate is working on).
                    let task = crate::team::task_line(&draft.task);
                    if task != b.task {
                        b.task = task;
                        b.task_state = String::new();
                    }
                    b.about = draft.about.trim().to_string();
                    b.notifications = draft.notifications;
                }
            }
            None => {
                let id = self.data.new_bot(name, draft.about.trim(), draft.tint);
                if let Some(b) = self.data.bot_mut(id) {
                    b.shape = draft.shape;
                    b.picture = draft.picture;
                    // From a template: its role and first task come too.
                    if !draft.title.trim().is_empty() {
                        b.title = draft.title.trim().chars().take(40).collect();
                    }
                    if !draft.task.trim().is_empty() {
                        b.task = crate::team::task_line(&draft.task);
                    }
                }
                // A new Bot says hello and asks where to start (a card of options to tap).
                let who = self.data.settings.account_name.split_whitespace().next().unwrap_or("there").to_string();
                if let Some(chat) = self.data.chats.iter_mut().find(|c| c.bot_id == id && c.messages.is_empty()) {
                    let mut hello = model::msg(Sender::Bot, &format!("Hi {who}, I'm {name}. Let's work out where I can be the most use to you."));
                    hello.question = "What would you like a hand with first?".into();
                    hello.choices = ["Email and inbox", "Calendar and scheduling", "Research and writing", "Code and tech", "Errands and bookings"].iter().map(|s| s.to_string()).collect();
                    chat.messages.push(hello);
                }
                self.focus_composer = true;
            }
        }
        self.scroll_to_bottom = true;
        self.save();
    }

    pub fn share_text(&self) -> String {
        let bot = self.data.current_bot();
        let Some(chat) = self.data.chat(self.data.current_chat) else { return String::new() };
        let mut out = format!("{}\n\n", chat.title);
        for m in &chat.messages {
            let who = if m.from == Sender::User { "Me" } else { bot.name.as_str() };
            out.push_str(&format!("{who}: {}\n", crate::markdown::plain(&m.text)));
            for a in &m.attachments {
                out.push_str(&format!("  [{}]\n", a.name));
            }
            out.push('\n');
        }
        out
    }

    // ---------- every frame ----------

    /// Follows the Theme setting, live with Windows' own light/dark choice.
    fn apply_theme(&mut self, ui: &Ui) {
        let dark = match self.data.settings.theme {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::System => match std::env::var("BOTCHAT_THEME").ok().as_deref() {
                Some("dark") => true,
                Some("light") => false,
                _ => ui.ctx().system_theme() == Some(egui::Theme::Dark),
            },
        };
        if self.applied_dark != Some(dark) {
            theme::apply_style(ui.ctx(), dark);
            self.applied_dark = Some(dark);
        }
    }

    fn shortcuts(&mut self, ui: &Ui) {
        let take = |s: &KeyboardShortcut| ui.input_mut(|i| i.consume_shortcut(s));
        let key = |m: Modifiers, k: Key| take(&KeyboardShortcut::new(m, k));
        if !self.modal_open() {
            let ids: Vec<u64> = self.data.bots.iter().filter(|b| !b.hidden).map(|b| b.id).collect();
            let current = self.data.current_bot().id;
            let numbers = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
            let mut to = numbers.iter().enumerate().find(|(_, k)| key(Modifiers::COMMAND, **k)).and_then(|(i, _)| ids.get(i).copied());
            if key(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Tab) || key(Modifiers::ALT, Key::ArrowUp) {
                to = model::bot_step(&ids, current, -1);
            } else if key(Modifiers::COMMAND, Key::Tab) || key(Modifiers::ALT, Key::ArrowDown) {
                to = model::bot_step(&ids, current, 1);
            }
            if let Some(bot) = to {
                self.chat_with(bot);
            }
            if key(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::U) {
                let chat = self.data.current_chat;
                if let Some(c) = self.data.chat_mut(chat) {
                    c.unread = !c.unread;
                }
                self.save();
            }
            if key(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::M) || key(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::W) {
                self.connect = Some(Default::default());
            }
            if key(Modifiers::COMMAND, Key::Slash) {
                self.notify_inline(ui, SHORTCUT_LIST, None);
            }
        }
        if key(Modifiers::NONE, Key::F11) {
            let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        if take(&SHORTCUT_SETTINGS) {
            self.open_settings(ui, SettingsTab::General, None);
        }
        if take(&SHORTCUT_INFO) {
            self.info_open = !self.info_open;
        }
        if take(&SHORTCUT_SEARCH) {
            // Ctrl+K opens search, and closes it again.
            self.search = match self.search.take() {
                Some(_) => None,
                None => Some(SearchState { query: String::new(), selected: 0 }),
            };
        }
        if take(&SHORTCUT_SIDEBAR) {
            self.toggle_panel();
        }
        if take(&SHORTCUT_NEW_BOT) {
            self.start_new_bot();
        }
        if take(&SHORTCUT_FOCUS_INPUT) {
            self.focus_composer = true;
        }
        if take(&SHORTCUT_DICTATE) {
            self.toggle_dictation(ui);
        }
        if self.dictation.is_some() && !self.modal_open() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.dictation = None;
        }
        if self.control.is_some() && !self.modal_open() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.control_off();
        }
    }

    fn poll_devices(&mut self) {
        if let Some(rx) = &self.devices_rx {
            if let Ok(found) = rx.try_recv() {
                self.devices = Some(found);
                self.devices_rx = None;
            }
        }
    }

    /// Remembers the window's place and size (saved a moment after it settles).
    fn track_layout(&mut self, ui: &Ui, now: f64) {
        if !self.persist {
            return;
        }
        // Parked off screen (standing in for minimised, so the phone keeps working):
        // it comes back when the person picks it on the taskbar, and that place isn't remembered.
        if crate::park::parked() {
            crate::park::focus(ui.input(|i| i.focused));
            return;
        }
        let (rect, maximized) = ui.input(|i| (i.viewport().outer_rect, i.viewport().maximized.unwrap_or(false)));
        if let Some(r) = rect {
            let w = [r.left(), r.top(), r.width(), r.height()];
            if !crate::park::sane_position(w[0], w[1]) {
                return;
            }
            let changed = self.data.layout.maximized != maximized || (!maximized && self.data.layout.window != Some(w));
            if changed {
                self.data.layout.maximized = maximized;
                if !maximized {
                    self.data.layout.window = Some(w);
                }
                self.layout_dirty_since.get_or_insert(now);
            }
        }
        if let Some(since) = self.layout_dirty_since {
            if now - since > LAYOUT_SAVE_SECONDS || since == 0.0 {
                self.layout_dirty_since = None;
                self.save();
            }
        }
    }

    fn handle_screenshot(&mut self, ui: &Ui) {
        let Some(job) = &mut self.screenshot else { return };
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        ui.ctx().request_repaint();
        if let Some(result) = job.done.lock().ok().and_then(|mut d| d.take()) {
            if let Err(e) = result {
                eprintln!("Couldn't save the picture: {e}");
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if job.requested || self.frames < SCREENSHOT_AFTER_FRAMES {
            return;
        }
        job.requested = true;
        let path = job.path.clone();
        let done = job.done.clone();
        let ctx = ui.ctx().clone();
        ui.ctx().request_screenshot(move |img| {
            let result = save_png(&path, &img);
            if let Ok(mut d) = done.lock() {
                *d = Some(result);
            }
            ctx.request_repaint();
        });
    }
}

/// A voice chat's title: the first few words you said.
fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

impl BotApp {
    /// Runs the phone server while Phone access is on, hands it a fresh copy of
    /// the chats every second, and sends what the phone wrote with the same
    /// reply flow as the window (one at a time, so nothing is dropped).
    fn phone_tick(&mut self, ui: &Ui, now: f64) {
        let want = self.data.settings.phone_access && self.persist;
        crate::park::set_wanted(want);
        if !want {
            self.phone = None;
            self.phone_error = None;
            return;
        }
        if self.phone.is_none() && self.phone_error.is_none() {
            let reach = crate::phone::reach();
            let started = crate::phone::load_or_create_token().and_then(|t| {
                let link = format!("http://{}:{}/?t={}", crate::phone::host(&reach), crate::phone::PORT, t);
                crate::phone::Server::start(t.clone(), ui.ctx().clone()).map(|s| (s, link, t))
            });
            match started {
                Ok((s, link, t)) => {
                    self.phone = Some(s);
                    self.phone_link = link;
                    self.phone_token = t;
                    self.phone_note = crate::phone::reach_note(&reach).map(str::to_string);
                    self.phone_reach_at = now;
                }
                Err(e) => self.phone_error = Some(e),
            }
        }
        // Every 30 s, check Tailscale again (off the UI thread): signing in or
        // out changes the link and the note in Settings.
        if self.phone.is_some() {
            if let Some(reach) = self.phone_reach.as_ref().and_then(|rx| rx.try_recv().ok()) {
                self.phone_reach = None;
                self.phone_note = crate::phone::reach_note(&reach).map(str::to_string);
                // Once Tailscale Serve is up, the link (and QR code) is the https
                // address, which Safari lets use the microphone for calls.
                let link = match crate::phone::secure_url() {
                    Some(secure) => format!("{secure}?t={}", self.phone_token),
                    None => format!("http://{}:{}/?t={}", crate::phone::host(&reach), crate::phone::PORT, self.phone_token),
                };
                if !self.phone_token.is_empty() && link != self.phone_link {
                    self.phone_link = link;
                }
            } else if self.phone_reach.is_none() && now - self.phone_reach_at >= 30.0 {
                self.phone_reach_at = now;
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::phone::reach());
                });
                self.phone_reach = Some(rx);
            }
        }
        let Some(server) = &self.phone else { return };
        server.shared.trust_tailscale.store(self.data.settings.trust_tailscale, std::sync::atomic::Ordering::Relaxed);
        let mut phone_settings = Vec::new();
        let mut new_bots = Vec::new();
        let mut computer_asks: Vec<(u64, String)> = Vec::new();
        for inbound in server.take_inbox() {
            match inbound {
                crate::phone::Inbound::Send { chat, text, call } => self.phone_queue.push_back((chat, text, call)),
                // A Bot brought onto a call on the phone: it answers next.
                crate::phone::Inbound::CallAdd { chat, name } => {
                    let host = self.data.chat(chat).map(|c| c.bot_id);
                    let id = self.data.bots.iter().find(|b| b.name.eq_ignore_ascii_case(&name) && Some(b.id) != host).map(|b| b.id);
                    if let (Some(host), Some(id)) = (host, id) {
                        let g = self.groups.entry(chat).or_insert_with(|| crate::group::Group::new(host));
                        if !g.live() {
                            *g = crate::group::Group::new(host);
                        }
                        g.add(id);
                    }
                }
                // A Bot on a real-time call on the phone was asked to do something on this PC.
                crate::phone::Inbound::Computer { chat, task } => computer_asks.push((chat, task)),
                crate::phone::Inbound::File { chat, path } => self.phone_files.entry(chat).or_default().push(path),
                crate::phone::Inbound::ClearFiles { chat, name } => {
                    // Taken back before sending: don't keep them on the PC.
                    let all = self.phone_files.remove(&chat).unwrap_or_default();
                    let goes = |p: &PathBuf| name.as_deref().is_none_or(|n| p.file_name().is_some_and(|f| crate::phone::taken_back(&f.to_string_lossy(), n)));
                    let (gone, kept): (Vec<PathBuf>, Vec<PathBuf>) = all.into_iter().partition(goes);
                    for p in gone {
                        let _ = std::fs::remove_file(&p);
                    }
                    if !kept.is_empty() {
                        self.phone_files.insert(chat, kept);
                    }
                }
                crate::phone::Inbound::Setting { key, value } => phone_settings.push((key, value)),
                crate::phone::Inbound::NewBot { name, about, instructions, tint, shape } => new_bots.push((name, about, instructions, tint, shape)),
                crate::phone::Inbound::Log(line) => {
                    // phone-errors.log next to data.json, kept under 64 KB.
                    if let Some(dir) = crate::model::app_dir() {
                        // Call steps (from the phone page and the server) get their own log.
                        let path = dir.join(if line.starts_with("call") { "phone-call.log" } else { "phone-errors.log" });
                        if std::fs::metadata(&path).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
                            let _ = std::fs::remove_file(&path);
                        }
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                            let _ = std::io::Write::write_all(&mut f, format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), line).as_bytes());
                        }
                    }
                }
                crate::phone::Inbound::EditBot { bot, name, tint, shape, notifications, voice } => {
                    if let Some(b) = self.data.bot_mut(bot) {
                        if let Some(n) = name {
                            b.name = n.chars().take(40).collect();
                        }
                        if let Some(t) = tint {
                            b.tint = t;
                        }
                        if let Some(sh) = shape {
                            b.shape = sh;
                        }
                        if let Some(on) = notifications {
                            b.notifications = on;
                        }
                        if let Some(v) = voice {
                            b.voice = v;
                        }
                        self.save();
                    }
                    self.phone_published = f64::NEG_INFINITY;
                }
                // The primary Bot is the first one (the big face on the phone, the app icon).
                crate::phone::Inbound::PrimaryBot { bot } => {
                    if let Some(i) = self.data.bots.iter().position(|b| b.id == bot) {
                        let b = self.data.bots.remove(i);
                        self.data.bots.insert(0, b);
                        self.save();
                    }
                    self.phone_published = f64::NEG_INFINITY;
                }
                crate::phone::Inbound::DeleteBot { bot } => {
                    if self.data.bot(bot).is_some() && !self.busy() {
                        self.data.delete_bot(bot);
                        self.selected_bots.remove(&bot);
                        self.save();
                    }
                    self.phone_published = f64::NEG_INFINITY;
                }
                crate::phone::Inbound::Brain { chat, to } => {
                    // As the + menu on the PC does, in that chat.
                    if self.data.chat(chat).is_some() {
                        let here = std::mem::replace(&mut self.data.current_chat, chat);
                        self.switch_brain(&to);
                        self.data.current_chat = here;
                        self.phone_published = f64::NEG_INFINITY;
                    }
                }
                crate::phone::Inbound::UseSkill { chat, name } => {
                    let changes = self.data.chat(chat).is_some_and(|c| c.skill != name);
                    if changes {
                        let here = std::mem::replace(&mut self.data.current_chat, chat);
                        self.use_skill(&name);
                        self.data.current_chat = here;
                        self.phone_published = f64::NEG_INFINITY;
                    }
                }
                crate::phone::Inbound::React { chat, index, emoji } => {
                    // Tapping a reaction puts it on; tapping it again takes it off (as on the PC).
                    if let Some(m) = self.data.chat_mut(chat).and_then(|c| c.messages.get_mut(index)) {
                        match m.reactions.iter().position(|r| *r == emoji) {
                            Some(k) => {
                                m.reactions.remove(k);
                            }
                            None if m.reactions.len() < 12 => m.reactions.push(emoji),
                            None => {}
                        }
                        self.save();
                        self.phone_published = f64::NEG_INFINITY;
                    }
                }
                crate::phone::Inbound::NewRoutine { bot, what, time, repeat } => {
                    if self.data.bot(bot).is_some() {
                        let id = self.data.next_id();
                        self.data.routines.push(Routine { id, bot_id: bot, what, time, enabled: true, repeat, last_run: String::new(), status: String::new() });
                        self.save();
                    }
                    self.phone_published = f64::NEG_INFINITY;
                }
                crate::phone::Inbound::SwitchRoutine { id, on } => {
                    if let Some(r) = self.data.routines.iter_mut().find(|r| r.id == id) {
                        r.enabled = on;
                        self.save();
                    }
                    self.phone_published = f64::NEG_INFINITY;
                }
                crate::phone::Inbound::DeleteRoutine { id } => {
                    self.data.routines.retain(|r| r.id != id);
                    self.save();
                    self.phone_published = f64::NEG_INFINITY;
                }
                crate::phone::Inbound::Unread { chat } => {
                    if let Some(c) = self.data.chat_mut(chat) {
                        c.unread = true;
                        self.save();
                        self.phone_published = f64::NEG_INFINITY;
                    }
                }
                crate::phone::Inbound::Read { chat } => {
                    if let Some(c) = self.data.chat_mut(chat) {
                        if c.unread {
                            c.unread = false;
                            self.save();
                            self.phone_published = f64::NEG_INFINITY;
                        }
                    }
                }
                crate::phone::Inbound::CallDone { chat, secs, turns } => {
                    // A real-time call from the phone: kept in the chat like a call made here.
                    let turns: Vec<Turn> = turns.into_iter().map(|(user, text)| Turn { who: if user { Sender::User } else { Sender::Bot }, text, at: clock_now() }).collect();
                    let title = call_title(&turns);
                    let summary = format!("{title} · {}", crate::chat_view::clock(secs));
                    self.data.count(&week_now(), |u| u.call_seconds += secs as u64);
                    if let Some(c) = self.data.chat_mut(chat) {
                        c.messages.push(model::Message { kind: MsgKind::Call { secs, turns, title, rating: None }, ..model::msg(Sender::User, &summary) });
                        self.save();
                        self.phone_published = f64::NEG_INFINITY;
                    }
                }
                crate::phone::Inbound::Retry { chat } => {
                    self.retry_chat = Some(chat);
                    self.retry(ui);
                }
            }
        }
        // Create New Bot on the phone: the same path as the window's own sheet,
        // without moving the window away from the chat it's showing.
        for (chat, task) in computer_asks {
            // A call's voice sometimes asks for the same job several times in a few minutes.
            if self.recent_computer.as_ref().is_some_and(|(c, t, at)| *c == chat && at.elapsed().as_secs() < 300 && routines::same_job(t, &task)) {
                reply_log(&format!("chat {chat}: the same computer job asked again, not repeated"));
                continue;
            }
            self.recent_computer = Some((chat, task.clone(), std::time::Instant::now()));
            self.computer_task(ui, chat, task);
        }
        for (name, about, instructions, tint, shape) in new_bots {
            let current = self.data.current_chat;
            let before = self.data.bots.len();
            self.create_bot(NewBotDraft { name, title: String::new(), task: String::new(), about, tint, shape, picture: None, notifications: true, editing: None });
            if self.data.bots.len() > before {
                if let Some(b) = self.data.bots.last_mut() {
                    b.instructions = instructions;
                }
                self.data.current_chat = current;
                self.focus_composer = false;
                self.save();
            }
            self.phone_published = f64::NEG_INFINITY;
        }
        if !phone_settings.is_empty() {
            for (key, value) in phone_settings {
                self.apply_phone_setting(&key, &value);
            }
            self.phone_published = f64::NEG_INFINITY;
        }
        if !self.busy() {
            if let Some((chat, text, call)) = self.phone_queue.pop_front() {
                self.next_is_call = call;
                self.send_to(ui, chat, &text);
                self.next_is_call = false;
            }
        }
        // While a reply is being written the phone gets it four times a second
        // (it used to be once a second, which made the phone feel slow).
        let every = if self.streaming.is_some() { 0.25 } else { 1.0 };
        // Building the phone's whole picture (every chat) took long enough, once a second, to keep this window busy
        // while nothing was happening. So when nothing a phone would show has changed, wait (up to ten seconds)
        // instead; anything the phone itself changes still sends at once.
        let forced = self.phone_published.is_infinite() || !self.phone_queue.is_empty();
        let due = now - self.phone_published >= every;
        let mut changed = forced;
        if due && !forced {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.data.current_chat.hash(&mut h);
            self.streaming.is_some().hash(&mut h);
            self.data.bots.len().hash(&mut h);
            for c in &self.data.chats {
                c.id.hash(&mut h);
                c.messages.len().hash(&mut h);
                if let Some(m) = c.messages.last() {
                    m.text.len().hash(&mut h);
                    m.attachments.len().hash(&mut h);
                    m.reactions.len().hash(&mut h);
                }
            }
            for b in &self.data.bots {
                self.working(b.id).hash(&mut h);
            }
            let fp = h.finish();
            if fp != self.phone_fp || now - self.phone_full_at >= 10.0 {
                self.phone_fp = fp;
                changed = true;
            }
        }
        if (due && changed) || forced {
            self.phone_published = now;
            self.phone_full_at = now;
            let mut snap = self.phone_snapshot();
            // The home-screen icon: the main Bot's face, redrawn only when it changes.
            let main = self.data.bots.first().map(|b| crate::character::svg(b.shape, &hex(theme::tint_avatar(b.tint)), false)).unwrap_or_default();
            if main != self.phone_icon.0 {
                self.phone_icon = (main.clone(), if main.is_empty() { Vec::new() } else { crate::phone::icon_png(&main) });
            }
            snap.icon = self.phone_icon.1.clone();
            if let Some(server) = &self.phone {
                server.publish(snap);
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// Sends `text` into `chat` exactly as if typed there, then puts the window back.
    fn send_to(&mut self, ui: &Ui, chat: u64, text: &str) {
        if self.data.chat(chat).is_none() {
            return;
        }
        let (current, draft, files) = (self.data.current_chat, std::mem::take(&mut self.draft), std::mem::take(&mut self.draft_files));
        self.data.current_chat = chat;
        self.draft = text.to_string();
        // Pictures and files the phone sent ahead of this message go with it.
        self.draft_files = self.phone_files.remove(&chat).unwrap_or_default().iter().filter_map(|p| Attachment::from_path(p)).collect();
        self.send(ui);
        self.data.current_chat = current;
        self.draft = draft;
        self.draft_files = files;
    }

    /// Chats and messages as JSON for the phone (never keys or settings).
    fn phone_snapshot(&self) -> crate::phone::Snapshot {
        let mut chats = Vec::new();
        let mut messages = std::collections::HashMap::new();
        let mut briefs = std::collections::HashMap::new();
        let mut team = std::collections::HashMap::new();
        let mut media = std::collections::HashMap::new();
        let main_bot = self.data.bots.first().map(|b| b.id);
        let mut main_shown = false;
        let auto_voice = crate::tts::auto_voices(&self.data.bots.iter().map(|b| (b.id, b.name.as_str(), b.voice.as_str())).collect::<Vec<_>>());
        for c in &self.data.chats {
            let Some(bot) = self.data.bot(c.bot_id) else { continue };
            let colour = hex(theme::tint_avatar(bot.tint));
            // The main Bot's first chat is the big face on the phone's home screen.
            let main = Some(bot.id) == main_bot && !main_shown;
            main_shown |= main;
            let working = self.working(bot.id).filter(|_| self.streaming.as_ref().is_none_or(|s| s.pending.chat_id == c.id));
            let error = (self.retry_chat == Some(c.id)).then(|| self.notice.as_ref().map(|n| n.text.clone())).flatten();
            let last = c.messages.last();
            chats.push(serde_json::json!({
                "id": c.id,
                "bot_id": bot.id,
                "name": bot.name,
                "title": c.title,
                "shape": crate::character::SHAPES.get(bot.shape).copied().unwrap_or("Blob"),
                "colour": hex(theme::tint_avatar(bot.tint)),
                "bubble": hex(theme::tint_user_bubble(bot.tint)),
                "button": hex(theme::tint_button(bot.tint)),
                "last": last.map(|m| crate::markdown::plain(&m.text).chars().take(80).collect::<String>()).unwrap_or_default(),
                "time": last.map(|m| m.at.clone()).unwrap_or_default(),
                "unread": c.unread,
                "working": working,
                "face": crate::character::svg(bot.shape, &colour, false),
                "face_front": crate::character::svg(bot.shape, &colour, true),
                "main": main,
                // For Bot info on the phone.
                "primary": Some(bot.id) == main_bot,
                "tint": bot.tint,
                "shape_i": bot.shape,
                "about": bot.about,
                // Its role in the team; the primary Bot manages the rest.
                "role": bot.title,
                "task": crate::team::task_label(&bot.task, &bot.task_state),
                "team": if Some(bot.id) == main_bot { self.data.bots.iter().filter(|b| b.id != bot.id).map(|b| b.name.clone()).collect::<Vec<_>>() } else { Vec::new() },
                "notifications": bot.notifications,
                "voice": bot.voice,
                // The voice chosen from the name when none was picked (not saved).
                "auto_voice": auto_voice.get(&bot.id),
                "bot_working": self.working(bot.id),
                // For the phone's + menu: which AI the Bot runs on, and the skill in use here.
                "brain": if reply::BRAINS.contains(&bot.brain.as_str()) { bot.brain.as_str() } else { "" },
                "skill": c.skill,
                "routines_on": self.data.routines.iter().filter(|r| r.bot_id == bot.id && r.enabled).count(),
                "routines": self.data.routines.iter().filter(|r| r.bot_id == bot.id).count(),
                "chats": self.data.chats.iter().filter(|x| x.bot_id == bot.id).count(),
                "routine_list": self.data.routines.iter().filter(|r| r.bot_id == bot.id).map(|r| serde_json::json!({ "id": r.id, "what": r.what.chars().take(600).collect::<String>(), "status": r.status, "time": r.time, "on": r.enabled, "when": routines::schedule_text(r) })).collect::<Vec<_>>(),
                "files": files_of(&self.data, bot.id),
                "activity": self.data.chats.iter().filter(|x| x.bot_id == bot.id).flat_map(|x| model::activity(&x.messages)).take(60).map(|(at, what)| serde_json::json!({ "at": at, "what": what })).collect::<Vec<_>>(),
            }));
            let list: Vec<serde_json::Value> = c
                .messages
                .iter()
                .enumerate()
                .map(|(mi, m)| {
                    let kind = match m.kind {
                        MsgKind::Text => "text",
                        MsgKind::Memo { .. } => "memo",
                        MsgKind::Call { .. } => "call",
                    };
                    // What was attached, by name (a video's still frames aren't listed one by one).
                    // Pictures and videos get an address the phone can show them from; a
                    // video's first still picture is what it shows before it plays.
                    let address = |ai: usize| format!("/api/att/{}/{mi}/{ai}", c.id);
                    let mut files = Vec::new();
                    for (ai, a) in m.attachments.iter().enumerate() {
                        if reply::is_video_frame(&a.name) {
                            continue;
                        }
                        let kind = crate::phone::media_kind(&a.name);
                        if kind == "file" {
                            files.push(serde_json::json!({ "name": a.name, "kind": kind }));
                            continue;
                        }
                        media.insert(format!("{}/{mi}/{ai}", c.id), PathBuf::from(&a.path));
                        let poster = m.attachments.iter().position(|f| f.image && f.name.starts_with(&format!("{} - frame 1 of ", a.name))).filter(|_| kind == "video");
                        if let Some(pi) = poster {
                            media.insert(format!("{}/{mi}/{pi}", c.id), PathBuf::from(&m.attachments[pi].path));
                        }
                        files.push(serde_json::json!({ "name": a.name, "kind": kind, "url": address(ai), "poster": poster.map(address) }));
                    }
                    serde_json::json!({ "from": if m.from == Sender::User { "user" } else { "bot" }, "text": crate::markdown::plain(&m.text), "at": m.at, "kind": kind, "question": m.question, "choices": m.choices, "multi": m.multi, "files": files, "i": mi, "reactions": m.reactions,
                        // A Bot's words as it wrote them (bold, lists, code, links), for the phone to lay out as the PC does.
                        "md": if m.from == Sender::Bot && matches!(m.kind, MsgKind::Text) { m.text.as_str() } else { "" },
                        "turns": model::call_turns(m, &bot.name).into_iter().map(|(who, text)| serde_json::json!({ "who": who, "text": text })).collect::<Vec<_>>() })
                })
                .collect();
            messages.insert(c.id, serde_json::json!({ "messages": list, "working": working, "error": error }).to_string());
            // For a real-time call in this chat: what it's told, and its ChatGPT voice.
            let asked = if bot.voice.is_empty() { auto_voice.get(&bot.id).cloned().unwrap_or_else(|| "auto".into()) } else { bot.voice.clone() };
            let voice = crate::tts::resolve(&asked, true).strip_prefix("openai:").filter(|v| crate::tts::OPENAI_VOICES.contains(v)).unwrap_or(model::OPENAI_SPEECH_VOICE).to_string();
            let mut brief = reply::call_brief(&self.persona(bot.id), &c.messages);
            // Any Bot can call on its teammates on a real-time call too (the primary one manages them).
            if self.data.bots.len() > 1 {
                let mut a = self.solo_account(bot.id);
                a.manager = bot.name.clone();
                a.leads = Some(bot.id) == main_bot;
                a.team = self.team_of(bot.id);
                brief.push_str(&crate::team::realtime_prompt(&a.team, a.leads));
                team.insert(c.id, a);
            }
            brief.push_str(reply::COMPUTER_REALTIME);
            brief.push_str(reply::LOOK_UP_REALTIME);
            if self.account.firefly_on {
                brief.push_str(&crate::firefly::homework_brief());
            }
            // Every chat's Bot can look things up on a real-time call (its sign-in details are kept for that).
            team.entry(c.id).or_insert_with(|| {
                let mut a = self.solo_account(bot.id);
                a.manager = bot.name.clone();
                a
            });
            briefs.insert(c.id, (brief, voice));
        }
        let me = self.account.email.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "M".into());
        let settings = self.phone_settings_json(&me);
        let skills = serde_json::Value::Array(crate::skills::load().iter().map(|s| serde_json::json!({ "name": s.name, "on": s.on, "about": s.description.chars().take(140).collect::<String>() })).collect()).to_string();
        let mut names: Vec<&str> = self.data.bots.iter().map(|b| b.name.as_str()).collect();
        names.extend(reply::HEARING_WORDS);
        names.dedup();
        let names = format!("{}.", names.join(", "));
        crate::phone::Snapshot { chats: serde_json::Value::Array(chats).to_string(), messages, me, icon: Vec::new(), settings, briefs, team, names, files: media, skills }
    }

    /// A setting changed on the phone's settings sheet (already checked by
    /// phone::setting_allowed): saved exactly as if changed in Settings here.
    fn apply_phone_setting(&mut self, key: &str, value: &str) {
        let on = value == "true";
        match key {
            "theme" => {
                self.data.settings.theme = match value {
                    "light" => ThemeChoice::Light,
                    "dark" => ThemeChoice::Dark,
                    _ => ThemeChoice::System,
                };
                self.save();
            }
            "spell_check" => {
                self.data.settings.spell_check = on;
                self.save();
            }
            "reduce_motion" => {
                self.data.settings.reduce_motion = on;
                self.save();
            }
            "auto_updates" => {
                self.data.settings.auto_updates = on;
                crate::update::AUTO.store(on, std::sync::atomic::Ordering::SeqCst);
                self.save();
            }
            "voice_provider" => {
                self.account.voice_provider = if value == crate::model::VOICE_CLAUDE { crate::model::VOICE_CLAUDE } else { crate::model::VOICE_CHATGPT }.into();
                self.save_account();
            }
            _ => {}
        }
    }

    /// What the phone's settings sheet shows (whether keys are set, never the keys).
    fn phone_settings_json(&self, me: &str) -> String {
        let s = &self.data.settings;
        let main = self.data.bots.first().map(|b| crate::character::svg(b.shape, &hex(theme::tint_avatar(b.tint)), false)).unwrap_or_default();
        serde_json::json!({
            "name": if s.account_name.trim().is_empty() { "Bot Chat".to_string() } else { s.account_name.clone() },
            "email": self.account.email,
            "initial": me,
            "claude": !self.account.api_key.trim().is_empty(),
            "chatgpt_plan": crate::chatgpt_plan::in_use(),
            "balance": crate::balance::for_phone(&self.account.endpoint, &self.account.api_key),
            "openai": !self.account.openai_key.trim().is_empty(),
            "model": self.account.model,
            "voice_provider": if self.account.voice_uses_chatgpt() { crate::model::VOICE_CHATGPT } else { crate::model::VOICE_CLAUDE },
            "voice_model": self.account.voice_model,
            "theme": match s.theme { ThemeChoice::System => "system", ThemeChoice::Light => "light", ThemeChoice::Dark => "dark" },
            "language": s.language,
            "time_zone": s.time_zone,
            "microphone": s.microphone,
            "spell_check": s.spell_check,
            "reduce_motion": s.reduce_motion,
            "auto_updates": s.auto_updates,
            "trust_tailscale": s.trust_tailscale,
            "update_track": format!("{:?}", s.update_track),
            "version": env!("CARGO_PKG_VERSION"),
            "face": main,
        })
        .to_string()
    }

    /// "Reset phone access": a new token; the old link stops working.
    pub fn reset_phone(&mut self) {
        match crate::phone::reset_token() {
            Ok(_) => {
                self.phone = None;
                self.phone_error = None;
            }
            Err(e) => self.phone_error = Some(e),
        }
    }
}

fn call_title(turns: &[Turn]) -> String {
    let first = turns.iter().find(|t| t.who == Sender::User).map(|t| t.text.as_str()).unwrap_or("");
    let words: Vec<&str> = first.split_whitespace().take(5).collect();
    if words.is_empty() {
        return "Voice chat".into();
    }
    let mut t = words.join(" ");
    if let Some(c) = t.get(0..1) {
        t = c.to_uppercase() + &t[1..];
    }
    t
}

fn tab_from_name(name: &str) -> SettingsTab {
    match name.to_lowercase().as_str() {
        "computer" => SettingsTab::Computer,
        "permissions" => SettingsTab::Permissions,
        "vault" => SettingsTab::Vault,
        "usage" => SettingsTab::Usage,
        "updates" => SettingsTab::Updates,
        _ => SettingsTab::General,
    }
}

fn save_png(path: &PathBuf, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    image::save_buffer(path, &bytes, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

impl eframe::App for BotApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if std::env::var_os("BOTCHAT_REPAINT_LOG").is_some() {
            use std::collections::HashMap;
            static COUNTS: std::sync::Mutex<Option<(HashMap<String, u32>, u32)>> = std::sync::Mutex::new(None);
            if let Ok(mut g) = COUNTS.lock() {
                let (m, n) = g.get_or_insert_with(|| (HashMap::new(), 0));
                for c in ui.ctx().repaint_causes() { *m.entry(format!("{}:{}", c.file, c.line)).or_insert(0) += 1; }
                *n += 1;
                if *n % 60 == 0 {
                    eprintln!("60 frames: chat {} ms, sidebar {} ms", PROF_CHAT.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000, PROF_SIDE.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000);
                }
                if *n % 300 == 0 {
                    let mut v: Vec<_> = m.iter().collect(); v.sort_by(|a, b| b.1.cmp(a.1));
                    eprintln!("frames {}: {:?}", n, &v[..v.len().min(6)]);
                }
            }
        }
        self.frames += 1;
        if self.frames == 3 {
            // It started properly: the start-up rescue isn't needed next time.
            if let Some(d) = model::app_dir() {
                let _ = std::fs::remove_file(d.join("starting"));
            }
        }
        self.apply_theme(ui);
        // BOTCHAT_DEBUG=1: outlines what can be clicked and names what's under the pointer.
        let now = ui.input(|i| i.time);
        crate::character::set_reduce_motion(self.data.settings.reduce_motion);
        self.collect_reply(ui);
        self.collect_plans(ui);
        self.poll_meeting(ui);
        // A picture Gemini made: put in the chat as soon as its download shows up.
        // (Gemini's download opens a "Save as" window and the picture is only a temporary file while
        // that's open, so it's looked for from the moment the task starts, not only when it ends.)
        if let Some((chat, since, until)) = self.picture_watch {
            let gave_up = until.is_some_and(|u| std::time::Instant::now() >= u);
            if self.picture_arrived(ui, chat, since, gave_up) || gave_up {
                self.picture_watch = None;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(700));
            }
        }
        // Reminders a Bot set during a real-time call on the phone.
        let set = reply::routines_set();
        if !set.is_empty() {
            let bot_id = self.data.current_bot().id;
            for mut r in set {
                r.id = self.data.next_id();
                r.bot_id = bot_id;
                self.data.routines.push(r);
            }
            self.phone_published = f64::NEG_INFINITY;
            self.save();
        }
        // A computer task a Bot handed over on a call on this PC.
        for task in reply::computer_tasks() {
            let chat = self.data.current_chat;
            self.computer_task(ui, chat, task);
        }
        // Jobs the manager's team did during a call, kept in each teammate's chat.
        let jobs = crate::team::kept();
        if !jobs.is_empty() {
            for d in jobs {
                self.keep_team_job(d);
            }
            self.save();
        }
        self.collect_picked();
        self.take_dropped_and_pasted(ui);
        self.poll_control(ui);
        self.poll_dictation(ui);
        self.poll_call(ui);
        self.poll_memos(ui);
        self.poll_notifier(ui);
        self.poll_updates(ui);
        self.poll_devices();
        if self.frames == 2 && self.persist {
            self.start_ai(ui);
        }
        if self.frames == 2 && std::env::var_os("BOTCHAT_NEWBOT").is_some() {
            self.start_new_bot();
            // BOTCHAT_NEWBOT=5,3 picks a shape and colour (for pictures).
            let pick: Vec<usize> = std::env::var("BOTCHAT_NEWBOT").unwrap_or_default().split(',').filter_map(|v| v.trim().parse().ok()).collect();
            if let (Some(d), [s, t]) = (self.new_bot.as_mut(), pick.as_slice()) {
                d.shape = *s % crate::character::SHAPES.len();
                d.tint = *t % theme::TINTS.len();
            }
        }
        // The Claude API key is asked for once: on first run, or if none is saved.
        // First run: the welcome (your name, email and which AI your Bots use).
        if self.frames == 2 && ((self.persist && !self.account.signed_in()) || std::env::var_os("BOTCHAT_WELCOME").is_some()) {
            self.sign_in = Some(SignInDraft { welcome: true, name: self.data.settings.account_name.clone(), ..Default::default() });
        } else if self.frames == 3 && std::env::var_os("BOTCHAT_PDF").is_some() {
            // For checking the PDF viewer by hand: BOTCHAT_PDF=C:\pathile.pdf
            let _ = crate::pdfview::open(&std::env::var("BOTCHAT_PDF").unwrap_or_default());
        } else if self.frames == 2 && ((self.persist && self.account.api_key.trim().is_empty() && !self.account.is_local() && !crate::chatgpt_plan::in_use()) || std::env::var_os("BOTCHAT_KEY").is_some()) {
            self.key_prompt.get_or_insert_with(Default::default);
        }
        if self.frames == 2 && self.persist {
            crate::google::check_in_background();
        }
        if self.frames == 2 && self.screenshot.is_some() {
            // BOTCHAT_MENU=plus|account opens that menu (for pictures).
            match std::env::var("BOTCHAT_MENU").ok().as_deref() {
                Some("plus") => self.menu = Menu::Plus,
                Some("account") => self.menu = Menu::Account,
                _ => {}
            }
            // BOTCHAT_REPLY_ERROR="HTTP 404 · …" shows the grey error line (for pictures).
            if let Ok(v) = std::env::var("BOTCHAT_REPLY_ERROR") {
                self.reply_error = Some((self.data.current_chat, v));
            }
            if let Ok(v) = std::env::var("BOTCHAT_CONTROL_ASK") {
                let (tx, _rx) = std::sync::mpsc::channel();
                if let Some(c) = self.control.as_mut() {
                    c.asking = Some((v, tx));
                }
            }
            if std::env::var_os("BOTCHAT_CONTROL_CONFIRM").is_some() {
                self.control_confirm = Some(control::Mode::from_key(&self.data.settings.control_mode));
            }
        }
        self.poll_skill_jobs();
        // A Google sign-in finishing in the browser.
        if let Some(rx) = &self.google_job {
            match rx.try_recv() {
                Ok(Ok(saved)) => {
                    self.google_job = None;
                    self.google_draft = None;
                    self.google_note = Some(if saved.email.is_empty() { "Gmail is connected.".into() } else { format!("Gmail is connected as {}.", saved.email) });
                }
                Ok(Err(e)) => {
                    self.google_job = None;
                    self.google_note = Some(e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.google_job = None,
            }
        }
        // A Firefly sign-in finishing (the key copied from the browser).
        if let Some(rx) = &self.firefly_job {
            match rx.try_recv() {
                Ok(Ok(saved)) => {
                    self.firefly_job = None;
                    self.firefly_note = Some(if saved.name.is_empty() { "Firefly is connected. Ask Tess what homework you have.".into() } else { format!("Firefly is connected as {}. Ask Tess what homework you have.", saved.name) });
                }
                Ok(Err(e)) => {
                    self.firefly_job = None;
                    self.firefly_note = Some(e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.firefly_job = None,
            }
        }
        self.poll_ai(ui, now);
        self.phone_tick(ui, now);
        self.run_routines(ui, now);
        self.shortcuts(ui);
        self.track_layout(ui, now);
        if self.notice.as_ref().is_some_and(|n| now > n.until) {
            self.notice = None;
        }
        let live = self.busy() || self.picker.is_some() || self.dictation.is_some() || self.call.is_some() || self.player.as_ref().is_some_and(|p| p.playing);
        if live && std::env::var_os("BOTCHAT_REPAINT_LOG").is_some() && self.frames % 60 == 0 {
            eprintln!("live: busy={} picker={} dictation={} call={} player={}", self.busy(), self.picker.is_some(), self.dictation.is_some(), self.call.is_some(), self.player.as_ref().is_some_and(|p| p.playing));
        }
        if live {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(ROUTINE_CHECK_SECONDS));

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, theme::p().chrome);

        // The side panel and info pane slide open and shut (180 ms).
        let panel_target = match self.data.layout.panel {
            PanelMode::Hidden => 0.0,
            PanelMode::Compact => COMPACT_WIDTH,
            PanelMode::Open => self.data.layout.panel_width,
        };
        let side_w = ui.ctx().animate_value_with_time(egui::Id::unique("panel-width"), panel_target, 0.18);
        // Opening Bot info in a narrow window: the window grows so the chat isn't squeezed.
        let info_was_open = ui.ctx().data_mut(|d| {
            let id = egui::Id::unique("info-was-open");
            let was = d.get_temp::<bool>(id).unwrap_or(false);
            d.insert_temp(id, self.info_open);
            was
        });
        if self.info_open && !info_was_open && !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let need = panel_target + theme::CHAT_MIN_WITH_INFO + theme::INFO_PANE_WIDTH;
            if full.width() < need {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(need, full.height())));
            }
        }
        // Opening the side panel in a narrow window: the same (the original
        // widens its window and leaves it wide afterwards).
        let panel_was_open = ui.ctx().data_mut(|d| {
            let id = egui::Id::unique("panel-was-open");
            let open = self.data.layout.panel == PanelMode::Open;
            let was = d.get_temp::<bool>(id).unwrap_or(false);
            d.insert_temp(id, open);
            was
        });
        if self.data.layout.panel == PanelMode::Open && !panel_was_open && !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let need = panel_target + theme::CHAT_MIN_WITH_PANEL + if self.info_open { theme::INFO_PANE_WIDTH } else { 0.0 };
            if full.width() < need {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(need, full.height())));
            }
        }
        let info_w = ui.ctx().animate_value_with_time(egui::Id::unique("info-width"), if self.info_open { theme::INFO_PANE_WIDTH } else { 0.0 }, 0.18);
        let chat_rect = Rect::from_min_max(egui::pos2(full.left() + side_w, full.top()), egui::pos2(full.right() - info_w, full.bottom()));
        let _t0 = std::time::Instant::now();
        chat_view::show(self, ui, chat_rect);
        PROF_CHAT.fetch_add(_t0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        if info_w > 0.5 {
            let r = Rect::from_min_size(egui::pos2(full.right() - info_w, full.top()), egui::vec2(theme::INFO_PANE_WIDTH, full.height()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(Rect::from_min_max(egui::pos2(full.right() - info_w, full.top()), full.max));
            info_pane::show(self, &mut child, r);
        }
        if side_w > 0.5 {
            let mode = self.data.layout.panel;
            let width = if mode == PanelMode::Hidden { self.data.layout.panel_width.max(COMPACT_WIDTH) } else { panel_target };
            let r = Rect::from_min_size(egui::pos2(full.left() + side_w - width, full.top()), egui::vec2(width, full.height()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(Rect::from_min_size(full.min, egui::vec2(side_w, full.height())));
            let _t1 = std::time::Instant::now();
            sidebar::show(self, &mut child, r);
            PROF_SIDE.fetch_add(_t1.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        chat_view::top_left_buttons(self, ui, full, side_w);
        overlays::caption_buttons(ui, full);
        overlays::window_border(ui, full);
        overlays::window_resize_edges(ui, full);
        overlays::menus(self, ui, full);
        settings_view::show(self, ui);
        overlays::caption_over_dim(self, ui, full);
        search::show(self, ui, full);
        crate::connect::show(self, ui, full);
        overlays::dialogs(self, ui);
        crate::settings_view::invite_dialog(self, ui);
        crate::pdfview::show(self, ui, full);
        overlays::control_frame(self, ui, full);
        overlays::computer_view(self, ui, full);
        overlays::drop_hint(self, ui, full);
        overlays::character_sheet(self, ui, full);

        self.handle_screenshot(ui);
    }
}

/// What the chat says after skills were added from GitHub.
pub fn skills_added_note(names: &[String]) -> String {
    let list = names.iter().take(12).map(|n| format!("\u{201c}{n}\u{201d}")).collect::<Vec<_>>().join(", ");
    let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
    format!("Added {} skill{}: {list}{more}. {} switched on, and all your Bots can use {} from the next message. You'll find {} under + > Skills.", names.len(), if names.len() == 1 { "" } else { "s" }, if names.len() == 1 { "It's" } else { "They're" }, if names.len() == 1 { "it" } else { "them" }, if names.len() == 1 { "it" } else { "them" })
}

/// Is this message a skill being added? Every attached file must be a skill,
/// and the words (if any) must be about a skill ("put this skill on").
/// Anything else is an ordinary message for the Bot.
pub fn wants_skill_added(text: &str, files_are_skills: &[bool]) -> bool {
    !files_are_skills.is_empty() && files_are_skills.iter().all(|s| *s) && (text.trim().is_empty() || text.to_lowercase().contains("skill"))
}

/// Pastes longer than this become a "Pasted text" attachment.
const LONG_PASTE: usize = 2000;

fn nanos() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7)
}

fn is_picture(p: &std::path::Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["png", "jpg", "jpeg", "svg", "gif", "webp", "bmp"].contains(&ext.as_str())
}

#[cfg(test)]
mod skill_tests {
    use super::*;

    #[test]
    fn a_skill_dropped_in_with_put_this_skill_on_is_added_not_sent() {
        assert_eq!(skills_added_note(&["pdf".to_string()]), "Added 1 skill: \u{201c}pdf\u{201d}. It's switched on, and all your Bots can use it from the next message. You'll find it under + > Skills.");
        assert!(skills_added_note(&(0..14).map(|i| format!("s{i}")).collect::<Vec<_>>()).contains("and 2 more. They're switched on"));
        assert!(wants_skill_added("put this skill on", &[true]));
        assert!(wants_skill_added("Add these Skills please", &[true, true]));
        assert!(wants_skill_added("", &[true]), "just the file");
        // Not about a skill, or not all skills, or nothing attached: an ordinary message.
        assert!(!wants_skill_added("what does this file say?", &[true]));
        assert!(!wants_skill_added("put this skill on", &[true, false]));
        assert!(!wants_skill_added("put this skill on", &[]));
    }
}

/// Copies a folder and everything in it (files already there are left alone).
fn copy_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else if !to.exists() {
            std::fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}
