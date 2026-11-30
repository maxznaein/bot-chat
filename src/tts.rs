//! Voices for calls on the phone. Replies are read aloud on this PC and sent
//! to the phone as WAV (which iPhone plays even on silent). In order of
//! preference for "auto": OpenAI (once a key is saved in Settings), a natural
//! offline voice (Piper, open source, in %APPDATA%\BotChat\piper), then
//! Windows' own voice. Keys are only read from Credential Manager to make the
//! request; they're never logged or sent to the phone.

use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};

/// The Piper voice used when none is chosen: Cori (English, UK), trained on
/// public-domain LibriVox recordings, "high" quality.
pub const DEFAULT_PIPER: &str = "en_GB-cori-high";
pub const SAMPLE: &str = "Hey Max, it's Dottie. What can I help you with today?";

/// The Kokoro voices offered (Kokoro-82M, Apache-2.0, offline in
/// %APPDATA%\BotChat\kokoro): id, name, description. The first is the default.
pub const KOKORO: [(&str, &str, &str); 16] = [
    ("af_heart", "Heart", "Warm, natural · American woman"),
    ("af_bella", "Bella", "Bright, friendly · American woman"),
    ("bf_emma", "Emma", "Clear, calm · British woman"),
    ("bf_isabella", "Isabella", "Soft, warm · British woman"),
    ("bf_alice", "Alice", "Crisp, confident · British woman"),
    ("bf_lily", "Lily", "Gentle, young · British woman"),
    ("af_nicole", "Nicole", "Quiet, close · American woman"),
    ("af_sarah", "Sarah", "Upbeat · American woman"),
    ("am_michael", "Michael", "Relaxed · American man"),
    ("am_fenrir", "Fenrir", "Deep, steady · American man"),
    ("am_puck", "Puck", "Playful · American man"),
    ("am_liam", "Liam", "Easy-going · American man"),
    ("bm_george", "George", "Measured · British man"),
    ("bm_fable", "Fable", "Lively · British man"),
    ("bm_lewis", "Lewis", "Deep, warm · British man"),
    ("bm_daniel", "Daniel", "Calm, clear · British man"),
];

fn kokoro_dir() -> Option<std::path::PathBuf> {
    Some(crate::model::app_dir()?.join("kokoro"))
}

/// Whether the Kokoro voices are installed (Python venv, server script, model).
pub fn kokoro_ready() -> bool {
    kokoro_dir().is_some_and(|d| d.join("venv").join("Scripts").join("python.exe").exists() && d.join("kokoro_server.py").exists() && d.join("kokoro-multi-lang-v1_0").join("model.onnx").exists())
}

fn kokoro_ok(v: &str) -> bool {
    KOKORO.iter().any(|k| k.0 == v)
}

fn piper_dir() -> Option<std::path::PathBuf> {
    Some(crate::model::app_dir()?.join("piper"))
}

/// Installed Piper voices (file stems of voices\*.onnx), best first.
pub fn piper_voices() -> Vec<String> {
    let Some(dir) = piper_dir() else { return Vec::new() };
    if !dir.join("piper").join("piper.exe").exists() {
        return Vec::new();
    }
    let mut list: Vec<String> = std::fs::read_dir(dir.join("voices"))
        .map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".onnx")).map(str::to_string)).collect())
        .unwrap_or_default();
    list.sort_by_key(|v| (v != DEFAULT_PIPER, !v.ends_with("-high"), v.clone()));
    list
}

/// "en_GB-cori-high" → "Cori (UK) · high quality".
pub fn piper_label(stem: &str) -> String {
    let mut parts = stem.splitn(3, '-');
    let lang = parts.next().unwrap_or("");
    let name = parts.next().unwrap_or(stem);
    let quality = parts.next().unwrap_or("");
    let pretty: String = name
        .split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let region = match lang {
        "en_GB" => "UK",
        "en_US" => "US",
        _ => lang,
    };
    if quality.is_empty() {
        format!("{pretty} ({region})")
    } else {
        format!("{pretty} ({region}) · {quality} quality")
    }
}

fn openai_key() -> Option<String> {
    crate::keystore::openai::load()
}

