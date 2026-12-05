//! The chat: messages (text, pictures, files, voice messages and calls), the
//! Bot pill and Share, the fade under the top bar, and the message box, which
//! turns into the dictation strip or the call bar while you talk.

use crate::app::{BotApp, CallPhase, Menu, NoticeGo};
use crate::character::Motion;
use crate::images;
use crate::markdown;
use crate::model::{Attachment, Bot, Message, MsgKind, PanelMode, Sender, Turn};
use crate::theme::*;
use crate::widgets::{self, Icon, Look};
use egui::epaint::{CornerRadius, RectShape};
use egui::{pos2, vec2, Align2, Color32, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};

const TRANSCRIPT_TOP_PAD: f32 = 64.0;
/// The call bar under the Bot's name: where it starts and how tall it is.
const CALL_BAR_TOP: f32 = 58.0;
const CALL_BAR_H: f32 = 68.0;
const SHARE_SIZE: egui::Vec2 = egui::vec2(70.0, 34.0);
const CAPTION_AREA: f32 = 148.0;
/// Below this window width "Share" is a round icon button (the original
/// switches at 1024).
const NARROW_WINDOW: f32 = 1024.0;
const COMPOSER_MAX_HEIGHT: f32 = 220.0;
/// Measured on the original: the chat is hidden at the very top of the window
/// and comes clear, evenly, over about 54 px (84% hidden at 11 px, 58% at 25 px).
const TOP_FADE: f32 = 54.0;
const BOTTOM_FADE: f32 = 16.0;
const FILE_CARD: egui::Vec2 = egui::vec2(260.0, 56.0);
const CHIP: f32 = 56.0;
const MEMO_SIZE: egui::Vec2 = egui::vec2(280.0, 48.0);
const MEMO_BARS: usize = 36;
const SHARE_COPIED_SECONDS: f64 = 1.6;
/// Your bubbles: a pill at least this wide, with wider sides than top and bottom.
const USER_PAD_X: f32 = 14.0;
const MIN_BUBBLE_W: f32 = 52.0;
/// A time divider appears after this long between messages.
const DIVIDER_GAP_MINUTES: i64 = 30;
const ACTION_SIZE: f32 = 24.0;
const REACTIONS: [&str; 6] = ["👍", "❤", "😂", "😮", "😢", "🙏"];

pub struct Column {
    pub left: f32,
    pub right: f32,
}

pub fn column(rect: Rect) -> Column {
    let w = COLUMN_WIDTH.min(rect.width() - 2.0 * COLUMN_SIDE_MIN).max(200.0);
    // The original's column sits 3 px right of centre (x 160-1120 in a 1273 px window).
    let left = (rect.center().x - w / 2.0 + 3.0).round();
    Column { left, right: left + w }
}

/// "00:26" (mm:ss), as the real voice chat line shows it.
pub fn clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// "Today 2:50 PM", "Yesterday 9:05 AM" or "Nov 10 2:50 PM".
fn divider_label(at: &chrono::NaiveDateTime) -> String {
    let today = crate::routines::now_local().date();
    let day = if at.date() == today {
        "Today".to_string()
    } else if Some(at.date()) == today.pred_opt() {
        "Yesterday".to_string()
    } else {
        at.format("%b %-d").to_string()
    };
    format!("{day} {}", at.format("%-I:%M %p"))
}

fn parse_at(at: &str) -> Option<chrono::NaiveDateTime> {
    chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M").ok()
}

