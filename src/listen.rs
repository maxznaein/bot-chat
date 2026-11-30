//! Listening for calls with OpenAI speech to text: records the default
//! microphone with Windows' own waveIn API (no extra installs), finds each
//! utterance with simple voice-activity detection (it starts when you speak and
//! ends after about 0.8 s of quiet) and hands it over as 16 kHz mono WAV bytes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub const RATE: u32 = 16_000;
/// 50 ms of samples per buffer.
const CHUNK: usize = (RATE as usize) / 20;
const BUFFERS: usize = 8;
/// Quiet this long ends an utterance.
/// How long a pause means you've finished (was 800 ms; shorter answers sooner).
const END_SILENCE_MS: u32 = 650;
/// Sound kept from just before speech starts.
const PRE_ROLL_MS: u32 = 300;
/// Shorter bursts (a cough, a click) are dropped.
const MIN_SPEECH_MS: u32 = 300;
/// Very long utterances are cut here.
const MAX_UTTERANCE_MS: u32 = 30_000;

pub enum Heard {
    /// Microphone loudness, 0..1.
    Level(f32),
    /// Someone started talking.
    Start,
    /// One finished utterance as WAV bytes.
    Utterance(Vec<u8>),
    Error(String),
}

/// The recorder thread; it stops when dropped. While `paused` (the Bot is
/// thinking or speaking) audio is measured but not collected.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub rx: Receiver<Heard>,
}

impl Recorder {
    pub fn events(&self) -> Vec<Heard> {
        self.rx.try_iter().collect()
    }
    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Root-mean-square loudness of 16-bit samples.
pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Finds utterances in 50 ms chunks: speech is louder than both a fixed floor
/// and three times the slowly tracked background noise.
pub struct Vad {
    noise: f32,
    speaking: bool,
    quiet_ms: u32,
    speech_ms: u32,
    pre: std::collections::VecDeque<Vec<i16>>,
    buf: Vec<i16>,
}

pub enum VadEvent {
    None,
    Start,
    End(Vec<i16>),
}

impl Default for Vad {
    fn default() -> Self {
        Self { noise: 300.0, speaking: false, quiet_ms: 0, speech_ms: 0, pre: Default::default(), buf: Vec::new() }
    }
}

impl Vad {
    pub fn reset(&mut self) {
        let noise = self.noise;
        *self = Self { noise, ..Default::default() };
    }