/// The voices the phone can pick from, as JSON (never a key, only whether one is saved).
pub fn voices_json() -> String {
    let has_key = openai_key().is_some();
    let kokoro = kokoro_ready();
    let mut list = vec![json!({ "id": "auto", "name": "Best available", "sub": if has_key { "Grok voice" } else if kokoro || !piper_voices().is_empty() { "Natural voice on your PC" } else { "Windows voice" } })];
    list.push(json!({ "id": format!("openai:{}", crate::model::OPENAI_SPEECH_VOICE), "name": "Grok (Eve)", "sub": if has_key { "Most natural · Grok voice" } else { "Add your OpenAI key in Bot Chat on your PC" }, "available": has_key }));
    if kokoro {
        for (id, name, sub) in KOKORO {
            list.push(json!({ "id": format!("kokoro:{id}"), "name": name, "sub": format!("{sub} · offline on your PC"), "available": true }));
        }
    }
    for v in piper_voices() {
        list.push(json!({ "id": format!("piper:{v}"), "name": piper_label(&v), "sub": "Older offline voice", "available": true }));
    }
    list.push(json!({ "id": "windows", "name": "Windows (Hazel)", "sub": "Robotic, but always there", "available": true }));
    json!({ "voices": list, "default": default_voice(), "sample": SAMPLE }).to_string()
}

/// What "auto" means right now.
pub fn default_voice() -> String {
    if openai_key().is_some() {
        return format!("openai:{}", crate::model::OPENAI_SPEECH_VOICE);
    }
    if kokoro_ready() {
        return format!("kokoro:{}", KOKORO[0].0);
    }
    match piper_voices().first() {
        Some(v) => format!("piper:{v}"),
        None => "windows".into(),
    }
}

/// Voices picked from a Bot's name: British first, then American.
/// (Each of the first five has its own ChatGPT voice too; see `resolve`.)
pub const MALE_VOICES: [&str; 8] = ["kokoro:bm_george", "kokoro:bm_fable", "kokoro:bm_lewis", "kokoro:bm_daniel", "kokoro:am_michael", "kokoro:am_fenrir", "kokoro:am_puck", "kokoro:am_liam"];
pub const FEMALE_VOICES: [&str; 8] = ["kokoro:bf_emma", "kokoro:bf_isabella", "kokoro:bf_alice", "kokoro:bf_lily", "kokoro:af_heart", "kokoro:af_bella", "kokoro:af_nicole", "kokoro:af_sarah"];

/// The automatic voice for each Bot that has no voice picked by hand, from
/// its name: a man's voice for a boy's name, a woman's for a girl's. Bots
/// (id, name, picked voice) are taken in order and each gets the first voice
/// on its list that no other Bot uses yet, so they sound different. A name
/// that could be either, or isn't known, gets nothing (the default voice).
/// Nothing is saved: rename the Bot and the choice follows the new name.
pub fn auto_voices(bots: &[(u64, &str, &str)]) -> std::collections::HashMap<u64, String> {
    let mut used: Vec<String> = bots.iter().filter(|b| !b.2.is_empty()).map(|b| b.2.to_string()).collect();
    let mut out = std::collections::HashMap::new();
    let (mut men, mut women) = (0usize, 0usize);
    for &(id, name, picked) in bots {
        if !picked.is_empty() {
            continue;
        }
        // A name that's neither (Byte, Coach, Scribe) takes from whichever list
        // has given out fewer voices, so it still sounds like nobody else.
        let (list, n) = match crate::names::gender(name) {
            Some(crate::names::Gender::Male) => (&MALE_VOICES, &mut men),
            Some(crate::names::Gender::Female) => (&FEMALE_VOICES, &mut women),
            None if men <= women => (&MALE_VOICES, &mut men),
            None => (&FEMALE_VOICES, &mut women),
        };
        let voice = list.iter().find(|v| !used.iter().any(|u| u == *v)).copied().unwrap_or(list[*n % list.len()]);
        *n += 1;
        used.push(voice.to_string());
        out.insert(id, voice.to_string());
    }
    out
}

/// Whether a voice id from the phone looks like one of ours.
pub fn voice_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
}

/// The order to try voices in for a request: the one asked for, then the
/// natural ones, then Windows.
pub fn plan(asked: &str, has_key: bool, kokoro: bool, piper: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let openai = format!("openai:{}", crate::model::OPENAI_SPEECH_VOICE);
    if asked != "auto" && voice_id_ok(asked) {
        let usable = match asked.split_once(':') {
            Some(("openai", _)) => has_key,
            Some(("kokoro", v)) => kokoro && kokoro_ok(v),
            Some(("piper", v)) => piper.iter().any(|p| p == v),
            _ => asked == "windows",
        };
        if usable {
            out.push(asked.to_string());
        }
    }
    if has_key {
        out.push(openai);
    }
    if kokoro {
        out.push(format!("kokoro:{}", KOKORO[0].0));
    }
    if let Some(p) = piper.first() {
        out.push(format!("piper:{p}"));
    }
    out.push("windows".into());
    let mut seen = std::collections::HashSet::new();
    out.retain(|v| seen.insert(v.clone()));
    out
}

