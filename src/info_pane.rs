//! The 320 px info pane on the right, laid out like the real one (viewed
//! 2026-11-14): a round X at the top, the Bot's large face and name, Activity /
//! Library tabs, then "Suggested" (Create a routine), the Bot's routines,
//! "Computer" (Bot's computer) and "Voice chat" (Voice, Language). The gear
//! opens the Bot's own settings as a page inside the pane.

use crate::app::{BotApp, InfoPage, RoutineDraft};
use crate::character::Motion;
use crate::model::Repeat;
use crate::routines::{self, DAYS};
use crate::theme::*;
use crate::widgets::{self, Icon, Look};
use egui::epaint::CornerRadius;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};

const PAD: f32 = 16.0;
const FACE: f32 = 64.0;
const VOICE_LANGUAGES: [&str; 8] = ["Auto-detect", "English", "Deutsch", "Español", "Français", "Italiano", "Nederlands", "Português"];
const SPEEDS: [f32; 5] = [0.8, 1.0, 1.2, 1.5, 2.0];

pub fn show(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let pal = p();
    ui.interact(rect, ui.scope_id().with("info-bg"), Sense::click());
    ui.painter().rect_filled(rect, 0.0, pal.chrome);
    ui.painter().line_segment([pos2(rect.left() + 0.5, rect.top()), pos2(rect.left() + 0.5, rect.bottom())], Stroke::new(1.0, pal.border_soft));
    // The round X sits left of the window buttons, with a hairline between.
    let x_c = pos2(rect.right() - 178.0, rect.top() + 30.0);
    let r = Rect::from_center_size(x_c, vec2(36.0, 36.0));
    let resp = ui.interact(r, ui.scope_id().with("info-x"), Sense::click());
    ui.painter().circle_filled(x_c, 18.0, pal.elevated);
    ui.painter().circle_filled(x_c, 18.0, widgets::hover_fill(ui, &resp));
    ui.painter().circle_stroke(x_c, 17.5, Stroke::new(1.0, pal.border));
    widgets::draw_icon(ui.painter(), Icon::Close, x_c, pal.icon);
    if resp.clicked() {
        app.info_open = false;
    }
    ui.painter().line_segment([pos2(x_c.x + 30.0, rect.top() + 18.0), pos2(x_c.x + 30.0, rect.top() + 42.0)], Stroke::new(1.0, pal.border));
    let body = Rect::from_min_max(pos2(rect.left() + PAD, rect.top() + 56.0), pos2(rect.right() - PAD, rect.bottom() - PAD));
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical().id_salt("info-pane").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
        identity(app, ui);
        tabs(app, ui);
        match app.info_page {
            InfoPage::Library => library(app, ui),
            _ => activity(app, ui),
        }
    });
}

fn identity(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let bot = app.data.current_bot();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), FACE + 44.0), Sense::hover());
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    let c = pos2(r.center().x, r.top() + FACE / 2.0 + 6.0);
    let face_resp = ui.interact(Rect::from_center_size(c, vec2(FACE + 8.0, FACE + 8.0)), ui.scope_id().with("edit-avatar"), Sense::click()).on_hover_text("Edit Bot avatar");
    if face_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let motion = if app.working(bot.id).is_some() { Motion::Working } else { Motion::Idle };
    widgets::face(ui, c, FACE, Look::of(&bot), tex.as_ref(), motion);
    // Drop a PNG, JPG or SVG here to make it this Bot's face.
    app.face_drop = Some(Rect::from_center_size(c, vec2(FACE, FACE)));
    if face_resp.clicked() {
        app.edit_bot();
    }
    ui.painter().text(pos2(r.center().x, r.bottom() - 12.0), Align2::CENTER_CENTER, &bot.name, bold_font(17.0), pal.text);
    if !bot.title.is_empty() {
        let (t, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        ui.painter().text(t.center(), Align2::CENTER_CENTER, &bot.title, small_font(), pal.text3);
    }
    // Share this Bot's setup as a template, and keep it in (or out of) the side panel.
    let (id, hidden) = (bot.id, bot.hidden);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let w = 230.0_f32.min(ui.available_width());
        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
        if ui.small_button("Share as template").on_hover_text("Saves this Bot's job and look (never its memory or chats) to Downloads, for someone else to drop into Bot Chat").clicked() {
            app.share_bot(id);
        }
        if ui.small_button(if hidden { "Show in side panel" } else { "Hide" }).on_hover_text("Hidden Bots stay out of the side panel; find them with search").clicked() {
            if let Some(b) = app.data.bot_mut(id) {
                b.hidden = !hidden;
            }
            app.save();
        }
    });
}

