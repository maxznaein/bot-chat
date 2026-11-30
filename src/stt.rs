//! Speech to text for calls on the phone, done offline on this PC with
//! whisper.cpp (MIT, in %APPDATA%\BotChat\whisper). The phone records each
//! thing said as a short 16 kHz mono WAV and posts it to /api/stt; this turns
//! it into text. Nothing leaves the PC, and no key or account is needed.

use serde_json::json;
use std::sync::Mutex;

/// Models in order of preference. Measured on this laptop (Ryzen 5 4500U) with
/// 96 test sentences: small.en (5-bit) with beam search got about 7% of words
/// wrong in about 1.5 s; base.en as used before got 13-16% wrong. medium.en and
/// large-v3-turbo took 4-17 s, too slow for a call.
const MODELS: [&str; 3] = ["ggml-small.en-q5_1.bin", "ggml-base.en.bin", "ggml-tiny.en.bin"];
/// Words the model should expect (names it would otherwise spell wrong).
pub const PROMPT: &str = "Max talks to Dottie, George and Rick about Cliniva and Phorest.";
/// Silence added before and after what was said, so the first and last words
/// aren't clipped.
const PAD_BEFORE_MS: u32 = 250;
const PAD_AFTER_MS: u32 = 350;
pub const MAX_WAV: usize = 2_000_000;

fn whisper_dir() -> Option<std::path::PathBuf> {
    Some(crate::model::app_dir()?.join("whisper"))
}

fn cli() -> Option<std::path::PathBuf> {
    let p = whisper_dir()?.join("bin").join("Release").join("whisper-cli.exe");
    p.exists().then_some(p)
}

/// The model file to use, if whisper.cpp and a model are installed.
pub fn model() -> Option<std::path::PathBuf> {
    cli()?;
    let dir = whisper_dir()?.join("models");
    MODELS.iter().map(|m| dir.join(m)).find(|p| p.exists())
}

pub fn info_json() -> String {
    let m = model();
    json!({
        "available": m.is_some(),
        // Real-time calls: the phone talks straight to ChatGPT's voice.
        "realtime": crate::tts::realtime_on(),
        "model": m.as_ref().and_then(|p| p.file_stem()).and_then(|s| s.to_str()).map(|s| s.trim_start_matches("ggml-").to_string()),
    })
    .to_string()
}