/// "0:42" or "1:05:09".
pub fn duration(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn show(app: &mut BotApp, ui: &mut Ui, rect: Rect) {
    let col = column(rect);
    let composer_h = composer_height(app, ui, &col);
    let composer_top = rect.bottom() - COMPOSER_BOTTOM - composer_h;
    let at_bottom = transcript(app, ui, rect, &col, rect.bottom() - composer_top + 18.0);
    fades(ui, rect, composer_top);
    if !at_bottom {
        jump_to_latest(app, ui, pos2((col.left + col.right) / 2.0, composer_top - 26.0));
    }
    notice(app, ui, &col, composer_top);
    crate::vview::card(app, ui, rect);
    // A call shows as a bar under the Bot's name; the
    // message box stays where it is, so you can still type.
    composer(app, ui, rect, &col, composer_h);
    if app.call.is_some() {
        let top = rect.top() + CALL_BAR_TOP;
        call_bar(app, ui, Rect::from_min_max(pos2(col.left, top), pos2(col.right, top + CALL_BAR_H)));
    }
    top_bar(app, ui, rect, &col);
}

fn bubble_text_width(col: &Column, max: f32) -> f32 {
    max.min((col.right - col.left) * 0.8) - 2.0 * BUBBLE_PAD_X
}

/// Draws the messages; returns whether the view is at the newest message.
fn transcript(app: &mut BotApp, ui: &mut Ui, rect: Rect, col: &Column, bottom_pad: f32) -> bool {
    let bot = app.data.current_bot();
    let waiting = app.is_waiting();
    let messages = app.data.chat(app.data.current_chat).map(|c| c.messages.clone()).unwrap_or_default();
    let stick = std::mem::take(&mut app.scroll_to_bottom);
    let mut chosen: Option<String> = None;
    let mut open_file: Option<String> = None;
    let mut rate: Option<(usize, bool)> = None;
    let mut act: Option<(usize, BubbleAction)> = None;
    let mut retry_clicked = false;
    let working = app.working(bot.id).filter(|s| *s != "Writing a reply" || waiting);
    // Room for the call bar under the Bot's name during a call.
    let top_pad = TRANSCRIPT_TOP_PAD + if app.call.is_some() { CALL_BAR_TOP + CALL_BAR_H - TRANSCRIPT_TOP_PAD + 16.0 } else { 0.0 };

    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let area = egui::ScrollArea::vertical().id_salt(("transcript", app.data.current_chat)).auto_shrink([false, false]).stick_to_bottom(true);
    let out = area.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let x0 = ui.max_rect().left();
        let (cl, cr) = (col.left - rect.left() + x0, col.right - rect.left() + x0);
        ui.add_space(top_pad);
        if messages.is_empty() && working.is_none() {
            empty_state(app, ui, &bot, rect.height() - top_pad - bottom_pad);
        }
        let mut prev: Option<Sender> = None;
        let mut last_at: Option<chrono::NaiveDateTime> = None;
        for (i, m) in messages.iter().enumerate() {
            let at = parse_at(&m.at);
            if let Some(at) = at {
                if last_at.is_none_or(|l| (at - l).num_minutes() >= DIVIDER_GAP_MINUTES) {
                    ui.add_space(if prev.is_some() { GAP_BETWEEN_TURNS } else { 0.0 });
                    time_divider(ui, cl, cr, &divider_label(&at));
                    prev = None;
                }
                last_at = Some(at);
            }
            if let MsgKind::Call { secs, title, rating, .. } = &m.kind {
                ui.add_space(if prev.is_some() { GAP_BETWEEN_TURNS } else { 0.0 });
                if let Some(r) = call_line(ui, cl, cr, *secs, title, *rating, i) {
                    rate = Some((i, r));
                }
                prev = None;
                continue;
            }
            if let Some(pv) = prev {
                ui.add_space(if pv == m.from { GAP_IN_TURN } else { GAP_BETWEEN_TURNS });
            }
            prev = Some(m.from);
            let mine = m.from == Sender::User;
            for (k, a) in m.attachments.iter().enumerate() {
                if k > 0 {
                    ui.add_space(GAP_IN_TURN);
                }
                if let Some(path) = attachment(app, ui, a, cl, cr, mine, (i, k)) {
                    open_file = Some(path);
                }
            }
            if let MsgKind::Memo { path, secs } = &m.kind {
                if !m.attachments.is_empty() {
                    ui.add_space(GAP_IN_TURN);
                }
                memo_bubble(app, ui, cl, cr, mine, path, *secs, bot.tint, i);
                continue;
            }
            if m.text.trim().is_empty() {
                continue;
            }
            if !m.attachments.is_empty() {
                ui.add_space(GAP_IN_TURN);
            }
            // A long chat is expensive to lay out every frame, so a bubble that is well off screen is skipped:
            // its height (measured the last time it was drawn) is left as empty space instead.
            let hkey = (app.data.current_chat, i, m.text.len(), m.choices.len(), (cr - cl) as i32);
            let y0 = ui.cursor().top();
            let clip = ui.clip_rect();
            let cached = ui.ctx().data(|d| d.get_temp::<std::collections::HashMap<(u64, usize, usize, usize, i32), f32>>(egui::Id::new("bubble-heights")).and_then(|h| h.get(&hkey).copied()));
            let last = i + 1 == messages.len();
            if let Some(h) = cached.filter(|h| !last && (y0 + h < clip.top() - 600.0 || y0 > clip.bottom() + 600.0)) {
                ui.add_space(h);
                continue;
            }
            if let Some(a) = text_bubble(ui, m, mine, cl, cr, col, &bot, i) {
                act = Some((i, a));
            }
            if !m.choices.is_empty() {
                let open = i + 1 == messages.len() && !waiting;
                let width = bubble_text_width(col, BOT_BUBBLE_MAX) + 2.0 * BUBBLE_PAD_X;
                if let Some(choice) = question_card(ui, &bot, cl, width, m, open, i) {
                    chosen = Some(choice);
                }
            }
            let drawn_h = ui.cursor().top() - y0;
            ui.ctx().data_mut(|d| {
                d.get_temp_mut_or_default::<std::collections::HashMap<(u64, usize, usize, usize, i32), f32>>(egui::Id::new("bubble-heights")).insert(hkey, drawn_h);
            });
        }
        if let Some(status) = working {
            ui.add_space(if prev.is_some() { GAP_BETWEEN_TURNS } else { 0.0 });
            working_line(app, ui, cl, &bot, status);
        } else if let Some((_, line)) = app.reply_error.clone().filter(|(id, _)| *id == app.data.current_chat) {
            ui.add_space(GAP_IN_TURN);
            retry_clicked = error_line(ui, cl, cr, &line);
        }
        ui.add_space(bottom_pad);
        if stick {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
    });
    if retry_clicked {
        let id = app.data.current_chat;
        app.retry_now(ui, id);
    }
    if let Some(choice) = chosen {
        app.answer_choice(ui, &choice);
    }
    if let Some(path) = open_file {
        // A PDF opens in Bot Chat's own viewer; anything else with the program Windows uses for it.
        if !crate::pdfview::open(&path) {
            open_with_system(&path);
        }
    }
    let chat_id = app.data.current_chat;
    if let Some((i, good)) = rate {
        if let Some(MsgKind::Call { rating, .. }) = app.data.chat_mut(chat_id).and_then(|c| c.messages.get_mut(i)).map(|m| &mut m.kind) {
            *rating = if *rating == Some(good) { None } else { Some(good) };
        }
        app.save();
    }
    if let Some((i, a)) = act {
        match a {
            BubbleAction::React(e) => {
                if let Some(m) = app.data.chat_mut(chat_id).and_then(|c| c.messages.get_mut(i)) {
                    match m.reactions.iter().position(|r| *r == e) {
                        Some(k) => {
                            m.reactions.remove(k);
                        }
                        None => m.reactions.push(e),
                    }
                }
                app.save();
            }
            BubbleAction::Reply(quote) => {
                let quoted: Vec<String> = quote.lines().take(3).map(|l| format!("> {l}")).collect();
                app.draft = format!("{}\n\n{}", quoted.join("\n"), app.draft.trim_start());
                app.focus_composer = true;
            }
        }
    }
    out.state.clamped_offset().y + out.inner_rect.height() >= out.content_size.y - 40.0
}

enum BubbleAction {
    React(String),
    Reply(String),
}

#[allow(clippy::too_many_arguments)]
fn text_bubble(ui: &mut Ui, m: &Message, mine: bool, cl: f32, cr: f32, col: &Column, bot: &Bot, i: usize) -> Option<BubbleAction> {
    let pal = p();
    let (color, max) = if mine { (Color32::WHITE, USER_BUBBLE_MAX) } else { (pal.text, BOT_BUBBLE_MAX) };
    let pad_x = if mine { USER_PAD_X } else { BUBBLE_PAD_X };
    let r = markdown::layout(ui, &m.text, color, mine, bubble_text_width(col, max));
    // Always a horizontal pill: never narrower than it is tall.
    let height = (r.size.y + 2.0 * BUBBLE_PAD_Y).max(ONE_LINE_BUBBLE);
    let bubble = vec2((r.size.x + 2.0 * pad_x).max(MIN_BUBBLE_W).max(height + 16.0), height);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), bubble.y), Sense::hover());
    let left = if mine { cr - bubble.x } else { cl };
    let brect = Rect::from_min_size(pos2(left, row.top()), bubble);
    let fill = if mine { tint_user_bubble(bot.tint) } else { pal.bubble_agent };
    let one_line = height <= ONE_LINE_BUBBLE + 0.5;
    let radius = if one_line { (height / 2.0) as u8 } else { BUBBLE_RADIUS };
    if pal.dark {
        ui.painter().rect_filled(brect, CornerRadius::same(radius), fill);
    } else if mine {
        // Measured: your bubbles are about 5% lighter at the top than the bottom.
        widgets::shaded_pill(ui.painter(), brect, radius, widgets::mix(fill, Color32::WHITE, 0.05), fill);
    } else {
        // Measured: Bot bubbles run 242 to 239 grey with a 232 hairline.
        // (The fill may be see-through, so the shading is laid over it.)
        ui.painter().rect_filled(brect, CornerRadius::same(radius), fill);
        widgets::shaded_pill(ui.painter(), brect, radius, Color32::from_white_alpha(60), Color32::from_white_alpha(15));
        ui.painter().rect_stroke(brect, CornerRadius::same(radius), Stroke::new(0.7, Color32::from_black_alpha(7)), StrokeKind::Inside);
    }
    let origin = pos2(brect.left() + (bubble.x - r.size.x) / 2.0, brect.top() + (bubble.y - r.size.y) / 2.0);
    let origin = if r.size.x + 2.0 * pad_x >= MIN_BUBBLE_W { pos2(brect.left() + pad_x, origin.y) } else { origin };
    let bg = ui.interact(brect, ui.scope_id().with(("bubble", i)), Sense::click());
    let mut responses = r.paint(ui, origin);
    r.interact(ui, origin, ui.scope_id().with(("msg", i)));
    responses.push(bg);
    let text = markdown::plain(&m.text);
    for resp in &responses {
        resp.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(text.clone());
                ui.close();
            }
        });
    }
    let mut action = None;
    if !m.reactions.is_empty() {
        ui.add_space(4.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let mut x = if mine { cr } else { cl };
        for e in &m.reactions {
            let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(e.clone(), egui::FontId::proportional(14.0), pal.text));
            let w = g.size().x + 16.0;
            let rr = if mine { Rect::from_min_size(pos2(x - w, row.top()), vec2(w, 24.0)) } else { Rect::from_min_size(pos2(x, row.top()), vec2(w, 24.0)) };
            let resp = ui.interact(rr, ui.scope_id().with(("reaction", i, e)), Sense::click()).on_hover_text("Remove reaction");
            ui.painter().rect_filled(rr, CornerRadius::same(12), pal.elevated);
            ui.painter().rect_stroke(rr, CornerRadius::same(12), Stroke::new(1.0, pal.border), StrokeKind::Inside);
            ui.painter().galley(rr.center() - g.size() / 2.0, g, pal.text);
            if resp.clicked() {
                action = Some(BubbleAction::React(e.clone()));
            }
            x = if mine { rr.left() - 4.0 } else { rr.right() + 4.0 };
        }
    }
    // Hovering a Bot message shows three small buttons just outside it on the right,
    // level with its middle and 25.7 px apart (measured on the original).
    let zone = brect.expand2(vec2(0.0, 4.0)).union(Rect::from_min_size(pos2(brect.right(), brect.top() - 4.0), vec2(3.0 * (ACTION_SIZE + 4.0) + 8.0, brect.height().max(ACTION_SIZE) + 8.0)));
    if !mine && ui.rect_contains_pointer(zone) {
        let y = brect.center().y.max(brect.top() + ACTION_SIZE / 2.0);
        let mut x = brect.right() + 7.0 + ACTION_SIZE / 2.0;
        let react = action_button(ui, pos2(x, y), Icon::Smile, "Add reaction", (i, 0));
        egui::Popup::menu(&react).show(|ui| {
            ui.horizontal(|ui| {
                for e in REACTIONS {
                    if ui.button(egui::RichText::new(e).size(18.0)).clicked() {
                        action = Some(BubbleAction::React(e.to_string()));
                        ui.close();
                    }
                }
            });
        });
        x += ACTION_SIZE + 1.7;
        if action_button(ui, pos2(x, y), Icon::Reply, &format!("Reply to {} message", bot.name), (i, 1)).clicked() {
            action = Some(BubbleAction::Reply(text.clone()));
        }
        x += ACTION_SIZE + 1.7;
        let more = action_button(ui, pos2(x, y), Icon::Dots, "More message actions", (i, 2));
        egui::Popup::menu(&more).show(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(text.clone());
                ui.close();
            }
        });
    }
    action
}

