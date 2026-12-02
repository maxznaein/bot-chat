//! Things drawn on top: window buttons and edges, menus, and the dialogs
//! (new Bot, new section, sign in, import memory, vault item, confirmations,
//! the Bot's computer view and the file-drop overlay).

use crate::app::{BotApp, Confirm, Menu, SettingsTab};
use crate::images::PickFor;
use crate::model::{VaultItem, VaultKind};
use crate::theme::*;
use crate::widgets::{self, Icon};
use egui::epaint::CornerRadius;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Order, Rect, ResizeDirection, Sense, Stroke, Ui, ViewportCommand};

/// Window buttons as measured on the real window: 45-46 × 50 px.
const CAPTION_W: f32 = 46.0;
const CAPTION_H: f32 = 50.0;
const EDGE: f32 = 5.0;
const CLOSE_RED: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
const MENU_W: f32 = 240.0;

pub fn caption_buttons(ui: &mut Ui, full: Rect) {
    let pal = p();
    // Measured on the original: the three buttons sit on a plain backing, so
    // messages sliding under the top bar never show through them.
    ui.painter().rect_filled(Rect::from_min_max(pos2(full.right() - CAPTION_W * 3.0, full.top()), pos2(full.right(), full.top() + CAPTION_H + 1.0)), 0.0, pal.chrome);
    for (i, icon) in [Icon::Minimise, Icon::Maximise, Icon::Close].iter().enumerate() {
        let left = full.right() - CAPTION_W * (3 - i) as f32;
        let r = Rect::from_min_size(pos2(left, full.top()), vec2(CAPTION_W, CAPTION_H));
        let resp = ui.interact(r, ui.scope_id().with(("caption", i)), Sense::click());
        let t = ui.ctx().animate_bool_with_time(resp.id.with("fade"), resp.hovered(), 0.12);
        let is_close = *icon == Icon::Close;
        if is_close {
            ui.painter().rect_filled(r, 0.0, CLOSE_RED.gamma_multiply(t));
        } else {
            ui.painter().rect_filled(r, 0.0, widgets::hover_fill(ui, &resp));
        }
        let color = if is_close && t > 0.5 { Color32::WHITE } else { pal.text };
        widgets::draw_icon(ui.painter(), *icon, pos2(r.center().x, full.top() + 25.0), color);
        if resp.clicked() {
            match icon {
                Icon::Minimise => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                Icon::Maximise => {
                    let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max));
                }
                _ => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
}

/// While Settings dims the app, the real window buttons stay white and usable:
/// redraw them above the dim.
pub fn caption_over_dim(app: &BotApp, ui: &mut Ui, full: Rect) {
    if app.settings.is_none() {
        return;
    }
    let r = Rect::from_min_max(pos2(full.right() - CAPTION_W * 3.0, full.top()), pos2(full.right(), full.top() + CAPTION_H));
    egui::Area::new(Id::unique("caption-over-dim")).order(Order::Tooltip).fixed_pos(r.min).show(ui.ctx(), |ui| {
        ui.painter().rect_filled(r, 0.0, p().chrome);
        let (_, _) = ui.allocate_exact_size(r.size(), Sense::hover());
        caption_buttons(ui, full);
    });
}

/// The 1 px window border (not drawn when maximised).
pub fn window_border(ui: &mut Ui, full: Rect) {
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    ui.painter().rect_stroke(full, 0.0, Stroke::new(1.0, p().border), egui::StrokeKind::Inside);
}

/// Lets the window be resized from its edges (it draws its own title area).
pub fn window_resize_edges(ui: &mut Ui, full: Rect) {
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else { return };
    let (l, r) = (pos.x - full.left() < EDGE, full.right() - pos.x < EDGE);
    let (t, b) = (pos.y - full.top() < EDGE, full.bottom() - pos.y < EDGE);
    let dir = match (l, r, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return,
    };
    let cursor = match dir {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

fn menu_frame() -> egui::Frame {
    let pal = p();
    egui::Frame::NONE
        .fill(pal.elevated)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0, pal.border))
        .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if pal.dark { 0 } else { 26 }) })
        .inner_margin(egui::Margin::same(6))
}

/// A 30 px menu row with an icon (the original's --sand-menu-row-height).
fn menu_row(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    let pal = p();
    let (r, resp) = widgets::row(ui, false, 32.0, label);
    widgets::draw_icon(ui.painter(), icon, pos2(r.left() + 16.0, r.center().y), pal.icon2);
    widgets::text_left(ui.painter(), pos2(r.left() + 30.0, r.center().y), label, ui_font(), pal.text);
    resp.clicked()
}

/// Is the pointer on the Skills list (or the few pixels between it and the
/// menu)? Decided from where the pointer is, not from which layer is on top.
pub fn on_skills_list(pointer: egui::Pos2, list: Rect) -> bool {
    list.is_positive() && list.expand(6.0).contains(pointer)
}

pub fn menus(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    if app.menu == Menu::None {
        return;
    }
    let anchor = app.menu_anchor;
    // Measured on the original: the + menu is 200 wide and lines up with the
    // message box's left edge; the account menu is 240 wide, 8 px left of the avatar.
    let menu_w = if app.menu == Menu::Plus && app.control.is_none() { 200.0 } else { MENU_W };
    let pos = pos2(anchor.left() - 9.0, anchor.top() - 8.0);
    // The Skills row, and whether the pointer is on it (its list opens beside the menu).
    let mut skills_row: Option<(Rect, bool)> = None;
    let mut skills_clicked = false;
    let area = egui::Area::new(Id::unique("menu"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos.clamp(full.min + vec2(4.0, 0.0), full.max - vec2(menu_w, 0.0)))
        .show(ui.ctx(), |ui| {
            menu_frame().show(ui, |ui| {
                ui.set_width(menu_w - 12.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                match app.menu {
                    Menu::Plus => {
                        if menu_row(ui, Icon::Paperclip, "Attach files") {
                            app.pick_files(ui, PickFor::Message);
                        }
                        // (No AI switch here any more: Bot Chat picks Claude or Gemini for
                        // each task itself, and ChatGPT does the talking on calls.)
                        // Skills: point at it and your skills come up beside the menu.
                        let (r, resp) = widgets::row(ui, false, 32.0, "menu-skills");
                        widgets::draw_icon(ui.painter(), Icon::Book, pos2(r.left() + 16.0, r.center().y), p().icon2);
                        widgets::text_left(ui.painter(), pos2(r.left() + 30.0, r.center().y), "Skills", ui_font(), p().text);
                        widgets::draw_icon(ui.painter(), Icon::ChevronRight, pos2(r.right() - 12.0, r.center().y), p().text3);
                        skills_clicked = resp.clicked();
                        skills_row = Some((r, resp.hovered() || resp.clicked()));
                        if menu_row(ui, Icon::RecordDot, "Teach a task") {
                            app.menu = Menu::None;
                            app.notify_inline(ui, "Teaching a task by recording your screen isn't available in this version.", None);
                        }
                        // Off by default; on only by choosing it here (and confirming).
                        let on = app.control.is_some();
                        if menu_row(ui, Icon::Monitor, if on { "Stop controlling this PC" } else { "Control this PC" }) {
                            app.menu = Menu::None;
                            if on {
                                app.control_off();
                            } else {
                                app.control_confirm = Some(crate::control::Mode::from_key(&app.data.settings.control_mode));
                            }
                        }
                    }
                    Menu::Account => account_menu(app, ui),
                    Menu::None => {}
                }
            });
        });
    let mut sub_rect = Rect::NOTHING;
    if let Some((row, over)) = skills_row {
        let pal = p();
        let open_id = Id::unique("skills-submenu-seen");
        let now = ui.input(|i| i.time);
        let last = ui.ctx().data_mut(|d| d.get_temp::<f64>(open_id).unwrap_or(f64::NEG_INFINITY));
        if over {
            ui.ctx().data_mut(|d| d.insert_temp(open_id, now));
        }
        // Stays up while the pointer is on the row or the list (and for a moment in between).
        // A click on the row pins the list open until the menu closes (for trackpads and touch).
        let pin_id = Id::unique("skills-submenu-pinned");
        if skills_clicked {
            ui.ctx().data_mut(|d| d.insert_temp(pin_id, true));
        }
        let pinned = ui.ctx().data_mut(|d| d.get_temp::<bool>(pin_id).unwrap_or(false));
        if over || pinned || now - last < 0.6 {
            let skills = crate::skills::load();
            let mut picked: Option<crate::skills::Skill> = None;
            let mut manage = false;
            let mut stop = false;
            let in_use = app.data.chat(app.data.current_chat).map(|c| c.skill.clone()).unwrap_or_default();
            let at = pos2(area.response.rect.right() + 2.0, (row.bottom() + 9.0).min(full.bottom() - 4.0));
            let sub = egui::Area::new(Id::unique("skills-submenu")).order(Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(at).show(ui.ctx(), |ui| {
                menu_frame().show(ui, |ui| {
                    ui.set_width(238.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if skills.is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                        widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y - 9.0), "No skills yet.", ui_font(), pal.text2);
                        widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y + 9.0), "Drop a skill file into the chat to add one.", small_font(), pal.text3);
                    }
                    if !in_use.is_empty() && menu_row(ui, Icon::Close, &format!("Stop using {in_use}")) {
                        stop = true;
                    }
                    egui::ScrollArea::vertical().id_salt("skills-submenu-list").max_height(304.0).show(ui, |ui| {
                        for s in &skills {
                            let (r, resp) = widgets::row(ui, false, 32.0, ("menu-skill", &s.name));
                            let mut job = egui::text::LayoutJob::simple_singleline(s.name.clone(), ui_font(), if s.on { pal.text } else { pal.text3 });
                            job.wrap = egui::text::TextWrapping { max_width: r.width() - 44.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                            let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                            ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, pal.text);
                            if s.name.eq_ignore_ascii_case(&in_use) {
                                ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, "in use", small_font(), pal.accent);
                            } else if !s.on {
                                ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, "off", small_font(), pal.text3);
                            }
                            let resp = resp.on_hover_text(s.description.chars().take(220).collect::<String>());
                            if resp.clicked() {
                                picked = Some(s.clone());
                            }
                        }
                    });
                    ui.add_space(2.0);
                    if menu_row(ui, Icon::Gear, "Manage skills…") {
                        manage = true;
                    }
                });
            });
            sub_rect = sub.response.rect;
            // Where the pointer really is (asking this panel would say "not here": the list covers it).
            if ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| on_skills_list(p, sub_rect)) {
                ui.ctx().data_mut(|d| d.insert_temp(open_id, now));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
            if stop {
                app.menu = Menu::None;
                app.use_skill("");
            } else if let Some(s) = picked {
                // Choosing a skill puts it in use in this chat straight away (and switches it on).
                if !s.on {
                    crate::skills::set_on(&s, true);
                }
                app.menu = Menu::None;
                app.use_skill(&s.name);
                app.focus_composer = true;
            } else if manage {
                app.menu = Menu::None;
                app.connect = Some(crate::connect::State { query: String::new(), chip: 2 });
            }
        }
    }
    let clicked_outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p) && !sub_rect.contains(p));
    if clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.menu = Menu::None;
    }
    if app.menu == Menu::None {
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("skills-submenu-pinned"), false));
    }
}