/// One Piper process kept running with its voice loaded, so a sentence takes
/// well under a second instead of loading the model every time.
struct Piper {
    voice: String,
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: BufReader<std::process::ChildStdout>,
}

static PIPER: Mutex<Option<Piper>> = Mutex::new(None);

fn start_piper(voice: &str) -> Result<Piper, String> {
    let dir = piper_dir().ok_or("no data folder")?;
    let stream = dir.join("stream");
    let _ = std::fs::create_dir_all(&stream);
    let mut cmd = std::process::Command::new(dir.join("piper").join("piper.exe"));
    cmd.current_dir(&dir)
        .arg("-m")
        .arg(dir.join("voices").join(format!("{voice}.onnx")))
        .arg("--output_dir")
        .arg(&stream)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start Piper ({e})"))?;
    let stdin = child.stdin.take().ok_or("no Piper input")?;
    let out = BufReader::new(child.stdout.take().ok_or("no Piper output")?);
    Ok(Piper { voice: voice.to_string(), child, stdin, out })
}

/// Loads the default natural voice in the background, so the first reply is quick.
pub fn warm() {
    std::thread::spawn(|| {
        if kokoro_ready() {
            let _ = kokoro_wav(KOKORO[0].0, "Hello.");
        } else if let Some(v) = piper_voices().first().cloned() {
            let _ = piper_wav(&v, "Hello.");
        }
    });
}

fn piper_wav(voice: &str, text: &str) -> Result<Vec<u8>, String> {
    let mut slot = PIPER.lock().map_err(|_| "Piper is busy")?;
    if slot.as_ref().is_none_or(|p| p.voice != voice) {
        if let Some(mut old) = slot.take() {
            let _ = old.child.kill();
        }
        *slot = Some(start_piper(voice)?);
    }
    let p = slot.as_mut().ok_or("Piper didn't start")?;
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut path = String::new();
    let ok = writeln!(p.stdin, "{}", line.trim()).and_then(|_| p.stdin.flush()).is_ok() && p.out.read_line(&mut path).map(|n| n > 0).unwrap_or(false);
    if !ok {
        if let Some(mut dead) = slot.take() {
            let _ = dead.child.kill();
        }
        return Err("Piper stopped".into());
    }
    let path = std::path::PathBuf::from(path.trim());
    let wav = std::fs::read(&path).map_err(|e| format!("Piper made no audio ({e})"));
    let _ = std::fs::remove_file(&path);
    let wav = wav?;
    if wav.len() < 100 {
        return Err("Piper made no audio".into());
    }
    Ok(wav)
}

/// The Kokoro voices: one Python process (kokoro_server.py) kept running with
/// the model loaded; a line of JSON in, "OK …" out and a WAV file written.
struct Kokoro {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: BufReader<std::process::ChildStdout>,
}

static KOKORO_PROC: Mutex<Option<Kokoro>> = Mutex::new(None);

fn start_kokoro() -> Result<Kokoro, String> {
    let dir = kokoro_dir().ok_or("no data folder")?;
    let mut cmd = std::process::Command::new(dir.join("venv").join("Scripts").join("python.exe"));
    cmd.current_dir(&dir)
        .arg(dir.join("kokoro_server.py"))
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUNBUFFERED", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start Kokoro ({e})"))?;
    let stdin = child.stdin.take().ok_or("no Kokoro input")?;
    let mut out = BufReader::new(child.stdout.take().ok_or("no Kokoro output")?);
    let mut first = String::new();
    if out.read_line(&mut first).unwrap_or(0) == 0 || !first.starts_with("READY") {
        let _ = child.kill();
        return Err("Kokoro didn't start".into());
    }
    Ok(Kokoro { child, stdin, out })
}