fn action_button(ui: &mut Ui, c: egui::Pos2, icon: Icon, tip: &str, id: (usize, u8)) -> egui::Response {
    let pal = p();
    let r = Rect::from_center_size(c, vec2(ACTION_SIZE, ACTION_SIZE));
    let resp = ui.interact(r, ui.scope_id().with(("msg-action", id)), Sense::click()).on_hover_text(tip);
    ui.painter().rect_filled(r, CornerRadius::same(6), widgets::hover_fill(ui, &resp));
    widgets::draw_icon(ui.painter(), icon, c, pal.icon2);
    resp
}

/// A centred grey time between groups of messages ("Today 2:50 PM").
fn time_divider(ui: &mut Ui, cl: f32, cr: f32, label: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(pos2((cl + cr) / 2.0, row.center().y), Align2::CENTER_CENTER, label, small_font(), p().text2);
    ui.add_space(6.0);
}

/// While a Bot works: its face (turning) and a grey status line with a shimmer
/// sweeping across it, under the last message.
fn working_line(app: &mut BotApp, ui: &mut Ui, cl: f32, bot: &Bot, status: &str) {
    let pal = p();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    widgets::face(ui, pos2(cl + 14.0, row.center().y), 28.0, Look::of(bot), tex.as_ref(), Motion::Working);
    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(status.to_string(), ui_font(), pal.text3));
    let at = pos2(cl + 38.0, row.center().y - g.size().y / 2.0);
    let size = g.size();
    ui.painter().galley(at, g.clone(), pal.text3);
    let t = (ui.input(|i| i.time) as f32 / 1.6).fract();
    let band = 46.0;
    let x = at.x - band + t * (size.x + 2.0 * band);
    let clip = Rect::from_min_max(pos2(x, at.y), pos2(x + band, at.y + size.y)).intersect(ui.clip_rect());
    ui.painter().with_clip_rect(clip).galley(at, g, pal.text);
    ui.ctx().request_repaint();
}

/// A grey line under the last message saying why the reply failed (HTTP
/// status and a short reason, never the key), with a Retry link.
fn error_line(ui: &mut Ui, cl: f32, cr: f32, line: &str) -> bool {
    let pal = p();
    let text = format!("Couldn't get a reply · {line}");
    let g = ui.ctx().fonts_mut(|f| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, small_font(), pal.text3);
        job.wrap = egui::text::TextWrapping::truncate_at_width((cr - cl - 70.0).max(80.0));
        f.layout_job(job)
    });
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y.max(18.0) + 6.0), Sense::hover());
    let y = row.center().y;
    ui.painter().circle_stroke(pos2(cl + 7.0, y), 6.0, Stroke::new(1.2, pal.text3));
    ui.painter().text(pos2(cl + 7.0, y), Align2::CENTER_CENTER, "!", small_font(), pal.text3);
    let gx = cl + 20.0;
    let w = g.size().x;
    ui.painter().galley(pos2(gx, y - g.size().y / 2.0), g, pal.text3);
    let rg = ui.ctx().fonts_mut(|f| f.layout_no_wrap("Retry".into(), small_font(), pal.text));
    let rr = Rect::from_min_size(pos2(gx + w + 10.0, y - rg.size().y / 2.0), rg.size()).expand(3.0);
    let resp = ui.interact(rr, ui.scope_id().with("reply-retry"), Sense::click());
    let ink = if resp.hovered() { pal.text } else { pal.text2 };
    ui.painter().galley(rr.min + vec2(3.0, 3.0), rg, ink);
    if resp.hovered() {
        ui.painter().hline(rr.left() + 3.0..=rr.right() - 3.0, rr.bottom() - 2.0, Stroke::new(1.0, ink));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Opens a file with the program Windows uses for it.
fn open_with_system(path: &str) {
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
        eprintln!("Couldn't open {path}: {e}");
    }
}

/// A picture card (rounded, up to 320×200, no border) or a file card; returns its path when clicked.
fn attachment(app: &mut BotApp, ui: &mut Ui, a: &Attachment, cl: f32, cr: f32, mine: bool, key: (usize, usize)) -> Option<String> {
    let picture = if a.image { app.images.get(ui.ctx(), &a.path) } else { None };
    let size = match &picture {
        // A card a Bot made (the forecast) is shown bigger than a picture someone sent.
        Some((_, px)) if !mine && a.path.replace('\\', "/").contains("/cards/") || (!mine && a.path.replace('\\', "/").contains("/BotChat/pictures/")) => images::fit(*px, egui::vec2(430.0, 420.0)),
        Some((_, px)) => images::fit(*px, IMAGE_MAX),
        None => FILE_CARD,
    };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
    let left = if mine { cr - size.x } else { cl };
    let r = Rect::from_min_size(pos2(left, row.top()), size);
    let resp = ui.interact(r, ui.scope_id().with(("att", key)), Sense::click()).on_hover_text(&a.name);
    match picture {
        Some((tex, _)) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().add(RectShape::filled(r, CornerRadius::same(IMAGE_RADIUS), Color32::WHITE).with_texture(tex.id(), uv));
        }
        None => file_card(ui, r, a, &resp),
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked().then(|| a.path.clone())
}