/// The account menu, as in the real app: plan usage, mobile, Support, Settings,
/// then Add account and Log out.
fn account_menu(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let used = crate::settings_view::weekly_percent(app);
    let (r, resp) = widgets::row(ui, false, 32.0, "menu-plan");
    widgets::draw_icon(ui.painter(), Icon::Gauge, pos2(r.left() + 16.0, r.center().y), pal.icon2);
    widgets::text_left(ui.painter(), pos2(r.left() + 34.0, r.center().y), "Free", ui_font(), pal.text);
    ui.painter().text(pos2(r.right() - 26.0, r.center().y), Align2::RIGHT_CENTER, format!("{used}% used"), small_font(), pal.text3);
    widgets::draw_icon(ui.painter(), Icon::ChevronRight, pos2(r.right() - 12.0, r.center().y), pal.text3);
    if resp.clicked() {
        app.open_settings(ui, SettingsTab::Usage, Some("Weekly usage"));
    }
    if menu_row(ui, Icon::PersonPlus, "Invite a teammate") {
        app.menu = Menu::None;
        ui.ctx().data_mut(|d| d.insert_temp(Id::new("invite-open"), true));
    }
    if menu_row(ui, Icon::Phone, "Get Bot Chat for mobile") {
        app.menu = Menu::None;
        app.notify_inline(ui, "Bot Chat for phones isn't available yet.", None);
    }
    let (r, support) = widgets::row(ui, false, 32.0, "menu-support");
    widgets::draw_icon(ui.painter(), Icon::Book, pos2(r.left() + 16.0, r.center().y), pal.icon2);
    widgets::text_left(ui.painter(), pos2(r.left() + 34.0, r.center().y), "Support", ui_font(), pal.text);
    widgets::draw_icon(ui.painter(), Icon::ChevronRight, pos2(r.right() - 12.0, r.center().y), pal.text3);
    egui::Popup::menu(&support).show(|ui| {
        if ui.button("Keyboard shortcuts").clicked() {
            app.notify_inline(ui, "Ctrl+N new Bot · Ctrl+B side panel · Ctrl+I message box · Ctrl+D dictate · Ctrl+, Settings · Ctrl+Shift+I Bot info", None);
            ui.close();
        }
        if ui.button(format!("About Bot Chat {}", env!("CARGO_PKG_VERSION"))).clicked() {
            ui.close();
        }
    });
    if menu_row(ui, Icon::Gear, "Settings") {
        app.open_settings(ui, SettingsTab::General, None);
    }
    ui.separator();
    if menu_row(ui, Icon::PersonPlus, "Add account") {
        app.menu = Menu::None;
        app.sign_in = Some(crate::app::SignInDraft::default());
    }
    if menu_row(ui, Icon::LogOut, "Log out") {
        app.menu = Menu::None;
        app.confirm = Some(Confirm::SignOut);
    }
}

/// While files are dragged over the window, say they'll be attached (estimated look).
pub fn drop_hint(app: &BotApp, ui: &mut Ui, full: Rect) {
    if ui.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let pal = p();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("drop")));
    let at = ui.input(|i| i.pointer.latest_pos());
    let over_face = app.info_open && matches!((app.face_drop, at), (Some(r), Some(p)) if r.expand(24.0).contains(p));
    if app.new_bot.is_some() || over_face {
        // Over a face: ring it and say what happens.
        let r = if app.new_bot.is_some() { app.preview_drop } else { app.face_drop };
        if let Some(r) = r {
            painter.circle_stroke(r.center(), r.width().max(r.height()) / 2.0 + 10.0, Stroke::new(2.0, pal.accent));
            painter.text(pos2(r.center().x, r.bottom() + 22.0), Align2::CENTER_CENTER, "Drop a picture to use it as this Bot's face", egui::FontId::proportional(13.0), pal.accent);
        }
        return;
    }
    painter.rect_filled(full, 0.0, pal.chrome.gamma_multiply(0.9));
    painter.text(full.center(), Align2::CENTER_CENTER, "Drop files to add them to your message", egui::FontId::proportional(17.0), pal.text);
}