fn kokoro_wav(voice: &str, text: &str) -> Result<Vec<u8>, String> {
    if !kokoro_ok(voice) {
        return Err("unknown Kokoro voice".into());
    }
    let mut slot = KOKORO_PROC.lock().map_err(|_| "Kokoro is busy")?;
    if slot.is_none() {
        *slot = Some(start_kokoro()?);
    }
    let path = std::env::temp_dir().join(format!("botchat-kokoro-{}.wav", crate::phone::new_token().unwrap_or_else(|_| crate::phone::fingerprint(text.as_bytes()))));
    let line = json!({ "text": text, "voice": voice, "speed": 1.0, "out": path.to_string_lossy() }).to_string();
    let k = slot.as_mut().ok_or("Kokoro isn't running")?;
    let mut answer = String::new();
    let ok = writeln!(k.stdin, "{line}").and_then(|_| k.stdin.flush()).is_ok() && k.out.read_line(&mut answer).unwrap_or(0) > 0;
    if !ok {
        if let Some(mut dead) = slot.take() {
            let _ = dead.child.kill();
        }
        let _ = std::fs::remove_file(&path);
        return Err("Kokoro stopped".into());
    }
    let wav = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    if !answer.starts_with("OK") {
        return Err(format!("Kokoro: {}", answer.trim().trim_start_matches("ERR ").chars().take(120).collect::<String>()));
    }
    let wav = wav.map_err(|e| format!("Kokoro made no audio ({e})"))?;
    if wav.len() < 100 {
        return Err("Kokoro made no audio".into());
    }
    Ok(wav)
}

/// OpenAI voices Bot Chat may ask for.
/// (These ten work for both real-time calls and spoken replies.)
pub const OPENAI_VOICES: [&str; 5] = ["eve", "ara", "rex", "sal", "leo"];

/// Each Bot's own Grok voice, from its own voice on this PC.
pub fn openai_for(kokoro: &str) -> &'static str {
    match kokoro {
        "bm_george" | "am_fenrir" | "bm_lewis" => "rex",
        "bm_fable" | "am_puck" | "am_liam" => "leo",
        "bm_daniel" | "am_michael" => "sal",
        "bf_emma" | "af_heart" | "bf_alice" | "af_sarah" => "eve",
        "bf_isabella" | "af_bella" | "bf_lily" | "af_nicole" => "ara",
        v if v.starts_with("am_") || v.starts_with("bm_") => "rex",
        _ => "eve",
    }
}

/// OpenAI voices that were turned down, so they aren't asked for again.
static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn refused(voice: &str) -> bool {
    REFUSED.lock().map(|r| r.iter().any(|v| v == voice)).unwrap_or(false)
}

/// Whether calls use ChatGPT: its key is saved and Voice model is ChatGPT.
pub fn chatgpt_on() -> bool {
    openai_key().is_some() && crate::model::load_account().voice_uses_chatgpt()
}

/// Real-time (OpenAI-style) calls: Grok has no such service here, so calls use the standard call
/// (listen, Grok thinks, Grok speaks).
pub fn realtime_on() -> bool {
    false
}

/// The voice that will really speak. With ChatGPT on, a Bot's own voice (or
/// "auto") becomes ChatGPT's: Cedar for a man's voice, Marin otherwise. A
/// voice picked as Windows, Piper or the iPhone is left alone.
pub fn resolve(asked: &str, chatgpt: bool) -> String {
    if !chatgpt {
        return asked.to_string();
    }
    match asked.split_once(':') {
        Some(("openai", _)) => asked.to_string(),
        Some(("kokoro", v)) => format!("openai:{}", openai_for(v)),
        None if asked == "auto" => "openai:eve".into(),
        _ => asked.to_string(),
    }
}

/// The end (byte index) of the first finished sentence in `s`, or with `all`
/// the end of the last finished one. A sentence is finished when its full
/// stop, ! or ? is followed by a space (so "3.5" and a still-growing last
/// word don't count), or at a line break.
/// Where the first piece of a long first sentence can end (after a comma,
/// semicolon, colon or dash with at least `min` letters before it), so the
/// voice starts before the whole sentence has been written.
pub fn clause_end(s: &str, min: usize) -> Option<usize> {
    let mut it = s.char_indices().peekable();
    let mut seen = 0usize;
    while let Some((i, c)) = it.next() {
        seen += 1;
        let Some(&(_, next)) = it.peek() else { break };
        if seen > min && matches!(c, ',' | ';' | ':' | '\u{2014}' | '\u{2013}') && next.is_whitespace() {
            return Some(i + c.len_utf8());
        }
    }
    None
}

