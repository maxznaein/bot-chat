//! The meeting note-taker: while a meeting (Google Meet, Teams, Zoom...) runs
//! on this PC, it records what the PC plays (the other people) and your
//! microphone (you), writes it down here with whisper (free, nothing leaves the
//! PC), and when you stop, the note-taker Bot sums it up.
//!
//! Started and stopped from that Bot's chat ("take notes" / "stop").

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Audio is written down in pieces this long (whisper here takes up to 30 s at a time).
const PIECE_SECS: usize = 27;
/// A piece this long is cut at the next pause in the talking.
const MIN_PIECE_SECS: usize = 9;
const RATE: usize = 16_000;

/// A meeting being listened to.
pub struct Meeting {
    pub chat: u64,
    pub bot: u64,
    pub started: std::time::Instant,
    stop: Arc<AtomicBool>,
    /// What's been written down so far (`[mm:ss] Others: ...`).
    pub lines: Arc<Mutex<Vec<String>>>,
    /// Problems (no sound device, whisper missing); shown in the chat.
    pub problems: Receiver<String>,
    /// Pieces still being written down.
    pub pending: Arc<std::sync::atomic::AtomicUsize>,
    /// Goes up each time what's been heard so far should be written down straight away.
    flush: Arc<std::sync::atomic::AtomicUsize>,
    /// Pieces of what the others said still being written down (these go before the microphone's).
    pub others_pending: Arc<std::sync::atomic::AtomicUsize>,
}

impl Meeting {
    pub fn minutes(&self) -> u64 {
        self.started.elapsed().as_secs() / 60
    }

    /// Stops recording; what's still being written down finishes by itself.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Writes down what's been heard so far now, without waiting for the next pause
    /// (the person has asked about the meeting).
    pub fn flush(&self) {
        self.flush.fetch_add(1, Ordering::SeqCst);
    }

    pub fn transcript(&self) -> String {
        let mut l = self.lines.lock().map(|l| l.clone()).unwrap_or_default();
        l.sort();
        clean(&l).join("\n")
    }
}

/// The meeting a window is showing, from its program and title: "Google Meet", "Teams" or "Zoom".
pub fn kind_of_window(exe: &str, title: &str) -> Option<&'static str> {
    let t = title.to_lowercase();
    let browser = ["chrome.exe", "msedge.exe", "firefox.exe"].contains(&exe);
    // A Meet call's tab is titled "Meet - abc-defg-hij" (or the meeting's name); the start page is "Google Meet".
    if browser && (t.starts_with("meet - ") || t.starts_with("meet \u{2013} ") || t.contains("meet.google.com")) {
        return Some("Google Meet");
    }
    if (exe == "zoom.exe" && (t.contains("zoom meeting") || t.contains("zoom webinar"))) || (browser && t.contains("zoom meeting")) {
        return Some("Zoom");
    }
    if (exe == "ms-teams.exe" || exe == "teams.exe" || browser) && t.contains("| microsoft teams") && (t.contains("meeting") || t.contains("call")) {
        return Some("Teams");
    }
    None
}

/// Things whisper writes when there's only noise or music: not said by anyone.
fn is_noise_line(text: &str) -> bool {
    let t = text.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    t.chars().filter(|c| c.is_alphabetic()).count() < 2
        || ["thank you", "thanks for watching", "thank you for watching", "thanks for watching and see you next time", "you", "bye", "subtitles by the amara.org community", "please subscribe", "like and subscribe", "music", "applause", "silence", "so", "okay", "uh", "um", "hmm"].contains(&t.as_str())
}

/// The words of a line that carry meaning (lowercase, 3+ letters).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3).map(str::to_string).collect()
}

fn secs_of(line: &str) -> usize {
    let s = line.trim_start_matches('[');
    let (m, rest) = s.split_once(':').unwrap_or(("0", ""));
    m.parse::<usize>().unwrap_or(0) * 60 + rest.get(..2).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0)
}