/// While Control this PC is on: a coloured border round the window, a banner
/// with a big Stop button, and the Approve / Deny card for risky actions.
pub fn control_frame(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    let Some(c) = app.control.as_ref() else { return };
    let orange = Color32::from_rgb(0xfd, 0x69, 0x0f);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("control-border")));
    painter.rect_stroke(full.shrink(2.0), CornerRadius::same(8), Stroke::new(4.0, orange), egui::StrokeKind::Inside);
    let running = c.running();
    let progress = if running && c.step > 0 { format!(" · step {} of {}", c.step, crate::control::MAX_STEPS) } else if running { " · working…".to_string() } else { String::new() };
    let label = format!("Controlling this PC · {}{progress}", c.mode.label());
    let asking = c.asking.as_ref().map(|(t, _)| t.clone());
    // What it's doing this moment, in a line under the title (cut to fit).
    let doing: String = if running { c.doing.chars().take(110).collect() } else { String::new() };
    let mut stop = false;
    let mut answer = None;
    let w = 560.0f32.min(full.width() - 40.0);
    egui::Area::new(Id::unique("control-banner")).order(Order::Foreground).fixed_pos(pos2(full.center().x - w / 2.0, full.top() + 54.0)).show(ui.ctx(), |ui| {
        egui::Frame::NONE.fill(orange).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::symmetric(14, 10)).shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(40) }).show(ui, |ui| {
            ui.set_width(w - 28.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).color(Color32::WHITE).font(bold_font(14.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = egui::Button::new(egui::RichText::new("Stop").color(orange).font(bold_font(16.0))).fill(Color32::WHITE).corner_radius(CornerRadius::same(18)).min_size(vec2(96.0, 36.0));
                    stop = ui.add(b).on_hover_text("Stop controlling this PC (Esc)").clicked();
                });
            });
            if !doing.is_empty() {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(format!("Now: {doing}")).color(Color32::WHITE).font(ui_font()));
            }
            if let Some(t) = &asking {
                ui.add_space(8.0);
                egui::Frame::NONE.fill(Color32::WHITE).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                    ui.set_width(w - 52.0);
                    ui.label(egui::RichText::new("Allow this action?").font(bold_font(14.0)).color(Color32::from_rgb(0x1c, 0x1c, 0x1c)));
                    ui.label(egui::RichText::new(t).font(ui_font()).color(Color32::from_rgb(0x3a, 0x3a, 0x3a)));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Approve", false) {
                            answer = Some(true);
                        }
                        if secondary_button(ui, "Deny") {
                            answer = Some(false);
                        }
                    });
                });
            }
        });
    });
    if let Some(a) = answer {
        app.control_answer(a);
    }
    if stop {
        app.control_off();
    }
}

/// The one-time "Claude API key" entry: masked field and Save.
fn key_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(d) = app.key_prompt.as_mut() else { return };
    let mut save = false;
    let mut later = false;
    let modal = egui::Modal::new(Id::unique("claude-key")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(400.0);
        title(ui, "API key");
        let note = if d.rejected {
            "Claude didn't accept the saved key. Paste a working key to keep getting replies."
        } else {
            "Paste your API key once. It's kept in Windows Credential Manager on this PC, so you won't be asked again."
        };
        ui.label(egui::RichText::new(note).font(ui_font()).color(pal.text2));
        ui.add_space(10.0);
        let edit = ui.add(egui::TextEdit::singleline(&mut d.key).password(true).hint_text("sk-…").font(ui_font()).margin(egui::Margin::symmetric(10, 7)).desired_width(f32::INFINITY));
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            save = true;
        }
        if let Some(e) = &d.error {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
        }
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            save |= primary_button(ui, "Save", false);
            later = secondary_button(ui, "Later");
        });
    });
    if modal.should_close() {
        later = true;
    }
    if save {
        if let Err(e) = app.save_key(ui) {
            if let Some(d) = app.key_prompt.as_mut() {
                d.error = Some(e);
            }
        }
    } else if later {
        app.key_prompt = None;
    }
}

/// "Control this PC": what it can do, the allowlist choice, Turn on / Cancel.
fn control_confirm_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(mut allow) = app.control_confirm else { return };
    let mut on = false;
    let mut cancel = false;
    let mut choose = false;
    // The apps switched on in Settings > Computer (read in the background).
    let reading = crate::control_policy::installed_apps().is_none();
    let apps = app.control_apps();
    if reading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    let modal = egui::Modal::new(Id::unique("control-confirm")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        title(ui, "Control this PC?");
        for line in [
            "Claude will see your screen (screenshots of this PC) and can move the mouse, click and type, one step at a time, for what you ask in this chat.",
            "Every action is written in the chat. A coloured border and a Stop button stay on screen; Esc also stops it.",
            "It stays on only until you stop it or close Bot Chat. It never runs by itself or on a schedule.",
        ] {
            ui.label(egui::RichText::new(line).font(ui_font()).color(pal.text2));
            ui.add_space(6.0);
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Apps it may open").font(small_font()).color(pal.text3));
        let line = if reading {
            "Looking for your apps…".to_string()
        } else if apps.is_empty() {
            "None yet, so it can only look at the screen. Choose the apps your Bots may use first.".to_string()
        } else {
            format!("{}.", crate::control::app_list_short(&apps, 6))
        };
        ui.label(egui::RichText::new(line).font(ui_font()).color(pal.text));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("How careful").font(small_font()).color(pal.text3));
        use crate::control::Mode;
        ui.radio_value(&mut allow, Mode::LookOnly, "Look only: open those apps, look and take screenshots; no clicks or typing");
        ui.radio_value(&mut allow, Mode::AskRisky, "Ask before risky actions: works in those apps; asks before other apps, closing windows, passwords, and anything that sends, deletes or buys");
        ui.radio_value(&mut allow, Mode::AskAll, "Ask before every action: asks before each click, key press and piece of typing");
        ui.radio_value(&mut allow, Mode::DontAsk, "Don't ask: works in those apps without ever asking you, and can't touch anything else");
        if allow == Mode::DontAsk {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("With Don't ask, the Bot can send, delete, close things and press buy or pay buttons in those apps on its own. Stay nearby: Stop or Esc ends it at once.").font(small_font()).color(pal.danger));
        }
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            on = primary_button(ui, "Turn on", false);
            cancel = secondary_button(ui, "Cancel");
            choose = secondary_button(ui, "Choose apps…");
        });
    });
    if modal.should_close() {
        cancel = true;
    }
    if choose {
        app.control_confirm = None;
        app.open_settings(ui, crate::app::SettingsTab::Computer, Some("Apps your Bots may use"));
    } else if on {
        app.control_on(allow);
    } else if cancel {
        app.control_confirm = None;
    } else {
        app.control_confirm = Some(allow);
    }
}

/// A small grey pill button (Surprise me, Add picture).
fn small_pill(ui: &mut Ui, label: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(label).font(small_font())).fill(p().hover).stroke(Stroke::NONE).corner_radius(CornerRadius::same(14)).min_size(vec2(104.0, 28.0));
    ui.add(b)
}

/// A bigger view of the Bot's computer: its live picture while it works, quiet otherwise.
pub fn computer_view(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    // The window eases open (fades in over a fifth of a second) each time, rather than appearing at once.
    let opened = ui.ctx().animate_bool_with_time_and_easing(Id::new("computer-open"), app.computer_view, 0.22, egui::emath::easing::cubic_out);
    if !app.computer_view {
        return;
    }
    let pal = p();
    // While someone is watching, the picture is kept fresh (only if the Bot's browser is open).
    static LAST_REFRESH: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if crate::botpc::running() {
        if let Ok(mut l) = LAST_REFRESH.lock() {
            if l.is_none_or(|t| t.elapsed().as_millis() > 1200) {
                *l = Some(std::time::Instant::now());
                std::thread::spawn(crate::botpc::refresh_picture);
            }
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(600));
    }
    let modal = egui::Modal::new(Id::unique("computer-view")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(40)).show(ui.ctx(), |ui| {
        let w = (full.width() - 240.0).clamp(340.0, 760.0);
        ui.set_width(w);
        ui.set_opacity(0.2 + 0.8 * opened);
        title(ui, "Bot's computer");
        // Take over: your clicks and typing go to the Bot's own browser (to sign in to a site, say).
        let (take_id, typed_id) = (Id::new("bc-take-over"), Id::new("bc-take-typed"));
        let mut taking: bool = ui.data(|d| d.get_temp(take_id)).unwrap_or(false);
        let mut typed: String = ui.data(|d| d.get_temp(typed_id)).unwrap_or_default();
        let (r, resp) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), if taking { Sense::click() } else { Sense::hover() });
        let live = crate::info_pane::live_thumb(ui, r);
        if !live {
            crate::info_pane::sleeping_thumb(ui, r);
        }
        if taking {
            ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
            if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                let x = ((at.x - r.left()) / r.width() * crate::botpc::W as f32).round();
                let y = ((at.y - r.top()) / r.height() * crate::botpc::H as f32).round();
                std::thread::spawn(move || {
                    let _ = crate::botpc::act("click", &serde_json::json!({ "coordinate": [x, y] }));
                    crate::botpc::refresh_picture();
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut typed).password(true).hint_text("Click a box above, then type here and press Enter").desired_width(w - 110.0));
                let send = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (secondary_button(ui, "Type it") || send) && !typed.is_empty() {
                    // Typed straight into the page; never saved or shown to the Bots.
                    let text = format!("{}\n", std::mem::take(&mut typed));
                    std::thread::spawn(move || {
                        let _ = crate::botpc::act("type", &serde_json::json!({ "text": text }));
                        crate::botpc::refresh_picture();
                    });
                }
            });
        }
        ui.add_space(8.0);
        let note = if taking { "You're in control: click on the page, and type in the box (it's hidden like a password and never saved). Press Give back when you're done." } else if crate::botpc::awake() { "Working. This is the Bot's own hidden browser; your screen, mouse and keyboard aren't touched." } else if live { "Asleep. This was the last thing it looked at." } else { "Asleep. Ask a Bot to do something on the web and you can watch it here." };
        ui.label(egui::RichText::new(note).color(pal.text2));
        ui.add_space(10.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if secondary_button(ui, "Close") {
                app.computer_view = false;
                taking = false;
            }
            if secondary_button(ui, if taking { "Give back" } else { "Take over" }) {
                taking = !taking;
                typed.clear();
            }
        });
        ui.data_mut(|d| {
            d.insert_temp(take_id, taking);
            d.insert_temp(typed_id, typed);
        });
    });
    if modal.should_close() {
        app.computer_view = false;
    }
}

