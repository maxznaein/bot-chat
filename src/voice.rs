//! Speech and sound, using what Windows already has (no extra installs):
//! a small PowerShell helper drives Windows speech recognition (dictation and
//! the listening half of calls), Windows voices (the Bot speaking, live or into
//! a voice-message file) and the notification-area balloon for new replies.
//! Voice messages play through Windows' MCI audio player.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    Ready,
    /// Microphone loudness, 0..1.
    Level(f32),
    /// Words heard so far (may still change).
    Partial(String),
    /// A finished phrase.
    Final(String),
    /// Someone started talking.
    SpeechStart,
    /// The Bot finished (or stopped) speaking.
    SpokeDone,
    /// A voice message was written to this file.
    Saved(String),
    /// A notification for this chat was clicked.
    Clicked(String),
    Voice(String),
    Mic(String),
    End,
    Error(String),
}

const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$mode = '__MODE__'
function Send-Line([string]$s) { [Console]::Out.WriteLine($s.Replace("`r", ' ').Replace("`n", ' ')); [Console]::Out.Flush() }
$in = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)
$pending = $in.ReadLineAsync()
$icon = $null
try {
  Add-Type -AssemblyName System.Speech
  if ($mode -eq 'devices') {
    $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
    foreach ($v in $s.GetInstalledVoices()) { if ($v.Enabled) { Send-Line ('V ' + $v.VoiceInfo.Name) } }
    Get-CimInstance Win32_PnPEntity -Filter "PNPClass='AudioEndpoint'" | ForEach-Object { Send-Line ('M ' + $_.Name) }
    Send-Line 'END'
    exit
  }
  $syn = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $rec = $null
  Register-ObjectEvent -InputObject $syn -EventName SpeakCompleted -SourceIdentifier done | Out-Null
  if ($mode -eq 'dictate' -or $mode -eq 'call') {
    # UK English dictation when that recogniser is installed, else Windows' default.
    try { $rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine([Globalization.CultureInfo]'en-GB') }
    catch { $rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine }
    $rec.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
    $rec.SetInputToDefaultAudioDevice()
    Register-ObjectEvent -InputObject $rec -EventName SpeechRecognized -SourceIdentifier rec | Out-Null
    Register-ObjectEvent -InputObject $rec -EventName SpeechHypothesized -SourceIdentifier hyp | Out-Null
    Register-ObjectEvent -InputObject $rec -EventName SpeechDetected -SourceIdentifier det | Out-Null
    Register-ObjectEvent -InputObject $rec -EventName AudioLevelUpdated -SourceIdentifier lvl | Out-Null
    $rec.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple)
  }
  if ($mode -eq 'notify') {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    # So Windows labels the pop-ups "Bot Chat", not "Windows PowerShell" (this helper runs in PowerShell).
    try {
      Add-Type -Namespace BotChat -Name Shell -MemberDefinition '[DllImport("shell32.dll")] public static extern int SetCurrentProcessExplicitAppUserModelID([MarshalAs(UnmanagedType.LPWStr)] string id);'
      [BotChat.Shell]::SetCurrentProcessExplicitAppUserModelID('Bot Chat') | Out-Null
    } catch {}
    $icon = New-Object System.Windows.Forms.NotifyIcon
    $icon.Icon = [System.Drawing.Icon]::ExtractAssociatedIcon('__EXE__')
    $icon.Text = 'Bot Chat'
    $icon.Visible = $true
    Register-ObjectEvent -InputObject $icon -EventName BalloonTipClicked -SourceIdentifier click | Out-Null
  }
  $last = ''
  Send-Line 'READY'
  while ($true) {
    if ($pending.IsCompleted) {
      $cmd = $pending.Result
      if ($null -eq $cmd -or $cmd -eq 'STOP') { break }
      $pending = $in.ReadLineAsync()
      if ($cmd.StartsWith('SAY ')) { $syn.SetOutputToDefaultAudioDevice(); [void]$syn.SpeakAsync($cmd.Substring(4)) }
      elseif ($cmd -eq 'HUSH') { $syn.SpeakAsyncCancelAll() }
      elseif ($cmd.StartsWith('VOICE ')) { try { $syn.SelectVoice($cmd.Substring(6)) } catch { } }
      elseif ($cmd.StartsWith('RATE ')) { $syn.Rate = [int]$cmd.Substring(5) }
      elseif ($cmd.StartsWith('MEMO ')) {
        $parts = $cmd.Substring(5).Split([char]9, 2)
        $syn.SetOutputToWaveFile($parts[0]); $syn.Speak($parts[1]); $syn.SetOutputToNull()
        Send-Line ('W ' + $parts[0])
      }
      elseif ($cmd.StartsWith('NOTE ') -and $icon) {
        $parts = $cmd.Substring(5).Split([char]9, 3)
        $last = $parts[0]; $icon.BalloonTipTitle = $parts[1]; $icon.BalloonTipText = $parts[2]; $icon.ShowBalloonTip(6000)
      }
    }
    foreach ($e in @(Get-Event -ErrorAction SilentlyContinue)) {
      switch ($e.SourceIdentifier) {
        'rec' { $r = $e.SourceEventArgs.Result; if ($r.Confidence -ge 0.35) { Send-Line ('F ' + $r.Text) } else { Send-Line ('P ' + $r.Text + ' (unclear)') } }
        'hyp' { Send-Line ('P ' + $e.SourceEventArgs.Result.Text) }
        'det' { Send-Line 'S' }
        'lvl' { Send-Line ('L ' + $e.SourceEventArgs.AudioLevel) }
        'done' { Send-Line 'D' }
        'click' { Send-Line ('C ' + $last) }
      }
      Remove-Event -EventIdentifier $e.EventIdentifier
    }
    if ($icon) { [System.Windows.Forms.Application]::DoEvents() }
    Start-Sleep -Milliseconds 25
  }
} catch {
  Send-Line ('E ' + $_.Exception.Message)
} finally {
  if ($icon) { $icon.Visible = $false; $icon.Dispose() }
  if ($rec) { $rec.Dispose() }
}
"#;

