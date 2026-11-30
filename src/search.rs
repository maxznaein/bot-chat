//! The search palette (search button or Ctrl+K). Results are grouped in the real
//! palette's order (index.eager-app.js section map): Bots, Chats, Pages, Plugins,
//! Actions, Settings, Routines, Files, Links, Messages. This version makes no
//! Pages or Plugins, so those groups never appear. Up/Down pick, Enter opens, Esc closes.

use crate::app::{BotApp, SettingsTab};
use crate::model::Sender;
use crate::theme::*;
use crate::widgets::{self, Icon};
use egui::epaint::CornerRadius;
use egui::{pos2, vec2, Color32, Id, Key, Order, Rect, Sense, Stroke, Ui};

// Measured on the original at 960 x 1020 (150%): the palette fills the window
// but for 24 px on the left, 16 on the right and 60 above and below; the search
// line is 20 px text starting 58 px in; rows are 58 px with a 29 px face or
// round icon 37 px in, the title 66 px in and one grey line under it; the
// picked row has a rounded fill 11 px in from each side.
const MAX_WIDTH: f32 = 760.0;
const MARGIN_L: f32 = 24.0;
const MARGIN_R: f32 = 16.0;
const MARGIN_Y: f32 = 60.0;
const FIELD_H: f32 = 64.0;
const ROW_H: f32 = 58.0;
const MAX_PER_GROUP: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    OpenSettings,
    NewChat,
    NewBot,
    ToggleSidebar,
    ToggleInfo,
    Dictate,
    Call,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Bot(u64),
    Chat(u64),
    Action(Action),
    Setting(SettingsTab, &'static str),
    Routine(u64),
    File(String),
    Link(String),
    Message(u64),
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub group: &'static str,
    pub title: String,
    pub detail: String,
    pub icon: Icon,
    pub target: Target,
}

const ACTIONS: [(&str, &str, Action, Icon); 7] = [
    ("Open settings", "", Action::OpenSettings, Icon::Gear),
    ("New chat", "", Action::NewChat, Icon::Chat),
    ("New Bot", "", Action::NewBot, Icon::Plus),
    ("Toggle compact sidebar", "", Action::ToggleSidebar, Icon::Sidebar),
    ("Toggle Bot info", "", Action::ToggleInfo, Icon::Dots),
    ("Dictate", "", Action::Dictate, Icon::Mic),
    ("Start a voice call", "", Action::Call, Icon::Phone),
];

fn has(text: &str, q: &str) -> bool {
    q.is_empty() || text.to_lowercase().contains(q)
}

/// Web links mentioned in messages.
fn links_in(text: &str) -> Vec<String> {
    crate::markdown::inline(&text.replace('\n', " ")).into_iter().filter_map(|r| r.link).collect()
}

/// Everything that matches `query`, in group order, at most a few per group.
pub fn find(app: &BotApp, query: &str) -> Vec<Hit> {
    let q = query.trim().to_lowercase();
    let d = &app.data;
    let mut hits = Vec::new();
    let mut push = |group: &'static str, items: Vec<Hit>| hits.extend(items.into_iter().take(MAX_PER_GROUP).map(|h| Hit { group, ..h }));
    let hit = |title: String, detail: String, icon: Icon, target: Target| Hit { group: "", title, detail, icon, target };

    // A Bot's row shows the last thing said in its chat, as the original does.
    push(
        "Bots",
        d.bots
            .iter()
            .filter(|b| has(&b.name, &q) || has(&b.title, &q))
            .map(|b| {
                let said = d.last_said(b.id);
                hit(b.name.clone(), if said.is_empty() { b.title.clone() } else { said }, Icon::Chat, Target::Bot(b.id))
            })
            .collect(),
    );
    push(
        "Chats",
        d.chats
            .iter()
            .filter(|c| !c.messages.is_empty() && has(&c.title, &q))
            .map(|c| hit(c.title.clone(), d.bot(c.bot_id).map(|b| b.name.clone()).unwrap_or_default(), Icon::Chat, Target::Chat(c.id)))
            .collect(),
    );
    push("Actions", ACTIONS.iter().filter(|a| has(a.0, &q)).map(|a| hit(a.0.into(), a.1.into(), a.3, Target::Action(a.2))).collect());
    push(
        "Settings",
        crate::settings_view::ROWS.iter().filter(|(n, _)| has(n, &q)).map(|(n, t)| hit((*n).into(), tab_name(*t).into(), Icon::Gear, Target::Setting(*t, n))).collect(),
    );
    push(
        "Routines",
        d.routines.iter().filter(|r| has(&r.what, &q)).map(|r| hit(r.what.clone(), crate::routines::schedule_text(r), Icon::Clock, Target::Routine(r.bot_id))).collect(),
    );
    let mut seen = std::collections::HashSet::new();
    let files = d.chats.iter().flat_map(|c| c.messages.iter().flat_map(|m| m.attachments.iter())).filter(|a| has(&a.name, &q));
    push(
        "Files",
        files
            .filter(|a| seen.insert(a.path.clone()))
            .map(|a| hit(a.name.clone(), a.kind_label(), if a.image { Icon::Image } else { Icon::File }, Target::File(a.path.clone())))
            .collect(),
    );
    let mut seen_links = std::collections::HashSet::new();
    let links = d.chats.iter().flat_map(|c| c.messages.iter().flat_map(|m| links_in(&m.text))).filter(|l| has(l, &q));
    push("Links", links.filter(|l| seen_links.insert(l.clone())).map(|l| hit(l.clone(), String::new(), Icon::Link, Target::Link(l))).collect());
    if q.len() >= 2 {
        let msgs = d.chats.iter().flat_map(|c| c.messages.iter().map(move |m| (c, m))).filter(|(_, m)| m.text.to_lowercase().contains(&q));
        push(
            "Messages",
            msgs.map(|(c, m)| {
                let who = if m.from == Sender::User { "You" } else { "Bot" };
                hit(snippet(&m.text, &q), format!("{who} · {}", c.title), Icon::Chat, Target::Message(c.id))
            })
            .collect(),
        );
    }
    hits
}

