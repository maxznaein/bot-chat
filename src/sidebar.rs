//! The side panel (the original's `sand-agents-sidebar`). Open, it shows round
//! search and + buttons at the top right, the Main Bot's large face with its
//! name, then the other Bots as rows (face, name, the last thing said), in
//! sections you make by moving Bots there, and your account at the bottom left
//! (measured on the real app, 2026-11-15). Compact, it is a strip of large faces.

use crate::app::{BotApp, Confirm, Menu, SearchState, COMPACT_WIDTH};
use crate::model::Bot;
use crate::theme::*;
use crate::character::Motion;
use crate::widgets::{self, Icon, Look};
use egui::{pos2, vec2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui, UiBuilder};

// Measured on the original at 150%: rows start 180 px down, 19.5 px in from
// the left and 12.5 from the right; each is 54 px with 4 px between, a 40 px
// face 45 px in, the name 73 px in and 10 px above the middle, the grey line
// 10 px below; the Main Bot's face is 58 px, 107 px down, its name 150 px down;
// the round buttons sit 30 px down, 34.5 and 80.5 px from the right; the
// account picture (36 px) sits 42 px above the bottom.
const PAD_L: f32 = 19.5;
const PAD_R: f32 = 12.5;
const LIST_TOP: f32 = 180.0;
const BOT_ROW_H: f32 = 54.0;
const SECTION_ROW_H: f32 = 28.0;
const ACCOUNT_AREA: f32 = 84.0;
const AVATAR: f32 = 40.0;
const HERO: f32 = 58.0;
const RESIZE_GRIP: f32 = 6.0;
const ACCOUNT_TEAL: egui::Color32 = egui::Color32::from_rgb(0x0f, 0x8a, 0x94);
const TILE: f32 = 54.0;

pub fn show(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let pal = p();
    ui.interact(rect, ui.scope_id().with("sidebar-bg"), Sense::click());
    ui.painter().rect_filled(rect, 0.0, pal.sidebar);
    ui.painter().line_segment([pos2(rect.right() - 0.5, rect.top()), pos2(rect.right() - 0.5, rect.bottom())], Stroke::new(1.0, pal.border_soft));
    if rect.width() <= COMPACT_WIDTH + 1.0 {
        compact(app, ui, rect);
        return;
    }
    resize_grip(app, ui, rect);
    header(app, ui, rect);
    let mut top = rect.top() + LIST_TOP;
    if !app.selected_bots.is_empty() {
        selection_bar(app, ui, Rect::from_min_size(pos2(rect.left() + PAD_L, top), vec2(rect.width() - PAD_L - PAD_R, 34.0)));
        top += 40.0;
    }
    let list_rect = Rect::from_min_max(pos2(rect.left() + PAD_L, top), pos2(rect.right() - PAD_R, rect.bottom() - ACCOUNT_AREA));
    let mut child = ui.new_child(UiBuilder::new().max_rect(list_rect));
    egui::ScrollArea::vertical().id_salt("sidebar-list").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        bot_list(app, ui);
    });
    account_button(app, ui, rect);
}