fn file_card(ui: &Ui, r: Rect, a: &Attachment, resp: &egui::Response) {
    let pal = p();
    let radius = CornerRadius::same(IMAGE_RADIUS);
    ui.painter().rect_filled(r, radius, pal.elevated);
    ui.painter().rect_filled(r, radius, widgets::hover_fill(ui, resp));
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let icon_box = Rect::from_center_size(pos2(r.left() + 28.0, r.center().y), vec2(36.0, 36.0));
    ui.painter().rect_filled(icon_box, CornerRadius::same(8), pal.hover);
    widgets::draw_icon(ui.painter(), if a.image { Icon::Image } else { Icon::File }, icon_box.center(), pal.icon2);
    let text_left = r.left() + 54.0;
    let max_w = r.right() - text_left - 12.0;
    let name = ui.ctx().fonts_mut(|f| {
        let mut job = egui::text::LayoutJob::simple_singleline(a.name.clone(), ui_font(), pal.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
        f.layout_job(job)
    });
    ui.painter().galley(pos2(text_left, r.center().y - 18.0), name, pal.text);
    widgets::text_left(ui.painter(), pos2(text_left, r.center().y + 10.0), &a.kind_label(), small_font(), pal.text3);
}

/// A spoken message: play/pause, a waveform that fills as it plays (click to
/// jump), and its length. Only one plays at a time.
#[allow(clippy::too_many_arguments)]
fn memo_bubble(app: &mut BotApp, ui: &mut Ui, cl: f32, cr: f32, mine: bool, path: &str, secs: f32, tint: usize, i: usize) {
    let pal = p();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), MEMO_SIZE.y), Sense::hover());
    let left = if mine { cr - MEMO_SIZE.x } else { cl };
    let r = Rect::from_min_size(pos2(left, row.top()), MEMO_SIZE);
    let (fill, ink, faint) = if mine { (tint_user_bubble(tint), Color32::WHITE, Color32::from_white_alpha(110)) } else { (pal.bubble_agent, pal.text, pal.text4) };
    ui.painter().rect_filled(r, CornerRadius::same(BUBBLE_RADIUS), fill);
    let this = app.player.as_ref().is_some_and(|pl| pl.path == path);
    let playing = this && app.player.as_ref().is_some_and(|pl| pl.playing);
    let progress = if this { app.player.as_mut().map(|pl| pl.progress()).unwrap_or(0.0) } else { 0.0 };
    let button = pos2(r.left() + 24.0, r.center().y);
    let bresp = ui.interact(Rect::from_center_size(button, vec2(30.0, 30.0)), ui.scope_id().with(("memo-play", i)), Sense::click());
    ui.painter().circle_filled(button, 15.0, if mine { Color32::from_white_alpha(60) } else { pal.hover });
    widgets::draw_icon(ui.painter(), if playing { Icon::Pause } else { Icon::Play }, button, ink);
    if bresp.clicked() {
        app.play_memo(path, None);
    }
    let wave = Rect::from_min_max(pos2(r.left() + 48.0, r.top() + 10.0), pos2(r.right() - 52.0, r.bottom() - 10.0));
    let wresp = ui.interact(wave, ui.scope_id().with(("memo-seek", i)), Sense::click());
    let seed = path.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let step = wave.width() / MEMO_BARS as f32;
    for k in 0..MEMO_BARS {
        let n = seed.wrapping_mul(2654435761).wrapping_add(k as u32 * 40503) >> 13;
        let h = 4.0 + (n % 100) as f32 / 100.0 * (wave.height() - 4.0) * (0.55 + 0.45 * ((k as f32 * 0.7).sin().abs()));
        let x = wave.left() + step * (k as f32 + 0.5);
        let color = if (k as f32 + 0.5) / MEMO_BARS as f32 <= progress { ink } else { faint };
        ui.painter().line_segment([pos2(x, wave.center().y - h / 2.0), pos2(x, wave.center().y + h / 2.0)], Stroke::new(2.0, color));
    }
    if wresp.clicked() {
        if let Some(pos) = wresp.interact_pointer_pos() {
            app.play_memo(path, Some((pos.x - wave.left()) / wave.width()));
        }
    }
    let shown = if playing { secs * (1.0 - progress) } else { secs };
    ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, duration(shown), small_font(), ink);
}

/// A finished voice chat: one centred small grey line with a waveform icon,
/// its title and length ("Adding character support · 00:26") and Good / Bad.
/// Returns a rating click.
fn call_line(ui: &mut Ui, cl: f32, cr: f32, secs: u32, title: &str, rating: Option<bool>, i: usize) -> Option<bool> {
    let pal = p();
    let title = if title.is_empty() { "Voice chat" } else { title };
    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(format!("{title} · {}", clock(secs)), small_font(), pal.text2));
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    // Measured on the original: a 12 px waveform 7 px before the text, and two
    // 11 px thumbs 22 px apart starting 13 px after it, all drawn finely.
    const K: f32 = 0.8;
    const THUMB: f32 = 20.0;
    const THUMB_STEP: f32 = 22.0;
    let w = 19.0 + g.size().x + 8.0 + THUMB_STEP + THUMB;
    let x0 = (cl + cr) / 2.0 - w / 2.0;
    widgets::draw_icon_k(ui.painter(), Icon::Wave, pos2(x0 + 6.0, row.center().y), pal.text2, K);
    ui.painter().galley(pos2(x0 + 19.0, row.center().y - g.size().y / 2.0), g.clone(), pal.text2);
    let mut x = x0 + 19.0 + g.size().x + 8.0 + THUMB / 2.0;
    let mut out = None;
    for (good, icon, tip) in [(true, Icon::ThumbUp, "Good"), (false, Icon::ThumbDown, "Bad")] {
        let c = pos2(x, row.center().y);
        let r = Rect::from_center_size(c, vec2(THUMB, THUMB));
        let resp = ui.interact(r, ui.scope_id().with(("msg-action", (i, if good { 3u8 } else { 4u8 }))), Sense::click()).on_hover_text(tip);
        ui.painter().rect_filled(r, CornerRadius::same(5), if rating == Some(good) { pal.active } else { widgets::hover_fill(ui, &resp) });
        widgets::draw_icon_k(ui.painter(), icon, c, pal.icon2, K);
        if resp.clicked() {
            out = Some(good);
        }
        x += THUMB_STEP;
    }
    out
}

#[allow(dead_code)]
fn call_turns(ui: &mut Ui, cl: f32, cr: f32, turns: &[Turn]) {
    let pal = p();
    {
        for t in turns {
            ui.add_space(4.0);
            let who = if t.who == Sender::User { "You" } else { "Bot" };
            let text = format!("{}  {who}: {}", t.at, t.text);
            let width = (cr - cl) * 0.7;
            let g = ui.ctx().fonts_mut(|f| f.layout(text, small_font(), pal.text2, width));
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
            ui.painter().galley(pos2((cl + cr) / 2.0 - width / 2.0, row.top()), g, pal.text2);
        }
    }
}