fn tab_name(t: SettingsTab) -> &'static str {
    crate::settings_view::TABS.iter().find(|x| x.0 == t).map(|x| x.1).unwrap_or("Settings")
}

/// About 60 characters around the first match.
fn snippet(text: &str, q: &str) -> String {
    let plain = crate::markdown::plain(text).replace('\n', " ");
    let lower = plain.to_lowercase();
    let at = lower.find(q).unwrap_or(0);
    let start = plain[..at.min(plain.len())].char_indices().rev().nth(20).map(|(i, _)| i).unwrap_or(0);
    let s: String = plain[start..].chars().take(60).collect();
    if start > 0 { format!("…{s}") } else { s }
}

fn open(app: &mut BotApp, ui: &Ui, target: Target) {
    match target {
        Target::Bot(id) => app.chat_with(id),
        Target::Chat(id) | Target::Message(id) => app.open_chat(id),
        Target::Routine(bot) => {
            app.chat_with(bot);
            app.info_open = true;
        }
        Target::File(path) => {
            if let Err(e) = std::process::Command::new("explorer").arg(&path).spawn() {
                eprintln!("Couldn't open {path}: {e}");
            }
        }
        Target::Link(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
        Target::Setting(tab, row) => app.open_settings(ui, tab, Some(row)),
        Target::Action(a) => match a {
            Action::OpenSettings => app.open_settings(ui, SettingsTab::General, None),
            Action::NewChat => app.new_chat(),
            Action::NewBot => app.start_new_bot(),
            Action::ToggleSidebar => app.toggle_panel(),
            Action::ToggleInfo => app.info_open = !app.info_open,
            Action::Dictate => app.toggle_dictation(ui),
            Action::Call => app.start_call(ui),
        },
    }
}

pub fn show(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    let Some(state) = app.search.as_ref() else { return };
    let query = state.query.clone();
    let hits = find(app, &query);
    let pal = p();
    let mut selected = state.selected.min(hits.len().saturating_sub(1));
    let (down, up, enter, esc) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, Key::Enter),
            i.consume_key(egui::Modifiers::NONE, Key::Escape),
        )
    });
    if down && selected + 1 < hits.len() {
        selected += 1;
    }
    if up {
        selected = selected.saturating_sub(1);
    }
    let mut chosen: Option<Target> = if enter { hits.get(selected).map(|h| h.target.clone()) } else { None };

    // Measured on the original: the app behind is dimmed to about half. (The dimming goes on a layer under the palette; on the same layer it greyed the palette too.)
    let backdrop = ui.ctx().layer_painter(egui::LayerId::new(Order::Middle, Id::unique("search-backdrop")));
    backdrop.rect_filled(full, 0.0, Color32::from_black_alpha(118));
    let width = (full.width() - MARGIN_L - MARGIN_R).min(MAX_WIDTH);
    let x = if width < MAX_WIDTH { full.left() + MARGIN_L } else { full.center().x - width / 2.0 };
    let height = (full.height() - 2.0 * MARGIN_Y).max(260.0);
    let mut query_now = query.clone();
    // One line of text that ends in "…" rather than running out of the palette.
    let one_line = |ui: &Ui, text: &str, font: egui::FontId, color: Color32, max: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
        job.wrap = egui::text::TextWrapping { max_width: max.max(30.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    let area = egui::Area::new(Id::unique("search-palette")).order(Order::Foreground).fixed_pos(pos2(x, full.top() + MARGIN_Y)).show(ui.ctx(), |ui| {
        egui::Frame::NONE
            .fill(pal.elevated)
            .corner_radius(CornerRadius::same(16))
            .stroke(Stroke::new(1.0, pal.border_soft))
            .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }) })
            .show(ui, |ui| {
                ui.set_width(width);
                ui.set_height(height);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // The search line: a magnifier 31 px in, 20 px text 58 px in, no rule under it.
                let (field, _) = ui.allocate_exact_size(vec2(width, FIELD_H), Sense::hover());
                widgets::draw_icon(ui.painter(), Icon::Search, pos2(field.left() + 31.0, field.center().y), pal.icon2);
                let big = egui::FontId::new(20.0, egui::FontFamily::Proportional);
                let edit_rect = Rect::from_min_max(pos2(field.left() + 58.0, field.center().y - 14.0), pos2(field.right() - 20.0, field.center().y + 14.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
                child.visuals_mut().weak_text_color = Some(pal.text4);
                let edit = egui::TextEdit::singleline(&mut query_now)
                    .frame(egui::Frame::NONE)
                    .font(big.clone())
                    .hint_text(egui::RichText::new("Search Bots, Chats, Settings…").font(big))
                    .desired_width(edit_rect.width());
                child.add(edit).request_focus();
                egui::ScrollArea::vertical().max_height(height - FIELD_H - 8.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    if hits.is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "No results", ui_font(), pal.text3);
                    }
                    let mut group = "";
                    for (k, h) in hits.iter().enumerate() {
                        if h.group != group {
                            if !group.is_empty() {
                                ui.add_space(14.0);
                            }
                            group = h.group;
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                            widgets::text_left(ui.painter(), pos2(r.left() + 22.0, r.center().y), group, small_font(), pal.text3);
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                        let resp = ui.interact(r, ui.scope_id().with(("hit", k)), Sense::click());
                        if k == selected {
                            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 11.0, r.top() + 1.0), pos2(r.right() - 11.0, r.bottom() - 1.0)), CornerRadius::same(14), pal.active);
                        }
                        let at = pos2(r.left() + 37.0, r.center().y);
                        if let Target::Bot(id) = h.target {
                            let bot = app.data.bot(id).cloned();
                            let tex = app.images.texture(ui.ctx(), bot.as_ref().and_then(|b| b.picture.as_deref()));
                            if let Some(b) = &bot {
                                widgets::face(ui, at, 29.0, widgets::Look::of(b), tex.as_ref(), crate::character::Motion::Still);
                            }
                        } else {
                            // Everything else: its icon in a pale round.
                            ui.painter().circle_filled(at, 14.5, pal.hover);
                            widgets::draw_icon(ui.painter(), h.icon, at, pal.icon2);
                        }
                        let text_w = r.width() - 66.0 - 24.0;
                        let title = one_line(ui, &h.title, ui_font(), pal.text, text_w);
                        if h.detail.is_empty() {
                            ui.painter().galley(pos2(r.left() + 66.0, r.center().y - title.size().y / 2.0), title, pal.text);
                        } else {
                            let detail = one_line(ui, &h.detail, small_font(), pal.text3, text_w);
                            ui.painter().galley(pos2(r.left() + 66.0, r.center().y - 9.5 - title.size().y / 2.0), title, pal.text);
                            ui.painter().galley(pos2(r.left() + 66.0, r.center().y + 9.5 - detail.size().y / 2.0), detail, pal.text3);
                        }
                        if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            selected = k;
                        }
                        if resp.clicked() {
                            chosen = Some(h.target.clone());
                        }
                    }
                    ui.add_space(10.0);
                });
            });
    });
    let clicked_outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !area.response.rect.contains(pos));
    if let Some(s) = app.search.as_mut() {
        s.selected = if s.query != query_now { 0 } else { selected };
        s.query = query_now;
    }
    if let Some(t) = chosen {
        app.search = None;
        open(app, ui, t);
    } else if esc || clicked_outside {
        app.search = None;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn snippet_centres_on_the_match() {
        let s = super::snippet("The quick brown fox jumps over the lazy dog and keeps running far away", "lazy");
        assert!(s.contains("lazy"));
        assert!(s.starts_with('…'));
    }

    #[test]
    fn finds_links_in_messages() {
        assert_eq!(super::links_in("see [docs](https://a.b/c) and https://x.y"), vec!["https://a.b/c".to_string(), "https://x.y".to_string()]);
    }
}