/// Dragging the panel's right edge resizes it between 240 and 400 px.
fn resize_grip(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let grip = Rect::from_min_max(pos2(rect.right() - RESIZE_GRIP / 2.0, rect.top() + 60.0), pos2(rect.right() + RESIZE_GRIP / 2.0, rect.bottom()));
    let resp = ui.interact(grip, ui.scope_id().with("sidebar-grip"), Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if resp.dragged() {
        app.data.layout.panel_width = (app.data.layout.panel_width + resp.drag_delta().x).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
    }
    if resp.drag_stopped() {
        app.save();
    }
    if resp.double_clicked() {
        app.data.layout.panel_width = SIDEBAR_WIDTH;
    }
}

fn header(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let pal = p();
    let y = rect.top() + 30.0;
    // The original shows no button to fold the panel away (it's Ctrl+B there);
    // ours appears when the mouse is near the top of the panel.
    let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 64.0));
    if ui.rect_contains_pointer(top) && widgets::icon_button(ui, pos2(rect.left() + 32.0, y), Icon::Sidebar, "Show only faces (Ctrl+B)", "side-toggle").clicked() {
        app.toggle_panel();
    }
    if widgets::round_button(ui, pos2(rect.right() - 80.5, y), Icon::Search, "Search").clicked() {
        app.search = Some(SearchState { query: String::new(), selected: 0 });
    }
    if widgets::round_button(ui, pos2(rect.right() - 34.5, y), Icon::Plus, "New Bot").clicked() {
        app.start_new_bot();
    }
    // The Main Bot: a large face with its star and its name under it.
    let Some(bot) = app.data.bots.first().cloned() else { return };
    let cx = rect.center().x + 4.0;
    let face_c = pos2(cx, rect.top() + 107.0);
    let hit = Rect::from_min_max(pos2(cx - 48.0, rect.top() + 68.0), pos2(cx + 48.0, rect.top() + 164.0));
    let resp = ui.interact(hit, ui.scope_id().with("main-bot"), Sense::click());
    let current = app.data.current_bot().id == bot.id;
    let working = app.working(bot.id).is_some();
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    widgets::face_alive(ui, face_c, HERO, Look::of(&bot), tex.as_ref(), if working { Motion::Working } else { Motion::Still }, current || resp.hovered());
    main_badge(ui, face_c + vec2(20.0, 20.0), 1.45);
    if app.data.bot_unread(bot.id) {
        ui.painter().circle_filled(face_c + vec2(30.0, -24.0), 4.0, pal.accent);
    }
    let name = one_line(ui, &bot.name, small_font(), pal.text, rect.width() - 60.0);
    ui.painter().galley(pos2(cx - 3.0 - name.size().x / 2.0, rect.top() + 150.0 - name.size().y / 2.0), name, pal.text);
    let task = crate::team::task_label(&bot.task, &bot.task_state);
    let tip = [format!("{}, Main Bot", bot.name), bot.title.trim().to_string(), task].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let resp = resp.on_hover_text(tip);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        app.selected_bots.clear();
        app.chat_with(bot.id);
    }
}

/// One line of text that ends in "…" rather than running on.
fn one_line(ui: &Ui, text: &str, font: egui::FontId, color: egui::Color32, max: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max.max(30.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// With Bots picked (Ctrl/Shift+click): move them to a section, delete them, or clear.
fn selection_bar(app: &mut BotApp, ui: &mut Ui, r: Rect) {
    let pal = p();
    ui.painter().rect_filled(r, CornerRadius::same(ROW_RADIUS), pal.active);
    let n = app.selected_bots.len();
    widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y), &format!("{n} selected"), ui_font(), pal.text);
    let move_c = pos2(r.right() - 76.0, r.center().y);
    let move_resp = widgets::icon_button(ui, move_c, Icon::Folder, "Move to section", "sel-move");
    let ids: Vec<u64> = app.selected_bots.iter().copied().collect();
    egui::Popup::menu(&move_resp).show(|ui| section_menu(app, ui, &ids));
    if widgets::icon_button(ui, pos2(r.right() - 46.0, r.center().y), Icon::Trash, "Delete", "sel-delete").clicked() {
        app.confirm = Some(Confirm::DeleteBots(ids.clone()));
    }
    if widgets::icon_button(ui, pos2(r.right() - 16.0, r.center().y), Icon::Close, "Clear selection", "sel-clear").clicked() {
        app.selected_bots.clear();
    }
}

