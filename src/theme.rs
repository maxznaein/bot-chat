//! Colours, sizes and fonts read from the original (see MECHANICS.md).
//!
//! The original builds both themes from one token table ("Sand Light" and
//! "Sand Dark"): a base colour, five surface greys, and each text/fill/border
//! token as a percentage of the base colour. The same table is used here.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct Palette {
    pub dark: bool,
    pub base: Color32,
    pub pane: Color32,
    pub chrome: Color32,
    pub sidebar: Color32,
    pub elevated: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub text4: Color32,
    pub icon: Color32,
    pub icon2: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub bubble_agent: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub border_soft: Color32,
    pub accent: Color32,
    pub shadow: u8,
    pub on_primary: Color32,
    pub danger: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `base` at `pct` percent opacity (the original's `mix` tokens).
const fn mix(base: u32, pct: u32) -> Color32 {
    let a = (pct * 255 + 50) / 100;
    let r = ((base >> 16) & 0xff) * a / 255;
    let g = ((base >> 8) & 0xff) * a / 255;
    let b = (base & 0xff) * a / 255;
    Color32::from_rgba_premultiplied(r as u8, g as u8, b as u8, a as u8)
}

const LB: u32 = 0x1c1c1c;
pub const LIGHT: Palette = Palette {
    dark: false,
    base: rgb(LB),
    pane: rgb(0xffffff),
    chrome: rgb(0xfcfcfc),
    sidebar: rgb(0xf5f5f5),
    elevated: rgb(0xffffff),
    text: rgb(LB),
    // The three greys for text are solid colours, not see-through black: text
    // drawn in a see-through colour comes out darker than the same colour does
    // for shapes (the message box's hint measured 119 where the original's is
    // 164). These are what 68%, 56% and 40% of the text colour give on white.
    text2: rgb(0x656565),
    text3: rgb(0x808080),
    text4: rgb(0xa4a4a4),
    icon: mix(LB, 92),
    icon2: mix(LB, 66),
    hover: mix(LB, 6),
    active: mix(LB, 8),
    bubble_agent: mix(LB, 6),
    border: mix(LB, 12),
    border_strong: mix(LB, 24),
    border_soft: mix(LB, 8),
    accent: rgb(0x0b6dd3),
    shadow: 18,
    on_primary: rgb(0xffffff),
    danger: rgb(0xe72e3b),
};

const DB: u32 = 0xf5f5f5;
pub const DARK: Palette = Palette {
    dark: true,
    base: rgb(DB),
    pane: rgb(0x161616),
    chrome: rgb(0x121212),
    sidebar: rgb(0x0e0e0e),
    elevated: rgb(0x1f1f1f),
    text: rgb(DB),
    text2: mix(DB, 66),
    text3: mix(DB, 54),
    text4: mix(DB, 38),
    icon: mix(DB, 90),
    icon2: mix(DB, 64),
    hover: mix(DB, 6),
    active: mix(DB, 8),
    bubble_agent: mix(DB, 4),
    border: mix(DB, 10),
    border_strong: mix(DB, 22),
    border_soft: mix(DB, 6),
    accent: rgb(0x4d9bff),
    shadow: 0,
    on_primary: rgb(0x1c1c1c),
    danger: rgb(0xfc2c3e),
};

static IS_DARK: AtomicBool = AtomicBool::new(false);

pub fn set_dark(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

/// The palette of the theme in use.
pub fn p() -> &'static Palette {
    if IS_DARK.load(Ordering::Relaxed) {
        &DARK
    } else {
        &LIGHT
    }
}

/// A Bot's colour family: [bright avatar fill, Fill, FillHover] per theme
/// (primitives /0, /1, /2 of the original's palette).
pub struct Tint {
    pub name: &'static str,
    light: [u32; 3],
    dark: [u32; 3],
}

/// The real colour list, in its order: Black, Brown, Red, Orange, Yellow, Green,
/// Cyan, Blue, Violet, Magenta, Gray (hues from the original's primitive table;
/// Black and Gray are its neutrals, estimated for dark mode).
pub const TINTS: [Tint; 11] = [
    Tint { name: "Black", light: [0x1c1c1c, 0x2a2a2a, 0x363636], dark: [0xe6e6e6, 0xd0d0d0, 0xdbdbdb] },
    Tint { name: "Brown", light: [0xa06b39, 0x9d6937, 0x86592e], dark: [0xa16b39, 0x8c5d31, 0xaa723d] },
    Tint { name: "Red", light: [0xfb2b3e, 0xe72e3b, 0xc82532], dark: [0xfc2c3e, 0xcf2b35, 0xf73643] },
    Tint { name: "Orange", light: [0xfd690f, 0xee620d, 0xd2550a], dark: [0xf9670e, 0xcd5309, 0xf4650e] },
    Tint { name: "Yellow", light: [0xf59312, 0xda830e, 0xc2730b], dark: [0xf69412, 0xc8770c, 0xea8c10] },
    Tint { name: "Green", light: [0x14c16f, 0x10ab61, 0x0d9655], dark: [0x14c370, 0x0e9f5a, 0x13bb6b] },
    Tint { name: "Cyan", light: [0x13b7a2, 0x10a693, 0x0d9381], dark: [0x13b8a3, 0x0e9886, 0x12b39f] },
    Tint { name: "Blue", light: [0x1e86fc, 0x1680f3, 0x126fd4], dark: [0x1884fc, 0x116dd2, 0x1784fb] },
    Tint { name: "Violet", light: [0x8f59f9, 0x8351e4, 0x7442d1], dark: [0x905afb, 0x7845d7, 0x8e59f8] },
    Tint { name: "Magenta", light: [0xf93498, 0xe52f8b, 0xc82779], dark: [0xfb3499, 0xcf297e, 0xf63397] },
    Tint { name: "Gray", light: [0x8e8e8e, 0x7d7d7d, 0x6b6b6b], dark: [0x9a9a9a, 0x8a8a8a, 0xa5a5a5] },
];

/// A Bot colour's face tone as "#rrggbb" (for the phone page).
pub fn tint_hex(i: usize, dark: bool) -> String {
    let t = &TINTS[i % TINTS.len()];
    format!("#{:06x}", if dark { t.dark[0] } else { t.light[0] })
}

/// The magenta Bot colour (the main Bot's in the original).
pub const MAGENTA: usize = 9;
/// Old saves numbered colours Magenta, Blue, Green, Orange, Purple, Cyan, Red, Yellow, Brown.
pub const OLD_TINT_TO_NEW: [usize; 9] = [9, 7, 5, 3, 8, 6, 2, 4, 1];

fn tone(i: usize, k: usize) -> Color32 {
    let t = &TINTS[i % TINTS.len()];
    rgb(if p().dark { t.dark[k] } else { t.light[k] })
}

/// The Bot's face colour (FillBright).
pub fn tint_avatar(i: usize) -> Color32 {
    tone(i, 0)
}

/// Your own bubbles: FillHover in light, Fill in dark (the theme's `userBubbleFill`).
pub fn tint_user_bubble(i: usize) -> Color32 {
    if p().dark {
        tone(i, 1)
    } else {
        tone(i, 2)
    }
}

/// The round voice/send button (Fill).
pub fn tint_button(i: usize) -> Color32 {
    tone(i, 1)
}

pub const SIDEBAR_WIDTH: f32 = 288.0;
/// Measured on the original: opening the side panel in a narrow window widens
/// the window until the chat has this much room.
pub const CHAT_MIN_WITH_PANEL: f32 = 431.0;
pub const SIDEBAR_MIN: f32 = 240.0;
pub const SIDEBAR_MAX: f32 = 400.0;
/// Measured on the original (431 px at 150%).
pub const INFO_PANE_WIDTH: f32 = 288.0;
/// With the info pane open the chat keeps at least this width: the window
/// grows instead (the original goes from 971 to 1209 px wide).
pub const CHAT_MIN_WITH_INFO: f32 = 422.0;
pub const COLUMN_WIDTH: f32 = 960.0;
pub const COLUMN_SIDE_MIN: f32 = 16.0;
pub const BOT_BUBBLE_MAX: f32 = 560.0;
pub const USER_BUBBLE_MAX: f32 = 560.0;
pub const BUBBLE_RADIUS: u8 = 18;
pub const BUBBLE_PAD_X: f32 = 12.0;
pub const BUBBLE_PAD_Y: f32 = 7.0;
pub const ONE_LINE_BUBBLE: f32 = 36.0;
pub const GAP_IN_TURN: f32 = 6.0;
pub const GAP_BETWEEN_TURNS: f32 = 18.0;
pub const MSG_FONT: f32 = 15.0;
pub const MSG_LINE: f32 = 22.0;
pub const UI_FONT: f32 = 14.0;
pub const SMALL_FONT: f32 = 13.0;
pub const COMPOSER_HEIGHT: f32 = 43.0;
pub const COMPOSER_BOTTOM: f32 = 19.0;
pub const COMPOSER_BUTTON: f32 = 28.0;
pub const ROUND_BUTTON: f32 = 34.0;
pub const TOP_BAR_HEIGHT: f32 = 56.0;
pub const ROW_RADIUS: u8 = 10;
pub const IMAGE_MAX: egui::Vec2 = egui::vec2(320.0, 200.0);
pub const IMAGE_RADIUS: u8 = 12;

pub const MEDIUM: &str = "medium";
/// The Bot name chip: Segoe UI a touch heavier than regular, because egui's
/// rasteriser draws thinner stems than Chrome's DirectWrite at the same weight.
pub const CHIP: &str = "chip";
pub const BOLD: &str = "bold";
pub const MONO: &str = "mono";

pub fn msg_font() -> FontId {
    FontId::new(MSG_FONT, FontFamily::Proportional)
}

pub fn ui_font() -> FontId {
    FontId::new(UI_FONT, FontFamily::Proportional)
}

pub fn small_font() -> FontId {
    FontId::new(SMALL_FONT, FontFamily::Proportional)
}

/// Weight 600 (the original's `font-weight-semibold`, used for **bold**).
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO.into()))
}