fn tabs(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let labels = [("Activity", InfoPage::Activity), ("Library", InfoPage::Library)];
    let widths: Vec<f32> = labels.iter().map(|(l, _)| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_string(), ui_font(), pal.text)).size().x + 20.0).collect();
    let mut x = r.center().x - (widths.iter().sum::<f32>() + 4.0) / 2.0;
    for ((label, page), w) in labels.iter().zip(widths) {
        let tr = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(w, 26.0));
        let resp = ui.interact(tr, ui.scope_id().with(("info-tab", *label)), Sense::click());
        let on = app.info_page == *page;
        let fill = if on { pal.active } else { widgets::hover_fill(ui, &resp) };
        ui.painter().rect_filled(tr, CornerRadius::same(8), fill);
        ui.painter().text(tr.center(), Align2::CENTER_CENTER, *label, ui_font(), if on { pal.text } else { pal.text2 });
        if resp.clicked() {
            app.info_page = *page;
        }
        x += w + 4.0;
    }
    ui.add_space(6.0);
}

fn group(ui: &mut Ui, title: &str, right: Option<&str>) -> bool {
    let pal = p();
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y), title, small_font(), pal.text3);
    let Some(right) = right else { return false };
    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(right.to_string(), small_font(), pal.text3));
    let rr = Rect::from_min_size(pos2(r.right() - g.size().x - 8.0, r.center().y - g.size().y / 2.0), g.size());
    let resp = ui.interact(rr, ui.scope_id().with(("group-link", title)), Sense::click());
    ui.painter().galley(rr.min, g, if resp.hovered() { pal.text } else { pal.text3 });
    resp.clicked()
}

fn card_frame() -> egui::Frame {
    let pal = p();
    egui::Frame::NONE.fill(pal.elevated).stroke(Stroke::new(1.0, pal.border_soft)).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(12, 6))
}

fn activity(app: &mut BotApp, ui: &mut Ui) {
    if !app.data.suggestions_hidden && app.new_routine.is_none() {
        if group(ui, "Suggested", Some("Hide")) {
            app.data.suggestions_hidden = true;
            app.save();
        }
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if link_row(ui, Icon::Clock, "Create a routine", "suggest-routine") {
                app.new_routine = Some(RoutineDraft { what: String::new(), time: "09:00".into(), repeat: Repeat::Daily, error: None });
            }
        });
    }
    routines_list(app, ui);
    group(ui, "Computer", None);
    computer_card(app, ui);
    group(ui, "Voice chat", None);
    voice_card(app, ui);
}

/// A full-width row with an icon, a label and a chevron.
fn link_row(ui: &mut Ui, icon: Icon, label: &str, id: &str) -> bool {
    let pal = p();
    let (r, resp) = widgets::row(ui, false, 38.0, id);
    widgets::draw_icon(ui.painter(), icon, pos2(r.left() + 12.0, r.center().y), pal.icon2);
    widgets::text_left(ui.painter(), pos2(r.left() + 30.0, r.center().y), label, ui_font(), pal.text);
    widgets::draw_icon(ui.painter(), Icon::ChevronRight, pos2(r.right() - 10.0, r.center().y), pal.text3);
    resp.clicked()
}

fn routines_list(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let bot_id = app.data.current_bot().id;
    let list: Vec<usize> = (0..app.data.routines.len()).filter(|&i| app.data.routines[i].bot_id == bot_id).collect();
    if list.is_empty() && app.new_routine.is_none() {
        return;
    }
    if group(ui, "Routines", Some("New")) {
        app.new_routine = Some(RoutineDraft { what: String::new(), time: "09:00".into(), repeat: Repeat::Daily, error: None });
    }
    let mut changed = false;
    let mut remove = None;
    if !list.is_empty() {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for i in &list {
                let (row, resp) = widgets::row(ui, false, 46.0, ("routine", app.data.routines[*i].id));
                let rt = &mut app.data.routines[*i];
                widgets::draw_icon(ui.painter(), Icon::Clock, pos2(row.left() + 12.0, row.center().y), pal.icon2);
                let what = ui.ctx().fonts_mut(|f| {
                    let mut job = egui::text::LayoutJob::simple_singleline(rt.what.clone(), ui_font(), pal.text);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(row.width() - 90.0);
                    f.layout_job(job)
                });
                ui.painter().galley(pos2(row.left() + 30.0, row.top() + 5.0), what, pal.text);
                widgets::text_left(ui.painter(), pos2(row.left() + 30.0, row.bottom() - 12.0), &routines::schedule_text(rt), small_font(), pal.text3);
                let toggle_rect = Rect::from_center_size(pos2(row.right() - 22.0, row.center().y), vec2(34.0, 20.0));
                let mut child = ui.new_child(UiBuilder::new().max_rect(toggle_rect));
                changed |= widgets::toggle(&mut child, &mut rt.enabled).changed();
                let id = rt.id;
                resp.context_menu(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Delete").color(pal.danger))).clicked() {
                        remove = Some(id);
                        ui.close();
                    }
                });
            }
        });
    }
    if let Some(id) = remove {
        app.data.routines.retain(|r| r.id != id);
        changed = true;
    }
    if changed {
        app.save();
    }
    new_routine_form(app, ui);
}