/// A Bot's question as a card of lettered options to tap, under its message.
/// Measured on the original: as wide as a Bot bubble, an 18 px radius and a
/// hairline; the heading 15 px in from the left; 41 px rows, each with a 23 px
/// lettered square and the option 49 px in. Until it's answered the squares
/// are in the Bot's colour; afterwards the whole card is grey. Only the latest
/// question can be answered. With `multi` ("Choose all that apply") options
/// are ticked and sent together. Returns the answer when one is given.
fn question_card(ui: &mut Ui, bot: &Bot, left: f32, width: f32, m: &Message, open: bool, msg: usize) -> Option<String> {
    const ROW: f32 = 41.0;
    let pal = p();
    let tint = tint_button(bot.tint);
    ui.add_space(GAP_IN_TURN + 6.0);
    let n = m.choices.len();
    let ink = if open { pal.text } else { pal.text3 };
    let head = (!m.question.trim().is_empty()).then(|| ui.ctx().fonts_mut(|f| f.layout(m.question.trim().to_string(), widgets::chip_font(), ink, width - 30.0)));
    let head_h = head.as_ref().map_or(0.0, |g| g.size().y + 10.0);
    let sub_h = if m.multi { 20.0 } else { 0.0 };
    let send_h = if m.multi && open { 46.0 } else { 0.0 };
    let pick_id = ui.scope_id().with(("ask-picked", msg));
    let mut picked: Vec<bool> = ui.ctx().data(|d| d.get_temp(pick_id)).unwrap_or_default();
    picked.resize(n, false);
    let h = 14.0 + head_h + sub_h + ROW * n as f32 + 8.0 + send_h;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let card = Rect::from_min_size(pos2(left, row.top()), vec2(width, h));
    ui.painter().rect_filled(card, CornerRadius::same(18), pal.elevated);
    ui.painter().rect_stroke(card, CornerRadius::same(18), Stroke::new(1.0, pal.border_soft), StrokeKind::Inside);
    let mut y = card.top() + 14.0;
    if let Some(g) = head {
        ui.painter().galley(pos2(card.left() + 15.0, y), g, ink);
        y += head_h;
    }
    if m.multi {
        widgets::text_left(ui.painter(), pos2(card.left() + 15.0, y + 6.0), "Choose all that apply", small_font(), pal.text3);
        y += sub_h;
    }
    let mut out = None;
    for (k, c) in m.choices.iter().enumerate() {
        let r = Rect::from_min_size(pos2(card.left() + 6.0, y), vec2(width - 12.0, ROW));
        let resp = ui.interact(r, ui.scope_id().with(("ask", msg, k)), if open { Sense::click() } else { Sense::hover() });
        if open {
            ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), CornerRadius::same(10), widgets::hover_fill(ui, &resp));
        }
        let badge = Rect::from_center_size(pos2(card.left() + 26.5, r.center().y), vec2(23.0, 23.0));
        let on = open && (!m.multi || picked[k]);
        let letter_ink = if on {
            ui.painter().rect_filled(badge, CornerRadius::same(6), tint);
            Color32::WHITE
        } else if open {
            ui.painter().rect_filled(badge, CornerRadius::same(6), tint.gamma_multiply(0.16));
            tint
        } else {
            ui.painter().rect_stroke(badge, CornerRadius::same(6), Stroke::new(1.0, pal.border), StrokeKind::Inside);
            pal.text3
        };
        ui.painter().text(badge.center(), Align2::CENTER_CENTER, ((b'A' + (k as u8).min(25)) as char).to_string(), small_font(), letter_ink);
        let mut job = egui::text::LayoutJob::simple_singleline(c.clone(), msg_font(), ink);
        job.wrap = egui::text::TextWrapping { max_width: (width - 49.0 - 15.0).max(40.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(pos2(card.left() + 49.0, r.center().y - g.size().y / 2.0), g, ink);
        if resp.clicked() {
            if m.multi {
                picked[k] = !picked[k];
            } else {
                out = Some(c.clone());
            }
        }
        y += ROW;
    }
    if m.multi && open {
        let any = picked.iter().any(|p| *p);
        let b = Rect::from_min_size(pos2(card.right() - 15.0 - 72.0, y + 6.0), vec2(72.0, 32.0));
        let resp = ui.interact(b, ui.scope_id().with(("ask-send", msg)), Sense::click());
        ui.painter().rect_filled(b, CornerRadius::same(16), if any { tint } else { pal.hover });
        ui.painter().text(b.center(), Align2::CENTER_CENTER, "Send", ui_font(), if any { Color32::WHITE } else { pal.text3 });
        if resp.clicked() && any {
            out = Some(m.choices.iter().zip(&picked).filter(|(_, on)| **on).map(|(c, _)| c.as_str()).collect::<Vec<_>>().join(", "));
            picked.iter_mut().for_each(|p| *p = false);
        }
        ui.ctx().data_mut(|d| d.insert_temp(pick_id, picked));
    }
    out
}

/// Tap-to-answer buttons under a Bot question. Only the latest question can be answered.
#[allow(dead_code)]
fn choice_buttons(ui: &mut Ui, left: f32, choices: &[String], open: bool, msg: usize) -> Option<String> {
    let pal = p();
    ui.add_space(GAP_IN_TURN);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let mut x = left;
    let mut picked = None;
    for (k, c) in choices.iter().enumerate() {
        let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(c.clone(), ui_font(), pal.text));
        let r = Rect::from_min_size(pos2(x, row.top()), vec2(g.size().x + 28.0, 32.0));
        let sense = if open { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, ui.scope_id().with(("choice", msg, k)), sense);
        ui.painter().rect_filled(r, CornerRadius::same(16), pal.elevated);
        if open {
            ui.painter().rect_filled(r, CornerRadius::same(16), widgets::hover_fill(ui, &resp));
        }
        ui.painter().rect_stroke(r, CornerRadius::same(16), Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let color = if open { pal.text } else { pal.text3 };
        ui.painter().galley(r.center() - g.size() / 2.0, g, color);
        if resp.clicked() {
            picked = Some(c.clone());
        }
        x = r.right() + 8.0;
    }
    picked
}

/// A new chat: the Bot's face and name (estimated: the real empty chat wasn't viewed).
fn empty_state(app: &mut BotApp, ui: &mut Ui, bot: &Bot, height: f32) {
    let pal = p();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height.max(200.0)), Sense::hover());
    let c = rect.center() - vec2(0.0, 30.0);
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    widgets::face(ui, c - vec2(0.0, 30.0), 64.0, Look::of(bot), tex.as_ref(), Motion::Idle);
    ui.painter().text(c + vec2(0.0, 20.0), Align2::CENTER_CENTER, &bot.name, bold_font(17.0), pal.text);
    if !bot.title.is_empty() {
        ui.painter().text(c + vec2(0.0, 44.0), Align2::CENTER_CENTER, &bot.title, ui_font(), pal.text3);
    }
}

/// The window colour at `a` opacity, rounded so faint steps don't show as bands.
fn chrome_at(a: f32) -> Color32 {
    let c = p().chrome;
    let alpha = (a.clamp(0.0, 1.0) * 255.0).round();
    let ch = |v: u8| (v as f32 * alpha / 255.0).round() as u8;
    Color32::from_rgba_premultiplied(ch(c.r()), ch(c.g()), ch(c.b()), alpha as u8)
}

/// The transcript slides under the top bar and the message box: a short, gentle
/// fade (the real app's chromeFadeTop gradient), with no solid bar.
fn fades(ui: &Ui, rect: Rect, composer_top: f32) {
    let width = rect.width() - 10.0;
    let steps = 16;
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let h = TOP_FADE / steps as f32;
        let r = Rect::from_min_size(pos2(rect.left(), rect.top() + t * TOP_FADE), vec2(width, h + 0.5));
        ui.painter().rect_filled(r, 0.0, chrome_at((1.0 - t).clamp(0.0, 1.0)));
    }
    let start = composer_top - BOTTOM_FADE;
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let h = BOTTOM_FADE / steps as f32;
        let r = Rect::from_min_size(pos2(rect.left(), start + t * BOTTOM_FADE), vec2(width, h + 0.5));
        ui.painter().rect_filled(r, 0.0, chrome_at(t.powf(1.3)));
    }
    let below = Rect::from_min_max(pos2(rect.left(), composer_top), pos2(rect.left() + width, rect.bottom()));
    ui.painter().rect_filled(below, 0.0, p().chrome);
}