fn dialog_frame() -> egui::Frame {
    let pal = p();
    egui::Frame::NONE
        .fill(pal.elevated)
        .corner_radius(CornerRadius::same(14))
        .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }) })
        .inner_margin(egui::Margin::same(22))
}

fn primary_button(ui: &mut Ui, label: &str, danger: bool) -> bool {
    let pal = p();
    let fill = if danger { pal.danger } else { pal.base };
    let text = if danger { Color32::WHITE } else { pal.on_primary };
    let b = egui::Button::new(egui::RichText::new(label).color(text).font(ui_font())).fill(fill).corner_radius(CornerRadius::same(16)).min_size(vec2(80.0, 32.0));
    ui.add(b).clicked()
}

fn secondary_button(ui: &mut Ui, label: &str) -> bool {
    let b = egui::Button::new(egui::RichText::new(label).font(ui_font())).fill(p().hover).stroke(Stroke::NONE).corner_radius(CornerRadius::same(16)).min_size(vec2(80.0, 32.0));
    ui.add(b).clicked()
}

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str, password: bool) {
    ui.label(egui::RichText::new(label).font(small_font()).color(p().text3));
    ui.add(egui::TextEdit::singleline(value).password(password).hint_text(hint).font(ui_font()).margin(egui::Margin::symmetric(10, 7)).desired_width(f32::INFINITY));
    ui.add_space(4.0);
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(bold_font(17.0)).color(p().text));
    ui.add_space(10.0);
}

pub fn dialogs(app: &mut BotApp, ui: &mut Ui) {
    update_bar(ui);
    if app.new_bot.is_some() {
        new_bot_dialog(app, ui);
    }
    if app.new_section_name.is_some() {
        section_dialog(app, ui);
    }
    if app.sign_in.is_some() {
        sign_in_dialog(app, ui);
    }
    if app.key_prompt.is_some() {
        key_dialog(app, ui);
    }
    if app.control_confirm.is_some() {
        control_confirm_dialog(app, ui);
    }
    if app.import_memory.is_some() {
        import_dialog(app, ui);
    }
    if app.vault_draft.is_some() {
        vault_dialog(app, ui);
    }
    if app.confirm.is_some() {
        confirm_dialog(app, ui);
    }
}

/// "Create New Bot" (and the same editor for an existing Bot): a large live
/// preview, a centred name field, 13 character shapes in the chosen colour and
/// 11 colour dots; Create stays grey until there's a name.
fn new_bot_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let picture = app.new_bot.as_ref().and_then(|d| d.picture.clone());
    let tex = app.images.texture(ui.ctx(), picture.as_deref());
    let Some(draft) = app.new_bot.as_mut() else { return };
    let editing = draft.editing.is_some();
    let mut create = false;
    let mut cancel = false;
    let mut pick = false;
    let mut preview_at = None;
    let frame = egui::Frame::NONE.fill(pal.elevated).corner_radius(CornerRadius::same(16)).shadow(egui::Shadow {
        offset: [0, 8],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }),
    });
    let modal = egui::Modal::new(Id::unique("new-bot")).frame(frame).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let (head, _) = ui.allocate_exact_size(vec2(440.0, 56.0), Sense::hover());
        ui.painter().text(pos2(head.left() + 22.0, head.center().y), Align2::LEFT_CENTER, if editing { "Edit Bot" } else { "Create New Bot" }, bold_font(16.0), pal.text);
        if widgets::icon_button(ui, pos2(head.right() - 26.0, head.center().y), Icon::Close, "Close dialog", "new-bot-x").clicked() {
            cancel = true;
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal.border_soft));
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            let (prev, _) = ui.allocate_exact_size(vec2(396.0, 124.0), Sense::hover());
            let look = widgets::Look { shape: draft.shape, tint: draft.tint, seed: 3 };
            widgets::face(ui, prev.center(), 110.0, look, tex.as_ref(), crate::character::Motion::Front);
            preview_at = Some(Rect::from_center_size(prev.center(), vec2(110.0, 110.0)));
            // Surprise me picks a random character; a picture (or one dropped
            // on the preview) is clipped to the shape.
            ui.horizontal(|ui| {
                let n = if draft.picture.is_some() { 3.0 } else { 2.0 };
                ui.add_space((396.0 - n * 112.0) / 2.0);
                if small_pill(ui, "Surprise me").on_hover_text("Pick a random character").clicked() {
                    let seed = ((ui.input(|i| i.time) * 1e6) as u64) ^ ((draft.shape as u64) << 8) ^ (draft.tint as u64);
                    let (s, t) = crate::character::surprise(seed, TINTS.len());
                    draft.shape = s;
                    draft.tint = t;
                    draft.picture = None;
                }
                pick = small_pill(ui, "Add picture").on_hover_text("PNG, JPG or SVG; or drop one on the face").clicked();
                if draft.picture.is_some() && small_pill(ui, "Remove picture").clicked() {
                    draft.picture = None;
                }
            });
            let edit = egui::TextEdit::singleline(&mut draft.name)
                .hint_text(egui::RichText::new("Name your Bot").color(pal.text4))
                .align(egui::Align2::CENTER_CENTER)
                .font(egui::FontId::proportional(15.0))
                .margin(egui::Margin::symmetric(12, 9))
                .desired_width(f32::INFINITY);
            ui.add(edit);
            if !editing {
                // Start from a ready-made job (fills in the name, role, task and instructions).
                ui.label(egui::RichText::new(format!("Start from a job (optional): {} ready-made Bots", crate::templates::ALL.len())).font(small_font()).color(pal.text3));
                // Like a marketplace: pick a group or search, then a job.
                let (cat_id, find_id) = (egui::Id::new("job-cat"), egui::Id::new("job-find"));
                let mut cat: String = ui.data(|d| d.get_temp(cat_id)).unwrap_or_else(|| "All".to_string());
                let mut find: String = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for c in std::iter::once("All").chain(crate::templates::categories()) {
                        if ui.selectable_label(cat == c, c).clicked() {
                            cat = c.to_string();
                        }
                    }
                });
                ui.add(egui::TextEdit::singleline(&mut find).hint_text("Search jobs").desired_width(f32::INFINITY));
                let q = find.trim().to_lowercase();
                egui::ScrollArea::vertical().id_salt("job-list").max_height(150.0).show(ui, |ui| {
                    let mut shown = 0;
                    for t in crate::templates::ALL.iter().filter(|t| cat == "All" || t.category == cat).filter(|t| q.is_empty() || format!("{} {} {}", t.title, t.task, t.category).to_lowercase().contains(&q)) {
                        shown += 1;
                        let on = draft.title == t.title;
                        let text = egui::RichText::new(format!("{}  \u{00b7}  {}", t.title, t.task)).font(small_font());
                        if ui.selectable_label(on, text).on_hover_text(t.about).clicked() {
                            draft.name = t.name.to_string();
                            draft.title = t.title.to_string();
                            draft.task = t.task.to_string();
                            draft.about = crate::templates::instructions(t);
                        }
                    }
                    if shown == 0 {
                        ui.label(egui::RichText::new("No jobs match. Leave it blank to make your own.").font(small_font()).color(pal.text3));
                    }
                });
                ui.data_mut(|d| {
                    d.insert_temp(cat_id, cat);
                    d.insert_temp(find_id, find);
                });
                if !draft.title.is_empty() {
                    ui.label(egui::RichText::new(format!("Job: {}", draft.task)).font(small_font()).color(pal.text2));
                }
            }
            shape_grid(ui, draft);
            colour_grid(ui, draft);
            if editing {
                // Its role in the team; the primary Bot manages the others.
                ui.label(egui::RichText::new("Role in your team").font(small_font()).color(pal.text3));
                ui.add(egui::TextEdit::singleline(&mut draft.title).hint_text("Researcher, Writer, Organiser\u{2026}").char_limit(40).desired_width(f32::INFINITY));
                ui.label(egui::RichText::new("Current task").font(small_font()).color(pal.text3));
                ui.add(egui::TextEdit::singleline(&mut draft.task).hint_text("What it should be working on").char_limit(120).desired_width(f32::INFINITY));
                ui.label(egui::RichText::new("Instructions").font(small_font()).color(pal.text3));
                ui.add(egui::TextEdit::multiline(&mut draft.about).hint_text("What it's for and how it should talk").desired_rows(3).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Notifications").font(ui_font()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        widgets::toggle(ui, &mut draft.notifications);
                    });
                });
            }
        });
        let (foot, _) = ui.allocate_exact_size(vec2(440.0, 64.0), Sense::hover());
        ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, pal.border_soft));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(22.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let ready = !draft.name.trim().is_empty();
        let label = if editing { "Save" } else { "Create" };
        let fill = if ready { pal.base } else { pal.active };
        let ink = if ready { pal.on_primary } else { pal.text4 };
        let b = egui::Button::new(egui::RichText::new(label).font(ui_font()).color(ink)).fill(fill).stroke(Stroke::NONE).corner_radius(CornerRadius::same(16)).min_size(vec2(80.0, 32.0));
        create = child.add_enabled(ready, b).clicked();
        child.add_space(8.0);
        cancel |= secondary_button(&mut child, "Cancel");
    });
    if modal.should_close() {
        cancel = true;
    }
    app.preview_drop = preview_at;
    if pick {
        app.pick_files(ui, PickFor::BotPicture);
    }
    if create {
        if let Some(d) = app.new_bot.take() {
            app.create_bot(d);
        }
    } else if cancel && app.picker.is_none() {
        app.new_bot = None;
    }
}

