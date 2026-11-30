//! Small drawing helpers: line icons, round buttons, toggles, Bot faces and rows.

use crate::theme::*;
use egui::epaint::{CornerRadius, Shadow};
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Sidebar,
    Plus,
    Mic,
    Wave,
    Send,
    Search,
    Gear,
    Close,
    Minimise,
    Maximise,
    Trash,
    Clock,
    ChevronDown,
    ChevronRight,
    Folder,
    File,
    Image,
    Monitor,
    Key,
    Link,
    Chat,
    Card,
    #[allow(dead_code)]
    Back,
    HangUp,
    MicOff,
    Play,
    Pause,
    ArrowDown,
    Phone,
    Dots,
    Shield,
    Vault,
    Chart,
    Download,
    Check,
    Smile,
    Reply,
    ThumbUp,
    ThumbDown,
    Upload,
    Paperclip,
    RecordDot,
    Apps,
    Copy,
    Gauge,
    Book,
    PersonPlus,
    LogOut,
}

pub fn soft_shadow() -> Shadow {
    Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(p().shadow) }
}

/// `a` moved `t` of the way towards `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// A rounded shape shaded softly from `top` to `bottom`: the same shape drawn
/// in a few horizontal bands, one per colour step.
pub fn shaded_pill(painter: &egui::Painter, rect: Rect, radius: u8, top: Color32, bottom: Color32) {
    let diff = |a: u8, b: u8| (a as i16 - b as i16).unsigned_abs();
    let steps = diff(top.r(), bottom.r()).max(diff(top.g(), bottom.g())).max(diff(top.b(), bottom.b())).max(diff(top.a(), bottom.a())).clamp(1, 12) as usize;
    let clip = painter.clip_rect();
    for k in 0..steps {
        let y0 = rect.top() + rect.height() * k as f32 / steps as f32;
        let y1 = rect.top() + rect.height() * (k + 1) as f32 / steps as f32;
        let band = Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)).intersect(clip);
        if band.is_positive() {
            let t = if steps == 1 { 1.0 } else { k as f32 / (steps - 1) as f32 };
            painter.with_clip_rect(band).rect_filled(rect, CornerRadius::same(radius), mix(top, bottom, t));
        }
    }
}

/// The waveform and thumbs at another size (`k` = 1 is the normal size), with
/// lines that thin with them: the small grey line under a voice chat.
pub fn draw_icon_k(painter: &egui::Painter, icon: Icon, c: Pos2, color: Color32, k: f32) {
    match icon {
        Icon::Wave => {
            // Measured from the original: five 2 px bars, 3.25 px apart, 6/14/8/14/6 px tall.
            let half = k.min(1.0);
            for (i, h) in [6.0f32, 14.0, 8.0, 14.0, 6.0].iter().enumerate() {
                let x = c.x + (i as f32 - 2.0) * 3.25 * k;
                let h = h * k;
                painter.line_segment([pos2(x, c.y - h / 2.0 + half), pos2(x, c.y + h / 2.0 - half)], Stroke::new(2.0 * half, color));
                painter.circle_filled(pos2(x, c.y - h / 2.0 + half), half, color);
                painter.circle_filled(pos2(x, c.y + h / 2.0 - half), half, color);
            }
        }
        Icon::ThumbUp | Icon::ThumbDown => {
            let s = Stroke::new(if k < 1.0 { 1.15 } else { 1.4 }, color);
            let flip = if icon == Icon::ThumbDown { -1.0 } else { 1.0 };
            let q = |x: f32, y: f32| c + vec2(x * k, y * k * flip);
            painter.rect_stroke(Rect::from_two_pos(q(-6.0, -1.0), q(-3.5, 6.0)), CornerRadius::same(1), s, StrokeKind::Middle);
            painter.add(Shape::line(vec![q(-3.5, 0.0), q(-0.5, -5.5), q(1.0, -6.0), q(1.5, -2.0), q(5.5, -2.0), q(5.0, 5.5), q(-3.5, 5.5)], s));
        }
        _ => draw_icon(painter, icon, c, color),
    }
}