/// A small round button that scrolls back to the newest message.
fn jump_to_latest(app: &mut BotApp, ui: &mut Ui, center: egui::Pos2) {
    let pal = p();
    let r = Rect::from_center_size(center, vec2(32.0, 32.0));
    let resp = ui.interact(r, ui.scope_id().with("jump-latest"), Sense::click());
    ui.painter().add(widgets::wide_shadow().as_shape(r, CornerRadius::same(16)));
    ui.painter().circle_filled(center, 16.0, pal.elevated);
    ui.painter().circle_filled(center, 16.0, widgets::hover_fill(ui, &resp));
    ui.painter().circle_stroke(center, 15.5, Stroke::new(1.0, pal.border_soft));
    widgets::draw_icon(ui.painter(), Icon::ArrowDown, center, pal.icon);
    if resp.clicked() {
        app.scroll_to_bottom = true;
    }
}

/// A short message above the message box, with an optional link into Settings.
fn notice(app: &mut BotApp, ui: &mut Ui, col: &Column, composer_top: f32) {
    let Some(n) = &app.notice else { return };
    let pal = p();
    let text = ui.ctx().fonts_mut(|f| f.layout(n.text.clone(), ui_font(), pal.text2, (col.right - col.left) * 0.7));
    let link = n.action.as_ref().map(|(l, _)| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.clone(), ui_font(), pal.accent)));
    let w = text.size().x + link.as_ref().map_or(0.0, |g| g.size().x + 14.0) + 28.0;
    let h = text.size().y + 14.0;
    let r = Rect::from_min_size(pos2((col.left + col.right) / 2.0 - w / 2.0, composer_top - h - 12.0), vec2(w, h));
    ui.painter().add(widgets::wide_shadow().as_shape(r, CornerRadius::same(12)));
    ui.painter().rect_filled(r, CornerRadius::same(12), pal.elevated);
    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let text_w = text.size().x;
    ui.painter().galley(pos2(r.left() + 14.0, r.top() + 7.0), text, pal.text2);
    let mut go = None;
    if let (Some(g), Some((_, target))) = (link, n.action.clone()) {
        let lr = Rect::from_min_size(pos2(r.left() + 28.0 + text_w, r.center().y - g.size().y / 2.0), g.size());
        let resp = ui.interact(lr, ui.scope_id().with("notice-link"), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().galley(lr.min, g, pal.accent);
        if resp.clicked() {
            go = Some(target);
        }
    }
    match go {
        Some(NoticeGo::Settings(tab, row)) => {
            app.notice = None;
            app.open_settings(ui, tab, Some(row));
        }
        Some(NoticeGo::Retry) => app.retry(ui),
        None => {}
    }
}

fn top_bar(app: &mut BotApp, ui: &mut Ui, rect: Rect, col: &Column) {
    let pal = p();
    // Empty parts of the top strip move the window; a double-click maximises it.
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TOP_BAR_HEIGHT));
    let drag = ui.interact(strip, ui.scope_id().with("drag-strip"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }

    let bot = app.data.current_bot();
    let center_x = (col.left + col.right) / 2.0;
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    let motion = if app.working(bot.id).is_some() { Motion::Working } else { Motion::Still };
    let limit = if app.info_open { rect.right() - 16.0 } else { rect.right() - CAPTION_AREA };
    let share_right = (col.right + 5.0).min(limit);
    let now = ui.input(|i| i.time);
    let narrow = ui.ctx().content_rect().width() < NARROW_WINDOW;
    // The name chip stops 9 px short of Share rather than sliding under it.
    let share_left = share_right - if app.info_open { 36.0 } else if narrow { 39.0 } else { SHARE_SIZE.x };
    let fit = Some((rect.left() + 157.0, share_left - 9.0));
    let resp = widgets::bot_chip(ui, pos2(center_x, rect.top() + 30.5), Look::of(&bot), tex.as_ref(), &bot.name, motion, "bot-pill", fit).on_hover_text("View conversation details");
    if resp.clicked() {
        app.info_open = !app.info_open;
    }
    if app.info_open || narrow {
        // With the info pane open, or in a narrow window, Share shrinks to a round icon button.
        let c = pos2(share_right - if app.info_open { 18.0 } else { 21.0 }, rect.top() + 31.0);
        let r = Rect::from_center_size(c, vec2(36.0, 36.0));
        let sresp = ui.interact(r, ui.scope_id().with("share-icon"), Sense::click()).on_hover_text("Share");
        widgets::card(ui, r, &sresp);
        widgets::draw_icon(ui.painter(), if now < app.share_copied_until { Icon::Check } else { Icon::Upload }, c, pal.icon);
        if sresp.clicked() {
            ui.ctx().copy_text(app.share_text());
            app.share_copied_until = now + SHARE_COPIED_SECONDS;
        }
        return;
    }
    let share = Rect::from_min_size(pos2(share_right - SHARE_SIZE.x, rect.top() + 14.0), SHARE_SIZE);
    let sresp = ui.interact(share, ui.scope_id().with("share"), Sense::click());
    widgets::card(ui, share, &sresp);
    let label = if now < app.share_copied_until { "Copied" } else { "Share" };
    ui.painter().text(share.center(), Align2::CENTER_CENTER, label, ui_font(), pal.text);
    if sresp.clicked() {
        ui.ctx().copy_text(app.share_text());
        app.share_copied_until = now + SHARE_COPIED_SECONDS;
    }
}

/// The panel button ("Toggle compact sidebar") and New chat, while the side panel is hidden.
pub fn top_left_buttons(app: &mut BotApp, ui: &mut Ui, full: Rect, side_w: f32) {
    if app.panel_mode() != PanelMode::Hidden || side_w > 1.0 {
        return;
    }
    let side = pos2(full.left() + 44.0, full.top() + 28.0);
    if widgets::round_button(ui, side, Icon::Sidebar, "Toggle compact sidebar").clicked() {
        app.toggle_panel();
    }
    let current = app.data.current_bot().id;
    let other_unread = app.data.chats.iter().any(|c| c.unread && c.bot_id != current);
    if other_unread {
        let dot = side + vec2(13.0, -13.0);
        ui.painter().circle_filled(dot, 5.0, p().chrome);
        ui.painter().circle_filled(dot, 3.6, p().accent);
    }
    let plus = pos2(full.left() + 87.0, full.top() + 28.0);
    if widgets::round_button(ui, plus, Icon::Plus, "New chat").clicked() {
        app.new_chat();
    }
}

fn composer_height(app: &BotApp, ui: &Ui, col: &Column) -> f32 {
    let wrap_w = (col.right - 82.0 - (col.left + 45.0)).max(50.0);
    let text_h = ui.ctx().fonts_mut(|f| f.layout(app.draft.clone(), msg_font(), p().text, wrap_w)).size().y.max(MSG_LINE);
    let chips = if app.draft_files.is_empty() { 0.0 } else { CHIP + 12.0 };
    (text_h + 20.0 + chips).clamp(COMPOSER_HEIGHT, COMPOSER_MAX_HEIGHT)
}