/// Checks a 16-bit PCM mono WAV and returns (sample rate, milliseconds).
pub fn wav_info(wav: &[u8]) -> Result<(u32, u32), String> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("that isn't a WAV recording".into());
    }
    let u16_at = |o: usize| u16::from_le_bytes([wav[o], wav[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([wav[o], wav[o + 1], wav[o + 2], wav[o + 3]]);
    let (mut pos, mut fmt, mut data) = (12usize, None, None);
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let len = u32_at(pos + 4) as usize;
        let body = pos + 8;
        if id == b"fmt " && body + 16 <= wav.len() {
            fmt = Some((u16_at(body), u16_at(body + 2), u32_at(body + 4), u16_at(body + 14)));
        } else if id == b"data" {
            data = Some(len.min(wav.len().saturating_sub(body)));
            break;
        }
        pos = body + len + (len & 1);
    }
    let (format, channels, rate, bits) = fmt.ok_or("the recording has no format")?;
    let data = data.ok_or("the recording is empty")?;
    if format != 1 || channels != 1 || bits != 16 || !(8_000..=48_000).contains(&rate) {
        return Err("the recording must be 16-bit mono".into());
    }
    let ms = (data as u64 * 1000 / (rate as u64 * 2)) as u32;
    if ms < 200 {
        return Err("the recording is too short".into());
    }
    if ms > 30_000 {
        return Err("the recording is too long".into());
    }
    Ok((rate, ms))
}

/// How much of whisper's 30 s window to use: the audio plus 3 s, in steps of
/// 64 (whisper's frames are 20 ms). Quicker than the full window, and the
/// margin keeps it accurate (a tight window made it repeat or miss words).
pub fn audio_ctx(ms: u32) -> u32 {
    let frames = (ms + 3000).div_ceil(20) + 64;
    let ctx = frames.div_ceil(64) * 64;
    if ctx >= 1500 {
        0
    } else {
        ctx
    }
}

/// whisper's output as plain text: no [BLANK_AUDIO], (music) or quotes.
pub fn clean(out: &str) -> String {
    let mut s = String::new();
    let mut depth = 0i32;
    for ch in out.chars() {
        match ch {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            '\r' | '\n' | '\t' if depth == 0 => s.push(' '),
            c if depth == 0 => s.push(c),
            _ => {}
        }
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| c == '"' || c == '\'' || c == '*' || c == '-' || c.is_whitespace()).to_string();
    if s.chars().any(|c| c.is_alphanumeric()) {
        s
    } else {
        String::new()
    }
}

/// The recording made ready for whisper: 16-bit mono with a little silence
/// before and after, and turned up if it was quiet (never down).
pub fn prepare(wav: &[u8]) -> Result<Vec<u8>, String> {
    let (rate, _) = wav_info(wav)?;
    let u32_at = |o: usize| u32::from_le_bytes([wav[o], wav[o + 1], wav[o + 2], wav[o + 3]]);
    let mut pos = 12usize;
    let mut data: &[u8] = &[];
    while pos + 8 <= wav.len() {
        let len = u32_at(pos + 4) as usize;
        if &wav[pos..pos + 4] == b"data" {
            data = &wav[pos + 8..(pos + 8 + len).min(wav.len())];
            break;
        }
        pos += 8 + len + (len & 1);
    }
    let samples: Vec<i16> = data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let peak = samples.iter().map(|s| (*s as i32).unsigned_abs()).max().unwrap_or(0).max(1) as f32;
    let gain = (0.7 * 32767.0 / peak).clamp(1.0, 10.0);
    let before = (rate * PAD_BEFORE_MS / 1000) as usize;
    let after = (rate * PAD_AFTER_MS / 1000) as usize;
    let n = before + samples.len() + after;
    let mut w = Vec::with_capacity(44 + n * 2);
    w.extend(b"RIFF");
    w.extend((36 + n as u32 * 2).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(rate.to_le_bytes());
    w.extend((rate * 2).to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend((n as u32 * 2).to_le_bytes());
    w.extend(std::iter::repeat(0u8).take(before * 2));
    for s in samples {
        w.extend((((s as f32) * gain).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    w.extend(std::iter::repeat(0u8).take(after * 2));
    Ok(w)
}

/// Fixes the spelling of names whisper hears but can't know: the Bots' and
/// Max's words. Only whole words are changed, keeping punctuation.
pub fn fix_names(text: &str) -> String {
    const FIX: [(&str, &str); 12] = [
        ("dotty", "Dottie"),
        ("dotti", "Dottie"),
        ("dottye", "Dottie"),
        ("dottee", "Dottie"),
        ("dotie", "Dottie"),
        ("doty", "Dottie"),
        ("cliniver", "Cliniva"),
        ("clinivah", "Cliniva"),
        ("clineva", "Cliniva"),
        ("cleaniva", "Cliniva"),
        ("phorrest", "Phorest"),
        ("ric", "Rick"),
    ];
    text.split(' ')
        .map(|word| {
            let start = word.find(|c: char| c.is_alphanumeric()).unwrap_or(word.len());
            let end = word.rfind(|c: char| c.is_alphanumeric()).map(|i| i + 1).unwrap_or(start);
            if start >= end {
                return word.to_string();
            }
            let core = &word[start..end];
            match FIX.iter().find(|(from, _)| core.eq_ignore_ascii_case(from)) {
                Some((_, to)) => format!("{}{}{}", &word[..start], to, &word[end..]),
                None => word.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

static BUSY: Mutex<()> = Mutex::new(());

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 6)
}

/// whisper.cpp's own small server, kept running with the model loaded so each
/// thing said doesn't pay to start a program and read the model again. It only
/// listens on this PC (127.0.0.1). If it can't be used, whisper-cli is.
struct Server {
    child: std::process::Child,
    port: u16,
    model: std::path::PathBuf,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server_exe() -> Option<std::path::PathBuf> {
    let p = whisper_dir()?.join("bin").join("Release").join("whisper-server.exe");
    p.exists().then_some(p)
}

fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Ties a helper program to Bot Chat so Windows closes it whenever Bot Chat
/// ends (even if it crashes): a job object that kills what's in it when its
/// last handle closes, and Bot Chat holds the only handle.
#[cfg(windows)]
fn close_with_app(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    type Handle = *mut std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        per_process_time: i64,
        per_job_time: i64,
        limit_flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attrs: *mut std::ffi::c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *mut std::ffi::c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    }
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: plain Win32 calls with a zeroed, correctly sized struct; the job
    // handle is kept for the life of the program on purpose.
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if !job.is_null() {
            let mut info = ExtendedLimits::default();
            info.basic.limit_flags = KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job, EXTENDED_LIMIT_INFORMATION, &mut info as *mut _ as *mut std::ffi::c_void, std::mem::size_of::<ExtendedLimits>() as u32);
        }
        job as usize
    });
    if job != 0 {
        unsafe {
            AssignProcessToJobObject(job as Handle, child.as_raw_handle() as Handle);
        }
    }
}

#[cfg(not(windows))]
fn close_with_app(_child: &std::process::Child) {}

/// The port of the running server, starting it if needed.
fn server_port(model: &std::path::Path) -> Result<u16, String> {
    let mut slot = SERVER.lock().map_err(|_| "speech to text is busy")?;
    if let Some(s) = slot.as_mut() {
        if s.model == model && matches!(s.child.try_wait(), Ok(None)) {
            return Ok(s.port);
        }
        let _ = s.child.kill();
        *slot = None;
    } else {
        // One left over from an earlier run of Bot Chat (it's Bot Chat's own program).
        let _ = hidden(std::process::Command::new("taskkill").args(["/F", "/IM", "whisper-server.exe"])).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
    let exe = server_exe().ok_or("no whisper server")?;
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("-m").arg(model);
    cmd.args(["-t", &threads().to_string(), "--host", "127.0.0.1", "--port", &port.to_string(), "-bs", "5", "-bo", "5", "-l", "en", "-sns", "-nth", "0.6", "-nt"]);
    if let Some(dir) = whisper_dir() {
        cmd.current_dir(dir);
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = hidden(&mut cmd).spawn().map_err(|e| format!("couldn't start the whisper server ({e})"))?;
    close_with_app(&child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    loop {
        if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(200)).is_ok() {
            break;
        }
        if !matches!(child.try_wait(), Ok(None)) || std::time::Instant::now() > deadline {
            let _ = child.kill();
            return Err("the whisper server didn't start".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    *slot = Some(Server { child, port, model: model.to_path_buf() });
    Ok(port)
}

fn stop_server() {
    if let Ok(mut slot) = SERVER.lock() {
        if let Some(mut s) = slot.take() {
            let _ = s.child.kill();
        }
    }
}

/// The multipart form posted to the server: the recording and its settings.
pub fn server_form(boundary: &str, wav: &[u8], audio_ctx: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(wav.len() + 600);
    for (name, value) in [("response_format", "json".to_string()), ("audio_ctx", audio_ctx.to_string()), ("prompt", PROMPT.to_string())] {
        b.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    b.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"said.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    b.extend(wav);
    b.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    b
}

/// The text from the server's answer (status line, headers, JSON body).
pub fn server_answer(raw: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no answer from the whisper server")?;
    let status: u16 = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    if status != 200 || head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        return Err(format!("the whisper server answered {status}"));
    }
    let v: serde_json::Value = serde_json::from_str(body.trim()).map_err(|_| "the whisper server's answer wasn't understood")?;
    if let Some(e) = v["error"].as_str() {
        return Err(format!("whisper: {e}"));
    }
    v["text"].as_str().map(str::to_string).ok_or_else(|| "the whisper server sent no text".into())
}

fn via_server(model: &std::path::Path, ready: &[u8], audio_ctx: u32) -> Result<String, String> {
    use std::io::{Read, Write};
    let port = server_port(model)?;
    let boundary = format!("botchat{}", crate::phone::fingerprint(&ready[..ready.len().min(4096)]));
    let form = server_form(&boundary, ready, audio_ctx);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(20)));
    let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(5)));
    let head = format!("POST /inference HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", form.len());
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(&form)).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    server_answer(&raw)
}

/// Turns a WAV recording into text. Returns (text, milliseconds taken).
pub fn transcribe(wav: &[u8]) -> Result<(String, u32, u32), String> {
    let (_, audio_ms) = wav_info(wav)?;
    let ready = prepare(wav)?;
    let model = model().ok_or("speech to text isn't installed on the PC")?;
    let exe = cli().ok_or("speech to text isn't installed on the PC")?;
    let _one_at_a_time = BUSY.lock().map_err(|_| "speech to text is busy")?;
    let started = std::time::Instant::now();
    // The server that's already running with the model loaded, if it works.
    if server_exe().is_some() {
        match via_server(&model, &ready, audio_ctx(audio_ms + PAD_BEFORE_MS + PAD_AFTER_MS)) {
            Ok(text) => return Ok((fix_names(&clean(&text)), started.elapsed().as_millis() as u32, audio_ms)),
            Err(e) => {
                eprintln!("whisper server: {e}; using whisper-cli");
                stop_server();
            }
        }
    }
    let path = std::env::temp_dir().join(format!("botchat-stt-{}.wav", crate::phone::new_token().unwrap_or_else(|_| format!("{}", started.elapsed().as_nanos()))));
    std::fs::write(&path, &ready).map_err(|e| format!("couldn't save the recording ({e})"))?;
    let threads = threads();
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("-m").arg(&model).arg("-f").arg(&path);
    // Beam search, English only, the names as a prompt, no non-speech tokens
    // (music, laughter), and quiet bits treated as silence rather than words.
    let padded = audio_ms + PAD_BEFORE_MS + PAD_AFTER_MS;
    cmd.args(["-t", &threads.to_string(), "-nt", "-np", "-bs", "5", "-bo", "5", "-l", "en", "-sns", "-nth", "0.6", "-ac", &audio_ctx(padded).to_string(), "--prompt", PROMPT]);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let result = (|| {
        let mut child = cmd.spawn().map_err(|e| format!("couldn't start speech to text ({e})"))?;
        let mut out = child.stdout.take().ok_or("no output")?;
        let reader = std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = std::io::Read::read_to_end(&mut out, &mut v);
            v
        });
        let deadline = started + std::time::Duration::from_secs(20);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(status)) => return Err(format!("speech to text failed ({status})")),
                Ok(None) if std::time::Instant::now() > deadline => {
                    let _ = child.kill();
                    return Err("speech to text took too long".into());
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(15)),
                Err(e) => return Err(format!("speech to text failed ({e})")),
            }
        }
        Ok(fix_names(&clean(&String::from_utf8_lossy(&reader.join().unwrap_or_default()))))
    })();
    let _ = std::fs::remove_file(&path);
    result.map(|t| (t, started.elapsed().as_millis() as u32, audio_ms))
}