pub fn draw_icon(painter: &egui::Painter, icon: Icon, c: Pos2, color: Color32) {
    let s = Stroke::new(1.4, color);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], s);
    match icon {
        Icon::Sidebar => {
            let r = Rect::from_center_size(c, vec2(15.0, 12.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(r.left() + 5.0, r.top()), pos2(r.left() + 5.0, r.bottom()));
        }
        Icon::Plus => {
            // Measured again at 150%: the message box's plus is 14 px across (21 px on screen), drawn at about 1.5 px.
            let s2 = Stroke::new(1.5, color);
            painter.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], s2);
            painter.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 7.0)], s2);
        }
        Icon::Mic => {
            // The filled mic glyph: a capsule, a cradle and a short stand.
            let body = Rect::from_center_size(c - vec2(0.0, 2.0), vec2(5.0, 9.0));
            painter.rect_filled(body, CornerRadius::same(3), color);
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 12.0);
                    c + vec2(-4.5 * a.cos(), 4.0 * a.sin() - 0.5)
                })
                .collect();
            painter.add(Shape::line(pts, Stroke::new(1.3, color)));
            painter.line_segment([c + vec2(0.0, 3.5), c + vec2(0.0, 6.0)], Stroke::new(1.3, color));
        }
        Icon::Wave => draw_icon_k(painter, icon, c, color, 1.0),
        Icon::Send => {
            let s2 = Stroke::new(2.0, color);
            painter.line_segment([c + vec2(0.0, 6.0), c - vec2(0.0, 6.0)], s2);
            painter.line_segment([c - vec2(0.0, 6.0), c + vec2(-5.0, -1.0)], s2);
            painter.line_segment([c - vec2(0.0, 6.0), c + vec2(5.0, -1.0)], s2);
        }
        Icon::Search => {
            painter.circle_stroke(c - vec2(1.5, 1.5), 5.0, s);
            line(c + vec2(2.2, 2.2), c + vec2(6.0, 6.0));
        }
        Icon::Gear => {
            painter.circle_stroke(c, 2.4, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * 4.6, c + d * 6.6], Stroke::new(1.8, color));
            }
            painter.circle_stroke(c, 4.8, s);
        }
        Icon::Close => {
            line(c - vec2(5.0, 5.0), c + vec2(5.0, 5.0));
            line(c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0));
        }
        Icon::Minimise => {
            painter.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], Stroke::new(1.0, color));
        }
        Icon::Maximise => {
            painter.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 0.0, Stroke::new(1.0, color), StrokeKind::Middle);
        }
        Icon::Trash => {
            line(c + vec2(-5.0, -4.0), c + vec2(5.0, -4.0));
            line(c + vec2(-2.0, -6.0), c + vec2(2.0, -6.0));
            let body = Rect::from_min_max(c + vec2(-4.0, -4.0), c + vec2(4.0, 6.0));
            painter.rect_stroke(body, CornerRadius::same(1), s, StrokeKind::Middle);
        }
        Icon::Clock => {
            painter.circle_stroke(c, 6.5, s);
            line(c, c + vec2(0.0, -4.0));
            line(c, c + vec2(3.0, 1.5));
        }
        Icon::ChevronDown => {
            line(c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0));
            line(c + vec2(0.0, 2.0), c + vec2(4.0, -2.0));
        }
        Icon::ChevronRight => {
            line(c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0));
            line(c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0));
        }
        Icon::Folder => {
            let r = Rect::from_center_size(c + vec2(0.0, 1.0), vec2(14.0, 10.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(r.left() + 1.0, r.top()), pos2(r.left() + 5.0, r.top() - 2.5));
            line(pos2(r.left() + 5.0, r.top() - 2.5), pos2(r.left() + 7.0, r.top()));
        }
        Icon::File => {
            let r = Rect::from_center_size(c, vec2(11.0, 14.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(r.left() + 3.0, c.y), pos2(r.right() - 3.0, c.y));
            line(pos2(r.left() + 3.0, c.y + 3.0), pos2(r.right() - 3.0, c.y + 3.0));
        }
        Icon::Image => {
            let r = Rect::from_center_size(c, vec2(14.0, 12.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            painter.circle_filled(r.left_top() + vec2(4.0, 4.0), 1.5, color);
            line(pos2(r.left() + 1.0, r.bottom() - 2.0), pos2(c.x, c.y));
            line(pos2(c.x, c.y), pos2(r.right() - 1.0, r.bottom() - 3.0));
        }
        Icon::Monitor => {
            let r = Rect::from_center_size(c - vec2(0.0, 1.5), vec2(15.0, 10.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(c.x - 3.0, r.bottom() + 3.0), pos2(c.x + 3.0, r.bottom() + 3.0));
        }
        Icon::Key => {
            painter.circle_stroke(c + vec2(-3.0, 0.0), 3.5, s);
            line(c + vec2(0.5, 0.0), c + vec2(7.0, 0.0));
            line(c + vec2(5.0, 0.0), c + vec2(5.0, 3.0));
        }
        Icon::Link => {
            let r1 = Rect::from_center_size(c + vec2(-2.5, 2.5), vec2(8.0, 5.0));
            let r2 = Rect::from_center_size(c + vec2(2.5, -2.5), vec2(8.0, 5.0));
            painter.rect_stroke(r1, CornerRadius::same(2), s, StrokeKind::Middle);
            painter.rect_stroke(r2, CornerRadius::same(2), s, StrokeKind::Middle);
        }
        Icon::Chat => {
            let r = Rect::from_center_size(c - vec2(0.0, 1.0), vec2(14.0, 10.0));
            painter.rect_stroke(r, CornerRadius::same(4), s, StrokeKind::Middle);
            line(pos2(r.left() + 3.0, r.bottom()), pos2(r.left() + 2.0, r.bottom() + 3.0));
        }
        Icon::Back => {
            line(c + vec2(3.0, -5.0), c + vec2(-2.0, 0.0));
            line(c + vec2(-2.0, 0.0), c + vec2(3.0, 5.0));
        }
        Icon::HangUp => {
            let s2 = Stroke::new(2.4, color);
            let pts: Vec<Pos2> = (0..=10).map(|i| {
                let a = std::f32::consts::PI * (1.15 + 0.7 * i as f32 / 10.0);
                c + vec2(7.0 * a.cos(), 7.0 * a.sin() + 5.0)
            }).collect();
            painter.add(Shape::line(pts, s2));
        }
        Icon::MicOff => {
            draw_icon(painter, Icon::Mic, c, color);
            painter.line_segment([c + vec2(-6.0, -7.0), c + vec2(6.0, 7.0)], Stroke::new(1.6, color));
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(vec![c + vec2(-3.5, -5.0), c + vec2(5.0, 0.0), c + vec2(-3.5, 5.0)], color, Stroke::NONE));
        }
        Icon::Pause => {
            painter.rect_filled(Rect::from_center_size(c + vec2(-2.5, 0.0), vec2(2.6, 10.0)), CornerRadius::same(1), color);
            painter.rect_filled(Rect::from_center_size(c + vec2(2.5, 0.0), vec2(2.6, 10.0)), CornerRadius::same(1), color);
        }
        Icon::ArrowDown => {
            line(c + vec2(0.0, -6.0), c + vec2(0.0, 5.0));
            line(c + vec2(0.0, 5.0), c + vec2(-4.0, 1.0));
            line(c + vec2(0.0, 5.0), c + vec2(4.0, 1.0));
        }
        Icon::Phone => {
            let r = Rect::from_center_size(c, vec2(9.0, 14.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(c.x - 1.5, r.bottom() - 2.5), pos2(c.x + 1.5, r.bottom() - 2.5));
        }
        Icon::Dots => {
            for dx in [-5.0, 0.0, 5.0] {
                painter.circle_filled(c + vec2(dx, 0.0), 1.3, color);
            }
        }
        Icon::Shield => {
            painter.add(Shape::closed_line(
                vec![c + vec2(0.0, -7.0), c + vec2(6.0, -4.5), c + vec2(5.0, 2.0), c + vec2(0.0, 7.0), c + vec2(-5.0, 2.0), c + vec2(-6.0, -4.5)],
                s,
            ));
        }
        Icon::Vault => {
            let r = Rect::from_center_size(c, vec2(14.0, 12.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            painter.circle_stroke(c, 3.0, s);
        }
        Icon::Chart => {
            for (i, h) in [5.0, 11.0, 8.0].iter().enumerate() {
                let x = c.x - 4.5 + i as f32 * 4.5;
                painter.line_segment([pos2(x, c.y + 6.0), pos2(x, c.y + 6.0 - h)], Stroke::new(1.6, color));
            }
        }
        Icon::Download => {
            painter.circle_stroke(c, 7.0, s);
            line(c + vec2(0.0, -3.5), c + vec2(0.0, 3.0));
            line(c + vec2(0.0, 3.0), c + vec2(-3.0, 0.0));
            line(c + vec2(0.0, 3.0), c + vec2(3.0, 0.0));
        }
        Icon::Check => {
            let s2 = Stroke::new(1.8, color);
            painter.line_segment([c + vec2(-5.0, 0.0), c + vec2(-1.5, 3.5)], s2);
            painter.line_segment([c + vec2(-1.5, 3.5), c + vec2(5.0, -4.0)], s2);
        }
        Icon::Smile => {
            painter.circle_stroke(c, 6.5, s);
            painter.circle_filled(c + vec2(-2.3, -1.8), 0.9, color);
            painter.circle_filled(c + vec2(2.3, -1.8), 0.9, color);
            let pts: Vec<Pos2> = (0..=8).map(|i| {
                let a = std::f32::consts::PI * (0.2 + 0.6 * i as f32 / 8.0);
                c + vec2(3.2 * a.cos(), 3.2 * a.sin() + 0.4)
            }).collect();
            painter.add(Shape::line(pts, s));
        }
        Icon::Reply => {
            line(c + vec2(-6.0, -1.0), c + vec2(-2.0, -5.0));
            line(c + vec2(-6.0, -1.0), c + vec2(-2.0, 3.0));
            painter.add(Shape::line(vec![c + vec2(-6.0, -1.0), c + vec2(2.0, -1.0), c + vec2(5.0, 1.5), c + vec2(6.0, 5.0)], s));
        }
        Icon::ThumbUp | Icon::ThumbDown => draw_icon_k(painter, icon, c, color, 1.0),
        Icon::Upload => {
            line(c + vec2(0.0, -6.0), c + vec2(0.0, 3.0));
            line(c + vec2(0.0, -6.0), c + vec2(-3.5, -2.5));
            line(c + vec2(0.0, -6.0), c + vec2(3.5, -2.5));
            painter.add(Shape::line(vec![c + vec2(-5.5, 0.5), c + vec2(-5.5, 6.0), c + vec2(5.5, 6.0), c + vec2(5.5, 0.5)], s));
        }
        Icon::Paperclip => {
            // Leaning about 40° to the right, as in the real menu.
            let (cs, sn) = (0.77f32, 0.64f32);
            let rot = |v: egui::Vec2| c + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs);
            let top: Vec<Pos2> = (0..=10).map(|i| {
                let a = std::f32::consts::PI * i as f32 / 10.0;
                rot(vec2(2.5 * a.cos(), -5.0 - 2.5 * a.sin()))
            }).collect();
            painter.add(Shape::line(top, s));
            line(rot(vec2(2.5, -5.0)), rot(vec2(2.5, 4.0)));
            line(rot(vec2(-2.5, -5.0)), rot(vec2(-2.5, 3.0)));
            let bottom: Vec<Pos2> = (0..=10).map(|i| {
                let a = std::f32::consts::PI * i as f32 / 10.0;
                rot(vec2(1.25 * a.cos() + 1.25, 4.0 + 1.25 * a.sin()))
            }).collect();
            painter.add(Shape::line(bottom, s));
        }
        Icon::RecordDot => {
            // A red dot in a red ring.
            let red = Color32::from_rgb(0xe7, 0x2e, 0x3b);
            painter.circle_stroke(c, 6.5, Stroke::new(1.4, red));
            painter.circle_filled(c, 3.6, red);
        }
        Icon::Gauge => {
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let a = std::f32::consts::PI * (0.85 + 1.3 * i as f32 / 16.0);
                c + vec2(6.5 * a.cos(), 6.5 * a.sin() + 1.5)
            }).collect();
            painter.add(Shape::line(pts, s));
            line(c + vec2(0.0, 1.5), c + vec2(3.0, -2.0));
        }
        Icon::Book => {
            let r = Rect::from_center_size(c, vec2(11.0, 14.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(r.left() + 3.0, r.top()), pos2(r.left() + 3.0, r.bottom()));
            line(pos2(r.left() + 3.0, r.bottom() - 3.0), pos2(r.right(), r.bottom() - 3.0));
        }
        Icon::PersonPlus => {
            painter.circle_stroke(c + vec2(-2.0, -3.0), 3.0, s);
            let pts: Vec<Pos2> = (0..=10).map(|i| {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
                c + vec2(-2.0 + 5.5 * a.cos(), 6.5 + 4.5 * a.sin())
            }).collect();
            painter.add(Shape::line(pts, s));
            line(c + vec2(5.0, -1.0), c + vec2(5.0, 4.0));
            line(c + vec2(2.5, 1.5), c + vec2(7.5, 1.5));
        }
        Icon::LogOut => {
            line(c + vec2(-1.0, -6.0), c + vec2(-6.0, -6.0));
            line(c + vec2(-6.0, -6.0), c + vec2(-6.0, 6.0));
            line(c + vec2(-6.0, 6.0), c + vec2(-1.0, 6.0));
            line(c + vec2(-2.5, 0.0), c + vec2(6.0, 0.0));
            line(c + vec2(6.0, 0.0), c + vec2(3.0, -3.0));
            line(c + vec2(6.0, 0.0), c + vec2(3.0, 3.0));
        }
        Icon::Apps => {
            // Measured on the original: three 6.7 px squares 1.3 px apart (14.7 px
            // across in all), a plus in the fourth corner, 1.3 px lines.
            let fine = Stroke::new(1.25, color);
            for (dx, dy) in [(-4.2, -4.2), (4.2, -4.2), (-4.2, 4.2)] {
                // Square corners: at this size a rounded corner turns the squares into circles.
                painter.rect_stroke(Rect::from_center_size(c + vec2(dx, dy), vec2(5.8, 5.8)), CornerRadius::ZERO, fine, StrokeKind::Middle);
            }
            painter.line_segment([c + vec2(4.2, 0.8), c + vec2(4.2, 7.6)], fine);
            painter.line_segment([c + vec2(0.8, 4.2), c + vec2(7.6, 4.2)], fine);
        }
        Icon::Copy => {
            painter.rect_stroke(Rect::from_center_size(c + vec2(1.5, 1.5), vec2(8.0, 9.0)), CornerRadius::same(2), s, StrokeKind::Middle);
            painter.add(Shape::line(vec![c + vec2(-4.5, 2.0), c + vec2(-4.5, -5.0), c + vec2(1.0, -5.0)], s));
        }
        Icon::Card => {
            let r = Rect::from_center_size(c, vec2(15.0, 11.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            line(pos2(r.left(), r.top() + 3.5), pos2(r.right(), r.top() + 3.5));
        }
    }
}

/// Hover and press shading that fades in over the real app's short 120 ms.
pub fn hover_fill(ui: &Ui, resp: &Response) -> Color32 {
    let pal = p();
    let t = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12);
    let base = if resp.is_pointer_button_down_on() { pal.active } else { pal.hover };
    base.gamma_multiply(t)
}

/// A soft, wide shadow (light theme only), like the real pill and buttons.
pub fn wide_shadow() -> Shadow {
    Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha(p().shadow / 2) }
}

/// A 34 px circle with a faint hairline and a soft shadow (the top-left buttons).
pub fn round_button(ui: &mut Ui, center: Pos2, icon: Icon, tip: &str) -> Response {
    let pal = p();
    let rect = Rect::from_center_size(center, vec2(ROUND_BUTTON, ROUND_BUTTON));
    let resp = ui.interact(rect, ui.scope_id().with(("round", icon as u8)), Sense::click()).on_hover_text(tip);
    let painter = ui.painter();
    painter.add(wide_shadow().as_shape(rect, CornerRadius::same(17)));
    painter.circle_filled(center, ROUND_BUTTON / 2.0, pal.elevated);
    painter.circle_filled(center, ROUND_BUTTON / 2.0, hover_fill(ui, &resp));
    if !pal.dark {
        painter.circle_stroke(center, ROUND_BUTTON / 2.0 - 0.5, Stroke::new(1.0, pal.border_soft.gamma_multiply(0.6)));
    }
    draw_icon(painter, icon, center, pal.icon);
    resp
}

/// A small filled circle button (inside the message box).
pub fn small_circle(ui: &mut Ui, center: Pos2, d: f32, fill: Color32, icon: Icon, icon_color: Color32, tip: &str) -> Response {
    let rect = Rect::from_center_size(center, vec2(d, d));
    let resp = ui.interact(rect, ui.scope_id().with(("circle", icon as u8)), Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    ui.painter().circle_filled(center, d / 2.0, fill);
    ui.painter().circle_filled(center, d / 2.0, hover_fill(ui, &resp));
    draw_icon(ui.painter(), icon, center, icon_color);
    resp
}

/// A plain square icon button that shows a soft square on hover.
pub fn icon_button(ui: &mut Ui, center: Pos2, icon: Icon, tip: &str, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let rect = Rect::from_center_size(center, vec2(28.0, 28.0));
    let resp = ui.interact(rect, ui.scope_id().with(("icon-btn", id)), Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    ui.painter().rect_filled(rect, CornerRadius::same(8), hover_fill(ui, &resp));
    draw_icon(ui.painter(), icon, center, p().icon2);
    resp
}

/// The Bot's face, traced row by row from the original's 22 px pill face at 6x:
/// a squashed blob, flat along the bottom, with a soft bump at the upper right.
/// Points are (x, y) in units of half the face's width, from its centre.
pub const BLOB: [(f32, f32); 40] = [
    (-0.284, -0.909), (-0.579, -0.818), (-0.739, -0.727), (-0.83, -0.636), (-0.886, -0.545),
    (-0.954, -0.455), (-0.954, -0.364), (-0.989, -0.273), (-0.989, -0.182), (-0.989, -0.091),
    (-0.966, 0.0), (-0.954, 0.091), (-1.012, 0.182), (-1.012, 0.273), (-1.023, 0.364),
    (-0.989, 0.455), (-0.954, 0.545), (-0.898, 0.636), (-0.83, 0.727), (-0.659, 0.818),
    (0.125, 0.818), (0.318, 0.727), (0.432, 0.636), (0.579, 0.545), (0.75, 0.455),
    (0.852, 0.364), (0.921, 0.273), (0.954, 0.182), (0.989, 0.091), (1.0, 0.0),
    (1.0, -0.091), (0.977, -0.182), (0.954, -0.273), (0.921, -0.364), (0.83, -0.455),
    (0.739, -0.545), (0.591, -0.636), (0.557, -0.727), (0.466, -0.818), (0.284, -0.909),
];

/// Which character a face shows: its shape, colour and a per-Bot seed so
/// several faces don't move in step.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub shape: usize,
    pub tint: usize,
    pub seed: u64,
}

impl Look {
    pub fn of(bot: &crate::model::Bot) -> Self {
        Self { shape: bot.shape, tint: bot.tint, seed: bot.id }
    }
}

/// A Bot's face: its character (shape, colour, eyes) or its picture clipped to
/// the shape, moving as `motion` says; keeps drawing frames while it moves.
pub fn face(ui: &Ui, center: Pos2, size: f32, look: Look, picture: Option<&TextureHandle>, motion: crate::character::Motion) {
    // These faces keep moving at full strength (a hop, a look around, a turn, a wiggle) and never settle,
    // like the Bot's face in the rail while it works.
    face_alive_inner(ui, center, size, look, picture, motion, false, false);
}

/// Pointer reach for a character's reaction, beyond its own edge.
const NOTICE_PX: f32 = 80.0;

/// How strongly a face is pulled towards the pointer `d` away from its centre:
/// (x, y) in −1..1 and whether the pointer is right over it.
pub fn pointer_pull(d: egui::Vec2, size: f32, active: bool) -> (f32, f32, bool) {
    let reach = NOTICE_PX + size / 2.0;
    let dist = d.length();
    if dist >= reach {
        return (0.0, 0.0, false);
    }
    let s = (1.0 - dist / reach).clamp(0.0, 1.0);
    let s = s * s * (3.0 - 2.0 * s);
    let k = if active { 0.4 } else { 1.0 };
    (d.x / dist.max(1.0) * s * k, d.y / dist.max(1.0) * s * k, dist < size * 0.6)
}

/// Adds the lean towards the pointer (eased values) to the ambient movement,
/// calming the wandering while the face pays attention.
pub fn lean(n: crate::character::Nudge, ax: f32, ay: f32, front: f32) -> crate::character::Nudge {
    let attention = (ax.abs() + ay.abs()).min(1.0).max(front);
    let mut n = n.scaled(1.0 - 0.7 * attention);
    n.dx += 0.05 * ax;
    n.dy += 0.04 * ay;
    n.spin += 0.1 * ax;
    n.eye_dx += 0.22 * ax;
    n.eye_dy += 0.16 * ay;
    n.front = front;
    n
}

/// A face that's alive when calm: it wanders a little on its own (staggered
/// per Bot), leans and looks towards the pointer when it comes within about
/// 80 px, and turns to face you when the pointer is right over it, as the real
/// rail does. `active` (the Bot you're talking to) reacts more subtly.
/// Settings → Reduce motion turns all of this off; nothing moves while the
/// window is minimised.
pub fn face_alive(ui: &Ui, center: Pos2, size: f32, look: Look, picture: Option<&TextureHandle>, motion: crate::character::Motion, active: bool) {
    face_alive_inner(ui, center, size, look, picture, motion, active, true);
}

#[allow(clippy::too_many_arguments)]
fn face_alive_inner(ui: &Ui, center: Pos2, size: f32, look: Look, picture: Option<&TextureHandle>, motion: crate::character::Motion, active: bool, settle: bool) {
    use crate::character::{self as ch, Motion, Nudge};
    let time = ui.input(|i| i.time);
    let hidden = ui.input(|i| i.viewport().minimized.unwrap_or(false));
    let calm = matches!(motion, Motion::Still | Motion::Idle);
    let alive = calm && !ch::reduce_motion();
    let mut drawn = motion;
    let mut n = Nudge::default();
    if alive {
        drawn = Motion::Idle;
        n = ch::ambient(look.seed, time).scaled(if active { 0.6 } else { 1.0 });
        let (tx, ty, over) = ui.input(|i| i.pointer.hover_pos()).map_or((0.0, 0.0, false), |ptr| pointer_pull(ptr - center, size, active));
        let id = egui::Id::unique(("face-lean", look.seed, size as i32, (center.y / 8.0) as i32));
        let ax = ui.ctx().animate_value_with_time(id.with("x"), tx, 0.3);
        let ay = ui.ctx().animate_value_with_time(id.with("y"), ty, 0.3);
        let af = ui.ctx().animate_value_with_time(id.with("f"), if over { if active { 0.5 } else { 1.0 } } else { 0.0 }, 0.25);
        n = lean(n, ax, ay, if over || af > 0.0 { af } else { 0.0 });
    }
    ch::draw_nudged(ui.painter(), center, size, look.shape, tint_avatar(look.tint), picture, drawn, time, look.seed, n);
    // Only a face that is really moving (working, speaking, listening) or breathing needs redrawing; a calm one with
    // "reduce motion" on, or a fixed pose, used to force a redraw every frame for nothing.
    let moving = matches!(motion, Motion::Working | Motion::Speaking(_) | Motion::Listening);
    if (alive || moving) && !hidden {
        // The calm "alive" faces only breathe a little: 30 frames a second is plenty, and a window you
        // aren't looking at barely needs one. (A face that is really working still redraws at full speed.)
        let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
        if !focused && !moving {
            // Nobody is looking: no breathing at all (the window still wakes for anything real, like a new message).
        } else if !focused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if alive && !moving {
            // Breathing is only for when you're using the app: after the pointer has been still for a while the faces
            // settle and the window goes quiet (using almost no power) until you move or press something.
            if !settle || ui.input(|i| i.pointer.time_since_last_movement()) < 8.0 {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
        } else {
            ui.ctx().request_repaint();
        }
    }
}

/// A plain dropdown like the real app's: its value and a thin chevron, a faint
/// rounded hover, and a menu below when clicked.
pub fn dropdown<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, text: impl ToString, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let pal = p();
    let text = text.to_string();
    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(text, ui_font(), pal.text));
    let size = vec2(g.size().x + 30.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("dropdown", id)), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(8), hover_fill(ui, &resp));
    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, pal.text);
    draw_icon(ui.painter(), Icon::ChevronDown, pos2(rect.right() - 12.0, rect.center().y + 1.0), pal.text3);
    egui::Popup::menu(&resp).show(add).map(|r| r.inner)
}

/// The Settings dropdown: like `dropdown` but in a light rounded box with a
/// hairline, as on the real Settings rows ("Follow System ⌄").
pub fn boxed_dropdown<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, text: impl ToString, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let pal = p();
    let text = text.to_string();
    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(text, ui_font(), pal.text));
    let size = vec2(g.size().x + 34.0, 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("dropdown", id)), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(8), pal.elevated);
    ui.painter().rect_filled(rect, CornerRadius::same(8), hover_fill(ui, &resp));
    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, pal.border_soft), StrokeKind::Inside);
    ui.painter().galley(pos2(rect.left() + 9.0, rect.center().y - g.size().y / 2.0), g, pal.text);
    draw_icon(ui.painter(), Icon::ChevronDown, pos2(rect.right() - 13.0, rect.center().y + 1.0), pal.text3);
    egui::Popup::menu(&resp).show(add).map(|r| r.inner)
}