/// The transcript tidied: noise lines dropped, and "You" lines that are only
/// the microphone hearing the speakers (the same words the others said at
/// about the same time) taken out, so nobody's words are counted twice.
pub fn clean(lines: &[String]) -> Vec<String> {
    let parsed: Vec<(usize, bool, &str, &String)> = lines
        .iter()
        .filter_map(|l| {
            let (_, rest) = l.split_once("] ")?;
            let (who, text) = rest.split_once(": ")?;
            Some((secs_of(l), who == "You", text, l))
        })
        .collect();
    parsed
        .iter()
        .filter(|(at, you, text, _)| {
            if is_noise_line(text) {
                return false;
            }
            if !*you {
                return true;
            }
            let mine = words(text);
            if mine.is_empty() {
                return false;
            }
            // Words the others said within about half a minute either side.
            let near: std::collections::HashSet<String> = parsed.iter().filter(|(t, y, _, _)| !*y && t.abs_diff(*at) <= 35).flat_map(|(_, _, x, _)| words(x)).collect();
            let shared = mine.iter().filter(|w| near.contains(*w)).count();
            // Mostly the same words: an echo, not the person.
            shared * 10 < mine.len() * 6
        })
        .map(|(_, _, _, l)| (*l).clone())
        .collect()
}

/// Speech close to the microphone (the person talking), not a TV across the room.
fn loud_enough_for_mic(samples: &[f32]) -> bool {
    // The loudest tenth of a second, so one clear sentence in a quiet piece still counts.
    let win = RATE / 10;
    samples.chunks(win).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).fold(0.0f32, f32::max) > 0.03
}

/// True when the newest audio is quiet: a good place to cut (between sentences).
fn tail_quiet(piece: &[f32]) -> bool {
    let n = RATE * 45 / 100;
    if piece.len() < n {
        return false;
    }
    let tail = &piece[piece.len() - n..];
    (tail.iter().map(|s| s * s).sum::<f32>() / n as f32).sqrt() < 0.0025
}

/// "take notes", "start the meeting", "listen to my meeting": start.
pub fn wants_start(text: &str) -> bool {
    let t = text.to_lowercase();
    let start = ["take notes", "taking notes", "start the meeting", "start listening", "listen to the meeting", "listen to my meeting", "join the meeting", "record the meeting", "start notes", "meeting is starting", "my meeting"].iter().any(|p| t.contains(p));
    start && !wants_stop(text)
}

/// "stop", "meeting's over", "end notes": stop and sum up.
pub fn wants_stop(text: &str) -> bool {
    let t = text.to_lowercase();
    let t = t.trim().trim_end_matches(['.', '!']);
    t == "stop" || t == "end" || t == "done" || ["stop taking notes", "stop listening", "stop recording", "stop the notes", "meeting is over", "meeting's over", "meeting has ended", "meeting ended", "end the notes", "end the meeting", "finish the notes", "sum it up", "summarise the meeting", "summarize the meeting"].iter().any(|p| t.contains(p))
}

/// A time stamp from seconds ("12:05").
pub fn stamp(secs: usize) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Mixes interleaved float samples (any channel count, any rate) down to 16 kHz mono.
pub fn to_16k_mono(samples: &[f32], channels: usize, rate: usize) -> Vec<f32> {
    let channels = channels.max(1);
    let frames = samples.len() / channels;
    let mono: Vec<f32> = (0..frames).map(|f| samples[f * channels..f * channels + channels].iter().sum::<f32>() / channels as f32).collect();
    if rate == RATE || rate == 0 {
        return mono;
    }
    let step = rate as f64 / RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    (0..n).map(|i| {
        // Average over each step (a simple low-pass so it doesn't alias).
        let a = (i as f64 * step) as usize;
        let b = (((i + 1) as f64 * step) as usize).min(mono.len()).max(a + 1);
        mono[a..b].iter().sum::<f32>() / (b - a) as f32
    }).collect()
}

/// 16 kHz mono samples as WAV bytes.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

/// Loud enough to be worth writing down (not silence or hiss).
pub fn has_speech(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return false;
    }
    let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
    rms > 0.004
}