fn new_routine_form(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(d) = app.new_routine.as_mut() else { return };
    let mut add = false;
    let mut cancel = false;
    card_frame().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new("New routine").font(bold_font(14.0)));
        ui.add(egui::TextEdit::singleline(&mut d.what).hint_text("What should the Bot do?").desired_width(f32::INFINITY));
        let kind = match d.repeat {
            Repeat::Daily => "Every day",
            Repeat::Weekdays => "Weekdays",
            Repeat::Weekly(_) => "Every week",
            Repeat::Once(_) => "Once",
            Repeat::Hourly => "Every hour",
            Repeat::Watch(_) => "When something changes",
        };
        ui.horizontal(|ui| {
            widgets::dropdown(ui, "routine-repeat", kind, |ui| {
                ui.selectable_value(&mut d.repeat, Repeat::Daily, "Every day");
                ui.selectable_value(&mut d.repeat, Repeat::Weekdays, "Weekdays");
                if ui.selectable_label(matches!(d.repeat, Repeat::Weekly(_)), "Every week").clicked() {
                    d.repeat = Repeat::Weekly(0);
                }
                if ui.selectable_label(matches!(d.repeat, Repeat::Once(_)), "Once").clicked() {
                    d.repeat = Repeat::Once(routines::now_local().format("%Y-%m-%d").to_string());
                }
                ui.selectable_value(&mut d.repeat, Repeat::Hourly, "Every hour");
            });
            ui.label(egui::RichText::new("at").color(pal.text3));
            ui.add(egui::TextEdit::singleline(&mut d.time).desired_width(52.0));
        });
        match &mut d.repeat {
            Repeat::Weekly(day) => {
                widgets::dropdown(ui, "routine-day", DAYS[*day as usize % 7], |ui| {
                    for (k, name) in DAYS.iter().enumerate() {
                        ui.selectable_value(day, k as u8, *name);
                    }
                });
            }
            Repeat::Once(date) => {
                ui.add(egui::TextEdit::singleline(date).hint_text("2026-12-24").desired_width(110.0));
            }
            _ => {}
        }
        if let Some(e) = &d.error {
            ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                add = ui.button("Create").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
    });
    if cancel {
        app.new_routine = None;
    } else if add {
        app.add_routine();
    }
}

/// The newest picture of the Bot's computer, drawn into `r` (false if there isn't one yet).
pub fn live_thumb(ui: &Ui, r: Rect) -> bool {
    static TEX: std::sync::Mutex<Option<(std::time::Instant, egui::TextureHandle)>> = std::sync::Mutex::new(None);
    let Some((when, png)) = crate::botpc::last_picture() else { return false };
    let Ok(mut cache) = TEX.lock() else { return false };
    if cache.as_ref().map(|c| c.0) != Some(when) {
        let Ok(img) = image::load_from_memory(&png) else { return false };
        let rgba = img.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
        *cache = Some((when, ui.ctx().load_texture("bot-computer", ci, egui::TextureOptions::LINEAR)));
    }
    let Some((_, tex)) = cache.as_ref() else { return false };
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().add(egui::epaint::RectShape::filled(r, CornerRadius::same(6), Color32::WHITE).with_texture(tex.id(), uv));
    true
}

/// "Bot's computer", the way Grok shows it: a quiet row with a small live picture, Asleep or
/// Working. Clicking opens a bigger view.
fn computer_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let resp = ui.interact(r, ui.scope_id().with("computer-card"), Sense::click());
    ui.painter().rect_filled(r, CornerRadius::same(12), pal.elevated);
    ui.painter().rect_filled(r, CornerRadius::same(12), widgets::hover_fill(ui, &resp));
    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, pal.border_soft), StrokeKind::Inside);
    widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y - 9.0), "Bot's computer", ui_font(), pal.text);
    let awake = crate::botpc::awake();
    widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y + 9.0), if awake { "Working" } else { "Asleep" }, small_font(), if awake { pal.text2 } else { pal.text3 });
    let thumb = Rect::from_min_size(pos2(r.right() - 76.0, r.top() + 10.0), vec2(64.0, 42.0));
    if !(awake && live_thumb(ui, thumb)) {
        sleeping_thumb(ui, thumb);
    }
    if awake {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
    if resp.clicked() {
        app.computer_view = true;
    }
}