fn composer(app: &mut BotApp, ui: &mut Ui, rect: Rect, col: &Column, height: f32) {
    let pal = p();
    let bot = app.data.current_bot();
    let bottom = rect.bottom() - COMPOSER_BOTTOM;
    let r = Rect::from_min_max(pos2(col.left, bottom - height), pos2(col.right, bottom));
    let radius = CornerRadius::same(21);
    ui.painter().add(widgets::soft_shadow().as_shape(r, radius));
    ui.painter().rect_filled(r, radius, pal.elevated);
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0, pal.border), StrokeKind::Inside);

    if !app.draft_files.is_empty() {
        draft_chips(app, ui, Rect::from_min_size(r.min + vec2(12.0, 10.0), vec2(r.width() - 24.0, CHIP)));
    }

    // Measured: three 28 px circles, centres 23.5 px from the left and 59.5 / 23.5 px from the right.
    let row_y = r.bottom() - 21.0;
    let plus_center = pos2(r.left() + 23.5, row_y);
    if widgets::small_circle(ui, plus_center, COMPOSER_BUTTON, pal.hover, Icon::Plus, pal.icon2, "Composer actions").clicked() {
        app.menu = if app.menu == Menu::Plus { Menu::None } else { Menu::Plus };
    }
    // Measured on the original: the plus button's circle has a hairline round it.
    ui.painter().circle_stroke(plus_center, COMPOSER_BUTTON / 2.0 - 0.35, Stroke::new(0.7, pal.border));
    if app.menu == Menu::Plus {
        app.menu_anchor = Rect::from_center_size(plus_center, vec2(COMPOSER_BUTTON, COMPOSER_BUTTON));
    }
    let listening = app.dictation.is_some();
    let mic_fill = if listening { tint_button(bot.tint) } else { pal.hover };
    let mic_ink = if listening { Color32::WHITE } else { pal.icon2 };
    let mic_center = pos2(r.right() - 59.5, row_y);
    if listening {
        let level = app.dictation.as_ref().map(|d| d.level).unwrap_or(0.0);
        ui.painter().circle_filled(mic_center, COMPOSER_BUTTON / 2.0 + 2.0 + level * 6.0, tint_button(bot.tint).gamma_multiply(0.25));
    }
    let mic_tip = if listening { "Stop voice input" } else { "Start voice input" };
    if widgets::small_circle(ui, mic_center, COMPOSER_BUTTON, mic_fill, Icon::Mic, mic_ink, mic_tip).clicked() {
        app.toggle_dictation(ui);
    }
    let can_send = !app.draft.trim().is_empty() || !app.draft_files.is_empty();
    let (icon, tip) = if can_send { (Icon::Send, "Send") } else { (Icon::Wave, "Start voice chat") };
    let send_resp = widgets::small_circle(ui, pos2(r.right() - 23.5, row_y), COMPOSER_BUTTON, tint_button(bot.tint), icon, Color32::WHITE, tip);

    let edit_id = ui.scope_id().with("composer-text");
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let ctrl_sends = app.data.settings.send_with_ctrl_enter;
    let enter = focused && ui.input_mut(|i| i.consume_key(if ctrl_sends { Modifiers::COMMAND } else { Modifiers::NONE }, Key::Enter));
    let text_top = if app.draft_files.is_empty() { r.top() + 10.0 } else { r.top() + CHIP + 22.0 };
    let edit_rect = Rect::from_min_max(pos2(col.left + 45.0, text_top), pos2(col.right - 82.0, r.bottom() - 10.0));
    if listening {
        dictation_strip(app, ui, edit_rect);
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(edit_rect));
    let hint_text = if listening { String::new() } else { format!("Message {}", bot.name) };
    let hint = egui::RichText::new(hint_text).color(pal.text4).font(msg_font());
    let mut resp = None;
    egui::ScrollArea::vertical().id_salt("composer-scroll").max_height(edit_rect.height()).auto_shrink([false, true]).stick_to_bottom(true).show(&mut child, |ui| {
        // The hint is drawn in egui's "weak text" colour whatever colour it's given
        // (it measured 119 where the original's is 164), so that colour is set here.
        ui.visuals_mut().weak_text_color = Some(pal.text4);
        let edit = egui::TextEdit::multiline(&mut app.draft)
            .id(edit_id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(msg_font())
            .text_color(pal.text)
            .hint_text(hint)
            .desired_rows(1)
            .desired_width(edit_rect.width())
            .return_key(egui::KeyboardShortcut::new(if ctrl_sends { Modifiers::NONE } else { Modifiers::SHIFT }, Key::Enter));
        resp = Some(ui.add(edit));
    });
    let Some(resp) = resp else { return };
    // Right-click: Paste (same as Ctrl+V: text, pictures and copied files), Copy, Select all.
    let mut paste = false;
    resp.context_menu(|ui| {
        if ui.button("Paste").clicked() {
            paste = true;
            ui.close();
        }
        if ui.add_enabled(!app.draft.is_empty(), egui::Button::new("Copy all")).clicked() {
            ui.ctx().copy_text(app.draft.clone());
            ui.close();
        }
    });
    if paste {
        app.paste_into_composer();
    }
    if app.focus_composer && !app.modal_open() && app.screenshot.is_none() {
        resp.request_focus();
        app.focus_composer = false;
    }
    if enter || (send_resp.clicked() && can_send) {
        app.dictation = None;
        app.send(ui);
        resp.request_focus();
    } else if send_resp.clicked() {
        app.start_call(ui);
    }
}

/// While dictating: a live level meter, the words being heard, and a stop control.
fn dictation_strip(app: &mut BotApp, ui: &mut Ui, area: Rect) {
    let pal = p();
    let Some(d) = app.dictation.as_ref() else { return };
    let (level, partial, ready) = (d.level, d.partial.clone(), d.ready);
    let y = area.top() + MSG_LINE / 2.0;
    let x0 = if app.draft.is_empty() { area.left() } else { return };
    for k in 0..5 {
        let h = 3.0 + level * 14.0 * [0.5, 0.9, 1.0, 0.8, 0.6][k];
        let x = x0 + 2.0 + k as f32 * 4.0;
        ui.painter().line_segment([pos2(x, y - h / 2.0), pos2(x, y + h / 2.0)], Stroke::new(2.0, pal.danger));
    }
    let text = if !ready {
        "Starting the microphone…".to_string()
    } else if partial.is_empty() {
        "Listening… (Esc to stop)".to_string()
    } else {
        partial
    };
    widgets::text_left(ui.painter(), pos2(x0 + 26.0, y), &text, msg_font(), pal.text3);
}