pub fn sentence_end(s: &str, all: bool) -> Option<usize> {
    let mut found = None;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let Some(&(_, next)) = it.peek() else { break };
        let ends = c == '\n' || (matches!(c, '.' | '!' | '?' | '\u{2026}') && next.is_whitespace());
        if ends && s[..i].chars().any(|c| c.is_alphanumeric()) {
            found = Some(i + c.len_utf8());
            if !all {
                break;
            }
        }
    }
    found
}

fn openai_wav(key: &str, voice: &str, text: &str) -> Result<Vec<u8>, String> {
    let voice = if OPENAI_VOICES.contains(&voice) { voice } else { crate::model::OPENAI_SPEECH_VOICE };
    let path = std::env::temp_dir().join(format!("botchat-oai-{}-{}.wav", voice, crate::phone::fingerprint(text.as_bytes())));
    if let Err(e) = crate::reply::openai_speech_as(key, voice, text, &path) {
        // A voice OpenAI won't do (not a lost connection): don't ask for it again.
        if voice != crate::model::OPENAI_SPEECH_VOICE && e.contains("HTTP 4") {
            if let Ok(mut r) = REFUSED.lock() {
                r.push(voice.to_string());
            }
        }
        return Err(e);
    }
    let wav = std::fs::read(&path).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&path);
    wav
}

/// Reads `text` aloud with the voice asked for (or the next best one), as WAV.
/// Returns the audio and the voice that made it. Results are kept ten minutes.
pub fn speak(text: &str, asked: &str, windows_rate: i32) -> Result<(Arc<Vec<u8>>, String), String> {
    let asked = &resolve(asked, chatgpt_on());
    type Cache = Vec<(String, std::time::Instant, Arc<Vec<u8>>, String)>;
    static CACHE: Mutex<Cache> = Mutex::new(Vec::new());
    let key = format!("{asked}|{windows_rate}|{}", crate::phone::fingerprint(text.as_bytes()));
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|e| e.1.elapsed() < std::time::Duration::from_secs(600));
        if let Some(e) = c.iter().find(|e| e.0 == key) {
            return Ok((e.2.clone(), e.3.clone()));
        }
    }
    let api_key = openai_key();
    let mut last = String::from("no voice");
    for voice in plan(asked, api_key.is_some(), kokoro_ready(), &piper_voices()) {
        let made = match voice.split_once(':') {
            Some(("openai", v)) if refused(v) => Err("that voice isn't available".to_string()),
            Some(("openai", v)) => api_key.as_deref().ok_or_else(|| "no key".to_string()).and_then(|k| openai_wav(k, v, text)),
            Some(("kokoro", v)) => kokoro_wav(v, text),
            Some(("piper", v)) => piper_wav(v, text),
            _ => crate::phone::tts_wav(text, windows_rate).map(|w| (*w).clone()),
        };
        match made {
            Ok(wav) => {
                let wav = Arc::new(wav);
                if let Ok(mut c) = CACHE.lock() {
                    c.push((key, std::time::Instant::now(), wav.clone(), voice.clone()));
                    let n = c.len();
                    if n > 12 {
                        c.drain(..n - 12);
                    }
                }
                return Ok((wav, voice));
            }
            Err(e) => last = format!("{voice}: {e}"),
        }
    }
    Err(last)
}

/// A reply cut into parts to read aloud one after another: the first
/// sentence by itself (so speaking starts quickly), then a sentence or two at
/// a time.
pub fn spoken_parts(text: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(if c == '\n' || c == '\r' { ' ' } else { c });
        let end_mark = matches!(c, '.' | '!' | '?' | '\u{2026}');
        let then_space = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        if (end_mark && then_space && cur.trim().chars().count() >= 2) || c == '\n' {
            if !cur.trim().is_empty() {
                sentences.push(cur.trim().to_string());
            }
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        sentences.push(cur.trim().to_string());
    }
    let mut out: Vec<String> = Vec::new();
    for s in sentences {
        // The first two sentences each go alone (short waits); later ones pair up.
        let pair = out.len() > 2;
        match out.last_mut() {
            Some(last) if pair && last.chars().count() + s.chars().count() < 140 => {
                last.push(' ');
                last.push_str(&s);
            }
            _ => out.push(s),
        }
    }
    out
}