fn parse(line: &str) -> Option<VoiceEvent> {
    let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim().to_string();
    Some(match tag {
        "READY" => VoiceEvent::Ready,
        "END" => VoiceEvent::End,
        "L" => VoiceEvent::Level(rest.parse::<f32>().unwrap_or(0.0) / 100.0),
        "P" => VoiceEvent::Partial(rest),
        "F" => VoiceEvent::Final(rest),
        "S" => VoiceEvent::SpeechStart,
        "D" => VoiceEvent::SpokeDone,
        "W" => VoiceEvent::Saved(rest),
        "C" => VoiceEvent::Clicked(rest),
        "V" => VoiceEvent::Voice(rest),
        "M" => VoiceEvent::Mic(rest),
        "E" => VoiceEvent::Error(rest),
        _ => return None,
    })
}

/// PowerShell's -EncodedCommand takes the script as base64 of UTF-16LE.
fn encode(script: &str) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A running helper; it stops when dropped.
pub struct Helper {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<VoiceEvent>,
}

impl Helper {
    /// mode: "dictate", "call", "speak" (a call's voice only; OpenAI listens),
    /// "memo", "notify" or "devices".
    pub fn start(mode: &str, ctx: &egui::Context) -> Result<Self, String> {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default().replace('\'', "''");
        let script = SCRIPT.replace("__MODE__", mode).replace("__EXE__", &exe);
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode(&script)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't start Windows speech ({e})."))?;
        let stdout = child.stdout.take().ok_or("no output")?;
        let stdin = child.stdin.take();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(ev) = parse(line.trim_start_matches('\u{feff}')) {
                    if tx.send(ev).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
            let _ = tx.send(VoiceEvent::End);
            ctx.request_repaint();
        });
        Ok(Self { child, stdin, rx })
    }

    pub fn send(&mut self, command: &str) {
        let line = command.replace(['\r', '\n'], " ");
        if let Some(stdin) = self.stdin.as_mut() {
            if writeln!(stdin, "{line}").and_then(|_| stdin.flush()).is_err() {
                self.stdin = None;
            }
        }
    }

    pub fn events(&self) -> Vec<VoiceEvent> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.send("STOP");
        self.stdin = None;
        let _ = self.child.kill();
    }
}

/// Windows' installed voices and the sound inputs that look like microphones.
pub fn list_devices(ctx: &egui::Context) -> Receiver<(Vec<String>, Vec<String>)> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let (mut voices, mut mics) = (Vec::new(), Vec::new());
        if let Ok(h) = Helper::start("devices", &ctx) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            'wait: while std::time::Instant::now() < deadline {
                for ev in h.events() {
                    match ev {
                        VoiceEvent::Voice(v) => voices.push(v),
                        VoiceEvent::Mic(m) if is_microphone(&m) => mics.push(m),
                        VoiceEvent::End | VoiceEvent::Error(_) => break 'wait,
                        _ => {}
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let _ = tx.send((voices, mics));
        ctx.request_repaint();
    });
    rx
}

fn is_microphone(name: &str) -> bool {
    let n = name.to_lowercase();
    ["microphone", "mic ", "mic(", "headset", "array", "line in", "input"].iter().any(|k| n.contains(k))
}

/// Windows voice speed (-10..10) for a speed like 1.0x.
pub fn rate_for(speed: f32) -> i32 {
    ((speed - 1.0) * 10.0).round().clamp(-10.0, 10.0) as i32
}

/// The length of a WAV file, from its header.
pub fn wav_seconds(path: &Path) -> f32 {
    let Ok(bytes) = std::fs::read(path) else { return 0.0 };
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" {
        return 0.0;
    }
    let byte_rate = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]) as f32;
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        if &bytes[i..i + 4] == b"data" {
            return if byte_rate > 0.0 { size as f32 / byte_rate } else { 0.0 };
        }
        i += 8 + size + (size & 1);
    }
    0.0
}

/// Plays one voice message at a time through Windows' MCI audio player.
pub struct Player {
    pub path: String,
    pub playing: bool,
    length_ms: u32,
    alias: &'static str,
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn mciSendStringW(command: *const u16, ret: *mut u16, ret_len: u32, callback: isize) -> u32;
}