/// A clickable full-width row (side panel, menus).
pub fn row(ui: &mut Ui, selected: bool, height: f32, id: impl std::hash::Hash + std::fmt::Debug) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(ROW_RADIUS), p().active);
    } else {
        ui.painter().rect_filled(rect, CornerRadius::same(ROW_RADIUS), hover_fill(ui, &resp));
    }
    (rect, resp)
}

pub fn text_left(painter: &egui::Painter, pos: Pos2, text: &str, font: egui::FontId, color: Color32) -> Rect {
    painter.text(pos, Align2::LEFT_CENTER, text, font, color)
}

/// An on/off switch like the original's settings toggles.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let pal = p();
    let track = if *on { pal.accent } else { pal.border_strong };
    ui.painter().rect_filled(rect, CornerRadius::same(10), track);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

/// A pill card with a faint hairline and a soft, wide shadow (Bot pill, Share).
pub fn card(ui: &Ui, r: Rect, resp: &Response) {
    let pal = p();
    let radius = CornerRadius::same((r.height() / 2.0) as u8);
    ui.painter().add(wide_shadow().as_shape(r, radius));
    ui.painter().rect_filled(r, radius, pal.elevated);
    ui.painter().rect_filled(r, radius, hover_fill(ui, resp));
    if !pal.dark {
        ui.painter().rect_stroke(r, radius, Stroke::new(1.0, pal.border_soft), StrokeKind::Inside);
    }
}