/// 13 character shapes, 48 px, in rows of 5, 5 and 3, drawn in the chosen colour.
fn shape_grid(ui: &mut Ui, draft: &mut crate::app::NewBotDraft) {
    let pal = p();
    for row in [0..5usize, 5..10, 10..13] {
        let n = row.len() as f32;
        let (r, _) = ui.allocate_exact_size(vec2(396.0, 45.0), Sense::hover());
        let x0 = r.center().x - (n * 56.0 - 8.0) / 2.0;
        for (k, s) in row.enumerate() {
            let c = pos2(x0 + k as f32 * 56.0 + 24.0, r.center().y);
            let cell = Rect::from_center_size(c, vec2(46.0, 46.0));
            let resp = ui.interact(cell, ui.scope_id().with(("shape", s)), Sense::click()).on_hover_text(crate::character::SHAPES[s]);
            if resp.hovered() {
                ui.painter().rect_filled(cell, CornerRadius::same(12), widgets::hover_fill(ui, &resp));
            }
            if draft.shape == s {
                // The real picker rings the selected character along its own outline.
                let still = crate::character::Motion::Still;
                crate::character::draw(ui.painter(), c, 47.0, s, pal.border_strong, None, still, 0.0, 0);
                crate::character::draw(ui.painter(), c, 44.0, s, pal.elevated, None, still, 0.0, 0);
            }
            crate::character::draw(ui.painter(), c, 36.0, s, tint_avatar(draft.tint), None, crate::character::Motion::Still, 0.0, 0);
            if resp.clicked() {
                draft.shape = s;
            }
        }
    }
}

/// 11 colour dots, 32 px, in rows of 6 and 5.
fn colour_grid(ui: &mut Ui, draft: &mut crate::app::NewBotDraft) {
    let pal = p();
    for row in [0..6usize, 6..11] {
        let n = row.len() as f32;
        let (r, _) = ui.allocate_exact_size(vec2(396.0, 38.0), Sense::hover());
        let x0 = r.center().x - (n * 42.0 - 10.0) / 2.0;
        for (k, i) in row.enumerate() {
            let c = pos2(x0 + k as f32 * 42.0 + 16.0, r.center().y);
            let resp = ui.interact(Rect::from_center_size(c, vec2(34.0, 34.0)), ui.scope_id().with(("colour", i)), Sense::click()).on_hover_text(TINTS[i].name);
            if draft.tint == i {
                ui.painter().circle_stroke(c, 17.5, Stroke::new(1.0, pal.border_strong));
            }
            ui.painter().circle_filled(c, 13.0, tint_avatar(i));
            if resp.clicked() {
                draft.tint = i;
            }
        }
    }
}

/// Naming a new section; the picked Bots move into it.
fn section_dialog(app: &mut BotApp, ui: &mut Ui) {
    let Some(name) = app.new_section_name.as_mut() else { return };
    let mut ok = false;
    let mut cancel = false;
    let modal = egui::Modal::new(Id::unique("section")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(340.0);
        title(ui, "New section");
        let resp = ui.add(egui::TextEdit::singleline(name).hint_text("Like Work or Family").desired_width(f32::INFINITY));
        resp.request_focus();
        ok = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ok |= primary_button(ui, "Create", false);
            cancel = secondary_button(ui, "Cancel");
        });
    });
    if modal.should_close() {
        cancel = true;
    }
    if ok {
        let Some(name) = app.new_section_name.take() else { return };
        if !name.trim().is_empty() {
            let id = app.data.add_section(name.trim());
            let ids: Vec<u64> = app.selected_bots.iter().copied().collect();
            crate::sidebar::move_bots(app, &ids, Some(id));
        }
    } else if cancel {
        app.new_section_name = None;
    }
}