fn section_menu(app: &mut BotApp, ui: &mut Ui, ids: &[u64]) {
    let sections = app.data.sections.clone();
    for s in &sections {
        if ui.button(&s.name).clicked() {
            move_bots(app, ids, Some(s.id));
            ui.close();
        }
    }
    if ui.button("New section…").clicked() {
        app.new_section_name = Some(String::new());
        ui.close();
    }
    if ids.iter().any(|id| app.data.bot(*id).is_some_and(|b| b.section.is_some())) && ui.button("Out of sections").clicked() {
        move_bots(app, ids, None);
        ui.close();
    }
}

pub fn move_bots(app: &mut BotApp, ids: &[u64], section: Option<u64>) {
    for id in ids {
        if let Some(b) = app.data.bot_mut(*id) {
            b.section = section;
        }
    }
    app.selected_bots.clear();
    app.save();
}

fn bot_list(app: &mut BotApp, ui: &mut Ui) {
    let known = |s: u64| app.data.sections.iter().any(|x| x.id == s);
    // The Main Bot is the large face above, not a row.
    let main = app.data.bots.first().map(|b| b.id);
    let loose: Vec<Bot> = app.data.bots.iter().filter(|b| Some(b.id) != main && !b.hidden && !b.section.is_some_and(known)).cloned().collect();
    let order: Vec<u64> = app.data.bots.iter().map(|b| b.id).collect();
    for bot in &loose {
        bot_row(app, ui, bot, &order, None);
    }
    let sections = app.data.sections.clone();
    for s in sections {
        ui.add_space(8.0);
        section_header(app, ui, s.id, &s.name, s.collapsed);
        if s.collapsed {
            continue;
        }
        let bots: Vec<Bot> = app.data.bots.iter().filter(|b| Some(b.id) != main && !b.hidden && b.section == Some(s.id)).cloned().collect();
        for bot in &bots {
            bot_row(app, ui, bot, &order, Some(s.id));
        }
    }
    // Dropping a Bot below the list takes it out of its section.
    let (rest, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(40.0)), Sense::hover());
    let drop = ui.interact(rest, ui.scope_id().with("list-drop"), Sense::hover());
    if let Some(id) = drop.dnd_release_payload::<u64>() {
        move_bots(app, &[*id], None);
    }
}