/// The Bot name chip ("View conversation details"), measured on the real app
/// at 1:1: 41 px tall, full pill radius, white with a hairline and soft
/// shadow, 10 px before a 22 px face, ~9.5 px gap, the name in 15 px regular
/// text (drawn a touch heavier), 15 px after it.
pub const CHIP_HEIGHT: f32 = 41.0;
const CHIP_FACE: f32 = 23.0;
const CHIP_PAD_L: f32 = 10.0;
const CHIP_GAP: f32 = 9.5;
const CHIP_PAD_R: f32 = 15.0;

pub fn chip_font() -> egui::FontId {
    egui::FontId::new(15.0, egui::FontFamily::Name(CHIP.into()))
}

/// Measured on the real chip: the white sits on a shadow that darkens the
/// backdrop by about 7 levels at the edge and fades out over ~10 px (a little
/// more below), inside a hairline about 18 levels below white.
fn chip_shadow() -> Shadow {
    Shadow { offset: [0, 2], blur: 16, spread: 0, color: Color32::from_black_alpha(if p().dark { 90 } else { 30 }) }
}

/// The narrowest a squeezed name chip gets (the original's shows "G…").
pub const CHIP_MIN: f32 = 64.0;

/// A chip of width `w` that must end at `right` and not start before `left`:
/// its (width, left edge). It never gets narrower than `CHIP_MIN`.
pub fn chip_fit(w: f32, left: f32, right: f32) -> (f32, f32) {
    let new_w = w.min(right - left).max(CHIP_MIN.min(w));
    (new_w, right - new_w)
}