/// Whether the call bar shows what's being said under its dots (the chat button on it).
static CALL_CAPTIONS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The live call, in place of the message box: the
/// Bot's face (moving while either of you talks), a row of dots that follows
/// the voices, then settings, words on or off, mute and a red hang-up.
fn call_bar(app: &mut BotApp, ui: &mut Ui, r: Rect) {
    let pal = p();
    let now = ui.input(|i| i.time);
    let Some(call) = app.call.as_ref() else { return };
    let (bot_id, phase, muted, level, secs, heard) = (call.bot_id, call.phase, call.muted, call.level, call.seconds(now), call.heard.clone());
    let note = call.note.clone();
    let bot = app.data.bot(bot_id).cloned().unwrap_or_else(|| app.data.current_bot());
    // Short: no wider than it needs to be, in the middle of where the message box was.
    let r = if r.width() > 560.0 { Rect::from_center_size(r.center(), egui::vec2(560.0, r.height())) } else { r };
    // A white pill: face, a row of dots in the Bot's colour that
    // moves with the voices, then settings, words, mute and a red hang-up.
    let radius = CornerRadius::same((r.height() / 2.0) as u8);
    ui.painter().add(widgets::soft_shadow().as_shape(r, radius));
    ui.painter().rect_filled(r, radius, pal.elevated);
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let talking = match phase {
        CallPhase::Speaking => 0.5 + 0.5 * ((now * 9.0).sin() as f32).abs(),
        CallPhase::Listening if !muted => level,
        _ => 0.0,
    };
    let colour = tint_avatar(bot.tint);
    let face_c = pos2(r.left() + 38.0, r.center().y);
    let tex = app.images.texture(ui.ctx(), bot.picture.as_deref());
    // A row of dots in the Bot's colour: pale when quiet, and a darker run
    // of them that grows with the voice (yours while it listens, the Bot's while it speaks)
    // or sweeps along while it thinks.
    let captions = CALL_CAPTIONS.load(std::sync::atomic::Ordering::Relaxed);
    let line_l = r.left() + 74.0;
    let line_r = (r.right() - 250.0).max(line_l + 20.0);
    let y = if captions { r.center().y - 7.0 } else { r.center().y };
    let step = 9.0;
    let count = (((line_r - line_l) / step).floor() as usize).max(3);
    let quiet = muted || matches!(phase, CallPhase::Connecting);
    for k in 0..count {
        let at = k as f32 / (count - 1) as f32;
        // How lit this dot is, 0 to 1.
        let lit = match phase {
            _ if quiet => 0.0,
            // The darker run sits at the right-hand end and reaches further left the louder it is.
            CallPhase::Speaking => ((at - (1.0 - (0.25 + 0.75 * talking))) * 6.0).clamp(0.0, 1.0),
            CallPhase::Listening => ((at - (1.0 - (0.12 + 0.88 * level.min(1.0)))) * 6.0).clamp(0.0, 1.0),
            CallPhase::Thinking => {
                let head = (now * 0.9).fract() as f32;
                (1.0 - ((at - head).abs() * 7.0)).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        let ink = if quiet { pal.text3.gamma_multiply(0.35) } else { colour.gamma_multiply(0.28 + 0.72 * lit) };
        ui.painter().circle_filled(pos2(line_l + k as f32 * step, y), 1.7 + 0.9 * lit, ink);
    }
    // Words under the dots only when the chat button has turned them on, or there's something you need to know.
    let words = match phase {
        CallPhase::Connecting => "Connecting…".to_string(),
        CallPhase::Listening if muted => "Muted".to_string(),
        _ if !captions => String::new(),
        CallPhase::Listening if !heard.is_empty() => heard.clone(),
        CallPhase::Listening if !note.is_empty() && secs < 10 => note.clone(),
        CallPhase::Thinking if !heard.is_empty() && heard != "…" => format!("“{heard}”"),
        _ => duration(secs as f32),
    };
    if !words.is_empty() {
        let g = ui.ctx().fonts_mut(|f| {
            let mut job = egui::text::LayoutJob::simple_singleline(words, small_font(), pal.text3);
            job.wrap = egui::text::TextWrapping::truncate_at_width(line_r - line_l);
            f.layout_job(job)
        });
        ui.painter().galley(pos2(line_l, r.center().y + 4.0), g, pal.text3);
    }
    // Four round buttons: settings, words on or off, mute, and a red hang-up.
    // (A soft grey a little darker than the bar, in light and dark themes alike.)
    let soft = pal.elevated.lerp_to_gamma(pal.text3, 0.14);
    let gear_c = pos2(r.right() - 208.0, r.center().y);
    if widgets::small_circle(ui, gear_c, 46.0, soft, Icon::Gear, pal.icon2, "Call settings").clicked() {
        app.open_settings(ui, crate::app::SettingsTab::General, None);
    }
    let words_c = pos2(r.right() - 153.0, r.center().y);
    let words_ink = if captions { colour } else { pal.icon2 };
    if widgets::small_circle(ui, words_c, 46.0, soft, Icon::Chat, words_ink, if captions { "Hide what's being said" } else { "Show what's being said" }).clicked() {
        CALL_CAPTIONS.store(!captions, std::sync::atomic::Ordering::Relaxed);
    }
    let mute_c = pos2(r.right() - 98.0, r.center().y);
    let mute_ink = if muted { pal.chrome } else { pal.icon2 };
    if widgets::small_circle(ui, mute_c, 46.0, soft, if muted { Icon::MicOff } else { Icon::Mic }, mute_ink, if muted { "Unmute" } else { "Mute" }).clicked() {
        app.toggle_mute();
    }
    let hang_c = pos2(r.right() - 40.0, r.center().y);
    if widgets::small_circle(ui, hang_c, 52.0, Color32::from_rgb(0xe7, 0x2e, 0x3b), Icon::HangUp, Color32::WHITE, "End call").clicked() {
        app.hang_up(ui);
    }
    if bot_id != app.data.current_bot().id {
        // Back to the call's chat from anywhere.
        let back = ui.interact(Rect::from_min_max(r.min, pos2(line_r, r.max.y)), ui.scope_id().with("call-return"), Sense::click());
        if back.clicked() {
            app.chat_with(bot_id);
        }
    }
    let motion = match phase {
        CallPhase::Speaking => Motion::Speaking(talking),
        CallPhase::Listening => Motion::Listening,
        CallPhase::Thinking => Motion::Working,
        CallPhase::Connecting => Motion::Idle,
    };
    widgets::face(ui, face_c, 34.0, Look::of(&bot), tex.as_ref(), motion);
}

/// Pictures and files waiting to be sent, each with a small × to remove it.
fn draft_chips(app: &mut BotApp, ui: &mut Ui, area: Rect) {
    let pal = p();
    let mut x = area.left();
    let mut remove = None;
    let files = app.draft_files.clone();
    for (k, a) in files.iter().enumerate() {
        let picture = if a.image { app.images.get(ui.ctx(), &a.path) } else { None };
        let w = if picture.is_some() { CHIP } else { 200.0 };
        if x + w > area.right() {
            break;
        }
        let r = Rect::from_min_size(pos2(x, area.top()), vec2(w, CHIP));
        let card_resp = ui.interact(r, ui.scope_id().with(("chip", k)), Sense::hover());
        match picture {
            Some((tex, _)) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().add(RectShape::filled(r, CornerRadius::same(10), Color32::WHITE).with_texture(tex.id(), uv));
            }
            None => file_card(ui, r, a, &card_resp),
        }
        let x_center = pos2(r.right() - 4.0, r.top() + 4.0);
        let xr = Rect::from_center_size(x_center, vec2(18.0, 18.0));
        let resp = ui.interact(xr, ui.scope_id().with(("chip-x", k)), Sense::click()).on_hover_text("Remove");
        ui.painter().circle_filled(x_center, 9.0, pal.base);
        let s = Stroke::new(1.4, pal.chrome);
        ui.painter().line_segment([x_center - vec2(3.0, 3.0), x_center + vec2(3.0, 3.0)], s);
        ui.painter().line_segment([x_center + vec2(-3.0, 3.0), x_center + vec2(3.0, -3.0)], s);
        if resp.clicked() {
            remove = Some(k);
        }
        x = r.right() + 8.0;
    }
    if let Some(k) = remove {
        app.draft_files.remove(k);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn durations_read_like_a_clock() {
        assert_eq!(super::duration(42.4), "0:42");
        assert_eq!(super::duration(125.0), "2:05");
        assert_eq!(super::duration(3725.0), "1:02:05");
    }
}