fn section_header(app: &mut BotApp, ui: &mut Ui, id: u64, name: &str, collapsed: bool) {
    let pal = p();
    let (r, resp) = widgets::row(ui, false, SECTION_ROW_H, ("section", id));
    if resp.dnd_hover_payload::<u64>().is_some() {
        ui.painter().rect_stroke(r, CornerRadius::same(ROW_RADIUS), Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
    }
    if let Some(bot) = resp.dnd_release_payload::<u64>() {
        move_bots(app, &[*bot], Some(id));
    }
    let icon = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    widgets::draw_icon(ui.painter(), icon, pos2(r.left() + 14.0, r.center().y), pal.text3);
    widgets::text_left(ui.painter(), pos2(r.left() + 26.0, r.center().y), name, small_font(), pal.text3);
    if resp.clicked() {
        if let Some(s) = app.data.sections.iter_mut().find(|s| s.id == id) {
            s.collapsed = !s.collapsed;
        }
        app.save();
    }
    resp.context_menu(|ui| {
        if ui.button("Delete section").clicked() {
            app.confirm = Some(Confirm::DeleteSection(id));
            ui.close();
        }
    });
}

fn bot_row(app: &mut BotApp, ui: &mut Ui, bot: &Bot, order: &[u64], section: Option<u64>) {
    let pal = p();
    let current = app.data.current_bot().id;
    let selected = app.selected_bots.contains(&bot.id);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BOT_ROW_H), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("bot", bot.id)), Sense::click_and_drag());
    let fill = if selected || bot.id == current { pal.active } else { widgets::hover_fill(ui, &resp) };
    ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
    resp.dnd_set_drag_payload(bot.id);
    if let Some(dragged) = resp.dnd_release_payload::<u64>() {
        if *dragged != bot.id {
            move_bots(app, &[*dragged], section);
        }
    }
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    let motion = if app.working(bot.id).is_some() { Motion::Working } else { Motion::Still };
    widgets::face(ui, pos2(rect.left() + 25.5, rect.center().y), AVATAR, Look::of(bot), tex.as_ref(), motion);
    let name_left = rect.left() + 53.5;
    let unread = app.data.bot_unread(bot.id);
    let max_w = rect.right() - name_left - if unread { 26.0 } else { 10.0 };
    let name = one_line(ui, &bot.name, ui_font(), pal.text, max_w);
    // Under the name: the last thing said, or what the Bot is for.
    let mut said = app.data.last_said(bot.id);
    if said.is_empty() {
        said = bot.title.clone();
    }
    // Its role next to its name ("George · Researcher"), lighter, when there's room.
    let name_w = name.size().x;
    let name_h = name.size().y;
    let role = (!bot.title.trim().is_empty() && max_w - name_w > 40.0).then(|| one_line(ui, &format!(" \u{b7} {}", bot.title.trim()), small_font(), pal.text3, max_w - name_w));
    let name_top = if said.is_empty() { rect.center().y - name_h / 2.0 } else { rect.center().y - 10.0 - name_h / 2.0 };
    ui.painter().galley(pos2(name_left, name_top), name, pal.text);
    if let Some(role) = role {
        let h = role.size().y;
        ui.painter().galley(pos2(name_left + name_w, name_top + (name_h - h) / 2.0 + 1.0), role, pal.text3);
    }
    if !said.is_empty() {
        let line = one_line(ui, &said, small_font(), pal.text2, max_w);
        ui.painter().galley(pos2(name_left, rect.center().y + 10.0 - line.size().y / 2.0), line, pal.text2);
    }
    // Hovering shows who it is, its role and its task.
    let task = crate::team::task_label(&bot.task, &bot.task_state);
    let tip = [bot.name.clone(), bot.title.trim().to_string(), task].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let resp = resp.on_hover_text(tip);
    if unread {
        ui.painter().circle_filled(pos2(rect.right() - 14.0, rect.center().y), 3.6, pal.accent);
    }
    if resp.clicked() {
        let mods = ui.input(|i| i.modifiers);
        if mods.command {
            if !app.selected_bots.remove(&bot.id) {
                app.selected_bots.insert(bot.id);
            }
            app.anchor_bot = Some(bot.id);
        } else if mods.shift {
            let anchor = app.anchor_bot.unwrap_or(current);
            let (a, b) = (order.iter().position(|x| *x == anchor), order.iter().position(|x| *x == bot.id));
            if let (Some(a), Some(b)) = (a, b) {
                for id in &order[a.min(b)..=a.max(b)] {
                    app.selected_bots.insert(*id);
                }
            }
        } else {
            app.selected_bots.clear();
            app.anchor_bot = Some(bot.id);
            app.chat_with(bot.id);
        }
    }
    let id = bot.id;
    resp.context_menu(|ui| {
        let ids: Vec<u64> = if app.selected_bots.contains(&id) { app.selected_bots.iter().copied().collect() } else { vec![id] };
        if ui.button("Mark as unread").clicked() {
            app.mark_unread(&ids);
            ui.close();
        }
        if ui.button("Share as template").clicked() {
            app.share_bot(id);
            ui.close();
        }
        if ui.button("Hide (find it with search)").clicked() {
            for b in app.data.bots.iter_mut().filter(|b| ids.contains(&b.id)) {
                b.hidden = true;
            }
            app.save();
            ui.close();
        }
        let delete = egui::Button::new(egui::RichText::new("Delete").color(pal.danger));
        if ui.add(delete).clicked() {
            app.confirm = Some(Confirm::DeleteBots(ids));
            ui.close();
        }
    });
}