#[cfg(windows)]
fn mci(command: &str) -> Result<String, String> {
    let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 128];
    // SAFETY: both buffers are valid for the given lengths and NUL-terminated.
    let err = unsafe { mciSendStringW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32, 0) };
    if err != 0 {
        return Err(format!("audio error {err}"));
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(String::from_utf16_lossy(&buf[..end]))
}

#[cfg(not(windows))]
fn mci(_command: &str) -> Result<String, String> {
    Err("voice messages play on Windows only".into())
}

const ALIAS: &str = "botchatmemo";
/// The Bot's spoken replies on a call (OpenAI voice) play under their own name,
/// so a voice message and a call never stop each other.
pub const CALL_ALIAS: &str = "botchatcall";

impl Player {
    pub fn open(path: &str) -> Result<Self, String> {
        Self::open_as(path, ALIAS)
    }

    pub fn open_as(path: &str, alias: &'static str) -> Result<Self, String> {
        let _ = mci(&format!("close {alias}"));
        mci(&format!("open \"{path}\" type waveaudio alias {alias}"))?;
        mci(&format!("set {alias} time format milliseconds"))?;
        let length_ms = mci(&format!("status {alias} length"))?.trim().parse().unwrap_or(0);
        Ok(Self { path: path.to_string(), playing: false, length_ms, alias })
    }

    pub fn play_from(&mut self, fraction: f32) {
        let ms = (fraction.clamp(0.0, 1.0) * self.length_ms as f32) as u32;
        self.playing = mci(&format!("play {} from {ms}", self.alias)).is_ok();
    }

    pub fn pause(&mut self) {
        let _ = mci(&format!("pause {}", self.alias));
        self.playing = false;
    }

    /// How far it has played, 0..1; stops itself at the end.
    pub fn progress(&mut self) -> f32 {
        let pos: f32 = mci(&format!("status {} position", self.alias)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
        let p = if self.length_ms > 0 { pos / self.length_ms as f32 } else { 0.0 };
        if self.playing && mci(&format!("status {} mode", self.alias)).is_ok_and(|m| m.trim() == "stopped") {
            self.playing = false;
            return if p >= 0.98 { 0.0 } else { p };
        }
        p
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = mci(&format!("close {}", self.alias));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_helper_lines() {
        assert_eq!(parse("F hello there"), Some(VoiceEvent::Final("hello there".into())));
        assert_eq!(parse("L 50"), Some(VoiceEvent::Level(0.5)));
        assert_eq!(parse("S"), Some(VoiceEvent::SpeechStart));
        assert_eq!(parse("junk"), None);
    }

    #[test]
    fn encodes_like_powershell_expects() {
        // "A" in UTF-16LE is 41 00 → base64 "QQA="
        assert_eq!(encode("A"), "QQA=");
    }

    #[test]
    fn speed_to_windows_rate() {
        assert_eq!(rate_for(1.0), 0);
        assert_eq!(rate_for(1.5), 5);
        assert_eq!(rate_for(3.0), 10);
    }

    /// Runs Windows speech for real (slow; run with --ignored).
    #[test]
    #[ignore]
    fn windows_voices_and_voice_messages_work() {
        let ctx = egui::Context::default();
        let wait = |h: &Helper, want: fn(&VoiceEvent) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(40);
            let mut seen = Vec::new();
            while std::time::Instant::now() < end {
                for ev in h.events() {
                    let hit = want(&ev);
                    seen.push(ev);
                    if hit {
                        return seen;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            seen
        };
        let devices = Helper::start("devices", &ctx).unwrap();
        let seen = wait(&devices, |e| matches!(e, VoiceEvent::End));
        assert!(seen.iter().any(|e| matches!(e, VoiceEvent::Voice(_))), "{seen:?}");
        let mut memo = Helper::start("memo", &ctx).unwrap();
        let path = std::env::temp_dir().join("botchat-test-memo.wav");
        memo.send(&format!("MEMO {}	Hello from Bot Chat.", path.display()));
        let seen = wait(&memo, |e| matches!(e, VoiceEvent::Saved(_) | VoiceEvent::Error(_)));
        assert!(seen.iter().any(|e| matches!(e, VoiceEvent::Saved(_))), "{seen:?}");
        assert!(wav_seconds(&path) > 0.5);
        let _ = std::fs::remove_file(path);
        let listen = Helper::start("dictate", &ctx).unwrap();
        let seen = wait(&listen, |e| matches!(e, VoiceEvent::Ready | VoiceEvent::Error(_) | VoiceEvent::End));
        println!("dictation start: {:?}", seen.last());
        assert!(seen.iter().any(|e| matches!(e, VoiceEvent::Ready | VoiceEvent::Error(_))), "{seen:?}");
    }

    #[test]
    fn picks_microphones_only() {
        assert!(is_microphone("Microphone (Realtek(R) Audio)"));
        assert!(!is_microphone("Speakers (Realtek(R) Audio)"));
    }
}