/// Signing in asks only who you are (name and email); the AI comes with the app.
/// The first-run welcome: create your account, then choose how your Bots think (your own API key,
/// or a free local AI on this PC). Nothing here is sent anywhere; it's all kept on this PC.
fn welcome_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let key_saved = crate::keystore::load().is_some();
    let Some(d) = app.sign_in.as_mut() else { return };
    let mut create = false;
    let modal = egui::Modal::new(Id::unique("welcome")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(110)).show(ui.ctx(), |ui| {
        ui.set_width(500.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("Welcome to Bot Chat").font(bold_font(22.0)).color(pal.text));
            ui.add_space(2.0);
            ui.label(egui::RichText::new("Create your account to get started.").font(ui_font()).color(pal.text2));
        });
        ui.add_space(16.0);
        field(ui, "Your name", &mut d.name, "What should your Bots call you?", false);
        field(ui, "Email", &mut d.email, "you@example.com", false);
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Your AI").font(small_font()).color(pal.text3));
        ui.horizontal(|ui| {
            if ui.selectable_label(!d.local && !d.google && d.other.is_none(), " Anthropic / OneProvider ").clicked() {
                (d.local, d.google, d.other) = (false, false, None);
            }
            if ui.selectable_label(d.other.is_some(), " Other key ").clicked() {
                (d.local, d.google, d.other) = (false, false, Some(d.other.unwrap_or(0)));
            }
            if ui.selectable_label(d.google, " Google AI Studio ").clicked() {
                (d.local, d.google, d.other) = (false, true, None);
            }
            if ui.selectable_label(d.local, " Local AI ").clicked() {
                (d.local, d.google, d.other) = (true, false, None);
            }
        });
        ui.add_space(6.0);
        if d.local {
            let sizes_id = egui::Id::new("local-model-sizes");
            if d.models.is_none() {
                let found = crate::localai::models().unwrap_or_default();
                d.models = Some(found.iter().map(|m| m.name.clone()).collect());
                // A finished download is picked; otherwise the biggest model there is.
                if crate::localai::pull_status() == Some(Ok("Ready".into())) && found.iter().any(|m| m.name == crate::localai::recommended().0) {
                    d.model = crate::localai::recommended().0.to_string();
                } else if d.model.is_empty() || !found.iter().any(|m| m.name == d.model) {
                    d.model = found.first().map(|m| m.name.clone()).unwrap_or_default();
                }
                ui.data_mut(|x| x.insert_temp(sizes_id, found));
            }
            let found: Vec<crate::localai::Model> = ui.data(|x| x.get_temp(sizes_id)).unwrap_or_default();
            let (rec, rec_size, why) = crate::localai::recommended();
            let mut get_good = false;
            if found.is_empty() {
                ui.label(egui::RichText::new("Runs an AI model on this PC with Ollama: free and private, but slower than an online AI. Install Ollama from ollama.com, then press Look again (or download a model below once it's running).").font(small_font()).color(pal.text2));
                ui.horizontal(|ui| {
                    if ui.button("Look again").clicked() {
                        d.models = None;
                    }
                    get_good = !crate::localai::pulling() && ui.button(format!("Download {rec} ({rec_size})")).clicked();
                });
            } else {
                let label = found.iter().find(|m| m.name == d.model).map(|m| m.label()).unwrap_or_else(|| d.model.clone());
                egui::ComboBox::from_id_salt("welcome-model").selected_text(label).width(300.0).show_ui(ui, |ui| {
                    for m in &found {
                        ui.selectable_value(&mut d.model, m.name.clone(), m.label());
                    }
                });
                let small = found.iter().find(|m| m.name == d.model).is_some_and(|m| m.too_small());
                if small {
                    ui.label(egui::RichText::new(format!("This model is too small to follow a Bot's instructions well (it repeats them back instead of answering). For good answers, get {rec} ({rec_size}): it suits this computer because {why}.")).font(small_font()).color(pal.danger));
                    get_good = !crate::localai::pulling() && !found.iter().any(|m| m.name == rec) && ui.button(format!("Download {rec} ({rec_size})")).clicked();
                } else {
                    ui.label(egui::RichText::new(format!("Runs on this PC with Ollama: free and private. Answers take longer than an online AI. Best for this computer: {rec} ({rec_size}), because {why}.")).font(small_font()).color(pal.text3));
                    get_good = !crate::localai::pulling() && !found.iter().any(|m| m.name == rec) && ui.button(format!("Download {rec} ({rec_size})")).clicked();
                }
            }
            if get_good {
                crate::localai::pull(rec, ui.ctx().clone());
            }
            match crate::localai::pull_status() {
                Some(Ok(s)) if s == "Ready" => {
                    if !found.iter().any(|m| m.name == rec) {
                        d.models = None;
                    }
                }
                Some(Ok(s)) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new(s).font(small_font()).color(pal.text2));
                    });
                }
                Some(Err(e)) => {
                    ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
                }
                None => {}
            }
        } else if let Some(i) = d.other {
            let mut pick = i;
            egui::ComboBox::from_id_salt("welcome-company").selected_text(crate::model::COMPAT_PROVIDERS[pick].0).width(260.0).show_ui(ui, |ui| {
                for (n, (name, _, _)) in crate::model::COMPAT_PROVIDERS.iter().enumerate() {
                    ui.selectable_value(&mut pick, n, *name);
                }
            });
            d.other = Some(pick);
            ui.add_space(4.0);
            field(ui, "API key", &mut d.key, "Paste the whole key", true);
            ui.label(egui::RichText::new("The key is checked with the company when you press Create account, and kept on this PC only. You pay the company for what you use.").font(small_font()).color(pal.text3));
        } else if d.google {
            field(ui, "Google AI Studio key", &mut d.key, "AIza…", true);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Get a free key at").font(small_font()).color(pal.text3));
                ui.hyperlink_to("aistudio.google.com/apikey", "https://aistudio.google.com/apikey");
                ui.label(egui::RichText::new("(sign in with Google, then Create API key). Kept on this PC only.").font(small_font()).color(pal.text3));
            });
        } else {
            let hint = if key_saved { "A key is already saved (leave empty to keep it)" } else { "sk-…" };
            field(ui, "API key", &mut d.key, hint, true);
            ui.label(egui::RichText::new("Use a key from Anthropic (console.anthropic.com) or OneProvider. It's kept in Windows Credential Manager on this PC only.").font(small_font()).color(pal.text3));
        }
        if let Some(e) = &d.error {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
        }
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            create = primary_button(ui, "Create account", false);
        });
    });
    let _ = modal;
    if !create {
        return;
    }
    let (name, email) = (d.name.trim().to_string(), d.email.trim().to_string());
    if name.is_empty() {
        d.error = Some("Enter your name.".into());
        return;
    }
    if !email.contains('@') || email.len() < 5 {
        d.error = Some("Enter your email address.".into());
        return;
    }
    if d.local {
        if d.model.is_empty() {
            d.error = Some("Install a local model first (see above), or use an API key.".into());
            return;
        }
        app.account.endpoint = crate::model::LOCAL_API.into();
        app.account.model = d.model.clone();
        app.account.api_key.clear();
    } else if let Some(i) = d.other {
        let (_, base, prefer) = crate::model::COMPAT_PROVIDERS[i];
        let key = d.key.trim().to_string();
        if key.len() < 16 {
            d.error = Some("Paste the whole API key.".into());
            return;
        }
        let models = match crate::reply::compat_models(base, &key) {
            Ok(m) => m,
            Err(e) => {
                d.error = Some(e);
                return;
            }
        };
        let Some(model) = crate::reply::pick_compat_model(&models, prefer) else {
            d.error = Some("That key works, but it has no chat models.".into());
            return;
        };
        if crate::keystore::save(&key).is_err() {
            d.error = Some("Couldn't save the key on this PC.".into());
            return;
        }
        app.account.api_key = key;
        app.account.endpoint = format!("{}{base}", crate::model::COMPAT_PREFIX);
        app.account.model = model;
    } else if d.google {
        let key = d.key.trim().to_string();
        if let Err(e) = crate::keystore::gemini::check(&key) {
            d.error = Some(e.to_string());
            return;
        }
        if crate::keystore::gemini::save(&key).is_err() {
            d.error = Some("Couldn't save the key on this PC.".into());
            return;
        }
        app.account.gemini_key = key;
        app.account.endpoint = crate::model::GEMINI_MAIN.into();
    } else {
        let key = d.key.trim().to_string();
        if key.is_empty() && !key_saved {
            d.error = Some("Paste your API key.".into());
            return;
        }
        if !key.is_empty() {
            if let Err(e) = crate::keystore::check(&key) {
                d.error = Some(e.to_string());
                return;
            }
            if crate::keystore::save(&key).is_err() {
                d.error = Some("Couldn't save the key on this PC.".into());
                return;
            }
            app.account.api_key = key.clone();
        } else if let Some(k) = crate::keystore::load() {
            app.account.api_key = k;
        }
        let k = app.account.api_key.clone();
        app.account.endpoint = if k.starts_with("sk-ant-") { "https://api.anthropic.com/v1".into() } else if app.account.endpoint.contains("2130706433") { app.account.endpoint.clone() } else { crate::model::CLAUDE_API.into() };
        if !app.account.model.starts_with("claude") {
            app.account.model = crate::model::DEFAULT_MODEL.into();
        }
    }
    app.account.email = email;
    app.data.settings.account_name = name;
    app.sign_in = None;
    app.save_account();
    app.save();
}

fn sign_in_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    if app.sign_in.as_ref().is_some_and(|d| d.welcome) {
        return welcome_dialog(app, ui);
    }
    let Some(d) = app.sign_in.as_mut() else { return };
    let mut ok = false;
    let mut cancel = false;
    let modal = egui::Modal::new(Id::unique("sign-in")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        title(ui, "Sign in");
        field(ui, "Email", &mut d.email, "you@example.com", false);
        if let Some(e) = &d.error {
            ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
        }
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ok = primary_button(ui, "Sign In", false);
            cancel = secondary_button(ui, "Cancel");
        });
    });
    if modal.should_close() {
        cancel = true;
    }
    if ok {
        let email = d.email.trim().to_string();
        if !email.contains('@') || email.len() < 5 {
            d.error = Some("Enter your email address.".into());
            return;
        }
        app.account.email = email;
        app.sign_in = None;
        app.save_account();
    } else if cancel {
        app.sign_in = None;
    }
}