/// The best listening there is for a call from the phone: OpenAI's when calls
/// use ChatGPT (more accurate), otherwise (or if that fails) whisper on this
/// PC. Returns (text, milliseconds taken, milliseconds of audio, who heard it).
pub fn transcribe_best(wav: &[u8]) -> Result<(String, u32, u32, &'static str), String> {
    static SKIP_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let (_, audio_ms) = wav_info(wav)?;
    let skip = SKIP_UNTIL.lock().map(|s| s.is_some_and(|t| std::time::Instant::now() < t)).unwrap_or(false);
    if !skip && crate::tts::chatgpt_on() {
        if let Some(key) = crate::keystore::openai::load() {
            let started = std::time::Instant::now();
            match crate::reply::transcribe(&key, wav) {
                Ok(text) => return Ok((fix_names(&clean(&text)), started.elapsed().as_millis() as u32, audio_ms, "openai")),
                Err(e) => {
                    eprintln!("OpenAI listening failed ({}), using whisper for five minutes", crate::reply::scrub(&e));
                    if let Ok(mut s) = SKIP_UNTIL.lock() {
                        *s = Some(std::time::Instant::now() + std::time::Duration::from_secs(300));
                    }
                }
            }
        }
    }
    transcribe(wav).map(|(t, ms, audio)| (t, ms, audio, "whisper"))
}

