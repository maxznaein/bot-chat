//! The Bot's own computer, live in the desktop window: while a Bot is working on its computer (its hidden
//! browser, drawn on the sky desktop by the helper on port 6080) a small screen shows what it is doing, so
//! you can see it using it. Click the screen to open it big in your browser.

use crate::app::BotApp;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CARD_W: f32 = 360.0;
const CAPTION_H: f32 = 28.0;

pub struct VView {
    bot: String,
    frame: Arc<Mutex<Option<Vec<u8>>>>,
    seq: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    seen: u64,
    tex: Option<TextureHandle>,
}

fn encode(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_string() } else { format!("%{:02X}", c as u32 & 0xFF) }).collect()
}

impl VView {
    fn start(bot: &str, ctx: &egui::Context) -> Self {
        let frame = Arc::new(Mutex::new(None));
        let seq = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (f, q, s, c, url) = (frame.clone(), seq.clone(), stop.clone(), ctx.clone(), format!("http://127.0.0.1:6080/computer/frame?bot={}", encode(bot)));
        std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                let mut cmd = std::process::Command::new(crate::CURL);
                cmd.args(["-s", "-m", "6", &url]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                if let Ok(out) = cmd.output() {
                    if out.stdout.len() > 1000 {
                        if let Ok(mut g) = f.lock() {
                            *g = Some(out.stdout);
                        }
                        q.fetch_add(1, Ordering::SeqCst);
                        c.request_repaint();
                    }
                }
                std::thread::sleep(Duration::from_millis(450));
            }
        });
        VView { bot: bot.to_string(), frame, seq, stop, seen: 0, tex: None }
    }

    fn texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        let now = self.seq.load(Ordering::SeqCst);
        if now != self.seen {
            self.seen = now;
            let bytes = self.frame.lock().ok().and_then(|g| g.clone());
            if let Some(img) = bytes.and_then(|b| image::load_from_memory(&b).ok()) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                self.tex = Some(ctx.load_texture("bot-computer", color, TextureOptions::LINEAR));
            }
        }
        self.tex.as_ref()
    }
}

impl Drop for VView {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Draws the live screen in the corner of the chat while a Bot is using its own computer.
pub fn card(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let active = app.control.as_ref().filter(|c| c.running() && c.virtual_pc && !c.quiet).map(|c| c.chat_id);
    match (active, app.vview.is_some()) {
        (Some(chat), false) => {
            let name = app.data.chat(chat).and_then(|c| app.data.bot(c.bot_id)).map(|b| b.name.clone()).unwrap_or_else(|| "Dottie".into());
            app.vview = Some(VView::start(&name, ui.ctx()));
        }
        (None, true) => {
            app.vview = None;
            return;
        }
        (None, false) => return,
        _ => {}
    }
    let Some(v) = app.vview.as_mut() else { return };
    let pal = crate::theme::p();
    let ctx = ui.ctx().clone();
    let h = CARD_W * 9.0 / 16.0;
    let card = Rect::from_min_size(pos2(rect.right() - CARD_W - 16.0, rect.top() + 74.0), vec2(CARD_W, h + CAPTION_H));
    let resp = ui.interact(card, egui::Id::new("bot-computer-card"), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(card.expand(3.0), CornerRadius::same(14), Color32::from_black_alpha(40));
    painter.rect_filled(card, CornerRadius::same(12), pal.chrome);
    let img = Rect::from_min_size(card.min + vec2(0.0, CAPTION_H), vec2(CARD_W, h));
    if let Some(t) = v.texture(&ctx) {
        let mut shape = Shape::image(t.id(), img.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if let Shape::Mesh(_) = &mut shape {}
        painter.add(shape);
    } else {
        painter.text(img.center(), Align2::CENTER_CENTER, "Connecting…", FontId::proportional(14.0), pal.text3);
    }
    painter.circle_filled(pos2(card.left() + 14.0, card.top() + CAPTION_H / 2.0), 4.0, Color32::from_rgb(52, 199, 89));
    painter.text(pos2(card.left() + 26.0, card.top() + CAPTION_H / 2.0), Align2::LEFT_CENTER, format!("{} is using its own computer", v.bot), FontId::proportional(13.0), pal.text);
    painter.rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, pal.text3.gamma_multiply(0.4)), StrokeKind::Inside);
    if resp.clicked() {
        let url = format!("http://127.0.0.1:6080/computer?bot={}", encode(&v.bot));
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
    }
    ui.ctx().request_repaint_after(Duration::from_millis(250));
}