/// Import Memory: paste what another assistant knows about you.
fn import_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(text) = app.import_memory.as_mut() else { return };
    let mut ok = false;
    let mut cancel = false;
    let modal = egui::Modal::new(Id::unique("import-memory")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(460.0);
        title(ui, "Import Memory");
        ui.label(egui::RichText::new("Ask your other AI assistant to list what it knows about you and your preferences, then paste it here. All your Bots will remember it.").color(pal.text2));
        ui.add_space(8.0);
        ui.add(egui::TextEdit::multiline(text).desired_rows(8).desired_width(f32::INFINITY).hint_text("Paste here"));
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ok = primary_button(ui, "Import", false);
            cancel = secondary_button(ui, "Cancel");
        });
    });
    if modal.should_close() {
        cancel = true;
    }
    if ok {
        let Some(text) = app.import_memory.take() else { return };
        if !text.trim().is_empty() {
            if !app.data.shared_memory.is_empty() {
                app.data.shared_memory.push('\n');
            }
            app.data.shared_memory.push_str(text.trim());
            app.save();
        }
    } else if cancel {
        app.import_memory = None;
    }
}

fn vault_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(d) = app.vault_draft.as_mut() else { return };
    let mut ok = false;
    let mut cancel = false;
    let (heading, t_label, d_label, s_label) = match d.kind {
        VaultKind::Login => ("New login", "Website or app", "Username", "Password"),
        VaultKind::Payment => ("New payment card", "Card name", "Name on card", "Card number"),
        VaultKind::Contact => ("New contact info", "Label", "Email or address", "Phone"),
    };
    let modal = egui::Modal::new(Id::unique("vault-item")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(380.0);
        title(ui, heading);
        field(ui, t_label, &mut d.title, "", false);
        field(ui, d_label, &mut d.detail, "", false);
        field(ui, s_label, &mut d.secret, "", d.kind != VaultKind::Contact);
        ui.label(egui::RichText::new("Locked with your Windows account; Bot Chat never shows it in full.").font(small_font()).color(pal.text3));
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ok = primary_button(ui, "Save", false);
            cancel = secondary_button(ui, "Cancel");
        });
    });
    if modal.should_close() {
        cancel = true;
    }
    if ok {
        let Some(d) = app.vault_draft.take() else { return };
        if d.title.trim().is_empty() {
            return;
        }
        let detail = match d.kind {
            VaultKind::Payment => {
                let digits: String = d.secret.chars().filter(|c| c.is_ascii_digit()).collect();
                let last = &digits[digits.len().saturating_sub(4)..];
                format!("{} · •••• {last}", d.detail.trim())
            }
            VaultKind::Contact => format!("{} {}", d.detail.trim(), d.secret.trim()).trim().to_string(),
            VaultKind::Login => d.detail.trim().to_string(),
        };
        let secret = if d.kind == VaultKind::Contact { String::new() } else { protect(&d.secret) };
        let id = app.data.next_id();
        app.data.vault.push(VaultItem { id, kind: d.kind, title: d.title.trim().to_string(), detail, secret });
        app.save();
    } else if cancel {
        app.vault_draft = None;
    }
}

fn confirm_dialog(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let Some(c) = app.confirm.clone() else { return };
    let (heading, body, action) = match &c {
        Confirm::DeleteBots(ids) if ids.len() == 1 => {
            let name = app.data.bot(ids[0]).map(|b| b.name.clone()).unwrap_or_default();
            (format!("Delete {name}?"), format!("{name} and its chat will be deleted for good."), "Delete")
        }
        Confirm::DeleteBots(ids) => (format!("Delete {} Bots?", ids.len()), "These Bots and their chats will be deleted for good.".to_string(), "Delete"),
        Confirm::DeleteSection(_) => ("Delete section?".to_string(), "The Bots in it stay; they move back to the top of the list.".to_string(), "Delete"),
        Confirm::ResetComputer => ("Reset Bot's Computer?".to_string(), "This restores the last saved snapshot. Recent work on the Bot's computer can be lost.".to_string(), "Reset"),
        Confirm::SignOut => ("Sign out?".to_string(), "Your chats stay on this computer.".to_string(), "Sign Out"),
    };
    let mut yes = false;
    let mut no = false;
    let modal = egui::Modal::new(Id::unique("confirm")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(80)).show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        title(ui, &heading);
        ui.label(egui::RichText::new(&body).color(pal.text2));
        ui.add_space(16.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            yes = primary_button(ui, action, true);
            no = secondary_button(ui, "Cancel");
        });
    });
    if modal.should_close() {
        no = true;
    }
    if yes {
        app.confirm = None;
        match c {
            Confirm::DeleteBots(ids) => app.delete_bots(ui, &ids),
            Confirm::DeleteSection(id) => {
                app.data.delete_section(id);
                app.save();
            }
            Confirm::ResetComputer => {
                app.images = Default::default();
                for r in app.data.routines.iter_mut() {
                    r.last_run.clear();
                }
                app.save();
            }
            Confirm::SignOut => {
                app.account.email.clear();
                app.save_account();
            }
        }
    } else if no {
        app.confirm = None;
    }
}