fn system_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    names.iter().find_map(|n| std::fs::read(format!(r"{dir}\Fonts\{n}")).ok())
}


/// Optical size of Windows 11's Segoe UI that matches the original's letters:
/// at 15 px its first bot line measures 528 px; opsz 8 gives 522 (static Segoe UI,
/// = opsz 10.5, gives 503). The rest is made up by a 0.07 px letter spacing.
const OPSZ: f32 = 8.0;
pub const LETTER_SPACING: f32 = 0.07;

fn variable(bytes: &[u8], weight: f32) -> FontData {
    let tweak = FontTweak { coords: VariationCoords::new([("wght", weight), ("opsz", OPSZ)]), ..Default::default() };
    FontData::from_owned(bytes.to_vec()).tweak(tweak)
}

fn install(fonts: &mut FontDefinitions, key: &str, data: Option<FontData>, family: FontFamily, base: &FontFamily) {
    let mut list = Vec::new();
    if let Some(data) = data {
        fonts.font_data.insert(key.into(), Arc::new(data));
        list.push(key.to_string());
    }
    list.extend(fonts.families.get(base).cloned().unwrap_or_default());
    fonts.families.insert(family, list);
}

/// The original asks for "Segoe UI" (css `--cursor-font-family-sans`) at weights
/// 400 / 500 / 600. Segoe UI has no 500, so Chrome draws 500 with the 400 face
/// (CSS weight matching falls back downwards from 500); 600 is semibold.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let var = system_font(&["SegUIVar.ttf"]);
    let pick = |w: f32, fallback: &[&str]| var.as_ref().map(|b| variable(b, w)).or_else(|| system_font(fallback).map(FontData::from_owned));
    let prop = FontFamily::Proportional;
    install(&mut fonts, "sans", pick(400.0, &["segoeui.ttf"]), prop.clone(), &prop);
    install(&mut fonts, "sans-medium", pick(400.0, &["segoeui.ttf"]), FontFamily::Name(MEDIUM.into()), &prop);
    install(&mut fonts, "sans-bold", pick(600.0, &["seguisb.ttf"]), FontFamily::Name(BOLD.into()), &prop);
    install(&mut fonts, "sans-chip", pick(520.0, &["segoeui.ttf"]), FontFamily::Name(CHIP.into()), &prop);
    // Consolas sits higher than Segoe UI on a shared line; nudge it onto the baseline.
    let mono_tweak = FontTweak { y_offset_factor: 0.16, ..Default::default() };
    install(&mut fonts, "mono-sys", system_font(&["consola.ttf", "cour.ttf"]).map(|b| FontData::from_owned(b).tweak(mono_tweak)), FontFamily::Name(MONO.into()), &FontFamily::Monospace);
    ctx.set_fonts(fonts);
}