/// Starts listening: what the PC plays ("Others") and the microphone ("You").
pub fn start(chat: u64, bot: u64, ctx: egui::Context) -> Result<Meeting, String> {
    if !crate::stt::can_write_down() {
        return Err("Writing a meeting down needs whisper on this PC, and it isn't installed yet (Settings \u{2192} Voice).".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (ptx, prx) = channel();
    let started = std::time::Instant::now();
    let flush = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let others_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // The writer-down is started now (a second of silence), so the first real piece isn't kept waiting while it loads.
    std::thread::spawn(|| {
        if crate::stt::model().is_some() {
            let _ = crate::stt::transcribe(&wav(&vec![0.0; RATE]));
        }
    });
    for (who, loopback) in [("Others", true), ("You", false)] {
        let (stop, lines, pending, ptx, ctx, flush, others) = (stop.clone(), lines.clone(), pending.clone(), ptx.clone(), ctx.clone(), flush.clone(), others_pending.clone());
        std::thread::spawn(move || {
            if let Err(e) = listen(who, loopback, stop, lines, pending, flush, others, started, ctx) {
                let _ = ptx.send(format!("{who}: {e}"));
            }
        });
    }
    Ok(Meeting { chat, bot, started, stop, lines, problems: prx, pending, flush, others_pending })
}

/// Records one side, writing each 30-second piece down as it fills.
#[cfg(windows)]
fn listen(who: &'static str, loopback: bool, stop: Arc<AtomicBool>, lines: Arc<Mutex<Vec<String>>>, pending: Arc<std::sync::atomic::AtomicUsize>, flush: Arc<std::sync::atomic::AtomicUsize>, others: Arc<std::sync::atomic::AtomicUsize>, started: std::time::Instant, ctx: egui::Context) -> Result<(), String> {
    use wasapi::*;
    let mut flushed = 0usize;
    let e = |x: WasapiError| x.to_string();
    let _ = initialize_mta();
    let enumerator = DeviceEnumerator::new().map_err(e)?;
    // What the PC plays is recorded from the speakers ("loopback"); you from the microphone.
    let device = enumerator.get_default_device(if loopback { Direction::Render } else { Direction::Capture }).map_err(|x| if loopback { format!("no speakers found ({x})") } else { format!("no microphone found ({x})") })?;
    let mut client = device.get_iaudioclient().map_err(e)?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    let (default, _) = client.get_device_period().map_err(e)?;
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: default };
    client.initialize_client(&format, Direction::Capture, mode, None).map_err(e)?;
    let event = client.set_get_eventhandle().map_err(e)?;
    let capture = client.get_audiocaptureclient().map_err(e)?;
    client.start_stream().map_err(e)?;
    let mut queue = std::collections::VecDeque::<u8>::new();
    let mut piece: Vec<f32> = Vec::new();
    let mut piece_start = started.elapsed().as_secs() as usize;
    let mut last_data = std::time::Instant::now();
    loop {
        let stopping = stop.load(Ordering::SeqCst);
        if !stopping {
            let _ = capture.read_from_device_to_deque(&mut queue);
            let bytes: Vec<u8> = queue.drain(..).collect();
            let floats: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            if !floats.is_empty() {
                last_data = std::time::Instant::now();
                piece.extend(to_16k_mono(&floats, 2, 48_000));
            } else if loopback && last_data.elapsed().as_millis() > 200 {
                // Nothing playing: loopback sends nothing, so count the quiet as silence.
                let quiet = (RATE as u128 * last_data.elapsed().as_millis() / 1000) as usize;
                piece.extend(std::iter::repeat_n(0.0, quiet));
                last_data = std::time::Instant::now();
            }
        }
        // A piece ends at a pause once it's long enough (so sentences aren't cut in half),
        // or at the longest whisper takes in one go.
        let at_pause = piece.len() >= MIN_PIECE_SECS * RATE && tail_quiet(&piece);
        // Asked about the meeting: what's been heard so far (2 s or more) is written down now.
        let asked = flush.load(Ordering::SeqCst);
        let flush_now = asked != flushed && piece.len() >= 2 * RATE;
        if asked != flushed && (flush_now || piece.len() < 2 * RATE) {
            flushed = asked;
        }
        if at_pause || flush_now || piece.len() >= PIECE_SECS * RATE || (stopping && !piece.is_empty()) {
            let mut chunk = std::mem::take(&mut piece);
            // Never longer than a piece (anything over carries into the next).
            if chunk.len() > PIECE_SECS * RATE {
                piece = chunk.split_off(PIECE_SECS * RATE);
            }
            let at = piece_start;
            piece_start = started.elapsed().as_secs() as usize;
            // The microphone hears the room all the time: only clear, close speech is worth writing down.
            if has_speech(&chunk) && (loopback || loud_enough_for_mic(&chunk)) {
                let (lines, pending, ctx, others) = (lines.clone(), pending.clone(), ctx.clone(), others.clone());
                if loopback {
                    others.fetch_add(1, Ordering::SeqCst);
                }
                pending.fetch_add(1, Ordering::SeqCst);
                let cut_at = started.elapsed().as_secs();
                crate::app::reply_log(&format!("meeting: {who} piece from {} cut at {}s ({:.1}s long)", stamp(at), cut_at, chunk.len() as f32 / RATE as f32));
                std::thread::spawn(move || {
                    // What the others said is written down first; the microphone's pieces wait their turn.
                    if !loopback {
                        let waited = std::time::Instant::now();
                        while others.load(Ordering::SeqCst) > 0 && waited.elapsed().as_secs() < 90 {
                            std::thread::sleep(std::time::Duration::from_millis(150));
                        }
                    }
                    let result = crate::stt::transcribe_any(&wav(&chunk));
                    if loopback {
                        others.fetch_sub(1, Ordering::SeqCst);
                    }
                    crate::app::reply_log(&format!("meeting: {who} piece from {} written at {}s: {}", stamp(at), started.elapsed().as_secs(), match &result { Ok((t, _, _)) => format!("{} characters", t.trim().len()), Err(e) => format!("failed: {e}") }));
                    if let Ok((text, _, _)) = result {
                        let text = text.trim().to_string();
                        if !text.is_empty() && !text.starts_with('[') {
                            if let Ok(mut l) = lines.lock() {
                                l.push(format!("[{}] {who}: {text}", stamp(at)));
                            }
                        }
                    }
                    pending.fetch_sub(1, Ordering::SeqCst);
                    ctx.request_repaint();
                });
            }
        }
        if stopping {
            break;
        }
        let _ = event.wait_for_event(200);
    }
    let _ = client.stop_stream();
    Ok(())
}

/// Records `secs` seconds from the speakers (loopback) or microphone, as 16 kHz mono (for checks).
#[cfg(windows)]
pub fn sample(loopback: bool, secs: u64) -> Result<Vec<f32>, String> {
    use wasapi::*;
    let e = |x: WasapiError| x.to_string();
    let _ = initialize_mta();
    let device = DeviceEnumerator::new().map_err(e)?.get_default_device(if loopback { Direction::Render } else { Direction::Capture }).map_err(e)?;
    let mut client = device.get_iaudioclient().map_err(e)?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    let (default, _) = client.get_device_period().map_err(e)?;
    client.initialize_client(&format, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: default }, None).map_err(e)?;
    let event = client.set_get_eventhandle().map_err(e)?;
    let capture = client.get_audiocaptureclient().map_err(e)?;
    client.start_stream().map_err(e)?;
    let mut queue = std::collections::VecDeque::<u8>::new();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while std::time::Instant::now() < until {
        let _ = capture.read_from_device_to_deque(&mut queue);
        let _ = event.wait_for_event(200);
    }
    let _ = client.stop_stream();
    let bytes: Vec<u8> = queue.into_iter().collect();
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    Ok(to_16k_mono(&floats, 2, 48_000))
}

