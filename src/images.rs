//! Pictures: loads images from disk into textures once (shrunk to a sensible
//! size), and opens Windows' own "Open" dialog to pick files.

use egui::{Context, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Largest side kept in memory for a picture (cards are at most 320×200).
const MAX_SIDE: u32 = 1024;

#[derive(Default)]
pub struct Images {
    cache: HashMap<String, Option<(TextureHandle, Vec2)>>,
}

impl Images {
    /// The picture at `path` and its pixel size, or None if it can't be read.
    pub fn get(&mut self, ctx: &Context, path: &str) -> Option<(TextureHandle, Vec2)> {
        if let Some(hit) = self.cache.get(path) {
            return hit.clone();
        }
        let loaded = load(ctx, path);
        if loaded.is_none() {
            eprintln!("Couldn't open the picture {path}");
        }
        self.cache.insert(path.to_string(), loaded.clone());
        loaded
    }

    pub fn texture(&mut self, ctx: &Context, path: Option<&str>) -> Option<TextureHandle> {
        path.and_then(|p| self.get(ctx, p)).map(|(t, _)| t)
    }
}

fn load(ctx: &Context, path: &str) -> Option<(TextureHandle, Vec2)> {
    let img = image::open(path).ok()?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let tex = ctx.load_texture(path, color, TextureOptions::LINEAR);
    Some((tex, egui::vec2(size[0] as f32, size[1] as f32)))
}

/// Fits a picture inside `max` keeping its shape.
pub fn fit(size: Vec2, max: Vec2) -> Vec2 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return max;
    }
    let scale = (max.x / size.x).min(max.y / size.y).min(1.0);
    size * scale
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickFor {
    Message,
    BotPicture,
    /// Settings > Skills > Upload skill.
    Skill,
}

/// A file dialog running on its own thread; poll it each frame.
pub struct Picker {
    pub purpose: PickFor,
    result: Arc<Mutex<Option<Vec<PathBuf>>>>,
}

impl Picker {
    pub fn open(purpose: PickFor, ctx: &Context) -> Self {
        let result = Arc::new(Mutex::new(None));
        let out = result.clone();
        let ctx = ctx.clone();
        let (filter, multi) = match purpose {
            PickFor::Message => ("All files (*.*)|*.*|Pictures|*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp", "$true"),
            PickFor::BotPicture => ("Pictures|*.png;*.jpg;*.jpeg;*.svg;*.gif;*.webp;*.bmp", "$false"),
            PickFor::Skill => ("Skills (*.zip;*.skill;*.md)|*.zip;*.skill;*.md", "$true"),
        };
        std::thread::spawn(move || {
            let files = run_dialog(filter, multi);
            if let Ok(mut r) = out.lock() {
                *r = Some(files);
            }
            ctx.request_repaint();
        });
        Self { purpose, result }
    }

    /// Some(files) once the dialog has closed (empty when cancelled).
    pub fn poll(&self) -> Option<Vec<PathBuf>> {
        self.result.lock().ok().and_then(|mut r| r.take())
    }
}

/// Windows' Open dialog through PowerShell, so no extra libraries are needed.
fn run_dialog(filter: &str, multi: &str) -> Vec<PathBuf> {
    use std::process::Command;
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $f = New-Object System.Windows.Forms.Form -Property @{{TopMost=$true; ShowInTaskbar=$false}}; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Multiselect = {multi}; $d.Filter = '{filter}'; \
         if ($d.ShowDialog($f) -eq 'OK') {{ $d.FileNames -join \"`n\" }}"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-STA", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .collect(),
        Err(e) => {
            eprintln!("Couldn't open the file picker: {e}");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_shape_and_never_enlarges() {
        let max = egui::vec2(320.0, 200.0);
        assert_eq!(fit(egui::vec2(1280.0, 400.0), max), egui::vec2(320.0, 100.0));
        assert_eq!(fit(egui::vec2(450.0, 400.0), max), egui::vec2(225.0, 200.0));
        assert_eq!(fit(egui::vec2(100.0, 50.0), max), egui::vec2(100.0, 50.0));
    }
}

/// Opens a picture of any kind Bot Chat takes, SVG included (drawn at 512 px).
pub fn load_any(path: &std::path::Path) -> Option<image::DynamicImage> {
    let is_svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if !is_svg {
        return image::open(path).ok();
    }
    let data = std::fs::read(path).ok()?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = 512.0 / size.width().max(size.height()).max(1.0);
    let (w, h) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    // tiny-skia keeps premultiplied alpha; undo it.
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(w.max(1), h.max(1), rgba).map(image::DynamicImage::ImageRgba8)
}