/// Applies the light or dark palette to egui's own widgets (text fields, menus).
pub fn apply_style(ctx: &egui::Context, dark: bool) {
    set_dark(dark);
    let pal = p();
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        s.visuals.panel_fill = pal.chrome;
        s.visuals.window_fill = pal.elevated;
        s.visuals.extreme_bg_color = pal.pane;
        s.visuals.faint_bg_color = pal.hover;
        s.visuals.override_text_color = None;
        s.visuals.widgets.noninteractive.fg_stroke.color = pal.text;
        s.visuals.widgets.inactive.fg_stroke.color = pal.text;
        s.visuals.widgets.hovered.fg_stroke.color = pal.text;
        s.visuals.widgets.active.fg_stroke.color = pal.text;
        s.visuals.selection.bg_fill = if dark { rgb(0x1e4a7d) } else { rgb(0xc8ddfb) };
        s.visuals.text_cursor.stroke.color = pal.text;
        s.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, pal.border);
        s.visuals.widgets.inactive.weak_bg_fill = pal.hover;
        s.visuals.widgets.hovered.weak_bg_fill = pal.active;
        s.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, pal.border);
        s.visuals.hyperlink_color = pal.accent;
        // Menus like the original's: elevated surface, 12 px corners, hairline, soft shadow.
        s.visuals.menu_corner_radius = egui::CornerRadius::same(12);
        s.visuals.window_stroke = egui::Stroke::new(1.0, pal.border);
        s.visuals.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: egui::Color32::from_black_alpha(if dark { 0 } else { 26 }) };
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.button_padding = egui::vec2(10.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        // No blue focus outlines: a focused field gets the strong hairline instead.
        s.visuals.selection.stroke = egui::Stroke::new(1.0, pal.border_strong);
        s.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        s.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
        s.visuals.widgets.hovered.expansion = 0.0;
        s.visuals.widgets.active.expansion = 0.0;
        s.visuals.widgets.hovered.bg_fill = pal.hover;
        s.visuals.widgets.active.bg_fill = pal.active;
        s.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        s.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
        s.visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);
        // Thin bars that float over the content and show on hover, like Chrome's.
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.animation_time = 0.12;
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, ui_font());
        s.text_styles.insert(egui::TextStyle::Button, ui_font());
        s.text_styles.insert(egui::TextStyle::Small, small_font());
    });
}
