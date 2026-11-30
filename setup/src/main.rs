//! Bot Chat Setup: the small download from the website. It shows an installer window, fetches the newest
//! Bot Chat (the same signed build the app updates itself from), checks its signature, installs it to
//! %LOCALAPPDATA%\Programs\BotChat with desktop and Start menu shortcuts, and opens it.
#![windows_subsystem = "windows"]

use std::sync::{Arc, Mutex};

const NOTE: &str = "https://docs.google.com/document/d/1NN6WczXW6E8R8uesV2P17qFmraxIBA45SFZMwujj-0M/export?format=txt";
const PUBLIC_KEY: &str = "04b20e2f4279768b88925b29a0938e53ecf6054de86c91a958d9d2875df945bf6f47304ce7c57208a0729ecdc2ff6556a1c7f42f96ef5fc12a5ba261aab8680032";
const PINK: egui::Color32 = egui::Color32::from_rgb(0xf0, 0x32, 0x8e);

#[derive(Clone)]
enum Stage {
    Working(f32, &'static str),
    Done,
    Failed(String),
}

fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn download(url: &str, to: &std::path::Path) -> Result<(), String> {
    let ok = hidden(std::process::Command::new("curl.exe").args(["-sSL", "--max-time", "600", "-o"]).arg(to).arg(url)).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("The download didn't finish. Check the internet connection and press Try again.".into()) }
}

fn hex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn genuine(build: u64, exe: &[u8], sig: &str) -> bool {
    use p256::ecdsa::signature::Verifier;
    let (Some(k), Some(s)) = (hex(PUBLIC_KEY), hex(sig)) else { return false };
    let (Ok(key), Ok(sig)) = (p256::ecdsa::VerifyingKey::from_sec1_bytes(&k), p256::ecdsa::Signature::from_der(&s)) else { return false };
    let mut m = format!("botchat-update:{build}:").into_bytes();
    m.extend_from_slice(exe);
    key.verify(&m, &sig).is_ok()
}

fn home() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("BotChat"))
}

fn install(stage: &Arc<Mutex<Stage>>) -> Result<(), String> {
    let set = |p: f32, t: &'static str| {
        if let Ok(mut s) = stage.lock() {
            *s = Stage::Working(p, t);
        }
    };
    set(0.05, "Getting ready…");
    let tmp = std::env::temp_dir();
    let note = tmp.join(format!("botchat-setup-{}.txt", std::process::id()));
    download(NOTE, &note)?;
    let text = String::from_utf8_lossy(&std::fs::read(&note).map_err(|e| e.to_string())?).to_string();
    let _ = std::fs::remove_file(&note);
    let json = text.find('{').and_then(|a| text.rfind('}').map(|b| &text[a..=b])).ok_or("Couldn't find the newest version. Press Try again.")?;
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "Couldn't read the newest version. Press Try again.")?;
    let build = v["build"].as_u64().unwrap_or(0);
    let id = v["file"].as_str().filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).ok_or("Couldn't find the newest version.")?;
    let sig = v["sig"].as_str().unwrap_or_default().to_string();
    set(0.15, "Downloading Bot Chat…");
    let gz = tmp.join(format!("botchat-setup-{}.gz", std::process::id()));
    let url = format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t");
    // Progress while it downloads: the file's size so far against the expected ~5.5 MB.
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (stage, done, gz) = (stage.clone(), done.clone(), gz.clone());
        std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                let got = std::fs::metadata(&gz).map(|m| m.len()).unwrap_or(0) as f32;
                if let Ok(mut s) = stage.lock() {
                    if let Stage::Working(_, t) = *s {
                        *s = Stage::Working(0.15 + 0.65 * (got / 5_600_000.0).min(1.0), t);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        });
    }
    let got = download(&url, &gz);
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    got?;
    set(0.82, "Checking it's genuine…");
    let mut exe = Vec::new();
    {
        use std::io::Read;
        let f = std::fs::File::open(&gz).map_err(|e| e.to_string())?;
        flate2::read::GzDecoder::new(f).read_to_end(&mut exe).map_err(|_| "The download was damaged. Press Try again.")?;
    }
    let _ = std::fs::remove_file(&gz);
    if !genuine(build, &exe, &sig) {
        return Err("The download didn't pass the safety check, so it wasn't installed.".into());
    }
    set(0.9, "Installing…");
    let dir = home().ok_or("No folder to install into.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join("bot-chat.exe");
    // An open Bot Chat can't be overwritten: it steps aside and is replaced.
    if std::fs::write(&target, &exe).is_err() {
        let old = dir.join("bot-chat.old.exe");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&target, &old).map_err(|_| "Close Bot Chat first, then press Try again.")?;
        std::fs::write(&target, &exe).map_err(|e| e.to_string())?;
    }
    set(0.96, "Adding shortcuts…");
    let t = target.display().to_string().replace('\'', "''");
    let script = format!("$s=New-Object -ComObject WScript.Shell; foreach($d in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))){{ $l=$s.CreateShortcut((Join-Path $d 'Bot Chat.lnk')); $l.TargetPath='{t}'; $l.WorkingDirectory=(Split-Path '{t}'); $l.IconLocation='{t},0'; $l.Save() }}");
    let _ = hidden(std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script])).status();
    Ok(())
}

struct App {
    stage: Arc<Mutex<Stage>>,
    open_after: bool,
}

impl App {
    fn start(&self) {
        let stage = self.stage.clone();
        std::thread::spawn(move || {
            let r = install(&stage);
            if let Ok(mut s) = stage.lock() {
                *s = match r {
                    Ok(()) => Stage::Done,
                    Err(e) => Stage::Failed(e),
                };
            }
        });
    }
}