#[cfg(not(windows))]
fn listen(_: &'static str, _: bool, _: Arc<AtomicBool>, _: Arc<Mutex<Vec<String>>>, _: Arc<std::sync::atomic::AtomicUsize>, _: Arc<std::sync::atomic::AtomicUsize>, _: Arc<std::sync::atomic::AtomicUsize>, _: std::time::Instant, _: egui::Context) -> Result<(), String> {
    Err("Meeting notes work on Windows only.".into())
}

/// What the note-taker is asked to do with the transcript.
pub fn summary_request(transcript: &str, minutes: u64, person: &str) -> String {
    let person = if person.trim().is_empty() { "the person" } else { person.trim() };
    format!(
        "You've just listened to a meeting ({minutes} min) on {person}'s computer. Below is what was written down: \"You\" is {person} (their microphone) and \"Others\" is everyone else (what the computer played). It was written down automatically, so some words and names may be wrong: go with the most likely meaning, and where a name or number matters and you're not sure you heard it right, put (check) after it. The microphone also picks up the room, so ignore \"You\" lines that are clearly not part of the meeting (a TV, someone else talking nearby).\n\nWrite {person} meeting notes, in this order, with these headings in bold:\n**In one line**: what the meeting was and the single most important outcome.\n**Summary**: 3 to 5 sentences.\n**Who was there**: the names you heard, and what each is doing if said (leave out if no names were said).\n**Key points**: short bullets, most important first.\n**Decisions**: what was agreed.\n**Actions**: a table with the columns Who | What | By when. Put {person}'s own actions first and in bold; write \"not said\" where no date was given.\n**Dates and numbers**: every date, time, price, amount or place that was mentioned, one per line.\n**Questions left open**: anything asked but not answered, and anything {person} was asked directly.\n**For {person} to do next**: the one or two things to do first, as plain instructions.\nLeave out a heading that has nothing under it. Keep it short enough to read on a phone. Never invent anything that wasn't said, and never guess who said something when the transcript doesn't show it.\n\nTranscript:\n{transcript}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn you_start_and_stop_it_in_plain_words() {
        for s in ["Penny, take notes", "my meeting is starting, start listening", "Listen to the meeting please"] {
            assert!(wants_start(s), "{s}");
        }
        for s in ["stop", "Stop.", "the meeting is over", "stop taking notes", "sum it up"] {
            assert!(wants_stop(s), "{s}");
            assert!(!wants_start(s), "{s}");
        }
        assert!(!wants_start("What did the meeting say about budgets?"));
        assert!(!wants_stop("Don't stop believing is a song"));
    }

    /// Plays a Windows sound and records the speakers at the same time (run with --ignored).
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn what_the_pc_plays_is_recorded() {
        let player = std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "(New-Object Media.SoundPlayer 'C:\\Windows\\Media\\Windows Notify System Generic.wav').PlaySync(); (New-Object Media.SoundPlayer 'C:\\Windows\\Media\\Alarm01.wav').PlaySync()"]).status();
        });
        let got = sample(true, 4).expect("recorded");
        player.join().unwrap();
        let peak = got.iter().fold(0f32, |m, s| m.max(s.abs()));
        println!("speakers: {} samples ({:.1} s), loudest {peak:.3}, speech-loud: {}", got.len(), got.len() as f32 / 16000.0, has_speech(&got));
        let mic = sample(false, 2).expect("microphone");
        println!("microphone: {} samples, loudest {:.3}", mic.len(), mic.iter().fold(0f32, |m, s| m.max(s.abs())));
        assert!(peak > 0.01, "the sound played should be heard");
    }

    #[test]
    fn sound_is_made_ready_for_writing_down() {
        // 48 kHz stereo, 1 s of a loud tone, becomes 16 kHz mono.
        let stereo: Vec<f32> = (0..48_000).flat_map(|i| { let v = (i as f32 * 0.05).sin() * 0.5; [v, v] }).collect();
        let mono = to_16k_mono(&stereo, 2, 48_000);
        assert_eq!(mono.len(), 16_000);
        assert!(has_speech(&mono));
        assert!(!has_speech(&vec![0.0; 1600]));
        let w = wav(&mono);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 16_000 * 2);
        assert_eq!(crate::stt::wav_info(&w).ok().map(|(rate, _)| rate), Some(16_000));
        assert_eq!(stamp(725), "12:05");
        let ask = summary_request("[00:00] Others: Hello", 12, "Max");
        assert!(ask.contains("\"You\" is Max") && ask.contains("**Actions**") && ask.contains("[00:00] Others: Hello"));
    }

    #[test]
    fn a_meeting_window_is_recognised() {
        assert_eq!(kind_of_window("chrome.exe", "Meet - abc-defg-hij - Google Chrome"), Some("Google Meet"));
        assert_eq!(kind_of_window("msedge.exe", "Meet \u{2013} Bake sale planning"), Some("Google Meet"));
        assert_eq!(kind_of_window("zoom.exe", "Zoom Meeting"), Some("Zoom"));
        assert_eq!(kind_of_window("chrome.exe", "Google Meet - Online video calls"), None);
        assert_eq!(kind_of_window("chrome.exe", "How to meet - a guide"), None);
        assert_eq!(kind_of_window("bot-chat.exe", "Meet - x"), None);
    }

    #[test]
    fn the_transcript_drops_echoes_and_noise() {
        let lines: Vec<String> = [
            "[00:00] Others: Sarah will bake fifty cupcakes by Friday and Tom does the posters.",
            "[00:05] You: Sarah will bake fifty cupcakes by Friday.",
            "[00:20] You: Can I do the posters with Tom instead?",
            "[00:30] Others: Thank you.",
            "[00:40] Others: Yes, that works. The sale is next Monday at lunchtime.",
        ].iter().map(|s| s.to_string()).collect();
        let out = clean(&lines);
        assert_eq!(out.len(), 3, "{out:?}");
        assert!(out[1].contains("Can I do the posters"));
        assert!(!out.iter().any(|l| l.contains("Thank you.")));
    }

    #[test]
    fn a_pause_is_a_place_to_cut() {
        let mut talk: Vec<f32> = (0..RATE * 2).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        assert!(!tail_quiet(&talk));
        talk.extend(std::iter::repeat_n(0.0, RATE / 2));
        assert!(tail_quiet(&talk));
    }
}