/// Your picture and account name; opens the account menu (Settings is also Ctrl+,).
fn account_button(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let pal = p();
    let y = rect.bottom() - 42.0;
    // The round "Connect apps" button, as on the strip of faces.
    let apps = pos2(rect.right() - 34.5, y);
    if widgets::round_button(ui, apps, Icon::Apps, "Connect apps").clicked() {
        app.connect = Some(Default::default());
    }
    let r = Rect::from_min_max(pos2(rect.left() + 12.0, y - 26.0), pos2(apps.x - 28.0, y + 26.0));
    let resp = ui.interact(r, ui.scope_id().with("account"), Sense::click());
    let fill = if app.menu == Menu::Account { pal.active } else { widgets::hover_fill(ui, &resp) };
    ui.painter().rect_filled(r, CornerRadius::same(12), fill);
    let name = app.data.settings.account_name.clone();
    account_avatar(ui, pos2(rect.left() + 41.5, y), 36.0, &name);
    let label = one_line(ui, &name, ui_font(), pal.text, r.right() - (rect.left() + 67.0) - 6.0);
    ui.painter().galley(pos2(rect.left() + 67.0, y - label.size().y / 2.0), label, pal.text);
    if resp.clicked() {
        app.menu = if app.menu == Menu::Account { Menu::None } else { Menu::Account };
    }
    if app.menu == Menu::Account {
        app.menu_anchor = r;
    }
}

/// A rail icon: a grey circle behind it on hover, and a tooltip.
fn rail_icon(ui: &mut Ui, c: egui::Pos2, icon: Icon, tip: &str) -> egui::Response {
    let r = Rect::from_center_size(c, vec2(32.0, 32.0));
    let resp = ui.interact(r, ui.scope_id().with(("rail-icon", tip)), Sense::click()).on_hover_text(tip);
    ui.painter().circle_filled(c, 16.0, widgets::hover_fill(ui, &resp));
    widgets::draw_icon(ui.painter(), icon, c, p().icon2);
    resp
}

/// The Main Bot's small orange badge with a white star.
fn main_badge(ui: &Ui, c: egui::Pos2, k: f32) {
    let pal = p();
    ui.painter().circle_filled(c, 7.0 * k, pal.sidebar);
    ui.painter().circle_filled(c, 5.8 * k, egui::Color32::from_rgb(0xf5, 0x93, 0x12));
    let pts: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { 3.6 * k } else { 1.5 * k };
            c + vec2(a.cos() * r, a.sin() * r)
        })
        .collect();
    for i in 0..10 {
        ui.painter().add(egui::Shape::convex_polygon(vec![c, pts[i], pts[(i + 1) % 10]], egui::Color32::WHITE, Stroke::NONE));
    }
}

/// The account picture: an initial on teal, as the real app shows without a photo.
pub fn account_avatar(ui: &Ui, center: egui::Pos2, size: f32, name: &str) {
    let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    ui.painter().circle_filled(center, size / 2.0, ACCOUNT_TEAL);
    ui.painter().text(center, egui::Align2::CENTER_CENTER, letter, egui::FontId::proportional(size * 0.55), egui::Color32::WHITE);
}