/// Draws the chip centred at `center`; every place that shows a Bot's name
/// chip uses this.
///
/// `fit` is (left, right): where the chip may not reach. If it would pass
/// `right`, it ends there, starts no further left than `left`, and the name is
/// cut short with "…" (measured on the original with its side panel open in a
/// narrow window: the chip keeps 157 px on its left and 9 px before Share).
pub fn bot_chip(ui: &Ui, center: Pos2, look: Look, picture: Option<&TextureHandle>, name: &str, motion: crate::character::Motion, id: &str, fit: Option<(f32, f32)>) -> Response {
    let pal = p();
    let mut g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), chip_font(), pal.text));
    let fixed = CHIP_PAD_L + 22.0 + CHIP_GAP + CHIP_PAD_R;
    let w = (fixed + g.size().x).round();
    let mut rect = Rect::from_center_size(center, vec2(w, CHIP_HEIGHT));
    if let Some((left, right)) = fit {
        if rect.right() > right {
            let (new_w, new_left) = chip_fit(w, left, right);
            if new_w < w {
                let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), chip_font(), pal.text);
                job.wrap = egui::text::TextWrapping { max_width: (new_w - fixed).max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                g = ui.ctx().fonts_mut(|f| f.layout_job(job));
            }
            rect = Rect::from_min_size(pos2(new_left, rect.top()), vec2(new_w, CHIP_HEIGHT));
        }
    }
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let radius = CornerRadius::same((rect.height() / 2.0) as u8);
    ui.painter().add(chip_shadow().as_shape(rect, radius));
    ui.painter().rect_filled(rect, radius, pal.elevated);
    ui.painter().rect_filled(rect, radius, hover_fill(ui, &resp));
    let edge = if pal.dark { pal.border_soft } else { Color32::from_black_alpha(20) };
    ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
    face_alive(ui, pos2(rect.left() + CHIP_PAD_L + 11.0, rect.center().y), CHIP_FACE, look, picture, motion, true);
    let text_at = pos2(rect.left() + CHIP_PAD_L + 22.0 + CHIP_GAP, rect.center().y - g.size().y / 2.0);
    ui.painter().galley(text_at, g, pal.text);
    resp
}

#[cfg(test)]
mod chip_tests {
    use super::*;

    #[test]
    fn a_squeezed_name_chip_stops_before_share() {
        // Room for all of it: it just ends where it must.
        assert_eq!(chip_fit(100.0, 157.0, 300.0), (100.0, 200.0));
        // Not enough room: it shrinks to what's there (the original: 157 px in, 70 px wide) ...
        assert_eq!(chip_fit(105.0, 157.0, 227.0), (70.0, 157.0));
        // ... but never to less than the smallest chip, and a small chip isn't stretched.
        assert_eq!(chip_fit(105.0, 157.0, 190.0), (CHIP_MIN, 190.0 - CHIP_MIN));
        assert_eq!(chip_fit(50.0, 157.0, 190.0), (50.0, 140.0));
    }
}