/// Everything the note-taker remembers from earlier meetings that bears on a question: the notes from
/// every meeting (newest first), then the lines from the word-for-word records that mention the
/// question's words. None when there are no saved meetings yet.
pub fn recall(question: &str) -> Option<String> {
    recall_in(&crate::model::app_dir()?.join("meetings"), question)
}

pub fn recall_in(dir: &std::path::Path, question: &str) -> Option<String> {
    const NOTES_MAX: usize = 24_000;
    const LINES_MAX: usize = 12_000;
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    files.sort();
    files.reverse();
    let when = |p: &std::path::Path| p.file_stem().and_then(|s| s.to_str()).unwrap_or("").trim_end_matches(" notes").to_string();
    let mut notes = String::new();
    for p in files.iter().filter(|p| p.extension().is_some_and(|x| x == "md")) {
        let Ok(t) = std::fs::read_to_string(p) else { continue };
        let block = format!("=== Meeting {} ===\n{}\n\n", when(p), t.trim());
        if notes.len() + block.len() > NOTES_MAX {
            notes.push_str("(older meetings' notes left out; their lines below still count)\n");
            break;
        }
        notes.push_str(&block);
    }
    let skip = ["what", "when", "where", "which", "about", "that", "this", "with", "they", "them", "have", "there", "from", "were", "said", "meeting", "meetings", "does", "tell", "remember", "would", "could", "should", "your", "mine"];
    let words: Vec<String> = question.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4 && !skip.contains(w)).map(String::from).collect();
    let mut lines = String::new();
    if !words.is_empty() {
        'files: for p in files.iter().filter(|p| p.extension().is_some_and(|x| x == "txt")) {
            let Ok(t) = std::fs::read_to_string(p) else { continue };
            let hits: Vec<&str> = t.lines().filter(|l| { let l = l.to_lowercase(); words.iter().any(|w| l.contains(w.as_str())) }).collect();
            if hits.is_empty() {
                continue;
            }
            let head = format!("--- Said in the meeting of {} ---\n", when(p));
            if lines.len() + head.len() > LINES_MAX {
                break;
            }
            lines.push_str(&head);
            for h in hits {
                if lines.len() + h.len() + 1 > LINES_MAX {
                    break 'files;
                }
                lines.push_str(h);
                lines.push('\n');
            }
        }
    }
    if notes.is_empty() && lines.is_empty() {
        return None;
    }
    let notes = if notes.is_empty() { String::new() } else { format!("NOTES FROM EARLIER MEETINGS (newest first):\n{notes}") };
    let lines = if lines.is_empty() { String::new() } else { format!("WORD-FOR-WORD LINES THAT MATCH THE QUESTION:\n{lines}") };
    Some(format!("{notes}{lines}"))
}

#[cfg(test)]
mod recall_tests {
    #[test]
    fn finds_notes_and_matching_lines() {
        let dir = std::env::temp_dir().join(format!("botchat-recall-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("2026-11-20 10-00.txt"), "[00:10] Others: The budget is 4000 pounds\n[00:20] Others: Lunch is at one").unwrap();
        std::fs::write(dir.join("2026-11-20 10-31 notes.md"), "Agreed the budget. Dave sends the plan by Friday.").unwrap();
        let r = super::recall_in(&dir, "What was the budget?").unwrap();
        assert!(r.contains("Dave sends the plan") && r.contains("4000 pounds") && !r.contains("Lunch"));
        assert!(r.contains("Meeting 2026-11-20 10-31"));
        assert!(super::recall_in(&dir.join("none"), "budget").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