/// The compact Bot rail (the real app's default): the main Bot in a tile with a
/// star badge, a divider, the other Bots, then + ("New Bot"), "Connect apps" and
/// your account at the bottom.
fn compact(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let pal = p();
    // Measured on the original: the rail's faces sit 4 px right of its middle.
    let cx = rect.center().x + 4.0;
    let list = Rect::from_min_max(pos2(rect.left(), rect.top() + 50.0), pos2(rect.right(), rect.bottom() - 136.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(list));
    let current = app.data.current_bot().id;
    let bots = app.data.bots.clone();
    egui::ScrollArea::vertical().id_salt("compact-list").auto_shrink([false, false]).show(&mut child, |ui| {
        for (k, bot) in bots.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TILE + 10.0), Sense::hover());
            let tile = Rect::from_center_size(pos2(cx, row.center().y), vec2(TILE, TILE));
            let working = app.working(bot.id);
            let mut name = bot.name.clone();
            if k == 0 {
                name.push_str(", Main Bot");
            }
            // Its role in the team (and what it's working on), so you know who does what.
            if !bot.title.trim().is_empty() {
                name.push_str(&format!(" \u{b7} {}", bot.title.trim()));
            }
            if working.is_some() {
                name.push_str(", Working");
            }
            let task = crate::team::task_label(&bot.task, &bot.task_state);
            if !task.is_empty() {
                name.push_str(&format!("\n{task}"));
            }
            let resp = ui.interact(tile, ui.scope_id().with(("tile", bot.id)), Sense::click()).on_hover_text(name);
            let fill = if bot.id == current { pal.active } else { widgets::hover_fill(ui, &resp) };
            ui.painter().rect_filled(tile, CornerRadius::same(12), fill);
            let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
            let motion = if working.is_some() { Motion::Working } else { Motion::Still };
            widgets::face_alive(ui, tile.center(), 40.0, Look::of(bot), tex.as_ref(), motion, bot.id == current);
            if k == 0 {
                main_badge(ui, tile.center() + vec2(14.0, 11.0), 1.0);
            }
            if app.data.bot_unread(bot.id) {
                ui.painter().circle_filled(tile.right_top() + vec2(-6.0, 6.0), 4.5, pal.sidebar);
                ui.painter().circle_filled(tile.right_top() + vec2(-6.0, 6.0), 3.5, pal.accent);
            }
            if resp.clicked() {
                app.chat_with(bot.id);
            }
            let id = bot.id;
            resp.context_menu(|ui| {
                if ui.button("Mark as unread").clicked() {
                    app.mark_unread(&[id]);
                    ui.close();
                }
                if ui.add(egui::Button::new(egui::RichText::new("Delete").color(pal.danger))).clicked() {
                    app.confirm = Some(Confirm::DeleteBots(vec![id]));
                    ui.close();
                }
            });
            if k == 0 && bots.len() > 1 {
                ui.painter().line_segment([pos2(cx - 26.0, row.bottom() - 1.0), pos2(cx + 26.0, row.bottom() - 1.0)], Stroke::new(1.0, pal.border));
            }
        }
    });
    // Measured on the original (960 x 1020 window): the plus, the grid and the
    // avatar sit 116.5, 80.5 and 35 px above the bottom; the plus has 6.7 px
    // arms drawn finely (the message box's plus is the heavier one).
    let plus_c = pos2(cx, rect.bottom() - 116.5);
    let plus_r = Rect::from_center_size(plus_c, vec2(32.0, 32.0));
    let plus = ui.interact(plus_r, ui.scope_id().with(("rail-icon", "New Bot")), Sense::click()).on_hover_text("New Bot");
    ui.painter().circle_filled(plus_c, 16.0, widgets::hover_fill(ui, &plus));
    let fine = egui::Stroke::new(1.3, p().icon2);
    ui.painter().line_segment([plus_c - vec2(6.7, 0.0), plus_c + vec2(6.7, 0.0)], fine);
    ui.painter().line_segment([plus_c - vec2(0.0, 6.7), plus_c + vec2(0.0, 6.7)], fine);
    if plus.clicked() {
        app.start_new_bot();
    }
    if rail_icon(ui, pos2(cx, rect.bottom() - 80.5), Icon::Apps, "Connect apps").clicked() {
        app.connect = Some(Default::default());
    }
    let me = pos2(cx, rect.bottom() - 35.0);
    let r = Rect::from_center_size(me, vec2(36.0, 36.0));
    let resp = ui.interact(r, ui.scope_id().with("compact-account"), Sense::click());
    account_avatar(ui, me, 36.0, &app.data.settings.account_name.clone());
    if resp.clicked() {
        app.menu = if app.menu == Menu::Account { Menu::None } else { Menu::Account };
    }
    if app.menu == Menu::Account {
        app.menu_anchor = r;
    }
}