/// Reads a reply aloud for a call on this PC with the Bot's natural voice,
/// part by part, on a background thread. Each part arrives as the path of a
/// WAV file to play (`stem-0.wav`, `stem-1.wav`, ...); the channel closes when
/// the whole reply has been made. Only a failure of the first part is sent on
/// (the caller then uses the Windows voice).
pub fn speak_parts_async(text: String, voice: String, stem: std::path::PathBuf, ctx: egui::Context) -> std::sync::mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (i, part) in spoken_parts(&text).into_iter().enumerate() {
            let path = std::path::PathBuf::from(format!("{}-{i}.wav", stem.display()));
            let made = speak(&part, &voice, 0).and_then(|(wav, _)| std::fs::write(&path, &*wav).map_err(|e| e.to_string()));
            let sent = match made {
                Ok(()) => tx.send(Ok(path.to_string_lossy().into_owned())).is_ok(),
                Err(e) => {
                    if i == 0 {
                        let _ = tx.send(Err(e));
                    }
                    false
                }
            };
            ctx.request_repaint();
            if !sent {
                let _ = std::fs::remove_file(&path);
                break;
            }
        }
        drop(tx);
        ctx.request_repaint();
    });
    rx
}

/// Whether a natural voice is installed on this PC (Kokoro or Piper).
pub fn natural_ready() -> bool {
    kokoro_ready() || !piper_voices().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_takes_over_the_bots_voice_only_when_its_on() {
        assert_eq!(resolve("kokoro:bf_emma", false), "kokoro:bf_emma");
        assert_eq!(resolve("kokoro:bf_emma", true), "openai:eve");
        assert_eq!(resolve("kokoro:bm_george", true), "openai:rex");
        assert_eq!(resolve("auto", true), "openai:eve");
        assert_eq!(resolve("windows", true), "windows");
        assert_eq!(resolve("piper:en_GB-cori-high", true), "piper:en_GB-cori-high");
        assert_eq!(resolve("openai:marin", true), "openai:marin");
    }

    #[test]
    fn sentences_end_at_a_stop_followed_by_a_space() {
        assert_eq!(sentence_end("Sure. It's 3.5 miles", false), Some(5));
        assert_eq!(sentence_end("Sure.", false), None, "may still be growing");
        assert_eq!(sentence_end("It's 3.5 miles", false), None);
        assert_eq!(sentence_end("One. Two! Three", true), Some(9));
        assert_eq!(sentence_end("... well", false), None);
        // The first piece of a long sentence can stop at a comma.
        assert_eq!(clause_end("Good morning Max, here are today's top stories", 12), Some(17));
        assert_eq!(clause_end("Hi, Max, here you go", 12), None, "too short before the comma");
        assert_eq!(clause_end("It costs 1,500 pounds in total", 5), None, "a number isn't a pause");
        assert_eq!(clause_end("Here's the thing,", 5), None, "may still be growing");
    }

    /// Real OpenAI voices with the saved key (run with --ignored).
    #[test]
    #[ignore]
    fn openai_voices_speak() {
        for v in OPENAI_VOICES {
            let t = std::time::Instant::now();
            let r = speak("Sure thing.", &format!("openai:{v}"), 0);
            println!("{v}: {:?} in {} ms", r.as_ref().map(|(w, used)| (w.len(), used.clone())), t.elapsed().as_millis());
        }
    }

    #[test]
    fn replies_are_read_a_sentence_at_a_time() {
        assert_eq!(spoken_parts("Sure. It's at three, in room 2.5. Want me to move it? I can."), vec!["Sure.", "It's at three, in room 2.5.", "Want me to move it? I can."]);
        assert_eq!(spoken_parts("Hello there"), vec!["Hello there"]);
        assert!(spoken_parts("  ").is_empty());
    }

    #[test]
    fn voices_are_tried_best_first() {
        let piper = vec!["en_GB-cori-high".to_string(), "en_GB-alba-medium".to_string()];
        assert_eq!(plan("auto", false, false, &piper), vec!["piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("auto", true, false, &piper), vec!["openai:eve", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("auto", false, true, &piper), vec!["kokoro:af_heart", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("auto", true, true, &piper), vec!["openai:eve", "kokoro:af_heart", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("kokoro:bm_george", false, true, &piper), vec!["kokoro:bm_george", "kokoro:af_heart", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("kokoro:bm_george", false, false, &piper), vec!["piper:en_GB-cori-high", "windows"], "not installed");
        assert_eq!(plan("kokoro:zz_nobody", false, true, &piper), vec!["kokoro:af_heart", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("piper:en_GB-alba-medium", false, true, &piper), vec!["piper:en_GB-alba-medium", "kokoro:af_heart", "piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("openai:marin", false, false, &piper), vec!["piper:en_GB-cori-high", "windows"], "no key: skip OpenAI");
        assert_eq!(plan("piper:../../evil", false, false, &piper), vec!["piper:en_GB-cori-high", "windows"]);
        assert_eq!(plan("windows", false, false, &[]), vec!["windows"]);
        assert!(!voice_id_ok("piper:../x") || plan("piper:../x", false, false, &piper)[0] != "piper:../x");
        assert!(!voice_id_ok("a b") && !voice_id_ok("") && voice_id_ok("piper:en_GB-cori-high"));
    }

    #[test]
    fn piper_voices_get_friendly_names() {
        assert_eq!(piper_label("en_GB-cori-high"), "Cori (UK) · high quality");
        assert_eq!(piper_label("en_GB-northern_english_male-medium"), "Northern English Male (UK) · medium quality");
    }

    /// Real Kokoro on this PC (run with --ignored).
    #[test]
    #[ignore]
    fn kokoro_reads_aloud() {
        let started = std::time::Instant::now();
        let wav = kokoro_wav("af_heart", "Hello Max.").expect("audio");
        assert!(wav.starts_with(b"RIFF"));
        let warm = std::time::Instant::now();
        let wav = kokoro_wav("bf_emma", "Hey Max, it's Dottie. What can I help you with today?").expect("audio");
        println!("first {} ms (with start-up), then {} ms for {} bytes", warm.duration_since(started).as_millis(), warm.elapsed().as_millis(), wav.len());
        assert!(warm.elapsed().as_millis() < 2500);
    }

    /// Real Piper on this PC (run with --ignored).
    #[test]
    #[ignore]
    fn piper_reads_aloud() {
        let (wav, used) = speak("Hello Max.", "auto", 0).expect("audio");
        assert!(wav.starts_with(b"RIFF"), "{used}");
    }

    #[test]
    fn voices_follow_the_name_but_never_replace_a_pick() {
        let bots = [(5, "George", "kokoro:bm_george"), (3, "rick", ""), (1, "Dottie", "kokoro:bf_emma"), (7, "Sam", ""), (8, "Lucy", ""), (9, "Robot 3000", "")];
        let auto = auto_voices(&bots);
        assert_eq!(auto.get(&3).map(String::as_str), Some("kokoro:bm_fable"));
        assert!(!auto.contains_key(&5) && !auto.contains_key(&1), "hand-picked voices stay");
        // A name that's neither still gets a voice of its own: everyone sounds different.
        assert!(auto.contains_key(&7) && auto.contains_key(&9));
        let mut all: Vec<String> = auto.values().cloned().chain(["kokoro:bm_george".to_string(), "kokoro:bf_emma".to_string()]).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n, "no two Bots share a voice");
        assert!(FEMALE_VOICES.contains(&auto[&8].as_str()), "Lucy gets a woman's voice");
        // On ChatGPT calls each sounds different too.
        let calls: Vec<&str> = ["bm_george", "bm_fable", "bm_lewis", "bm_daniel", "am_michael", "bf_emma", "bf_isabella", "bf_alice", "bf_lily", "af_heart"].iter().map(|k| openai_for(k)).collect();
        let mut c = calls.clone();
        c.sort();
        c.dedup();
        assert_eq!(c.len(), OPENAI_VOICES.len(), "every Grok voice is used by one of them");
        assert!(calls.iter().all(|v| OPENAI_VOICES.contains(v)));
        assert_eq!(resolve("kokoro:bm_lewis", true), "openai:rex");
        assert_eq!(resolve("kokoro:bm_lewis", false), "kokoro:bm_lewis");
        // Renamed: the automatic voice follows the new name.
        let auto = auto_voices(&[(3, "Ruby", "")]);
        assert_eq!(auto.get(&3).map(String::as_str), Some("kokoro:bf_emma"));
        // More boys than voices: they share, in turn.
        let many: Vec<(u64, &str, &str)> = (0..6).map(|i| (i, "Tom", "")).collect();
        let auto = auto_voices(&many);
        let mut v: Vec<&String> = auto.values().collect();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), 6, "six boys, six different voices");
        assert!(auto.values().all(|x| MALE_VOICES.contains(&x.as_str())));
    }
}