    pub fn push(&mut self, chunk: &[i16]) -> VadEvent {
        let ms = (chunk.len() as u32 * 1000) / RATE;
        let level = rms(chunk);
        let loud = level > (self.noise * 3.0).max(450.0);
        if !loud {
            // Background noise follows quiet sound slowly.
            self.noise = (self.noise * 0.95 + level * 0.05).clamp(50.0, 3000.0);
        }
        if !self.speaking {
            self.pre.push_back(chunk.to_vec());
            while self.pre.len() as u32 * ms > PRE_ROLL_MS {
                self.pre.pop_front();
            }
            if loud {
                self.speaking = true;
                self.quiet_ms = 0;
                self.speech_ms = ms;
                self.buf = self.pre.drain(..).flatten().collect();
                return VadEvent::Start;
            }
            return VadEvent::None;
        }
        self.buf.extend_from_slice(chunk);
        if loud {
            self.quiet_ms = 0;
            self.speech_ms += ms;
        } else {
            self.quiet_ms += ms;
        }
        let total_ms = (self.buf.len() as u32 * 1000) / RATE;
        if self.quiet_ms >= END_SILENCE_MS || total_ms >= MAX_UTTERANCE_MS {
            let speech = self.speech_ms;
            let samples = std::mem::take(&mut self.buf);
            self.reset();
            if speech >= MIN_SPEECH_MS {
                return VadEvent::End(samples);
            }
        }
        VadEvent::None
    }
}

/// 16 kHz mono 16-bit samples as a WAV file.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

#[cfg(windows)]
mod wavein {
    use std::ffi::c_void;
    #[repr(C, packed(2))]
    pub struct WaveFormatEx {
        pub format_tag: u16,
        pub channels: u16,
        pub samples_per_sec: u32,
        pub avg_bytes_per_sec: u32,
        pub block_align: u16,
        pub bits_per_sample: u16,
        pub cb_size: u16,
    }
    #[repr(C)]
    pub struct WaveHdr {
        pub data: *mut i8,
        pub buffer_length: u32,
        pub bytes_recorded: u32,
        pub user: usize,
        pub flags: u32,
        pub loops: u32,
        pub next: *mut WaveHdr,
        pub reserved: usize,
    }
    pub const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    pub const WHDR_DONE: u32 = 1;
    #[link(name = "winmm")]
    extern "system" {
        pub fn waveInGetNumDevs() -> u32;
        pub fn waveInOpen(h: *mut *mut c_void, device: u32, fmt: *const WaveFormatEx, callback: usize, instance: usize, flags: u32) -> u32;
        pub fn waveInPrepareHeader(h: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        pub fn waveInUnprepareHeader(h: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        pub fn waveInAddBuffer(h: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        pub fn waveInStart(h: *mut c_void) -> u32;
        pub fn waveInReset(h: *mut c_void) -> u32;
        pub fn waveInClose(h: *mut c_void) -> u32;
    }
}

/// True when Windows reports at least one recording device.
pub fn has_microphone() -> bool {
    #[cfg(windows)]
    {
        // SAFETY: a plain count query.
        unsafe { wavein::waveInGetNumDevs() > 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Starts recording the default microphone on a background thread.
pub fn start(ctx: &egui::Context) -> Result<Recorder, String> {
    if !has_microphone() {
        return Err("No microphone found.".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (s, p, ctx) = (stop.clone(), paused.clone(), ctx.clone());
    let (ok_tx, ok_rx) = channel::<Result<(), String>>();
    std::thread::spawn(move || record(s, p, tx, ok_tx, ctx));
    match ok_rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(Recorder { stop, paused, rx }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("The microphone didn't start.".into()),
    }
}

#[cfg(not(windows))]
fn record(_: Arc<AtomicBool>, _: Arc<AtomicBool>, _: std::sync::mpsc::Sender<Heard>, ok: std::sync::mpsc::Sender<Result<(), String>>, _: egui::Context) {
    let _ = ok.send(Err("Recording works on Windows only.".into()));
}

#[cfg(windows)]
fn record(stop: Arc<AtomicBool>, paused: Arc<AtomicBool>, tx: std::sync::mpsc::Sender<Heard>, ok: std::sync::mpsc::Sender<Result<(), String>>, ctx: egui::Context) {
    use wavein::*;
    let fmt = WaveFormatEx { format_tag: 1, channels: 1, samples_per_sec: RATE, avg_bytes_per_sec: RATE * 2, block_align: 2, bits_per_sample: 16, cb_size: 0 };
    let mut h: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: fmt and h outlive the call; CALLBACK_NULL means no callback.
    let err = unsafe { waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, 0) };
    if err != 0 || h.is_null() {
        let _ = ok.send(Err(format!("The microphone didn't open (waveIn error {err}).")));
        return;
    }
    let mut data: Vec<Vec<i16>> = (0..BUFFERS).map(|_| vec![0i16; CHUNK]).collect();
    let size = std::mem::size_of::<WaveHdr>() as u32;
    let mut hdrs: Vec<Box<WaveHdr>> = data
        .iter_mut()
        .map(|d| Box::new(WaveHdr { data: d.as_mut_ptr() as *mut i8, buffer_length: (CHUNK * 2) as u32, bytes_recorded: 0, user: 0, flags: 0, loops: 0, next: std::ptr::null_mut(), reserved: 0 }))
        .collect();
    // SAFETY: the headers and their buffers stay alive (boxed, never moved)
    // until they're unprepared below, after waveInReset returns them all.
    unsafe {
        for hd in hdrs.iter_mut() {
            waveInPrepareHeader(h, &mut **hd, size);
            waveInAddBuffer(h, &mut **hd, size);
        }
        waveInStart(h);
    }
    let _ = ok.send(Ok(()));
    let mut vad = Vad::default();
    let mut was_paused = false;
    let mut last_audio = std::time::Instant::now();
    let mut told = false;
    while !stop.load(Ordering::Relaxed) {
        let mut idle = true;
        for (i, hd) in hdrs.iter_mut().enumerate() {
            // SAFETY: flags is written by the driver; read it volatile.
            let flags = unsafe { std::ptr::read_volatile(&hd.flags) };
            if flags & WHDR_DONE == 0 {
                continue;
            }
            idle = false;
            let n = (hd.bytes_recorded as usize / 2).min(CHUNK);
            let chunk: Vec<i16> = data[i][..n].to_vec();
            let level = (rms(&chunk) / 6000.0).min(1.0);
            let _ = tx.send(Heard::Level(level));
            let now_paused = paused.load(Ordering::Relaxed);
            if now_paused {
                if !was_paused {
                    vad.reset();
                }
            } else {
                match vad.push(&chunk) {
                    VadEvent::Start => {
                        let _ = tx.send(Heard::Start);
                    }
                    VadEvent::End(samples) => {
                        let _ = tx.send(Heard::Utterance(wav(&samples)));
                    }
                    VadEvent::None => {}
                }
            }
            was_paused = now_paused;
            hd.flags &= !WHDR_DONE;
            hd.bytes_recorded = 0;
            // SAFETY: re-queues the same prepared header.
            unsafe {
                waveInAddBuffer(h, &mut **hd, size);
            }
            ctx.request_repaint();
        }
        if idle {
            if !told && last_audio.elapsed() > std::time::Duration::from_secs(3) {
                told = true;
                let _ = tx.send(Heard::Error("The microphone stopped sending sound.".into()));
                ctx.request_repaint();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        } else {
            last_audio = std::time::Instant::now();
        }
    }
    // SAFETY: reset returns every buffer before they're unprepared and freed.
    unsafe {
        waveInReset(h);
        for hd in hdrs.iter_mut() {
            waveInUnprepareHeader(h, &mut **hd, size);
        }
        waveInClose(h);
    }
    drop(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u32, amp: f32) -> Vec<i16> {
        (0..(RATE * ms / 1000)).map(|i| (amp * ((i as f32) * 0.2).sin()) as i16).collect()
    }

    #[test]
    fn an_utterance_ends_after_quiet() {
        let mut vad = Vad::default();
        let mut audio = tone(500, 50.0);
        audio.extend(tone(900, 8000.0));
        audio.extend(tone(1000, 50.0));
        let (mut started, mut got) = (false, None);
        for c in audio.chunks(CHUNK) {
            match vad.push(c) {
                VadEvent::Start => started = true,
                VadEvent::End(s) => got = Some(s.len()),
                VadEvent::None => {}
            }
        }
        assert!(started);
        let n = got.expect("utterance ended after the quiet");
        let ms = n as u32 * 1000 / RATE;
        let expect = 1200 + END_SILENCE_MS;
        assert!((expect - 100..=expect + 100).contains(&ms), "pre-roll + speech + {END_SILENCE_MS} ms tail: {ms} ms");
    }

    #[test]
    fn a_click_is_dropped() {
        let mut vad = Vad::default();
        let mut audio = tone(500, 50.0);
        audio.extend(tone(100, 8000.0));
        audio.extend(tone(1200, 50.0));
        assert!(!audio.chunks(CHUNK).any(|c| matches!(vad.push(c), VadEvent::End(_))));
    }

    #[test]
    fn wav_header_is_16k_mono() {
        let w = wav(&[0i16; 16_000]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 16_000);
        assert_eq!(w.len(), 44 + 32_000);
    }
}