fn face(ui: &egui::Ui, c: egui::Pos2, size: f32) {
    let p = ui.painter();
    p.circle_filled(c, size * 0.5, PINK);
    for dx in [0.08, 0.26] {
        let r = egui::Rect::from_center_size(c + egui::vec2(dx * size, -0.04 * size), egui::vec2(size * 0.1, size * 0.24));
        p.rect_filled(r, egui::CornerRadius::same((size * 0.05) as u8), egui::Color32::WHITE);
    }
}

/// A dark rounded button with its words in the middle.
fn pill(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(120.0, 38.0), egui::Sense::click());
    let fill = if resp.hovered() { egui::Color32::from_rgb(0x33, 0x30, 0x36) } else { egui::Color32::from_rgb(0x0e, 0x0d, 0x10) };
    ui.painter().rect_filled(r, egui::CornerRadius::same(19), fill);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(14.5), egui::Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A pink tick box with its words, the whole line clickable.
fn tick(ui: &mut egui::Ui, on: &mut bool, label: &str) {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(160.0, 24.0), egui::Sense::click());
    let b = egui::Rect::from_min_size(egui::pos2(r.left(), r.center().y - 9.0), egui::vec2(18.0, 18.0));
    if *on {
        ui.painter().rect_filled(b, egui::CornerRadius::same(5), PINK);
        let s = egui::Stroke::new(2.0, egui::Color32::WHITE);
        ui.painter().line_segment([b.left_center() + egui::vec2(4.0, 0.5), b.center_bottom() + egui::vec2(-1.5, -5.0)], s);
        ui.painter().line_segment([b.center_bottom() + egui::vec2(-1.5, -5.0), b.right_top() + egui::vec2(-4.0, 5.0)], s);
    } else {
        ui.painter().rect_stroke(b, egui::CornerRadius::same(5), egui::Stroke::new(1.5, egui::Color32::from_rgb(0xb8, 0xb3, 0xbc)), egui::StrokeKind::Inside);
    }
    ui.painter().text(egui::pos2(b.right() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(14.0), egui::Color32::from_rgb(0x0e, 0x0d, 0x10));
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *on = !*on;
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        let stage = self.stage.lock().map(|s| s.clone()).unwrap_or(Stage::Done);
        egui::Frame::NONE.fill(egui::Color32::WHITE).inner_margin(egui::Margin::same(28)).show(root, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
                face(ui, r.center(), 48.0);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let title = match stage { Stage::Done => "Bot Chat is ready", Stage::Failed(_) => "Setup couldn't finish", _ => "Installing Bot Chat" };
                    ui.label(egui::RichText::new(title).size(21.0).strong().color(egui::Color32::from_rgb(0x0e, 0x0d, 0x10)));
                    ui.label(egui::RichText::new("Your own team of AI Bots").size(13.0).color(egui::Color32::from_rgb(0x77, 0x72, 0x7b)));
                });
            });
            ui.add_space(26.0);
            match &stage {
                Stage::Working(p, what) => {
                    ui.label(egui::RichText::new(*what).size(14.0).color(egui::Color32::from_rgb(0x33, 0x30, 0x36)));
                    ui.add_space(8.0);
                    ui.add(egui::ProgressBar::new(*p).desired_height(10.0).fill(PINK).corner_radius(5.0));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("This takes a few seconds.").size(12.5).color(egui::Color32::from_rgb(0x77, 0x72, 0x7b)));
                }
                Stage::Done => {
                    ui.label(egui::RichText::new("Bot Chat is installed, with a shortcut on your desktop and in the Start menu.").size(14.0).color(egui::Color32::from_rgb(0x33, 0x30, 0x36)));
                    ui.add_space(14.0);
                    tick(ui, &mut self.open_after, "Open Bot Chat");
                }
                Stage::Failed(e) => {
                    ui.label(egui::RichText::new(e).size(14.0).color(egui::Color32::from_rgb(0xb4, 0x1c, 0x3c)));
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
                ui.add_space(4.0);
                match &stage {
                    Stage::Done => {
                        if pill(ui, "Finish").clicked() {
                            if self.open_after {
                                if let Some(t) = home().map(|d| d.join("bot-chat.exe")) {
                                    let _ = std::process::Command::new(t).spawn();
                                }
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Stage::Failed(_) => {
                        if pill(ui, "Try again").clicked() {
                            if let Ok(mut s) = self.stage.lock() {
                                *s = Stage::Working(0.0, "Getting ready…");
                            }
                            self.start();
                        }
                    }
                    Stage::Working(..) => {}
                }
            });
        });
    }
}

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default().with_title("Bot Chat Setup").with_inner_size([520.0, 300.0]).with_resizable(false).with_maximize_button(false);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Bot Chat Setup", options, Box::new(|cc| {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        // Windows' own font (no fonts are carried inside, which keeps this download small).
        let mut fonts = egui::FontDefinitions::empty();
        for (name, file) in [("ui", "segoeui.ttf"), ("bold", "segoeuib.ttf")] {
            if let Ok(bytes) = std::fs::read(format!("C:/Windows/Fonts/{file}")) {
                fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            }
        }
        fonts.families.insert(egui::FontFamily::Proportional, vec!["ui".into()]);
        fonts.families.insert(egui::FontFamily::Monospace, vec!["ui".into()]);
        cc.egui_ctx.set_fonts(fonts);
        let app = App { stage: Arc::new(Mutex::new(Stage::Working(0.0, "Getting ready…"))), open_after: true };
        app.start();
        Ok(Box::new(app))
    }))
}