/// Turns a recording into text on a background thread (calls on this PC).
pub fn transcribe_async(wav: Vec<u8>, ctx: egui::Context) -> std::sync::mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(transcribe(&wav).map(|(text, _, _)| text));
        ctx.request_repaint();
    });
    rx
}

/// Reads the model once in the background so the first call is quick.
pub fn warm() {
    std::thread::spawn(|| {
        if model().is_some() {
            let mut w = vec![0u8; 44];
            let samples = vec![0u8; 16_000];
            w[..4].copy_from_slice(b"RIFF");
            w[4..8].copy_from_slice(&(36 + samples.len() as u32).to_le_bytes());
            w[8..16].copy_from_slice(b"WAVEfmt ");
            w[16..20].copy_from_slice(&16u32.to_le_bytes());
            w[20..22].copy_from_slice(&1u16.to_le_bytes());
            w[22..24].copy_from_slice(&1u16.to_le_bytes());
            w[24..28].copy_from_slice(&16_000u32.to_le_bytes());
            w[28..32].copy_from_slice(&32_000u32.to_le_bytes());
            w[32..34].copy_from_slice(&2u16.to_le_bytes());
            w[34..36].copy_from_slice(&16u16.to_le_bytes());
            w[36..40].copy_from_slice(b"data");
            w[40..44].copy_from_slice(&(samples.len() as u32).to_le_bytes());
            w.extend(samples);
            let _ = transcribe(&w);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, ms: u32) -> Vec<u8> {
        let n = (rate * ms / 1000) as usize * 2;
        let mut w = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + n as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend((rate * 2).to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend((n as u32).to_le_bytes());
        w.extend(vec![0u8; n]);
        w
    }

    #[test]
    fn recordings_are_checked() {
        assert_eq!(wav_info(&wav(16_000, 1500)), Ok((16_000, 1500)));
        assert!(wav_info(&wav(16_000, 100)).is_err());
        assert!(wav_info(&wav(16_000, 31_000)).is_err());
        assert!(wav_info(b"hello").is_err());
        let mut stereo = wav(16_000, 1000);
        stereo[22] = 2;
        assert!(wav_info(&stereo).is_err());
    }

    #[test]
    fn short_sentences_use_a_small_window() {
        assert_eq!(audio_ctx(2000), 320);
        assert_eq!(audio_ctx(9300), 704);
        assert_eq!(audio_ctx(27_000), 0);
    }

    #[test]
    fn transcripts_are_cleaned() {
        assert_eq!(clean(" [BLANK_AUDIO]\r\n"), "");
        assert_eq!(clean(" Hi Max, it's Dottie.\n How are you? "), "Hi Max, it's Dottie. How are you?");
        assert_eq!(clean("(music) Sure thing. [laughs]"), "Sure thing.");
        assert_eq!(clean("\"Okay.\""), "Okay.");
        assert_eq!(clean(" ... "), "");
    }

    #[test]
    fn recordings_are_padded_and_turned_up() {
        let mut w = wav(16_000, 1000);
        for i in 0..16_000 {
            let v: i16 = if i % 2 == 0 { 1000 } else { -1000 };
            w[44 + i * 2..46 + i * 2].copy_from_slice(&v.to_le_bytes());
        }
        let p = prepare(&w).unwrap();
        assert_eq!(wav_info(&p), Ok((16_000, 1000 + PAD_BEFORE_MS + PAD_AFTER_MS)));
        let first = 44 + (16 * PAD_BEFORE_MS as usize) * 2;
        assert_eq!(&p[44..46], &[0, 0]);
        assert_eq!(i16::from_le_bytes([p[first], p[first + 1]]), 10_000);
        // Loud recordings aren't turned down.
        for i in 0..16_000 {
            w[44 + i * 2..46 + i * 2].copy_from_slice(&30_000i16.to_le_bytes());
        }
        let p = prepare(&w).unwrap();
        assert_eq!(i16::from_le_bytes([p[first], p[first + 1]]), 30_000);
    }

    #[test]
    fn the_server_is_asked_and_answered_properly() {
        let form = String::from_utf8_lossy(&server_form("xyz", b"RIFFdata", 384)).into_owned();
        assert!(form.contains("name=\"audio_ctx\"\r\n\r\n384\r\n") && form.contains("name=\"file\"; filename=\"said.wav\"") && form.contains("RIFFdata\r\n--xyz--\r\n"));
        assert!(form.contains(PROMPT));
        assert_eq!(server_answer(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n{\"text\":\" Hi Max.\\n\"}"), Ok(" Hi Max.\n".to_string()));
        assert!(server_answer(b"HTTP/1.1 500 Oops\r\n\r\n{}").is_err());
        assert!(server_answer(b"HTTP/1.1 200 OK\r\n\r\n{\"error\":\"bad wav\"}").is_err());
        assert!(server_answer(b"garbage").is_err());
    }

    #[test]
    fn names_are_spelt_right() {
        assert_eq!(fix_names("Dotty, can you email Ric?"), "Dottie, can you email Rick?");
        assert_eq!(fix_names("What's new on the Cliniver account?"), "What's new on the Cliniva account?");
        assert_eq!(fix_names("A dotted line, a rice cake."), "A dotted line, a rice cake.");
        assert_eq!(fix_names(""), "");
    }

    #[test]
    #[ignore]
    fn whisper_hears_a_sentence() {
        let path = crate::model::app_dir().unwrap().join("whisper").join("test").join("stt-short.wav");
        let (text, ms, audio) = transcribe(&std::fs::read(path).unwrap()).unwrap();
        println!("{text:?} {ms} ms for {audio} ms of audio");
        assert!(text.to_lowercase().contains("max"));
        assert!(ms < 2500);
    }
}

/// Speech to text for the meeting note-taker: whisper on this PC when it's installed (free, private),
/// otherwise the AI provider's speech to text with the saved key (a download without whisper stays small).
pub fn transcribe_any(wav: &[u8]) -> Result<(String, u32, u32), String> {
    if model().is_some() {
        return transcribe(wav);
    }
    let (_, audio_ms) = wav_info(wav)?;
    let key = crate::keystore::load().ok_or("there's no API key saved yet")?;
    let account = crate::model::load_account();
    let base = if account.endpoint.contains("oneprovider.dev") { account.endpoint.trim_end_matches('/').to_string() } else { crate::model::OPENAI_API.to_string() };
    let started = std::time::Instant::now();
    let text = crate::reply::transcribe_at(&base, &key, wav)?;
    Ok((fix_names(&clean(&text)), started.elapsed().as_millis() as u32, audio_ms))
}

/// Whether the note-taker can write a meeting down (whisper here, or a saved key for online speech to text).
pub fn can_write_down() -> bool {
    model().is_some() || crate::keystore::load().is_some()
}