fn base64(bytes: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= chunk.len() { B64[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Encrypts a secret for this Windows user only (DPAPI), as base64.
#[cfg(windows)]
fn protect(secret: &str) -> String {
    #[repr(C)]
    struct Blob {
        cb: u32,
        pb: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(input: *const Blob, desc: *const u16, entropy: *const Blob, reserved: *mut std::ffi::c_void, prompt: *mut std::ffi::c_void, flags: u32, out: *mut Blob) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    let mut data = secret.as_bytes().to_vec();
    let input = Blob { cb: data.len() as u32, pb: data.as_mut_ptr() };
    let mut out = Blob { cb: 0, pb: std::ptr::null_mut() };
    // SAFETY: the input blob points at `data`, which outlives the call; the output
    // is allocated by Windows and freed with LocalFree after copying.
    unsafe {
        if CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 || out.pb.is_null() {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb.cast());
        base64(&bytes)
    }
}

#[cfg(not(windows))]
fn protect(_secret: &str) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
    }

    #[test]
    fn protected_secrets_are_not_plain_text() {
        let s = super::protect("hunter2");
        assert!(!s.is_empty());
        assert!(!s.contains("hunter2"));
    }
}

/// Screenshot mode only (BOTCHAT_FACES=1): a sheet of every character, for
/// checking them against the real app: 13 shapes in each of the 11 colours,
/// then working-turn and idle frames drawn at fixed times.
pub fn character_sheet(app: &BotApp, ui: &mut Ui, full: Rect) {
    if app.screenshot.is_none() || std::env::var_os("BOTCHAT_FACES").is_none() {
        return;
    }
    use crate::character::{draw, Motion, SHAPES};
    let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("faces")));
    painter.rect_filled(full, 0.0, Color32::WHITE);
    let ink = Color32::from_rgb(0x55, 0x55, 0x55);
    let font = egui::FontId::proportional(11.0);
    let (x0, y0, step) = (full.left() + 96.0, full.top() + 40.0, 56.0);
    for (s, name) in SHAPES.iter().enumerate() {
        painter.text(pos2(x0 + s as f32 * step, y0 - 22.0), Align2::CENTER_CENTER, *name, font.clone(), ink);
    }
    for (t, tint) in TINTS.iter().enumerate() {
        let y = y0 + 10.0 + t as f32 * step;
        painter.text(pos2(full.left() + 16.0, y), Align2::LEFT_CENTER, tint.name, font.clone(), ink);
        for s in 0..SHAPES.len() {
            draw(&painter, pos2(x0 + s as f32 * step, y), 36.0, s, tint_avatar(t), None, Motion::Still, 0.0, 0);
        }
    }
    // Animation frames: working turn (every 0.2 s) and idle (every 0.5 s), for the cloud in magenta and the heart in orange.
    let mut y = y0 + 10.0 + TINTS.len() as f32 * step + 20.0;
    for (label, shape, tint, motion, dt) in [
        ("Working, cloud", 1usize, 9usize, Motion::Working, 0.2f64),
        ("Working, heart", 5, 3, Motion::Working, 0.2),
        ("Idle, cloud", 1, 9, Motion::Idle, 0.5),
        ("Front (New Bot preview)", 5, 3, Motion::Front, 0.5),
    ] {
        painter.text(pos2(full.left() + 16.0, y), Align2::LEFT_CENTER, label, font.clone(), ink);
        for f in 0..14 {
            draw(&painter, pos2(x0 + 60.0 + f as f32 * 52.0, y), 40.0, shape, tint_avatar(tint), None, motion, f as f64 * dt, 0);
        }
        y += 58.0;
    }
    // Ambient life: three Bots side by side over 7 s (0.5 s steps); they move on their own and out of step.
    use crate::character::{ambient, draw_nudged};
    for (label, seed, shape, tint) in [("Ambient, Bot 1 (cloud)", 1u64, 1usize, 9usize), ("Ambient, Bot 2 (blob)", 2, 0, 7), ("Ambient, Bot 3 (heart)", 3, 5, 3)] {
        painter.text(pos2(full.left() + 16.0, y), Align2::LEFT_CENTER, label, font.clone(), ink);
        for f in 0..14 {
            let t = 2.0 + f as f64 * 0.5;
            let c = pos2(x0 + 60.0 + f as f32 * 52.0, y);
            painter.rect_stroke(Rect::from_center_size(c, vec2(52.0, 52.0)), 10.0, Stroke::new(1.0, Color32::from_gray(225)), egui::StrokeKind::Inside);
            draw_nudged(&painter, c, 40.0, shape, tint_avatar(tint), None, Motion::Idle, t, seed, ambient(seed, t));
        }
        y += 58.0;
    }
    // Pointer reaction (settled values): the pointer (grey dot) comes in from the right, passes over, and
    // sits above, below and to the left; a non-active Bot leans and looks, then turns to face you when over it.
    for (label, active) in [("Pointer, other Bot", false), ("Pointer, active Bot", true)] {
        painter.text(pos2(full.left() + 16.0, y), Align2::LEFT_CENTER, label, font.clone(), ink);
        let spots = [vec2(140.0, 0.0), vec2(90.0, 0.0), vec2(60.0, 0.0), vec2(35.0, 0.0), vec2(8.0, 0.0), vec2(0.0, -50.0), vec2(0.0, 50.0), vec2(-50.0, 0.0), vec2(-50.0, -40.0)];
        for (f, d) in spots.iter().enumerate() {
            let c = pos2(x0 + 60.0 + f as f32 * 76.0, y);
            let (tx, ty, over) = widgets::pointer_pull(*d, 40.0, active);
            let front = if over { if active { 0.5 } else { 1.0 } } else { 0.0 };
            let n = widgets::lean(crate::character::Nudge::default(), tx, ty, front);
            draw_nudged(&painter, c, 40.0, 1, tint_avatar(9), None, Motion::Idle, 0.3, 1, n);
            let dot = c + *d * 0.3;
            painter.circle_filled(dot, 3.0, Color32::from_gray(150));
        }
        y += 64.0;
    }
}

/// "A new version of Bot Chat is ready": a centred page with the progress bar full and a Restart button
/// (Later puts it away until next time). Pressing Restart shows "Restarting..." for a moment, then restarts.
/// "Updating Bot Chat": shown while Check for Updates is downloading a new build.
fn updating_page(ui: &mut Ui) {
    use std::sync::atomic::Ordering;
    let pal = p();
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let pink = Color32::from_rgb(0xf0, 0x32, 0x8e);
    let now = ctx.input(|i| i.time) as f32;
    let pct = crate::update::PERCENT.load(Ordering::SeqCst).min(100) as f32;
    egui::Area::new(Id::new("updating-screen")).order(Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, pal.pane);
        // A turning ring around the face while it works.
        let c = pos2(rect.center().x, rect.center().y - 120.0);
        ui.painter().circle_filled(c, 20.0, pink);
        ui.painter().circle_stroke(c, 30.0, Stroke::new(2.0, pal.hover));
        let a0 = now * 4.0;
        let pts: Vec<egui::Pos2> = (0..=16).map(|i| { let a = a0 + i as f32 * 0.07; c + vec2(a.cos(), a.sin()) * 30.0 }).collect();
        ui.painter().add(egui::Shape::line(pts, Stroke::new(2.5, pal.text)));
        let body = Rect::from_center_size(pos2(rect.center().x, rect.center().y + 10.0), vec2(360.0, 200.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Updating Bot Chat").font(bold_font(20.0)).color(pal.text));
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Your Bots keep running the whole time").font(small_font()).color(pal.text3));
                ui.add_space(16.0);
                let (bar, _) = ui.allocate_exact_size(vec2(300.0, 6.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(3), pal.hover);
                let mut done = bar;
                done.set_width(bar.width() * pct / 100.0);
                ui.painter().rect_filled(done, CornerRadius::same(3), pink);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(if pct >= 93.0 { "Installing\u{2026}".to_string() } else { format!("{}%", pct as u32) }).font(small_font()).color(pal.text3));
            });
        });
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

fn update_bar(ui: &mut Ui) {
    use std::sync::atomic::Ordering;
    let ready = crate::update::READY.load(Ordering::SeqCst);
    let downloading = crate::update::SHOW.load(Ordering::SeqCst) && crate::update::BUSY.load(Ordering::SeqCst) && ready == 0;
    if downloading {
        updating_page(ui);
        return;
    }
    if ready == 0 || crate::update::DISMISSED.load(Ordering::SeqCst) {
        return;
    }
    let pal = p();
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let restarting = Id::new("update-restarting");
    let started: Option<f64> = ctx.data(|d| d.get_temp(restarting));
    let now = ctx.input(|i| i.time);
    if started.is_some_and(|t| now - t > 0.9) {
        crate::update::restart(&ctx);
        return;
    }
    if started.is_some() {
        ctx.request_repaint();
    }
    let pink = Color32::from_rgb(0xf0, 0x32, 0x8e);
    egui::Area::new(Id::new("update-screen")).order(Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, pal.pane);
        // Bot Chat's own face: a pink round shape with two eyes.
        let face = pos2(rect.center().x, rect.center().y - 142.0);
        ui.painter().circle_filled(face, 28.0, pink);
        // The eyes look side to side and blink now and then.
        let t = now as f32;
        let blink = if (t % 3.2) < 0.15 { 0.15 } else { 1.0 };
        let look = (t * 0.9).sin() * 3.0;
        for dx in [4.0, 15.0] {
            ui.painter().rect_filled(Rect::from_center_size(face + vec2(dx + look, -2.0), vec2(5.0, 13.0 * blink)), CornerRadius::same(3), Color32::WHITE);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        let body = Rect::from_center_size(pos2(rect.center().x, rect.center().y + 10.0), vec2(360.0, 200.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(if started.is_some() { "Restarting\u{2026}" } else { "A new Bot Chat is ready" }).font(bold_font(20.0)).color(pal.text));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(if started.is_some() { "One moment." } else { "Restart to use it. It takes a few seconds." }).font(small_font()).color(pal.text3));
                ui.add_space(16.0);
                let (bar, _) = ui.allocate_exact_size(vec2(300.0, 6.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(3), pal.hover);
                ui.painter().rect_filled(bar, CornerRadius::same(3), pink);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("Bot Chat update {ready}")).font(small_font()).color(pal.text3));
                ui.add_space(16.0);
                if started.is_none() {
                    if primary_button(ui, "Restart to update", false) {
                        ctx.data_mut(|d| d.insert_temp(restarting, now));
                    }
                    ui.add_space(8.0);
                    let later = ui.add(egui::Label::new(egui::RichText::new("Later").font(small_font()).color(pal.text3)).sense(Sense::click()));
                    if later.clicked() {
                        crate::update::DISMISSED.store(true, Ordering::SeqCst);
                    }
                    ui.add_space(4.0);
                    let link = ui.add(egui::Label::new(egui::RichText::new("Download the latest version").font(small_font()).color(pal.text3).underline()).sense(Sense::click()));
                    if link.clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab("https://github.com/maxznaein/bot-chat/releases/latest"));
                    }
                }
            });
        });
    });
}