/// A grey thumbnail with a sleeping cloud, like the real "Asleep" picture.
pub fn sleeping_thumb(ui: &Ui, r: Rect) {
    let pal = p();
    ui.painter().rect_filled(r, CornerRadius::same(6), if pal.dark { Color32::from_gray(0x3a) } else { Color32::from_gray(0xd9) });
    let c = r.center() + vec2(0.0, 3.0);
    let cloud = Color32::from_gray(if pal.dark { 0x6a } else { 0x9a });
    for (dx, dy, rad) in [(-8.0, 2.0, 6.0), (0.0, -2.0, 8.0), (8.0, 2.0, 6.0)] {
        ui.painter().circle_filled(c + vec2(dx, dy), rad, cloud);
    }
    ui.painter().rect_filled(Rect::from_center_size(c + vec2(0.0, 4.0), vec2(22.0, 8.0)), CornerRadius::same(3), cloud);
    for dx in [-3.5, 3.5] {
        ui.painter().line_segment([c + vec2(dx - 1.5, 0.0), c + vec2(dx + 1.5, 0.0)], Stroke::new(1.2, Color32::from_gray(0x40)));
    }
    ui.painter().text(r.right_top() + vec2(-8.0, 8.0), Align2::CENTER_CENTER, "z", small_font(), cloud);
}

fn voice_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    app.ensure_devices(ui);
    let voices = app.devices.as_ref().map(|d| d.0.clone()).unwrap_or_default();
    let mut changed = false;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let v = &mut app.data.voice;
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.label(egui::RichText::new("Voice").font(ui_font()).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let short = |name: &str| name.replace("Microsoft ", "").replace(" Desktop", "");
                let current = if v.voice.is_empty() { voices.first().cloned().unwrap_or_default() } else { v.voice.clone() };
                let shown = format!("{} {:.1}x", short(&current), v.speed).trim().to_string();
                widgets::dropdown(ui, "voice-pick", shown, |ui| {
                    for name in &voices {
                        changed |= ui.selectable_value(&mut v.voice, name.clone(), short(name)).changed();
                    }
                    ui.separator();
                    for s in SPEEDS {
                        changed |= ui.selectable_value(&mut v.speed, s, format!("Speed {s:.1}x")).changed();
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.label(egui::RichText::new("Language").font(ui_font()).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::dropdown(ui, "voice-lang", v.language.clone(), |ui| {
                    for l in VOICE_LANGUAGES {
                        changed |= ui.selectable_value(&mut v.language, l.to_string(), l).changed();
                    }
                });
            });
        });
    });
    if changed {
        app.save();
    }
}

/// Pictures and files shared in this Bot's chats.
fn library(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let bot_id = app.data.current_bot().id;
    let files: Vec<crate::model::Attachment> =
        app.data.chats.iter().filter(|c| c.bot_id == bot_id).flat_map(|c| c.messages.iter().flat_map(|m| m.attachments.iter().cloned())).collect();
    if files.is_empty() {
        ui.add_space(20.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Pictures and files you share appear here.", small_font(), pal.text3);
        return;
    }
    let cell = (ui.available_width() - 16.0) / 3.0;
    for chunk in files.chunks(3) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell), Sense::hover());
        for (k, a) in chunk.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left() + k as f32 * (cell + 8.0), row.top()), vec2(cell, cell));
            let resp = ui.interact(r, ui.scope_id().with(("lib", &a.path)), Sense::click()).on_hover_text(&a.name);
            match a.image.then(|| app.images.get(ui.ctx(), &a.path)).flatten() {
                Some((tex, _)) => {
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().add(egui::epaint::RectShape::filled(r, CornerRadius::same(10), Color32::WHITE).with_texture(tex.id(), uv));
                }
                None => {
                    ui.painter().rect_filled(r, CornerRadius::same(10), pal.hover);
                    widgets::draw_icon(ui.painter(), Icon::File, r.center() - vec2(0.0, 8.0), pal.icon2);
                    let name: String = a.name.chars().take(14).collect();
                    ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, name, small_font(), pal.text2);
                }
            }
            if resp.clicked() {
                let _ = std::process::Command::new("explorer").arg(&a.path).spawn();
            }
        }
        ui.add_space(8.0);
    }
}
