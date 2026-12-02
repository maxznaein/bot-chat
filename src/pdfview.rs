//! The PDF viewer: a PDF in a chat opens inside Bot Chat (file name, page counter, zoom, a copy in
//! Explorer, close) with a bar at the bottom to message a Bot about it. The pages are drawn by
//! Windows' own PDF renderer through a small hidden PowerShell script (src/pdfrender.ps1): no
//! extra install, nothing leaves the PC. Other systems open the PDF with their own program.

use crate::app::BotApp;
use crate::theme::*;
use crate::widgets::{self, Icon};
use egui::epaint::CornerRadius;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SCRIPT: &str = include_str!("pdfrender.ps1");
/// A page is shown from a copy this wide (the renderer's own picture can be larger).
const TEXTURE_WIDTH: u32 = 1100;
/// Pages this far from the one in view are let go, so a long PDF doesn't fill memory.
const KEEP_PAGES: usize = 3;
const ZOOM_STEPS: [f32; 8] = [0.5, 0.7, 0.85, 1.0, 1.25, 1.5, 1.75, 2.0];

struct View {
    path: PathBuf,
    name: String,
    dir: PathBuf,
    pages: usize,
    zoom: usize,
    tex: Vec<Option<TextureHandle>>,
    /// Height over width of each page (A4 until its picture is loaded).
    ratio: Vec<f32>,
    error: Option<String>,
    current: usize,
    draft: String,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

pub fn is_pdf(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Where a PDF's pages are drawn to: the same folder every time for the same file.
fn cache_dir(pdf: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    pdf.hash(&mut h);
    if let Ok(m) = std::fs::metadata(pdf) {
        m.len().hash(&mut h);
        m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).hash(&mut h);
    }
    std::env::temp_dir().join("botchat-pdf").join(format!("{:016x}", h.finish()))
}

#[cfg(windows)]
fn start_render(pdf: &Path, dir: &Path) {
    use std::os::windows::process::CommandExt;
    if dir.join("done.txt").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let Some(script) = dir.parent().map(|p| p.join("render.ps1")) else { return };
    let _ = std::fs::write(&script, SCRIPT);
    let (pdf, dir) = (pdf.to_path_buf(), dir.to_path_buf());
    std::thread::spawn(move || {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .arg("-Pdf")
            .arg(&pdf)
            .arg("-Out")
            .arg(&dir)
            .arg("-Width")
            .arg("1300")
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

#[cfg(not(windows))]
fn start_render(_pdf: &Path, _dir: &Path) {
    let _ = SCRIPT;
}

/// Opens a PDF in the viewer. False when it can't be shown here (not a PDF, or not on Windows),
/// so the caller opens it with the system's own program instead.
pub fn open(path: &str) -> bool {
    let pdf = PathBuf::from(path);
    if !cfg!(windows) || !is_pdf(path) || !pdf.is_file() {
        return false;
    }
    let dir = cache_dir(&pdf);
    start_render(&pdf, &dir);
    let name = pdf.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "PDF".into());
    if let Ok(mut v) = VIEW.lock() {
        *v = Some(View { path: pdf, name, dir, pages: 0, zoom: 3, tex: Vec::new(), ratio: Vec::new(), error: None, current: 0, draft: String::new() });
    }
    true
}

/// A page's picture from disk, shrunk to TEXTURE_WIDTH (None until the renderer has written it).
fn load_page(ctx: &egui::Context, dir: &Path, i: usize) -> Option<(TextureHandle, f32)> {
    let img = image::open(dir.join(format!("p{i}.png"))).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let img = if w > TEXTURE_WIDTH { image::imageops::resize(&img, TEXTURE_WIDTH, (h as f32 * TEXTURE_WIDTH as f32 / w as f32).round().max(1.0) as u32, image::imageops::FilterType::Triangle) } else { img };
    let (w, h) = img.dimensions();
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some((ctx.load_texture(format!("pdf-page-{i}"), color, egui::TextureOptions::LINEAR), h as f32 / w as f32))
}

fn shorten(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        name.to_string()
    } else {
        format!("{}…", name.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

/// The viewer window, when one is open.
pub fn show(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    let Ok(mut guard) = VIEW.lock() else { return };
    let Some(v) = guard.as_mut() else { return };
    let pal = p();
    // What the renderer has written so far.
    if v.pages == 0 {
        if let Some(n) = std::fs::read_to_string(v.dir.join("pages.txt")).ok().and_then(|t| t.trim().parse::<usize>().ok()) {
            v.pages = n;
            v.tex = vec![None; n];
            v.ratio = vec![std::f32::consts::SQRT_2; n];
        }
    }
    if v.error.is_none() {
        v.error = std::fs::read_to_string(v.dir.join("error.txt")).ok().map(|e| e.trim().chars().take(200).collect());
    }
    let rendering = v.error.is_none() && !v.dir.join("done.txt").exists();
    if rendering {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let (mut close, mut send) = (false, false);
    let size = vec2((full.width() - 80.0).clamp(360.0, 1100.0), (full.height() - 40.0).clamp(300.0, 900.0));
    let modal = egui::Modal::new(Id::new("pdf-viewer"))
        .frame(egui::Frame::NONE.fill(pal.chrome).corner_radius(CornerRadius::same(14)).shadow(egui::Shadow { offset: [0, 10], blur: 40, spread: 0, color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }) }))
        .backdrop_color(Color32::from_black_alpha(110))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            // Top bar: file name, page counter, zoom, show in Explorer, close.
            let bar_y = rect.top() + 30.0;
            let pill = Rect::from_min_size(pos2(rect.left() + 20.0, bar_y - 18.0), vec2(300.0_f32.min(rect.width() * 0.4), 36.0));
            ui.painter().rect_filled(pill, CornerRadius::same(18), pal.elevated);
            ui.painter().rect_stroke(pill, CornerRadius::same(18), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Inside);
            widgets::text_left(ui.painter(), pos2(pill.left() + 16.0, pill.center().y), &shorten(&v.name, 34), ui_font(), pal.text);
            let counter = if v.pages == 0 { String::new() } else { format!("{} / {}", v.current.min(v.pages - 1) + 1, v.pages) };
            widgets::text_left(ui.painter(), pos2(pill.right() + 14.0, bar_y), &counter, small_font(), pal.text3);
            let zoom_box = Rect::from_min_size(pos2(pill.right() + 90.0, bar_y - 18.0), vec2(124.0, 36.0));
            ui.painter().rect_filled(zoom_box, CornerRadius::same(18), pal.elevated);
            ui.painter().rect_stroke(zoom_box, CornerRadius::same(18), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Inside);
            ui.painter().text(zoom_box.center(), Align2::CENTER_CENTER, format!("{}%", (ZOOM_STEPS[v.zoom] * 100.0).round()), small_font(), pal.text);
            let minus = ui.interact(Rect::from_center_size(pos2(zoom_box.left() + 16.0, bar_y), vec2(28.0, 28.0)), Id::new("pdf-zoom-out"), Sense::click());
            let plus = ui.interact(Rect::from_center_size(pos2(zoom_box.right() - 16.0, bar_y), vec2(28.0, 28.0)), Id::new("pdf-zoom-in"), Sense::click());
            ui.painter().text(minus.rect.center(), Align2::CENTER_CENTER, "−", ui_font(), pal.text);
            ui.painter().text(plus.rect.center(), Align2::CENTER_CENTER, "+", ui_font(), pal.text);
            if minus.clicked() && v.zoom > 0 {
                v.zoom -= 1;
            }
            if plus.clicked() && v.zoom + 1 < ZOOM_STEPS.len() {
                v.zoom += 1;
            }
            if widgets::icon_button(ui, pos2(rect.right() - 66.0, bar_y), Icon::Download, "Show the file in Explorer", "pdf-save").clicked() {
                let _ = std::process::Command::new("explorer").arg(format!("/select,{}", v.path.display())).spawn();
            }
            if widgets::icon_button(ui, pos2(rect.right() - 30.0, bar_y), Icon::Close, "", "pdf-x").clicked() {
                close = true;
            }
            // The pages.
            let body = Rect::from_min_max(pos2(rect.left() + 12.0, rect.top() + 64.0), pos2(rect.right() - 12.0, rect.bottom() - 6.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(body));
            if let Some(e) = &v.error {
                child.add_space(40.0);
                child.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(format!("Couldn't show this PDF here: {e}")).font(ui_font()).color(pal.text3));
                    if ui.button("Open it with Windows").clicked() {
                        let _ = std::process::Command::new("explorer").arg(&v.path).spawn();
                        close = true;
                    }
                });
            } else if v.pages == 0 {
                child.add_space(60.0);
                child.vertical_centered(|ui| ui.label(egui::RichText::new("Opening the PDF…").font(ui_font()).color(pal.text3)));
            } else {
                let page_w = (body.width() - 40.0).clamp(240.0, 820.0) * ZOOM_STEPS[v.zoom];
                let mut loaded_one = false;
                egui::ScrollArea::both().id_salt("pdf-scroll").auto_shrink([false, false]).show_viewport(&mut child, |ui, viewport| {
                    let width = ui.available_width().max(page_w + 24.0);
                    let (mut top, mid) = (0.0_f32, viewport.center().y);
                    for i in 0..v.pages {
                        let h = page_w * v.ratio[i];
                        let (slot, _) = ui.allocate_exact_size(vec2(width, h + 14.0), Sense::hover());
                        if top <= mid && mid < top + h + 14.0 {
                            v.current = i;
                        }
                        top += h + 14.0;
                        if !ui.is_rect_visible(slot) {
                            continue;
                        }
                        let page = Rect::from_min_size(pos2(slot.center().x - page_w / 2.0, slot.top() + 7.0), vec2(page_w, h));
                        ui.painter().rect_filled(page, CornerRadius::same(2), Color32::WHITE);
                        ui.painter().rect_stroke(page, CornerRadius::same(2), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Outside);
                        // One page picture is loaded a frame, so scrolling stays smooth.
                        if v.tex[i].is_none() && !loaded_one {
                            if let Some((t, r)) = load_page(ui.ctx(), &v.dir, i) {
                                v.tex[i] = Some(t);
                                v.ratio[i] = r;
                                loaded_one = true;
                            }
                        }
                        match &v.tex[i] {
                            Some(t) => {
                                ui.painter().image(t.id(), page, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                ui.painter().text(page.center(), Align2::CENTER_CENTER, format!("Page {}…", i + 1), ui_font(), Color32::from_gray(150));
                            }
                        }
                    }
                });
                if loaded_one {
                    ui.ctx().request_repaint();
                }
                let near = v.current;
                for (j, t) in v.tex.iter_mut().enumerate() {
                    if j.abs_diff(near) > KEEP_PAGES {
                        *t = None;
                    }
                }
            }
            // Message a Bot about it.
            let bar = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 40.0), vec2((rect.width() - 160.0).clamp(260.0, 560.0), 44.0));
            ui.painter().rect_filled(bar, CornerRadius::same(22), pal.elevated);
            ui.painter().rect_stroke(bar, CornerRadius::same(22), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Inside);
            widgets::draw_icon(ui.painter(), Icon::Plus, pos2(bar.left() + 24.0, bar.center().y), pal.icon2);
            let field = Rect::from_min_max(pos2(bar.left() + 44.0, bar.top() + 6.0), pos2(bar.right() - 52.0, bar.bottom() - 6.0));
            let edit = ui.put(field, egui::TextEdit::singleline(&mut v.draft).hint_text(format!("Message about “{}”", shorten(&v.name, 28))).frame(egui::Frame::NONE).desired_width(field.width()));
            let go = widgets::icon_button(ui, pos2(bar.right() - 26.0, bar.center().y), Icon::Send, "Send", "pdf-send").clicked();
            if (go || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !v.draft.trim().is_empty() {
                send = true;
            }
        });
    if modal.should_close() {
        close = true;
    }
    if send {
        let (text, path) = (v.draft.trim().to_string(), v.path.clone());
        *guard = None;
        drop(guard);
        app.draft = text;
        app.attach(&[path]);
        app.send(ui);
    } else if close {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pdfs_open_here_and_long_names_are_shortened() {
        assert!(is_pdf("C:\\a\\Guide.PDF") && is_pdf("x.pdf") && !is_pdf("x.docx") && !is_pdf("pdf"));
        assert_eq!(shorten("short.pdf", 34), "short.pdf");
        assert_eq!(shorten("Year 10 Computer Science - Revision Guide.pdf", 20).chars().count(), 20);
        assert!(!open("C:\\no\\such\\file.pdf"));
    }

    #[test]
    fn a_pdf_is_drawn_to_the_same_folder_every_time() {
        let a = cache_dir(Path::new("C:\\x\\a.pdf"));
        assert_eq!(a, cache_dir(Path::new("C:\\x\\a.pdf")));
        assert_ne!(a, cache_dir(Path::new("C:\\x\\b.pdf")));
    }
}
