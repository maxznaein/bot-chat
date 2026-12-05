//! The Settings window, rebuilt from the real one (viewed 2026-11-14): a 900×700
//! pop-up with tabs down the left (General, Computer, Permissions, Vault, Usage &
//! Billing, Updates), a title, grey group labels and rows in white cards. Every
//! row has a name that search and links can jump to (it scrolls there and glows).

use crate::app::{BotApp, Confirm, SettingsTab, SignInDraft, VaultDraft};
use crate::model::{ThemeChoice, VaultKind};
use crate::theme::*;
use crate::widgets::{self, Icon};
use egui::epaint::CornerRadius;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, Ui, UiBuilder};

const WINDOW: egui::Vec2 = egui::vec2(900.0, 700.0);
const TABS_W: f32 = 198.0;
const UPDATE_CHECK_SECONDS: f64 = 1.2;
const HIGHLIGHT_SECONDS: f64 = 1.6;
const LANGUAGES: [&str; 9] = ["Follow System", "English", "Deutsch", "Español", "Français", "Italiano", "Nederlands", "Português", "Türkçe"];
const TIME_ZONES: [&str; 12] = [
    "UTC",
    "Europe/London",
    "Europe/Berlin",
    "Europe/Istanbul",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Singapore",
    "Asia/Tokyo",
    "Australia/Sydney",
    "America/New_York",
    "America/Chicago",
    "America/Los_Angeles",
];
const EXECUTION: [&str; 3] = ["Always allow", "Ask every time", "Never"];
const APPROVALS: [&str; 3] = ["Auto-review", "Always ask", "Allow everything"];

pub const TABS: [(SettingsTab, &str, Icon); 6] = [
    (SettingsTab::General, "General", Icon::Gear),
    (SettingsTab::Computer, "Computer", Icon::Monitor),
    (SettingsTab::Permissions, "Permissions", Icon::Shield),
    (SettingsTab::Vault, "Vault", Icon::Vault),
    (SettingsTab::Usage, "Usage & Billing", Icon::Chart),
    (SettingsTab::Updates, "Updates", Icon::Download),
];

/// Every row search can find, with its tab.
pub const ROWS: [(&str, SettingsTab); 30] = [
    ("Account", SettingsTab::General),
    ("ChatGPT (OpenAI) API key", SettingsTab::General),
    ("Gemini (Google) API key", SettingsTab::General),
    ("Google", SettingsTab::General),
    ("Firefly", SettingsTab::General),
    ("Voice model", SettingsTab::General),
    ("Theme", SettingsTab::General),
    ("Accent", SettingsTab::General),
    ("Language", SettingsTab::General),
    ("Check Spelling While Typing", SettingsTab::General),
    ("Reduce motion", SettingsTab::General),
    ("Microphone", SettingsTab::General),
    ("Use hardware acceleration", SettingsTab::General),
    ("Timezone", SettingsTab::General),
    ("Import Memory to Bot Chat", SettingsTab::General),
    ("Use hardware security keys", SettingsTab::General),
    ("Microsoft Teams account", SettingsTab::General),
    ("Improve Bot Chat and more", SettingsTab::General),
    ("Execution on this computer", SettingsTab::Computer),
    ("Route traffic through this computer", SettingsTab::Computer),
    ("Apps your Bots may use", SettingsTab::Computer),
    ("Manage devices", SettingsTab::Computer),
    ("Update Bot's Computer", SettingsTab::Computer),
    ("Reset Bot's Computer", SettingsTab::Computer),
    ("Approvals", SettingsTab::Permissions),
    ("Vault", SettingsTab::Vault),
    ("My plan", SettingsTab::Usage),
    ("Weekly usage", SettingsTab::Usage),
    ("Automatic Updates", SettingsTab::Updates),
    ("Version", SettingsTab::Updates),
];

pub fn show(app: &mut BotApp, ui: &mut Ui) {
    let Some(win) = app.settings.as_ref() else { return };
    let tab = win.tab;
    let pal = p();
    let screen = ui.ctx().content_rect();
    // Measured on the original: 51 px above (clear of the window buttons) and below.
    let size = vec2(WINDOW.x.min(screen.width() - 40.0), WINDOW.y.min(screen.height() - 103.0));
    let mut close = false;
    let modal = egui::Modal::new(Id::unique("settings-window"))
        .frame(egui::Frame::NONE.fill(pal.chrome).corner_radius(CornerRadius::same(14)).shadow(egui::Shadow {
            offset: [0, 10],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }),
        }))
        .backdrop_color(Color32::from_black_alpha(118))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let tabs = Rect::from_min_size(rect.min, vec2(TABS_W, rect.height()));
            ui.painter().line_segment([pos2(tabs.right(), tabs.top()), pos2(tabs.right(), tabs.bottom())], Stroke::new(1.0, pal.border_soft));
            let mut y = tabs.top() + 16.0;
            for (t, label, icon) in TABS {
                let r = Rect::from_min_size(pos2(tabs.left() + 12.0, y), vec2(TABS_W - 24.0, 32.0));
                let resp = ui.interact(r, ui.scope_id().with(("tab", label)), Sense::click());
                let fill = if t == tab { pal.active } else { widgets::hover_fill(ui, &resp) };
                ui.painter().rect_filled(r, CornerRadius::same(8), fill);
                widgets::draw_icon(ui.painter(), icon, pos2(r.left() + 16.0, r.center().y), pal.icon2);
                widgets::text_left(ui.painter(), pos2(r.left() + 34.0, r.center().y), label, ui_font(), pal.text);
                if resp.clicked() {
                    if let Some(w) = app.settings.as_mut() {
                        w.tab = t;
                        w.highlight = None;
                    }
                }
                y += 34.0;
            }
            // Invite a teammate: opens the little invite form (see `invite_dialog`).
            let invite = Rect::from_min_size(pos2(tabs.left() + 12.0, tabs.bottom() - 52.0), vec2(TABS_W - 24.0, 38.0));
            let iresp = ui.interact(invite, ui.scope_id().with("invite-teammate"), Sense::click());
            ui.painter().rect_filled(invite, CornerRadius::same(19), widgets::hover_fill(ui, &iresp));
            ui.painter().rect_stroke(invite, CornerRadius::same(19), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Inside);
            widgets::text_left(ui.painter(), pos2(invite.left() + 18.0, invite.center().y), "Invite a teammate", ui_font(), pal.text);
            if iresp.clicked() {
                ui.data_mut(|d| d.insert_temp(Id::new("invite-open"), true));
            }
            if widgets::icon_button(ui, pos2(rect.right() - 27.0, rect.top() + 27.0), Icon::Close, "", "settings-x").clicked() {
                close = true;
            }
            let title = TABS.iter().find(|t| t.0 == tab).map(|t| t.1).unwrap_or("Settings");
            ui.painter().text(pos2(tabs.right() + 40.0, rect.top() + 44.0), Align2::LEFT_CENTER, title, egui::FontId::proportional(19.0), pal.text);
            let body = Rect::from_min_max(pos2(tabs.right() + 32.0, rect.top() + 76.0), pos2(rect.right() - 20.0, rect.bottom() - 12.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(body));
            egui::ScrollArea::vertical().id_salt(("settings-body", tab as u8)).auto_shrink([false, false]).show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.set_max_width(ui.available_width() - 14.0);
                match tab {
                    SettingsTab::General => general(app, ui),
                    SettingsTab::Computer => computer(app, ui),
                    SettingsTab::Permissions => permissions(app, ui),
                    SettingsTab::Vault => vault(app, ui),
                    SettingsTab::Usage => usage(app, ui),
                    SettingsTab::Updates => updates(app, ui),
                }
                ui.add_space(16.0);
            });
        });
    let inviting: bool = ui.data(|d| d.get_temp(Id::new("invite-open"))).unwrap_or(false);
    let busy = inviting || app.confirm.is_some() || app.sign_in.is_some() || app.import_memory.is_some() || app.vault_draft.is_some();
    if modal.should_close() && !busy {
        close = true;
    }
    if close {
        app.settings = None;
        app.save();
    }
}

/// The email addresses in what was typed (split on commas, spaces and new lines; only real-looking ones).
pub fn invite_addresses(typed: &str) -> Vec<String> {
    typed
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|a| a.len() <= 120 && a.matches('@').count() == 1 && !a.starts_with('@') && !a.ends_with('@') && a.split('@').nth(1).is_some_and(|d| d.contains('.') && !d.ends_with('.')))
        .map(str::to_string)
        .collect()
}

/// The link that opens the person's own email app with the invite written (they press Send there).
pub fn invite_mailto(team: &str, addresses: &[String]) -> String {
    let team = team.trim();
    let team = if team.is_empty() { "my team" } else { team };
    let body = format!("Hi! I'd like you to join {team} on Bot Chat, a free app with a team of AI Bots.

Get it here: https://github.com/maxznaein/bot-chat/releases/latest

There's nothing to pay.");
    format!("mailto:{}?subject={}&body={}", addresses.join(","), crate::google::pct("Join my team on Bot Chat"), crate::google::pct(&body))
}

/// The invite form: a team name and the emails to invite. Bot Chat has no seats or bills (it's free), and it
/// sends nothing itself: Send invite opens the person's own email app with the invite ready for them to send.
pub fn invite_dialog(app: &mut BotApp, ui: &mut Ui) {
    let open_id = Id::new("invite-open");
    if !ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false) {
        return;
    }
    let (team_id, mail_id, note_id) = (Id::new("invite-team"), Id::new("invite-emails"), Id::new("invite-note"));
    let mut team: String = ui.data(|d| d.get_temp(team_id)).unwrap_or_else(|| {
        let n = app.data.settings.account_name.trim();
        if n.is_empty() { "My team".to_string() } else { format!("{n}'s team") }
    });
    let mut emails: String = ui.data(|d| d.get_temp(mail_id)).unwrap_or_default();
    let note: String = ui.data(|d| d.get_temp(note_id)).unwrap_or_default();
    let pal = p();
    let (mut send, mut close) = (false, false);
    let modal = egui::Modal::new(Id::new("invite-window")).show(ui.ctx(), |ui| {
        ui.set_width(400.0);
        ui.label(egui::RichText::new("Invite teammates").font(egui::FontId::proportional(17.0)).color(pal.text));
        ui.label(egui::RichText::new("Bot Chat is free, so there are no seats or bills. Send invite opens your email app with the invitation written, ready for you to send.").font(small_font()).color(pal.text3));
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Team name").font(small_font()).color(pal.text));
        ui.add(egui::TextEdit::singleline(&mut team).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Emails").font(small_font()).color(pal.text));
        ui.add(egui::TextEdit::multiline(&mut emails).hint_text("Add email...").desired_rows(3).desired_width(f32::INFINITY));
        if !note.is_empty() {
            ui.label(egui::RichText::new(&note).font(small_font()).color(pal.text3));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new("Send invite").color(pal.chrome)).fill(pal.text).corner_radius(CornerRadius::same(14)).min_size(vec2(110.0, 30.0))).clicked() {
                send = true;
            }
            if ui.add(egui::Button::new("Cancel").corner_radius(CornerRadius::same(14)).min_size(vec2(80.0, 30.0))).clicked() {
                close = true;
            }
        });
    });
    let mut note = String::new();
    if send {
        let to = invite_addresses(&emails);
        if to.is_empty() {
            note = "Add at least one email address.".into();
        } else {
            ui.ctx().open_url(egui::OpenUrl::new_tab(invite_mailto(&team, &to)));
            close = true;
        }
    }
    if modal.should_close() {
        close = true;
    }
    ui.data_mut(|d| {
        if close {
            d.remove::<bool>(open_id);
            d.remove::<String>(mail_id);
            d.remove::<String>(note_id);
        } else {
            d.insert_temp(team_id, team);
            d.insert_temp(mail_id, emails);
            d.insert_temp(note_id, note);
        }
    });
}

fn group_label(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    widgets::text_left(ui.painter(), pos2(r.left() + 14.0, r.center().y), text, small_font(), p().text3);
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let pal = p();
    egui::Frame::NONE
        .fill(pal.elevated)
        .stroke(Stroke::new(1.0, pal.border_soft))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// A settings row: label (and note) left, control right. Scrolls into view and
/// glows when search or a link jumps to it.
fn row(app: &BotApp, ui: &mut Ui, label: &str, note: &str, control: impl FnOnce(&mut Ui)) {
    let pal = p();
    let width = ui.available_width();
    let note_g = (!note.is_empty()).then(|| ui.ctx().fonts_mut(|f| f.layout(note.to_string(), small_font(), pal.text3, width * 0.62)));
    // Measured on the original: 49 px from one plain row to the next (with the 6 px between rows).
    let h = 43.0f32.max(note_g.as_ref().map_or(0.0, |g| g.size().y + 34.0));
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    if let Some((target, since)) = app.settings.as_ref().and_then(|w| w.highlight) {
        if target == label {
            let now = ui.input(|i| i.time);
            let t = ((now - since) / HIGHLIGHT_SECONDS).clamp(0.0, 1.0) as f32;
            if now - since < 0.1 {
                ui.scroll_to_rect(r, Some(egui::Align::Center));
            }
            if t < 1.0 {
                ui.painter().rect_filled(r.expand2(vec2(10.0, 0.0)), CornerRadius::same(8), pal.accent.gamma_multiply(0.14 * (1.0 - t)));
                ui.ctx().request_repaint();
            }
        }
    }
    let label_y = if note_g.is_some() { r.top() + 16.0 } else { r.center().y };
    widgets::text_left(ui.painter(), pos2(r.left(), label_y), label, ui_font(), pal.text);
    if let Some(g) = note_g {
        ui.painter().galley(pos2(r.left(), r.top() + 26.0), g, pal.text3);
    }
    let ctrl = Rect::from_min_max(pos2(r.left() + width * 0.55, r.top()), r.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(ctrl).layout(egui::Layout::right_to_left(egui::Align::Center)));
    control(&mut child);
}

/// A grey pill button, like "Sign Out" or "Start Import".
/// Labels on the left of a card whose buttons are laid out afterwards on the
/// right: each is drawn once the buttons' left edge is known, ending in "…"
/// rather than running underneath them (a narrow window used to overlap them).
struct Labels(Vec<(egui::layers::ShapeIdx, egui::Pos2, String, egui::FontId, Color32)>);

impl Labels {
    fn new() -> Self {
        Labels(Vec::new())
    }
    /// Reserves the label's place in the drawing order (left-centred at `pos`).
    fn add(&mut self, ui: &Ui, pos: egui::Pos2, text: &str, font: egui::FontId, color: Color32) {
        self.0.push((ui.painter().add(egui::Shape::Noop), pos, text.to_string(), font, color));
    }
    /// Draws them, none going past `right`. Returns where each one ended up.
    fn finish(self, ui: &Ui, right: f32) -> Vec<Rect> {
        self.0
            .into_iter()
            .map(|(idx, pos, text, font, color)| {
                let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
                job.wrap = egui::text::TextWrapping { max_width: (right - pos.x).max(24.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                let r = Rect::from_min_size(pos2(pos.x, pos.y - g.size().y / 2.0), g.size());
                ui.painter().set(idx, egui::Shape::galley(r.min, g, color));
                r
            })
            .collect()
    }
}

/// The smaller grey pill, like "Add Rule".
fn small_pill(ui: &mut Ui, label: &str) -> bool {
    let b = egui::Button::new(egui::RichText::new(label).font(small_font())).fill(p().hover).stroke(Stroke::NONE).corner_radius(CornerRadius::same(13)).min_size(vec2(0.0, 26.0));
    ui.add(b).clicked()
}

fn pill_button(ui: &mut Ui, label: &str) -> bool {
    let b = egui::Button::new(egui::RichText::new(label).font(ui_font())).fill(p().hover).stroke(Stroke::NONE).corner_radius(CornerRadius::same(16)).min_size(vec2(0.0, 32.0));
    ui.add(b).clicked()
}

fn dropdown(ui: &mut Ui, id: &str, value: &mut String, options: &[&str]) -> bool {
    let mut changed = false;
    widgets::boxed_dropdown(ui, id, value.clone(), |ui| {
        for o in options {
            changed |= ui.selectable_value(value, o.to_string(), *o).changed();
        }
    });
    changed
}

/// Skills: instructions the Bots follow for particular jobs, kept as folders
/// with a SKILL.md (the form Claude uses) in %APPDATA%\BotChat\skills. The
/// card lists them with a switch each, opens the folder, and starts a new one.
/// Plug-ins: ready-made packs of skills, added with one click (Settings > Skills).
fn plugins_card(app: &BotApp, ui: &mut Ui) {
    group_label(ui, "Plug-ins");
    let mut add: Option<usize> = None;
    card(ui, |ui| {
        row(app, ui, "Add abilities with one click", "Each plug-in is a pack of Claude skills from a public collection. Adding one puts its skills in your Skills list below, where you can switch each one off. To add your own Claude skill, use Upload skill below.", |_| {});
        for (i, pack) in crate::skills::PACKS.iter().enumerate() {
            let status = crate::skills::pack_status(pack.name);
            let done = crate::skills::pack_added(pack);
            let note = match &status {
                Some(Ok(t)) | Some(Err(t)) => format!("{} {t}", pack.about),
                None => pack.about.to_string(),
            };
            row(app, ui, pack.name, &note, |ui| {
                let busy = matches!(&status, Some(Ok(t)) if t.starts_with("Adding"));
                if done {
                    ui.label(egui::RichText::new("Added").font(small_font()).color(p().text3));
                } else if busy {
                    ui.spinner();
                } else if small_pill(ui, "Add") {
                    add = Some(i);
                }
            });
        }
    });
    if let Some(i) = add {
        crate::skills::add_pack(i, ui.ctx().clone());
    }
}

fn skills_card(app: &mut BotApp, ui: &mut Ui) {
    plugins_card(app, ui);
    group_label(ui, "Skills");
    let skills = crate::skills::load();
    let (mut open_folder, mut new_skill, mut upload) = (false, false, false);
    let upload_note = app.skill_notice.clone();
    let mut switch: Option<(usize, bool)> = None;
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        let note = if skills.is_empty() {
            "Instructions your Bots follow for particular jobs, in the same SKILL.md form Claude uses. Skills you have in Claude on this PC are found automatically; you can also put a skill's folder in the skills folder, or start a new one.".to_string()
        } else {
            format!("{} of {} on. A Bot picks a skill up when what you ask fits it. Skills you have in Claude on this PC (your own and plugins') are found automatically; to add another, put its folder (with a SKILL.md) in the skills folder.", skills.iter().filter(|s| s.on).count(), skills.len())
        };
        // The note gets the full width; the two buttons sit on their own line under it
        // (side by side with it they ran over the words in a narrow window).
        let width = ui.available_width();
        let note_g = ui.ctx().fonts_mut(|f| f.layout(note, small_font(), p().text3, width));
        let (r, _) = ui.allocate_exact_size(vec2(width, note_g.size().y + 34.0), Sense::hover());
        widgets::text_left(ui.painter(), pos2(r.left(), r.top() + 16.0), "Skills", ui_font(), p().text);
        ui.painter().galley(pos2(r.left(), r.top() + 28.0), note_g, p().text3);
        ui.allocate_ui_with_layout(vec2(width, 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if small_pill(ui, "Upload skill") {
                upload = true;
            }
            ui.add_space(6.0);
            if small_pill(ui, "New skill") {
                new_skill = true;
            }
            ui.add_space(6.0);
            if small_pill(ui, "Open folder") {
                open_folder = true;
            }
        });
        if let Some(n) = &upload_note {
            ui.label(egui::RichText::new(n).font(small_font()).color(p().text2));
        }
        ui.add_space(4.0);
        for (i, s) in skills.iter().enumerate() {
            let about: String = if s.description.chars().count() > 130 { s.description.chars().take(130).collect::<String>() + "…" } else { s.description.clone() };
            let about = format!("From {} · {about}", s.source);
            row(snapshot, ui, &s.name, &about, |ui| {
                let mut on = s.on;
                if widgets::toggle(ui, &mut on).changed() {
                    switch = Some((i, on));
                }
            });
        }
    });
    if let Some((i, on)) = switch {
        crate::skills::set_on(&skills[i], on);
    }
    if upload {
        // A .zip or .skill (a packed skill folder) or a SKILL.md, as Claude's Upload skill takes.
        app.skill_notice = None;
        app.pick_files(ui, crate::images::PickFor::Skill);
    }
    let open = |path: &std::path::Path| {
        if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
            eprintln!("Couldn't open {}: {e}", path.display());
        }
    };
    if open_folder {
        if let Some(dir) = crate::skills::dir() {
            let _ = std::fs::create_dir_all(&dir);
            open(&dir);
        }
    }
    if new_skill {
        match crate::skills::new_template() {
            // Opens the new SKILL.md to fill in (Notepad knows .md as plain text).
            Ok(file) => {
                if let Err(e) = std::process::Command::new("notepad").arg(&file).spawn() {
                    eprintln!("Couldn't open {}: {e}", file.display());
                }
            }
            Err(e) => app.notify_inline(ui, &format!("Couldn't make a new skill: {e}"), None),
        }
    }
}

/// "Sign in with ChatGPT": typed replies paid for by the person's own ChatGPT plan.
/// The wording follows what OpenAI asks apps to use.
fn plan_card(ui: &mut Ui) {
    use crate::chatgpt_plan as plan;
    use crate::mcp_auth::Status;
    let pal = p();
    group_label(ui, "ChatGPT plan");
    let on = plan::in_use();
    let status = plan::status();
    let working = status == Some(Status::Working);
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let mut labels = Labels::new();
        labels.add(ui, pos2(r.left(), r.center().y - 9.0), if on { "Using ChatGPT plan" } else { "Use your ChatGPT plan" }, ui_font(), pal.text);
        labels.add(ui, pos2(r.left(), r.center().y + 10.0), if on { "Typed replies use it" } else { "Use usage included in your plan" }, small_font(), pal.text3);
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if working {
            child.label(egui::RichText::new("Waiting for your browser\u{2026}").font(small_font()).color(pal.text3));
        } else if on {
            if pill_button(&mut child, "Sign out") {
                plan::sign_out(child.ctx().clone());
            }
            child.add_space(8.0);
            if pill_button(&mut child, "Manage usage") {
                let _ = crate::outlook::open_browser(plan::USAGE_PAGE);
            }
            let offered = plan::models();
            if !offered.is_empty() {
                child.add_space(8.0);
                let mut picked = plan::chosen_model();
                if !offered.contains(&picked) {
                    picked = offered[0].clone();
                }
                let mut changed = false;
                widgets::boxed_dropdown(&mut child, "plan-model", picked.clone(), |ui| {
                    for m in &offered {
                        changed |= ui.selectable_value(&mut picked, m.clone(), m).changed();
                    }
                });
                if changed {
                    plan::choose_model(&picked);
                }
            }
        } else if pill_button(&mut child, "Continue with ChatGPT") {
            plan::sign_in(child.ctx().clone());
        }
        labels.finish(ui, child.min_rect().left() - 12.0);
    });
    if let Some(Status::Done(result)) = status {
        let text = result.unwrap_or_else(|e| e);
        ui.label(egui::RichText::new(text).font(small_font()).color(pal.text3));
    }
}

/// "Helpers use Gemini": the lead Bot stays on its AI; teammates do their jobs with the Gemini key.
fn helpers_card(app: &mut BotApp, ui: &mut Ui) {
    let mut on = app.data.settings.team_on_gemini;
    let mut changed = false;
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        row(snapshot, ui, "Helpers use Gemini", "Teammates do their jobs with your Gemini key", |ui| {
            changed |= widgets::toggle(ui, &mut on).changed();
        });
    });
    if changed {
        app.set_team_on_gemini(on);
    }
}

/// ChatGPT (OpenAI) for voice: the API key (pasted, masked, kept in Windows
/// Credential Manager as BotChat/openai-key; the card only ever says "Saved"),
/// who answers on voice calls, and the ChatGPT model.
fn chatgpt_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "ChatGPT (OpenAI)");
    let has = !app.account.openai_key.trim().is_empty();
    if !has && app.openai_draft.is_none() {
        app.openai_draft = Some(String::new());
    }
    let (mut save, mut paste, mut change, mut remove, mut cancel) = (false, false, false, false, false);
    let note = app.openai_note.clone();
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let mut labels = Labels::new();
        labels.add(ui, pos2(r.left(), r.center().y - 9.0), "ChatGPT (OpenAI) API key", ui_font(), pal.text);
        let status = match (&note, has) {
            (Some(n), _) => n.clone(),
            (None, true) => "Saved".to_string(),
            (None, false) => "No key saved · voice calls need it".to_string(),
        };
        labels.add(ui, pos2(r.left(), r.center().y + 10.0), &status, small_font(), pal.text3);
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        match app.openai_draft.as_mut() {
            Some(draft) => {
                save = pill_button(&mut child, "Save");
                child.add_space(6.0);
                paste = pill_button(&mut child, "Paste");
                child.add_space(6.0);
                let field = egui::TextEdit::singleline(draft).password(true).hint_text("Paste key (sk-…)").desired_width(190.0);
                let resp = child.add(field);
                if resp.lost_focus() && child.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                if paste {
                    resp.request_focus();
                }
                if has {
                    child.add_space(6.0);
                    cancel = pill_button(&mut child, "Cancel");
                }
            }
            None => {
                if has {
                    remove = pill_button(&mut child, "Remove key");
                    child.add_space(8.0);
                }
                change = pill_button(&mut child, if has { "Change key" } else { "Add key" });
            }
        }
        labels.finish(ui, child.min_rect().left() - 12.0);
    });
    if paste {
        // Ctrl+V into the (now focused) key field, as the composer's Paste does.
        #[cfg(windows)]
        crate::control::win::press_paste();
    }
    if save {
        app.save_openai_key(ui);
    }
    if change {
        app.openai_draft = Some(String::new());
        app.openai_note = None;
    }
    if cancel {
        app.openai_draft = None;
        app.openai_note = None;
    }
    if remove {
        app.remove_openai_key(ui);
    }
    let mut provider = app.account.voice_provider.clone();
    let mut model = app.account.voice_model.clone();
    let (mut picked, mut edited, mut done) = (false, false, false);
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        row(snapshot, ui, "Voice model", "Who answers on voice calls and speaks voice messages", |ui| {
            let shown = if provider == crate::model::VOICE_CLAUDE { "Claude" } else { "ChatGPT" };
            widgets::boxed_dropdown(ui, "voice-provider", shown, |ui| {
                picked |= ui.selectable_value(&mut provider, crate::model::VOICE_CHATGPT.to_string(), "ChatGPT").changed();
                picked |= ui.selectable_value(&mut provider, crate::model::VOICE_CLAUDE.to_string(), "Claude").changed();
            });
        });
        row(snapshot, ui, "ChatGPT model", "For voice replies. The spoken voice is OpenAI's gpt-4o-mini-tts (an AI-generated voice)", |ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut model).desired_width(170.0));
            edited |= resp.changed();
            done |= resp.lost_focus();
        });
    });
    if edited {
        app.account.voice_model = model;
    }
    if picked {
        app.account.voice_provider = provider;
    }
    if done || picked {
        if app.account.voice_model.trim().is_empty() {
            app.account.voice_model = crate::model::OPENAI_VOICE_MODEL.into();
        }
        app.account.voice_model = app.account.voice_model.trim().to_string();
        app.save_account();
    }
}

/// Gemini (Google), for Bots switched to Gemini from the + menu: the API key
/// (pasted, masked, kept in Windows Credential Manager as BotChat/gemini-key;
/// the card only ever says "Saved") and the Gemini model.
fn gemini_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "Gemini (Google)");
    let has = !app.account.gemini_key.trim().is_empty();
    let (mut save, mut paste, mut change, mut remove, mut cancel) = (false, false, false, false, false);
    let note = app.gemini_note.clone();
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let mut labels = Labels::new();
        labels.add(ui, pos2(r.left(), r.center().y - 9.0), "Gemini (Google) API key", ui_font(), pal.text);
        let status = match (&note, has) {
            (Some(n), _) => n.clone(),
            (None, true) => "Saved".to_string(),
            (None, false) => "No key saved \u{b7} needed for Bots switched to Gemini".to_string(),
        };
        labels.add(ui, pos2(r.left(), r.center().y + 10.0), &status, small_font(), pal.text3);
        let mut child = ui.new_child(UiBuilder::new().id_salt("gemini-key").max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        match app.gemini_draft.as_mut() {
            Some(draft) => {
                save = pill_button(&mut child, "Save");
                child.add_space(6.0);
                paste = pill_button(&mut child, "Paste");
                child.add_space(6.0);
                let resp = child.add(egui::TextEdit::singleline(draft).password(true).hint_text("Paste key").desired_width(190.0));
                if resp.lost_focus() && child.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                if paste {
                    resp.request_focus();
                }
                child.add_space(6.0);
                cancel = pill_button(&mut child, "Cancel");
            }
            None => {
                if has {
                    remove = pill_button(&mut child, "Remove key");
                    child.add_space(8.0);
                }
                change = pill_button(&mut child, if has { "Change key" } else { "Add key" });
            }
        }
        labels.finish(ui, child.min_rect().left() - 12.0);
    });
    if paste {
        #[cfg(windows)]
        crate::control::win::press_paste();
    }
    if save {
        app.save_gemini_key(ui);
    }
    if change {
        app.gemini_draft = Some(String::new());
        app.gemini_note = None;
    }
    if cancel {
        app.gemini_draft = None;
        app.gemini_note = None;
    }
    if remove {
        app.remove_gemini_key(ui);
    }
    let mut model = app.account.gemini_model.clone();
    let (mut edited, mut done) = (false, false);
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        row(snapshot, ui, "Gemini model", "For Bots switched to Gemini (+ menu \u{2192} Switch to Gemini)", |ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut model).desired_width(170.0));
            edited |= resp.changed();
            done |= resp.lost_focus();
        });
    });
    if edited {
        app.account.gemini_model = model;
    }
    if done {
        if app.account.gemini_model.trim().is_empty() {
            app.account.gemini_model = crate::model::GEMINI_MODEL.into();
        }
        app.account.gemini_model = app.account.gemini_model.trim().to_string();
        app.save_account();
    }
}

/// What Connect says when there is no usable Client ID yet.
pub fn gmail_needs_id(typed: &str) -> &'static str {
    if typed.trim().is_empty() {
        "Connect needs a Client ID first. The steps for getting one have opened in Notepad: do Part 1 there, paste the Client ID and Client secret into the two boxes below, then press Connect again."
    } else {
        "That doesn't look like a Google Client ID (they end in .apps.googleusercontent.com). The steps have opened in Notepad: step 7 shows where to copy it from."
    }
}

/// Slack and Microsoft Teams with the person's own accounts (see chatapps.rs).
/// Bot Chat in Chrome: puts the add-on (carried inside the app) in place and opens Chrome, so
/// it's three clicks to add; it then links in with this app (same Bots, memory and AI).
fn chrome_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let id = egui::Id::new("chrome-addon-note");
    let mut note: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    group_label(ui, "Bot Chat in Chrome");
    card(ui, |ui| {
        ui.label(egui::RichText::new("Your Bots in Chrome's side panel: they help with the page you're on and can click and type for you there. It links in with this app, so it has the same Bots, memory and AI, with nothing to set up.").font(small_font()).color(pal.text2));
        ui.add_space(4.0);
        if pill_button(ui, if crate::chromeaddon::placed() { "Add to Chrome again" } else { "Add to Chrome" }) {
            note = match crate::chromeaddon::add_to_chrome() {
                Ok(folder) => {
                    ui.ctx().copy_text(folder.clone());
                    // The add-on links in through the phone connection, so that has to be on.
                    if !app.data.settings.phone_access {
                        app.data.settings.phone_access = true;
                        app.save();
                    }
                    format!("Chrome's extensions page is open. Now:
1. Switch on Developer mode (top right).
2. Press Load unpacked.
3. Click the address bar at the top of the window, press Ctrl+V and Enter, then Select Folder.
(The folder is {folder}: it's copied for you.) Then click the puzzle piece in Chrome and pin Bot Chat. Phone access is on, so the add-on can link in.")
                }
                Err(e) => e,
            };
        }
        if !note.is_empty() {
            ui.label(egui::RichText::new(&note).font(small_font()).color(pal.text3));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, note));
}

/// Outlook (Microsoft email and calendar): paste the Application (client) ID of your own free Microsoft app, then Connect.
fn outlook_card(ui: &mut Ui) {
    let pal = p();
    let id = egui::Id::new("outlook-draft");
    let mut client: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    group_label(ui, "Outlook");
    card(ui, |ui| {
        let saved = crate::outlook::load();
        if crate::outlook::connected() {
            let who = if saved.email.is_empty() { "your Microsoft account".to_string() } else { saved.email.clone() };
            ui.label(egui::RichText::new(format!("Connected as {who}. Bots can search and read your Outlook email, see your calendar and save drafts in your Drafts folder. They can't send, delete or change anything.")).font(small_font()).color(pal.text2));
            if ui.button("Disconnect Outlook").clicked() {
                let _ = crate::outlook::disconnect();
            }
        } else {
            ui.label(egui::RichText::new("Use your own free Microsoft app (it takes about two minutes):\n1. Go to entra.microsoft.com and sign in. Open App registrations, then New registration.\n2. Name it Bot Chat. For accounts, pick \"Any organizational directory and personal Microsoft accounts\".\n3. Under Redirect URI, pick \"Public client/native (mobile & desktop)\" and type http://localhost. Press Register.\n4. Copy the Application (client) ID and paste it below.\n5. In the app's Authentication page, switch on \"Allow public client flows\" and Save.\nThen press Connect and sign in with Microsoft. Bot Chat never sees your password and can't send email.").font(small_font()).color(pal.text3));
            if client.is_empty() && !saved.client_id.is_empty() {
                client = saved.client_id.clone();
            }
            ui.add(egui::TextEdit::singleline(&mut client).hint_text("Application (client) ID").desired_width(f32::INFINITY));
            match crate::outlook::status() {
                crate::outlook::Status::Working => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new("Waiting for you to sign in, in your browser…").font(small_font()).color(pal.text2));
                    });
                }
                other => {
                    if ui.button("Connect Outlook").clicked() {
                        crate::outlook::connect(client.clone(), ui.ctx().clone());
                    }
                    if let crate::outlook::Status::Done(r) = other {
                        match r {
                            Ok(m) => ui.label(egui::RichText::new(m).font(small_font()).color(pal.text2)),
                            Err(e) => ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger)),
                        };
                    }
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, client));
}

/// What pressing Test found for each server (by name): "N tools" or the error.
static TOOL_TESTS: std::sync::Mutex<Vec<(String, Result<String, String>)>> = std::sync::Mutex::new(Vec::new());

fn tools_card(ui: &mut Ui) {
    let pal = p();
    let id = egui::Id::new("tools-draft");
    let (mut name, mut command, mut pasted, mut note): (String, String, String, String) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    group_label(ui, "Tool servers");
    card(ui, |ui| {
        ui.label(egui::RichText::new("Tools a Bot can use, from tool servers (MCP) on this computer or online. Each is off until you switch it on. Anything that changes something asks you first with Run it / Not now.").font(small_font()).color(pal.text2));
        let mut servers = crate::mcp::load();
        let mut changed = false;
        let mut remove = None;
        for (i, s) in servers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut s.on, egui::RichText::new(&s.name).strong()).changed();
                let what = if s.url.is_empty() { format!("{} {}", s.command, s.args.join(" ")) } else { format!("Online: {}", s.url) };
                ui.label(egui::RichText::new(what).font(small_font()).color(pal.text3));
            });
            ui.horizontal(|ui| {
                if ui.button("Test").clicked() {
                    let (srv, ctx) = (s.clone(), ui.ctx().clone());
                    set_tool_test(&s.name, Ok("Testing…".into()));
                    std::thread::spawn(move || {
                        let r = crate::mcp::list_tools(&srv).map(|t| format!("Works: {} tool{} ({})", t.len(), if t.len() == 1 { "" } else { "s" }, t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")));
                        set_tool_test(&srv.name, r);
                        ctx.request_repaint();
                    });
                }
                // Online servers that need it: sign in with the service's own page in the browser.
                if !s.url.is_empty() {
                    match crate::mcp_auth::status(&s.name) {
                        Some(crate::mcp_auth::Status::Working) => {
                            ui.spinner();
                            ui.label(egui::RichText::new("Finish signing in, in your browser…").font(small_font()).color(pal.text2));
                        }
                        _ if crate::mcp_auth::signed_in(&s.name) => {
                            if ui.button("Sign out").clicked() {
                                crate::mcp_auth::sign_out(&s.name);
                                crate::mcp::forget_tools();
                            }
                        }
                        other => {
                            if ui.button("Sign in").clicked() {
                                crate::mcp_auth::sign_in(s.clone(), ui.ctx().clone());
                            }
                            if let Some(crate::mcp_auth::Status::Done(Err(e))) = other {
                                ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
                            }
                        }
                    }
                }
                if ui.button("Remove").clicked() {
                    crate::mcp_auth::sign_out(&s.name);
                    remove = Some(i);
                }
                if let Some(r) = TOOL_TESTS.lock().ok().and_then(|t| t.iter().find(|(n, _)| *n == s.name).map(|(_, r)| r.clone())) {
                    match r {
                        Ok(m) => ui.label(egui::RichText::new(m).font(small_font()).color(pal.text2)),
                        Err(e) => ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger)),
                    };
                }
            });
        }
        if let Some(i) = remove {
            servers.remove(i);
            changed = true;
        }
        ui.add_space(6.0);
        ui.add(egui::TextEdit::singleline(&mut name).hint_text("Name (one word, like notes)").desired_width(f32::INFINITY));
        ui.add(egui::TextEdit::singleline(&mut command).hint_text("Command that starts it (npx -y @modelcontextprotocol/server-memory), or its web address (https://...)").desired_width(f32::INFINITY));
        if ui.button("Add tool server").clicked() {
            let words = crate::mcp::split_command(&command);
            let clean: String = name.trim().chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
            if clean.is_empty() || words.is_empty() {
                note = "Give it a name and the command that starts it.".into();
            } else if servers.iter().any(|s| s.name == clean) {
                note = format!("There's already one called {clean}.");
            } else if words[0].starts_with("http") && !crate::mcp::web_address(&words[0]) {
                note = "Online tool servers need an address starting with https://.".into();
            } else {
                let online = words[0].starts_with("http");
                servers.push(if online { crate::mcp::Server { name: clean, url: words[0].clone(), ..Default::default() } } else { crate::mcp::Server { name: clean, command: words[0].clone(), args: words[1..].to_vec(), ..Default::default() } });
                changed = true;
                (name, command, note) = (String::new(), String::new(), "Added. Switch it on to let Bots use it.".into());
            }
        }
        ui.add(egui::TextEdit::multiline(&mut pasted).hint_text("Or paste Claude Desktop's settings (the mcpServers part)").desired_rows(2).desired_width(f32::INFINITY));
        if ui.button("Add from pasted settings").clicked() {
            note = match crate::mcp::parse_pasted(&pasted) {
                Ok(new) => {
                    let before = servers.len();
                    for n in new {
                        if !servers.iter().any(|s| s.name == n.name) {
                            servers.push(n);
                        }
                    }
                    changed = true;
                    pasted.clear();
                    format!("Added {}. Switch them on to let Bots use them.", servers.len() - before)
                }
                Err(e) => e,
            };
        }
        if changed {
            if let Err(e) = crate::mcp::save(&servers) {
                note = e;
            }
        }
        if !note.is_empty() {
            ui.label(egui::RichText::new(&note).font(small_font()).color(pal.text2));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (name, command, pasted, note)));
}

fn set_tool_test(name: &str, r: Result<String, String>) {
    if let Ok(mut t) = TOOL_TESTS.lock() {
        t.retain(|(n, _)| n != name);
        t.push((name.to_string(), r));
    }
}

fn chat_apps_card(ui: &mut Ui) {
    let pal = p();
    let id = egui::Id::new("chat-apps-draft");
    let (mut bot, mut app_tok, mut hook, mut note): (String, String, String, String) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    group_label(ui, "Slack");
    card(ui, |ui| {
        if crate::chatapps::slack_on() {
            ui.label(egui::RichText::new("Connected. Bots can read channels the Slack app is in, and post there when you press Send it on their draft.").font(small_font()).color(pal.text2));
            if ui.button("Disconnect Slack").clicked() {
                crate::chatapps::disconnect_slack();
                note = "Slack disconnected.".into();
            }
        } else {
            ui.label(egui::RichText::new("Use your own free Slack app:\n1. Go to api.slack.com/apps > Create New App > From scratch, pick your workspace.\n2. OAuth & Permissions > Bot Token Scopes: add channels:read, channels:history, groups:read, groups:history, chat:write, users:read.\n3. Install to Workspace, then copy the Bot User OAuth Token (xoxb-...).\n4. In Slack, invite the app to the channels you want (/invite @app-name).").font(small_font()).color(pal.text3));
            ui.add(egui::TextEdit::singleline(&mut bot).password(true).hint_text("Bot token (xoxb-...)").desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::singleline(&mut app_tok).password(true).hint_text("App token (xapp-..., optional: lets Bots answer @mentions)").desired_width(f32::INFINITY));
            if ui.button("Connect Slack").clicked() {
                note = match crate::chatapps::save_slack(&bot, &app_tok) {
                    Ok(t) => {
                        bot.clear();
                        app_tok.clear();
                        t
                    }
                    Err(e) => e,
                };
            }
        }
    });
    group_label(ui, "Microsoft Teams");
    card(ui, |ui| {
        if crate::chatapps::teams_on() {
            ui.label(egui::RichText::new("Connected. Bots can post to your Teams channel when you press Send it on their draft.").font(small_font()).color(pal.text2));
            if ui.button("Disconnect Teams").clicked() {
                crate::chatapps::disconnect_teams();
                note = "Teams disconnected.".into();
            }
        } else {
            ui.label(egui::RichText::new("Let Bots post in a Teams channel:\n1. In Teams, open the channel > ... > Workflows.\n2. Pick \"Post to a channel when a webhook request is received\" and finish the steps.\n3. Copy the link it gives you and paste it here.").font(small_font()).color(pal.text3));
            ui.add(egui::TextEdit::singleline(&mut hook).password(true).hint_text("Workflow link (https://...)").desired_width(f32::INFINITY));
            if ui.button("Connect Teams").clicked() {
                note = match crate::chatapps::save_teams(&hook) {
                    Ok(t) => {
                        hook.clear();
                        t
                    }
                    Err(e) => e,
                };
            }
        }
    });
    if !note.is_empty() {
        ui.label(egui::RichText::new(&note).font(small_font()).color(pal.text2));
    }
    ui.data_mut(|d| d.insert_temp(id, (bot, app_tok, hook, note)));
}

/// Gmail with Google sign-in, read only: the Client ID and secret of your own
/// Google "Desktop app" client, Connect / Disconnect, and who is connected.
/// Everything is kept in Windows Credential Manager (BotChat/google).
fn gmail_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "Google Workspace (Gmail, Calendar, Drive, Docs, Sheets, Contacts, Tasks)");
    let saved = crate::google::load();
    let on = !saved.refresh_token.is_empty();
    let waiting = app.google_job.is_some();
    if !on && app.google_draft.is_none() {
        app.google_draft = Some((saved.client_id.clone(), saved.client_secret.clone()));
    }
    let (mut id, mut secret) = app.google_draft.clone().unwrap_or_default();
    let (mut connect, mut disconnect, mut steps, mut edited, mut from_file) = (false, false, false, false, false);
    let note = app.google_note.clone();
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        let status = if waiting {
            "Waiting for you to finish in your browser\u{2026}".to_string()
        } else if on {
            format!("Connected{} \u{b7} your Bots can read your Gmail, Calendar, Drive, Contacts and Tasks; never send, change or delete", if saved.email.is_empty() { String::new() } else { format!(" as {}", saved.email) })
        } else {
            "Not connected. Bots will be able to read your Gmail, Calendar, Drive (Docs, Sheets, Slides), Contacts and Tasks; never send, change or delete.".to_string()
        };
        row(snapshot, ui, "Google", &status, |ui| {
            if on {
                disconnect = pill_button(ui, "Disconnect");
            } else if !waiting {
                connect = pill_button(ui, "Connect");
            }
        });
        // What the last press did, right under the button that was pressed.
        if let Some(n) = &note {
            let g = ui.ctx().fonts_mut(|f| f.layout(n.clone(), small_font(), pal.accent, ui.available_width() - 8.0));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 10.0), Sense::hover());
            ui.painter().galley(pos2(r.left(), r.top() + 2.0), g, pal.accent);
        }
        row(snapshot, ui, "How to set it up", "Google needs you to register Bot Chat once (about ten minutes). The steps open in Notepad.", |ui| {
            steps = pill_button(ui, "Open steps");
        });
        if !on {
            row(snapshot, ui, "Use Google's file", "After pressing \"Download JSON\" on your client in the Google console. Bot Chat finds it in Downloads and fills in the two boxes.", |ui| {
                from_file = pill_button(ui, "Use file");
            });
            row(snapshot, ui, "Client ID", "From your own Google Cloud project (a Desktop app client)", |ui| {
                edited |= ui.add(egui::TextEdit::singleline(&mut id).hint_text("\u{2026}apps.googleusercontent.com").desired_width(210.0)).changed();
            });
            row(snapshot, ui, "Client secret", "From the same client", |ui| {
                edited |= ui.add(egui::TextEdit::singleline(&mut secret).password(true).hint_text("Paste secret").desired_width(210.0)).changed();
            });
        }
    });
    if edited {
        app.google_draft = Some((id.clone(), secret.clone()));
    }
    if from_file {
        // Google's own file for the client, read here: nobody has to copy the secret.
        let read = crate::google::downloaded_client_file().ok_or("I couldn't find Google's file in your Downloads folder. On your client's page in the Google console press \"Download JSON\", then press Use file again.".to_string()).and_then(|p| {
            std::fs::read_to_string(&p).map_err(|_| "The file in Downloads couldn't be read.".to_string()).and_then(|t| crate::google::client_from_json(&t).map_err(str::to_string))
        });
        match read {
            Ok((file_id, file_secret)) => {
                id = file_id;
                secret = file_secret;
                app.google_draft = Some((id.clone(), secret.clone()));
                app.google_note = Some("Found Google's file and filled in both boxes. Your browser is opening Google's sign-in page: choose your account, press Continue on \"Google hasn't verified this app\", then allow \"Read your email\".".into());
                connect = true;
            }
            Err(e) => app.google_note = Some(e),
        }
    }
    if connect {
        if !crate::google::client_id_ok(&id) {
            // Nothing to sign in with yet: say so here, and open the steps.
            app.google_note = Some(gmail_needs_id(&id).into());
            steps = true;
        } else {
            if !from_file {
                app.google_note = None;
            }
            app.google_job = Some(crate::google::connect(id, secret, ui.ctx().clone()));
        }
    }
    if disconnect {
        app.google_note = Some(match crate::google::disconnect() {
            Ok(()) => "Google is disconnected.".into(),
            Err(e) => e,
        });
    }
    if steps {
        let opened = crate::model::app_dir().is_some_and(|dir| {
            let file = dir.join("gmail-setup.txt");
            std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&file, include_str!("../assets/gmail-setup.txt")).is_ok() && std::process::Command::new("notepad.exe").arg(&file).spawn().is_ok()
        });
        if !opened {
            app.google_note = Some("The steps couldn't be opened in Notepad. They are also in the file gmail-setup.txt in Bot Chat's folder.".into());
        }
    }
    if waiting {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
}

/// Firefly, the school's homework site: its address, Connect / Disconnect.
/// You sign in in your own browser and copy the page Firefly then shows;
/// the key is kept in Windows Credential Manager (BotChat/firefly).
fn firefly_card(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "Firefly (school homework)");
    let saved = crate::firefly::load();
    let on = !saved.secret.is_empty();
    let waiting = app.firefly_job.is_some();
    if app.firefly_draft.is_none() {
        app.firefly_draft = Some(if saved.school.is_empty() { "hillside.fireflycloud.net".into() } else { saved.school.clone() });
    }
    let mut address = app.firefly_draft.clone().unwrap_or_default();
    let (mut connect, mut disconnect, mut edited) = (false, false, false);
    let note = app.firefly_note.clone();
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        let status = if waiting {
            "Sign in to Firefly in your browser. When a page of code appears, press Ctrl+A then Ctrl+C. Bot Chat picks it up by itself.".to_string()
        } else if on {
            format!("Connected{} \u{b7} your Bots can see your homework, when it's due and whether it's done; never hand in or change anything", if saved.name.is_empty() { String::new() } else { format!(" as {}", saved.name) })
        } else {
            "Not connected. Your Bots (Tess especially) will be able to see your homework, due dates and what's done.".to_string()
        };
        row(snapshot, ui, "Firefly", &status, |ui| {
            if on {
                disconnect = pill_button(ui, "Disconnect");
            } else if !waiting {
                connect = pill_button(ui, "Connect");
            }
        });
        if let Some(n) = &note {
            let g = ui.ctx().fonts_mut(|f| f.layout(n.clone(), small_font(), pal.accent, ui.available_width() - 8.0));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 10.0), Sense::hover());
            ui.painter().galley(pos2(r.left(), r.top() + 2.0), g, pal.accent);
        }
        if !on {
            row(snapshot, ui, "School's Firefly address", "The address when you log in to Firefly", |ui| {
                edited |= ui.add(egui::TextEdit::singleline(&mut address).hint_text("yourschool.fireflycloud.net").desired_width(210.0)).changed();
            });
        }
    });
    if edited {
        app.firefly_draft = Some(address.clone());
    }
    if connect {
        match crate::firefly::host_from(&address) {
            Some(host) => {
                app.firefly_note = None;
                app.firefly_job = Some(crate::firefly::connect(host, ui.ctx().clone()));
            }
            None => app.firefly_note = Some("That doesn't look like a Firefly address (like yourschool.fireflycloud.net).".into()),
        }
    }
    if disconnect {
        app.firefly_note = Some(match crate::firefly::disconnect() {
            Ok(()) => "Firefly is disconnected.".into(),
            Err(e) => e,
        });
    }
    if waiting {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
}

fn general(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "Account");
    let mut sign = None;
    let mut add_account = false;
    card(ui, |ui| {
        // Measured on the original: 87 px tall; in a narrow window the buttons
        // go on their own line under the name and the card is 132 px tall.
        let narrow = ui.available_width() < 430.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if narrow { 124.0 } else { 78.0 }), Sense::hover());
        let top = if narrow { Rect::from_min_max(r.min, pos2(r.right(), r.top() + 74.0)) } else { r };
        let name = app.data.settings.account_name.clone();
        crate::sidebar::account_avatar(ui, pos2(r.left() + 20.0, top.center().y), 42.0, &name);
        let mut labels = Labels::new();
        labels.add(ui, pos2(r.left() + 52.0, top.center().y - 10.0), &name, ui_font(), pal.text);
        let email = if app.account.email.is_empty() { "Not signed in".to_string() } else { app.account.email.clone() };
        labels.add(ui, pos2(r.left() + 52.0, top.center().y + 10.0), &email, small_font(), pal.text3);
        let buttons = if narrow { Rect::from_min_max(pos2(r.left(), r.top() + 72.0), pos2(r.right(), r.bottom() - 8.0)) } else { r };
        let mut child = ui.new_child(UiBuilder::new().max_rect(buttons).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if app.account.signed_in() {
            if pill_button(&mut child, "Sign Out") {
                sign = Some(false);
            }
        } else if pill_button(&mut child, "Sign In") {
            sign = Some(true);
        }
        child.add_space(8.0);
        add_account = pill_button(&mut child, "Add account");
        // The copy button keeps its place after the address, so the address stops short of it.
        let right = if narrow { r.right() } else { child.min_rect().left() - 12.0 };
        let placed = labels.finish(ui, right - if app.account.email.is_empty() { 0.0 } else { 26.0 });
        if !app.account.email.is_empty() {
            let er = placed[1];
            let c = pos2(er.right() + 14.0, er.center().y);
            let copy = ui.interact(Rect::from_center_size(c, vec2(18.0, 18.0)), ui.scope_id().with("copy-email"), Sense::click()).on_hover_text("Copy email");
            widgets::draw_icon(ui.painter(), Icon::Copy, c, pal.text3);
            if copy.clicked() {
                ui.ctx().copy_text(app.account.email.clone());
            }
        }
    });
    // The Claude API key: only "Key saved" and its last 4 characters are shown.
    group_label(ui, "Claude");
    let mut change_key = false;
    let mut remove_key = false;
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let mut labels = Labels::new();
        labels.add(ui, pos2(r.left(), r.center().y - 9.0), "Claude API key", ui_font(), pal.text);
        let has = !app.account.api_key.trim().is_empty();
        let status = if has { format!("Key saved · ends {}", crate::keystore::last4(&app.account.api_key)) } else { "No key saved".to_string() };
        labels.add(ui, pos2(r.left(), r.center().y + 10.0), &status, small_font(), pal.text3);
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if has {
            remove_key = pill_button(&mut child, "Remove key");
            child.add_space(8.0);
        }
        change_key = pill_button(&mut child, if has { "Change key" } else { "Add key" });
        labels.finish(ui, child.min_rect().left() - 12.0);
    });
    if change_key {
        app.key_prompt = Some(Default::default());
    }
    if remove_key {
        app.remove_key(ui);
    }
    plan_card(ui);
    chatgpt_card(app, ui);
    gemini_card(app, ui);
    helpers_card(app, ui);
    gmail_card(app, ui);
    outlook_card(ui);
    tools_card(ui);
    chat_apps_card(ui);
    chrome_card(app, ui);
    firefly_card(app, ui);
    skills_card(app, ui);

    match sign {
        Some(true) => app.sign_in = Some(SignInDraft { email: app.account.email.clone(), ..Default::default() }),
        Some(false) => app.confirm = Some(Confirm::SignOut),
        None if add_account => app.sign_in = Some(SignInDraft::default()),
        None => {}
    }

    group_label(ui, "Appearance");
    let tints: Vec<&str> = TINTS.iter().map(|t| t.name).collect();
    let mut changed = false;
    let devices = app.devices.clone();
    let snapshot: &BotApp = app;
    let mut s = snapshot.data.settings.clone();
    card(ui, |ui| {
        row(snapshot, ui, "Theme", "", |ui| {
            let shown = match s.theme {
                ThemeChoice::System => "Follow System",
                ThemeChoice::Light => "Light",
                ThemeChoice::Dark => "Dark",
            };
            widgets::boxed_dropdown(ui, "theme", shown, |ui| {
                changed |= ui.selectable_value(&mut s.theme, ThemeChoice::System, "Follow System").changed();
                changed |= ui.selectable_value(&mut s.theme, ThemeChoice::Light, "Light").changed();
                changed |= ui.selectable_value(&mut s.theme, ThemeChoice::Dark, "Dark").changed();
            });
        });
        row(snapshot, ui, "Accent", "", |ui| {
            let shown = s.accent.map(|i| tints[i % tints.len()]).unwrap_or("Bot color");
            widgets::boxed_dropdown(ui, "accent", shown, |ui| {
                changed |= ui.selectable_value(&mut s.accent, None, "Bot color").changed();
                for (i, n) in tints.iter().enumerate() {
                    changed |= ui.selectable_value(&mut s.accent, Some(i), *n).changed();
                }
            });
        });
        row(snapshot, ui, "Language", "", |ui| {
            changed |= dropdown(ui, "language", &mut s.language, &LANGUAGES);
        });
        row(snapshot, ui, "Check Spelling While Typing", "", |ui| {
            changed |= widgets::toggle(ui, &mut s.spell_check).changed();
        });
        row(snapshot, ui, "Send with Ctrl+Enter", "Enter starts a new line", |ui| {
            changed |= widgets::toggle(ui, &mut s.send_with_ctrl_enter).changed();
        });
        row(snapshot, ui, "Reduce motion", "Characters stay still instead of wandering and following the pointer", |ui| {
            changed |= widgets::toggle(ui, &mut s.reduce_motion).changed();
        });
    });
    group_label(ui, "System");
    card(ui, |ui| {
        row(snapshot, ui, "Microphone", "", |ui| {
            let shown = if s.microphone.is_empty() { "System Default".to_string() } else { s.microphone.clone() };
            widgets::boxed_dropdown(ui, "mic", shown, |ui| {
                changed |= ui.selectable_value(&mut s.microphone, String::new(), "System Default").changed();
                match &devices {
                    Some((_, mics)) => {
                        for m in mics {
                            changed |= ui.selectable_value(&mut s.microphone, m.clone(), m).changed();
                        }
                    }
                    None => {
                        ui.label("Looking for microphones…");
                    }
                }
            });
        });
        let note = if s.hardware_acceleration == snapshot.data.settings.hardware_acceleration { "" } else { "Restart Bot Chat to apply" };
        row(snapshot, ui, "Use hardware acceleration", note, |ui| {
            changed |= widgets::toggle(ui, &mut s.hardware_acceleration).changed();
        });
    });
    group_label(ui, "Bot");
    card(ui, |ui| {
        row(snapshot, ui, "Timezone", "", |ui| {
            let local = local_zone();
            let shown = if s.time_zone.is_empty() { format!("Auto-detect ({local})") } else { s.time_zone.clone() };
            widgets::boxed_dropdown(ui, "tz", shown, |ui| {
                changed |= ui.selectable_value(&mut s.time_zone, String::new(), format!("Auto-detect ({local})")).changed();
                for z in TIME_ZONES {
                    changed |= ui.selectable_value(&mut s.time_zone, z.to_string(), z).changed();
                }
            });
        });
    });
    let mut import = false;
    group_label(ui, "Import");
    card(ui, |ui| {
        row(snapshot, ui, "Import Memory to Bot Chat", "Transfer your preferences and context from another AI assistant", |ui| {
            import = pill_button(ui, "Start Import");
        });
    });
    group_label(ui, "Security Key");
    card(ui, |ui| {
        row(snapshot, ui, "Use hardware security keys", "Allow Bot Chat to use a security key (such as a YubiKey) connected to your computer. You'll be asked to approve each use.", |ui| {
            changed |= widgets::toggle(ui, &mut s.security_keys).changed();
        });
    });
    group_label(ui, "Team Bots");
    card(ui, |ui| {
        row(snapshot, ui, "Microsoft Teams account", "Let Team Bots and Cloud Agents recognize you in Microsoft Teams", |ui| {
            ui.label(egui::RichText::new("Not linked").font(small_font()).color(pal.text3));
        });
    });
    group_label(ui, "Data sharing");
    card(ui, |ui| {
        row(snapshot, ui, "Improve Bot Chat and more", "", |ui| {
            changed |= widgets::toggle(ui, &mut s.data_sharing).changed();
        });
    });
    ui.label(egui::RichText::new("Bot Chat keeps your chats on this computer. Messages go only to the AI service you signed in to.").font(small_font()).color(pal.text3));
    if changed {
        app.data.settings = s;
        app.save();
    }
    if import {
        app.import_memory = Some(String::new());
    }
    phone_access(app, ui);
}

/// The computer's own time zone by name ("Europe/London"), from Windows' zone.
fn local_zone() -> String {
    static ZONE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ZONE.get_or_init(|| {
        let mut cmd = std::process::Command::new("tzutil");
        cmd.arg("/g");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let win = cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let map = [
            ("GMT Standard Time", "Europe/London"),
            ("W. Europe Standard Time", "Europe/Berlin"),
            ("Romance Standard Time", "Europe/Paris"),
            ("Central Europe Standard Time", "Europe/Budapest"),
            ("Turkey Standard Time", "Europe/Istanbul"),
            ("Arabian Standard Time", "Asia/Dubai"),
            ("India Standard Time", "Asia/Kolkata"),
            ("Singapore Standard Time", "Asia/Singapore"),
            ("China Standard Time", "Asia/Shanghai"),
            ("Tokyo Standard Time", "Asia/Tokyo"),
            ("AUS Eastern Standard Time", "Australia/Sydney"),
            ("Eastern Standard Time", "America/New_York"),
            ("Central Standard Time", "America/Chicago"),
            ("Mountain Standard Time", "America/Denver"),
            ("Pacific Standard Time", "America/Los_Angeles"),
            ("UTC", "UTC"),
        ];
        map.iter().find(|(w, _)| *w == win).map(|(_, i)| i.to_string()).unwrap_or_else(|| if win.is_empty() { format!("UTC{}", chrono::Local::now().format("%:z")) } else { win })
    })
    .clone()
}

/// Where the Bots' own browser runs: built into Bot Chat on this PC (free), or a Bot
/// computer the person set up themselves (a cloud browser they signed up for, or another
/// computer of theirs running Chrome). Its address is kept in Windows Credential Manager.
fn bot_computer(app: &BotApp, ui: &mut Ui) {
    let pal = p();
    let id = egui::Id::new("bot-computer-draft");
    let mut draft: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let saved = crate::botpc::remote();
    group_label(ui, "Your Bots' computer");
    card(ui, |ui| {
        let now = if saved.is_some() { "Your own Bot computer" } else { "Built into Bot Chat" };
        row(app, ui, "Where your Bots' browser runs", "Built in: a hidden Chrome or Edge on this PC, free. Or use your own: a cloud browser you sign up for yourself (it gives you an address starting wss://), or another computer of yours with Chrome open for remote use (ws:// or http://its-name:9222).", |ui| {
            ui.label(egui::RichText::new(now).font(small_font()).color(pal.text2));
        });
        row(app, ui, "Your own Bot computer", "Paste its address. It's kept in Windows Credential Manager, never in a file, and only Bot Chat on this PC uses it.", |ui| {
            let field = egui::TextEdit::singleline(&mut draft).password(true).hint_text(if saved.is_some() { "Saved (paste a new one to change it)" } else { "wss://\u{2026}" }).desired_width(210.0);
            ui.add(field);
        });
        let mut note: Option<(String, bool)> = None;
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if ui.button("Connect").clicked() {
                match crate::botpc::set_remote(Some(draft.trim())) {
                    Ok(()) => {
                        draft.clear();
                        crate::botpc::check_remote();
                    }
                    Err(e) => note = Some((e, false)),
                }
            }
            if saved.is_some() {
                if ui.button("Test").clicked() {
                    crate::botpc::check_remote();
                }
                if ui.button("Use the built-in one").clicked() {
                    let _ = crate::botpc::set_remote(None);
                }
            }
        });
        let note = note.or_else(|| crate::botpc::check_result().map(|r| match r {
            Ok(t) => (t, true),
            Err(e) => (e, false),
        }));
        if let Some((t, ok)) = note {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(egui::RichText::new(t).font(small_font()).color(if ok { pal.text2 } else { pal.text3 }));
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, draft));
}

fn computer(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let snapshot: &BotApp = app;
    let mut s = snapshot.data.settings.clone();
    let mut changed = false;
    group_label(ui, "Your computer");
    card(ui, |ui| {
        row(snapshot, ui, "Execution on this computer", "Let your Bots open files and run tasks on your computer. Auto-review still checks everything first.", |ui| {
            changed |= dropdown(ui, "execution", &mut s.execution, &EXECUTION);
        });
        row(snapshot, ui, "Route traffic through this computer", "Route network traffic from your Bots' computer through your local desktop computer instead of the cloud. 0 routed this session.", |ui| {
            changed |= widgets::toggle(ui, &mut s.route_traffic).changed();
        });
    });
    bot_computer(snapshot, ui);
    let (mut allow_all, mut allow_none) = (false, false);
    group_label(ui, "Apps your Bots may use");
    card(ui, |ui| {
        row(snapshot, ui, "Apps your Bots may use", "With Control this PC on (the + by the message box), a Bot can open and work in only the apps switched on here. It asks you before touching anything else, and before anything that sends, deletes or buys.", |_| {});
        // Every app at once, or none (on their own line: beside the words above they covered them).
        row(snapshot, ui, "All apps at once", "Switch every app on, or every app off", |ui| {
            allow_none = pill_button(ui, "Allow none");
            ui.add_space(6.0);
            allow_all = pill_button(ui, "Allow all");
        });
        match crate::control_policy::installed_apps() {
            None => {
                ui.label(egui::RichText::new("Looking for your apps…").font(small_font()).color(pal.text3));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
            Some(apps) => {
                // A box to find an app by name (there are a hundred or so).
                let find_id = egui::Id::unique("control-apps-find");
                let mut find = ui.ctx().data_mut(|d| d.get_temp::<String>(find_id).unwrap_or_default());
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut find).hint_text("Search apps").font(ui_font()).margin(egui::Margin::symmetric(10, 6)).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.ctx().data_mut(|d| d.insert_temp(find_id, find.clone()));
                let wanted = find.trim().to_lowercase();
                let apps: Vec<_> = apps.iter().filter(|a| wanted.is_empty() || a.name.to_lowercase().contains(&wanted)).cloned().collect();
                if apps.is_empty() {
                    ui.label(egui::RichText::new("No app with that name.").font(small_font()).color(pal.text3));
                }
                // The ones switched on come first.
                let (on, off): (Vec<_>, Vec<_>) = apps.iter().partition(|a| s.control_apps.contains(&a.name));
                egui::ScrollArea::vertical().id_salt("control-apps").max_height(232.0).min_scrolled_height(232.0).auto_shrink([false, true]).show(ui, |ui| {
                    for a in on.into_iter().chain(off) {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                        widgets::text_left(ui.painter(), pos2(r.left() + 10.0, r.center().y), &a.name, ui_font(), pal.text);
                        let mut is_on = s.control_apps.contains(&a.name);
                        let at = Rect::from_min_max(pos2(r.right() - 58.0, r.top()), pos2(r.right() - 10.0, r.bottom()));
                        // Each switch needs its own id, or one click flips them all.
                        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("control-app", &a.name)).max_rect(at).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        if widgets::toggle(&mut child, &mut is_on).changed() {
                            s.control_apps.retain(|n| n != &a.name);
                            if is_on {
                                s.control_apps.push(a.name.clone());
                            }
                            changed = true;
                        }
                    }
                });
            }
        }
    });
    if allow_all {
        if let Some(apps) = crate::control_policy::installed_apps() {
            s.control_apps = apps.iter().map(|a| a.name.clone()).collect();
            changed = true;
        }
    }
    if allow_none {
        s.control_apps.clear();
        changed = true;
    }
    group_label(ui, "Manage devices");
    card(ui, |ui| {
        let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "This PC".into());
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        widgets::draw_icon(ui.painter(), Icon::Monitor, pos2(r.left() + 10.0, r.center().y), pal.icon2);
        widgets::text_left(ui.painter(), pos2(r.left() + 32.0, r.center().y - 9.0), &name, ui_font(), pal.text);
        ui.painter().circle_filled(pos2(r.left() + 35.0, r.center().y + 10.0), 3.0, Color32::from_rgb(0x10, 0xab, 0x61));
        widgets::text_left(ui.painter(), pos2(r.left() + 42.0, r.center().y + 10.0), "Computer · Online now", small_font(), pal.text3);
    });
    group_label(ui, "Bot's computer");
    let confirm_update = snapshot.settings.as_ref().is_some_and(|w| w.confirm_update);
    let mut update_clicked = false;
    let mut reset = false;
    card(ui, |ui| {
        row(snapshot, ui, "Update Bot's Computer", "Updates the computer your Bots share. Your files and logins stay, but installed apps and packages are removed. All Bots update together.", |ui| {
            update_clicked = pill_button(ui, if confirm_update { "Click Again to Confirm" } else { "Update" });
        });
        row(snapshot, ui, "Reset Bot's Computer", "Last resort: restores the last saved snapshot. Recent work on the Bot's computer can be lost.", |ui| {
            let b = egui::Button::new(egui::RichText::new("Reset").font(ui_font()).color(pal.danger)).fill(pal.hover).stroke(Stroke::NONE).corner_radius(CornerRadius::same(16)).min_size(vec2(0.0, 32.0));
            reset = ui.add(b).clicked();
        });
    });
    if changed {
        app.data.settings = s;
        app.save();
    }
    if update_clicked {
        if let Some(w) = app.settings.as_mut() {
            if w.confirm_update {
                w.confirm_update = false;
                app.images = Default::default();
            } else {
                w.confirm_update = true;
            }
        }
    }
    if reset {
        app.confirm = Some(Confirm::ResetComputer);
    }
}

fn permissions(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let snapshot: &BotApp = app;
    let mut s = snapshot.data.settings.clone();
    let mut changed = false;
    let mut add_rule = None;
    card(ui, |ui| {
        row(snapshot, ui, "Approvals", "Your Bots check each action against your rules and ask when one needs your OK", |ui| {
            changed |= dropdown(ui, "approvals", &mut s.approvals, &APPROVALS);
        });
    });
    ui.add_space(6.0);
    for (ask, label, note) in [(true, "Always Ask", "Stop and ask when an action matches these rules"), (false, "Allow without Asking", "Continue automatically when an action matches these rules")] {
        // Measured on the original: a grey heading and note, lined up with the
        // text inside the card above, and a small "Add Rule".
        {
            let width = ui.available_width();
            let note_g = ui.ctx().fonts_mut(|f| f.layout(note.to_string(), small_font(), pal.text3, (width - 14.0) * 0.62));
            let (r, _) = ui.allocate_exact_size(vec2(width, note_g.size().y + 34.0), Sense::hover());
            widgets::text_left(ui.painter(), pos2(r.left() + 14.0, r.top() + 16.0), label, small_font(), pal.text2);
            ui.painter().galley(pos2(r.left() + 14.0, r.top() + 26.0), note_g, pal.text3);
            let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + width * 0.6, r.top()), r.max)).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if small_pill(&mut child, "Add Rule") {
                add_rule = Some(ask);
            }
        }
        let rules = if ask { &mut s.always_ask } else { &mut s.allow_without_asking };
        let mut remove = None;
        for (k, rule) in rules.iter().enumerate() {
            let (r, resp) = widgets::row(ui, false, 30.0, (label, k));
            widgets::text_left(ui.painter(), pos2(r.left() + 12.0, r.center().y), rule, small_font(), pal.text2);
            resp.context_menu(|ui| {
                if ui.button("Delete rule").clicked() {
                    remove = Some(k);
                    ui.close();
                }
            });
        }
        if let Some(k) = remove {
            rules.remove(k);
            changed = true;
        }
    }
    let mut commit = None;
    if let Some((ask, text)) = app.settings.as_mut().and_then(|w| w.new_rule.as_mut()) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(text).hint_text(if *ask { "Like: sending email" } else { "Like: reading my calendar" }).desired_width(320.0));
            if ui.button("Add").clicked() && !text.trim().is_empty() {
                commit = Some((*ask, text.trim().to_string()));
            }
        });
    }
    if let Some((ask, text)) = commit {
        if ask { s.always_ask.push(text) } else { s.allow_without_asking.push(text) }
        changed = true;
        if let Some(w) = app.settings.as_mut() {
            w.new_rule = None;
        }
    }
    if let Some(ask) = add_rule {
        if let Some(w) = app.settings.as_mut() {
            w.new_rule = Some((ask, String::new()));
        }
    }
    if changed {
        app.data.settings = s;
        app.save();
    }
}

fn vault(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let counts = |k: Option<VaultKind>| app.data.vault.iter().filter(|v| k.is_none_or(|k| v.kind == k)).count();
    let tabs = [("All", None), ("Logins", Some(VaultKind::Login)), ("Payments", Some(VaultKind::Payment)), ("Contact info", Some(VaultKind::Contact))];
    let labels: Vec<String> = tabs.iter().map(|(l, k)| format!("{l}  {}", counts(*k))).collect();
    let mut new_kind = None;
    let Some(win) = app.settings.as_mut() else { return };
    // Measured on the original in a narrow window: "New item" sits above, the
    // kinds fold into "All" and "More", and the search box takes the rest.
    let narrow = ui.available_width() < 560.0;
    let new_item = |ui: &mut Ui, new_kind: &mut Option<VaultKind>| {
        let pill = egui::Button::new(egui::RichText::new("New item  ⌄").font(ui_font()).color(pal.on_primary)).fill(pal.base).corner_radius(CornerRadius::same(16)).min_size(vec2(0.0, 30.0));
        let new_resp = ui.add(pill);
        egui::Popup::menu(&new_resp).show(|ui| {
            for (label, kind) in [("Login", VaultKind::Login), ("Payment card", VaultKind::Payment), ("Contact info", VaultKind::Contact)] {
                if ui.button(label).clicked() {
                    *new_kind = Some(kind);
                    ui.close();
                }
            }
        });
    };
    if narrow {
        // One row's height only (an open-ended layout here would take the whole page).
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| new_item(ui, &mut new_kind));
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        for (i, l) in labels.iter().enumerate() {
            if narrow && i > 0 {
                break;
            }
            let on = win.vault_tab == i;
            let b = egui::Button::new(egui::RichText::new(l).font(ui_font()).color(if on { pal.text } else { pal.text2 })).fill(if on { pal.active } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(8));
            if ui.add(b).clicked() {
                win.vault_tab = i;
            }
        }
        if narrow {
            let on = win.vault_tab > 0;
            let label = if on { format!("{}  ⌄", labels[win.vault_tab.min(3)]) } else { "More  ⌄".to_string() };
            let more = egui::Button::new(egui::RichText::new(label).font(ui_font()).color(if on { pal.text } else { pal.text2 })).fill(if on { pal.active } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(8));
            let more_resp = ui.add(more);
            egui::Popup::menu(&more_resp).show(|ui| {
                for (i, l) in labels.iter().enumerate().skip(1) {
                    if ui.button(l).clicked() {
                        win.vault_tab = i;
                        ui.close();
                    }
                }
            });
            let w = (ui.available_width() - 8.0).clamp(80.0, 220.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut win.vault_search).hint_text("Search Vault").desired_width(w));
            });
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pill = egui::Button::new(egui::RichText::new("New item  ⌄").font(ui_font()).color(pal.on_primary)).fill(pal.base).corner_radius(CornerRadius::same(16)).min_size(vec2(0.0, 30.0));
            let new_resp = ui.add(pill);
            egui::Popup::menu(&new_resp).show(|ui| {
                for (label, kind) in [("Login", VaultKind::Login), ("Payment card", VaultKind::Payment), ("Contact info", VaultKind::Contact)] {
                    if ui.button(label).clicked() {
                        new_kind = Some(kind);
                        ui.close();
                    }
                }
            });
            ui.add(egui::TextEdit::singleline(&mut win.vault_search).hint_text("Search Vault").desired_width(170.0));
        });
    });
    let filter = tabs[win.vault_tab.min(3)].1;
    let q = win.vault_search.to_lowercase();
    let items: Vec<_> = app.data.vault.iter().filter(|v| filter.is_none_or(|k| v.kind == k) && (q.is_empty() || v.title.to_lowercase().contains(&q))).cloned().collect();
    ui.add_space(12.0);
    if items.is_empty() {
        // Wrapped and centred, so it never runs off a narrow window.
        let mut job = egui::text::LayoutJob::simple("Nothing saved yet. Add a login, card, or contact info with New item.".to_string(), ui_font(), pal.text2, (ui.available_width() - 40.0).max(120.0));
        job.halign = egui::Align::Center;
        let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 36.0), Sense::hover());
        ui.painter().galley(pos2(r.center().x, r.center().y - g.size().y / 2.0), g, pal.text2);
    }
    let mut remove = None;
    for v in &items {
        let (r, resp) = widgets::row(ui, false, 44.0, ("vault", v.id));
        let icon = match v.kind {
            VaultKind::Login => Icon::Key,
            VaultKind::Payment => Icon::Card,
            VaultKind::Contact => Icon::Chat,
        };
        widgets::draw_icon(ui.painter(), icon, pos2(r.left() + 16.0, r.center().y), pal.icon2);
        widgets::text_left(ui.painter(), pos2(r.left() + 36.0, r.center().y - 8.0), &v.title, ui_font(), pal.text);
        widgets::text_left(ui.painter(), pos2(r.left() + 36.0, r.center().y + 10.0), &v.detail, small_font(), pal.text3);
        resp.context_menu(|ui| {
            if ui.button("Delete").clicked() {
                remove = Some(v.id);
                ui.close();
            }
        });
    }
    ui.add_space(12.0);
    ui.label(egui::RichText::new("Bot Chat never shows a saved card's number or security code. Passwords and card numbers are locked with your Windows account.").font(small_font()).color(pal.text3));
    if let Some(id) = remove {
        app.data.vault.retain(|v| v.id != id);
        app.save();
    }
    if let Some(kind) = new_kind {
        app.vault_draft = Some(VaultDraft { kind, title: String::new(), detail: String::new(), secret: String::new() });
    }
}

/// How much of the week's included use has gone, in percent (an allowance of
/// 400 messages a week is assumed; the real limit wasn't readable).
const WEEKLY_ALLOWANCE: f32 = 400.0;

fn week_start() -> chrono::NaiveDate {
    let today = crate::routines::now_local().date();
    today - chrono::Duration::days(chrono::Datelike::weekday(&today).num_days_from_monday() as i64)
}

/// Messages this week, per day (Monday first), for one Bot or all.
fn week_counts(app: &BotApp, bot: Option<u64>) -> [f32; 7] {
    let start = week_start();
    let mut days = [0.0f32; 7];
    for c in app.data.chats.iter().filter(|c| bot.is_none_or(|b| c.bot_id == b)) {
        for m in &c.messages {
            if let Ok(at) = chrono::NaiveDateTime::parse_from_str(&m.at, "%Y-%m-%d %H:%M") {
                let d = (at.date() - start).num_days();
                if (0..7).contains(&d) {
                    days[d as usize] += 1.0;
                }
            }
        }
    }
    days
}

/// A plain-words summary of this week's use, for a Bot to quote when asked ("how much have I used?").
pub fn usage_summary(app: &BotApp) -> String {
    let total: f32 = week_counts(app, None).iter().sum();
    let mut per: Vec<(String, f32)> = app.data.bots.iter().map(|b| (b.name.clone(), week_counts(app, Some(b.id)).iter().sum::<f32>())).filter(|(_, n)| *n > 0.0).collect();
    per.sort_by(|a, b| b.1.total_cmp(&a.1));
    let busiest = per.iter().take(5).map(|(n, c)| format!("{n} {c:.0}")).collect::<Vec<_>>().join(", ");
    let on = app.data.routines.iter().filter(|r| r.enabled).count();
    let mut s = format!("This week (Monday until now) there have been {total:.0} messages in total, about {}% of the weekly allowance of {WEEKLY_ALLOWANCE:.0}.", weekly_percent(app));
    if !busiest.is_empty() {
        s.push_str(&format!(" Busiest Bots (messages): {busiest}."));
    }
    s.push_str(&format!(" Routines switched on: {on}."));
    let minutes = app.data.usage.call_seconds / 60;
    if minutes > 0 {
        s.push_str(&format!(" Voice calls this week: {minutes} minutes."));
    }
    s
}

pub fn weekly_percent(app: &BotApp) -> u32 {
    let n: f32 = week_counts(app, None).iter().sum();
    ((n / WEEKLY_ALLOWANCE) * 100.0).round().min(100.0) as u32
}

/// Money left on the AI key, where the company lets an app ask (OneProvider, OpenRouter, DeepSeek).
fn balance_card(app: &BotApp, ui: &mut Ui) {
    use crate::balance;
    group_label(ui, "API key balance");
    let source = balance::source(&app.account.endpoint);
    if let Some(s) = source {
        if balance::latest().is_none() {
            balance::check(s, app.account.api_key.clone(), ui.ctx().clone());
        }
    }
    card(ui, |ui| {
        let note = match (source, balance::latest()) {
            (None, _) => "Your AI company doesn't let apps read this. Check its billing page.".to_string(),
            (_, Some(Some(said))) => said,
            _ => "Checking\u{2026}".to_string(),
        };
        row(app, ui, "Money left", &note, |ui| {
            if let Some(s) = source {
                if pill_button(ui, "Refresh") {
                    balance::check(s, app.account.api_key.clone(), ui.ctx().clone());
                }
            }
        });
    });
}

fn usage(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    let snapshot: &BotApp = app;
    let mut manage = false;
    group_label(ui, "My plan");
    card(ui, |ui| {
        row(snapshot, ui, "My plan", "Plan, payment methods, and invoices", |ui| {
            manage = pill_button(ui, "Manage plan");
        });
    });
    let pct = weekly_percent(snapshot);
    let start = week_start();
    let days_left = 7 - (crate::routines::now_local().date() - start).num_days();
    let big = |ui: &mut Ui, at: egui::Pos2, value: u32, tail: &str| {
        let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(format!("{value}%"), egui::FontId::proportional(24.0), pal.text));
        let w = g.size().x;
        ui.painter().galley(at, g, pal.text);
        widgets::text_left(ui.painter(), pos2(at.x + w + 6.0, at.y + 18.0), tail, small_font(), pal.text3);
    };
    let bar = |ui: &mut Ui, r: Rect, f: f32| {
        ui.painter().rect_filled(r, CornerRadius::same(3), pal.hover);
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f.clamp(0.0, 1.0), r.height())), CornerRadius::same(3), pal.accent);
    };
    balance_card(snapshot, ui);
    group_label(ui, "Usage limits");
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
        widgets::text_left(ui.painter(), pos2(r.left(), r.top() + 18.0), "Weekly usage", ui_font(), pal.text);
        big(ui, pos2(r.left(), r.top() + 36.0), pct, "used");
        bar(ui, Rect::from_min_size(pos2(r.left(), r.top() + 76.0), vec2(r.width(), 4.0)), pct as f32 / 100.0);
        widgets::text_left(ui.painter(), pos2(r.left(), r.top() + 96.0), &format!("Resets in {days_left} days"), small_font(), pal.text3);
    });
    group_label(ui, "Bot Chat usage");
    let by_bot_id = ui.scope_id().with("usage-by-bot");
    let mut by_bot = ui.data(|d| d.get_temp::<bool>(by_bot_id).unwrap_or(false));
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        big(ui, pos2(r.left(), r.top() + 14.0), pct, "");
        let end = start + chrono::Duration::days(7);
        widgets::text_left(ui.painter(), pos2(r.left(), r.top() + 56.0), &format!("of your weekly limit · {} – {}", start.format("%b %-d"), end.format("%b %-d")), small_font(), pal.text3);
        let mut seg = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() - 170.0, r.top() + 10.0), pos2(r.right(), r.top() + 40.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        for (label, v) in [("By Bot", true), ("By source", false)] {
            let on = by_bot == v;
            let b = egui::Button::new(egui::RichText::new(label).font(small_font()).color(if on { pal.text } else { pal.text3 })).fill(if on { pal.active } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(7));
            if seg.add(b).clicked() {
                by_bot = v;
            }
        }
        bar(ui, Rect::from_min_size(pos2(r.left(), r.bottom() - 18.0), vec2(r.width(), 5.0)), 1.0);
        // Legend: you, or each Bot with its colour.
        let entries: Vec<(String, Color32, f32)> = if by_bot {
            snapshot.data.bots.iter().map(|b| (b.name.clone(), tint_button(b.tint), week_counts(snapshot, Some(b.id)).iter().sum::<f32>() / WEEKLY_ALLOWANCE * 100.0)).collect()
        } else {
            vec![("You".to_string(), pal.accent, pct as f32)]
        };
        for (name, color, v) in &entries {
            let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            ui.painter().circle_filled(pos2(lr.left() + 4.0, lr.top() + 10.0), 3.5, *color);
            widgets::text_left(ui.painter(), pos2(lr.left() + 14.0, lr.top() + 10.0), name, small_font(), pal.text2);
            widgets::text_left(ui.painter(), pos2(lr.left(), lr.top() + 27.0), &format!("{}%", v.round()), small_font(), pal.text);
        }
        chart(ui, snapshot);
    });
    ui.data_mut(|d| d.insert_temp(by_bot_id, by_bot));
    if manage {
        app.notify_inline(ui, "Bot Chat is free, so there's no plan to manage.", None);
    }
}

/// The week's use as a blue area chart, with a % axis.
fn chart(ui: &mut Ui, app: &BotApp) {
    let pal = p();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
    let plot = Rect::from_min_max(pos2(r.left() + 30.0, r.top() + 8.0), pos2(r.right() - 6.0, r.bottom() - 18.0));
    let counts = week_counts(app, None);
    let mut total = 0.0;
    let cumulative: Vec<f32> = counts.iter().map(|c| {
        total += c / WEEKLY_ALLOWANCE * 100.0;
        total
    }).collect();
    let top = (cumulative.iter().cloned().fold(0.0, f32::max) / 2.0).ceil().max(1.0) * 2.0 + 2.0;
    for k in 0..=5 {
        let v = top * k as f32 / 5.0;
        let y = plot.bottom() - plot.height() * k as f32 / 5.0;
        ui.painter().hline(plot.x_range(), y, Stroke::new(1.0, pal.border_soft));
        ui.painter().text(pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{}%", v.round()), egui::FontId::proportional(10.0), pal.text3);
    }
    let today = (crate::routines::now_local().date() - week_start()).num_days() as usize;
    let pts: Vec<egui::Pos2> = cumulative.iter().take(today + 1).enumerate().map(|(i, v)| pos2(plot.left() + plot.width() * i as f32 / 6.0, plot.bottom() - plot.height() * v / top)).collect();
    if pts.len() >= 2 {
        let fill = pal.accent.gamma_multiply(0.3);
        for w in pts.windows(2) {
            let quad = vec![w[0], w[1], pos2(w[1].x, plot.bottom()), pos2(w[0].x, plot.bottom())];
            ui.painter().add(egui::Shape::convex_polygon(quad, fill, Stroke::NONE));
        }
        ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, pal.accent)));
    }
    for (i, d) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
        ui.painter().text(pos2(plot.left() + plot.width() * i as f32 / 6.0, r.bottom() - 6.0), Align2::CENTER_CENTER, *d, egui::FontId::proportional(10.0), pal.text3);
    }
}

fn updates(app: &mut BotApp, ui: &mut Ui) {
    use std::sync::atomic::Ordering;
    let version = if crate::update::BUILD > 0 { format!("{} (update {})", env!("CARGO_PKG_VERSION"), crate::update::BUILD) } else { env!("CARGO_PKG_VERSION").to_string() };
    let checking = crate::update::BUSY.load(Ordering::SeqCst);
    if checking {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let snapshot: &BotApp = app;
    let mut s = snapshot.data.settings.clone();
    let mut changed = false;
    let mut check = false;
    let note = crate::update::last_note();
    group_label(ui, "Bot Chat Updates");
    card(ui, |ui| {
        row(snapshot, ui, "Automatic Updates", "Automatically update your client while you're away", |ui| {
            changed |= widgets::toggle(ui, &mut s.auto_updates).changed();
        });
        let ready = crate::update::READY.load(Ordering::SeqCst);
        let line = if checking { format!("Version {version}. Looking for a new one\u{2026} {}%", crate::update::PERCENT.load(Ordering::SeqCst)) } else if !note.is_empty() { format!("Version {version}. {note}") } else if ready > 0 { format!("Version {version}. Update {ready} is ready. Restart to use it.") } else { format!("Version {version}") };
        row(snapshot, ui, "Version", &line, |ui| {
            if checking {
                ui.add(egui::Spinner::new());
            } else if ready > 0 {
                if pill_button(ui, "Restart") {
                    crate::update::restart(ui.ctx());
                }
            } else {
                check = pill_button(ui, "Check for Updates");
            }
        });
    });
    if changed {
        crate::update::AUTO.store(s.auto_updates, Ordering::SeqCst);
        app.data.settings = s;
        app.save();
    }
    if check {
        crate::update::check_now();
    }
}

/// Settings > General > Phone access: the switch, the link and its QR code, and Reset.
/// What to do after scanning the code, in plain steps (also on the website's Get set up guide).
const PHONE_STEPS: &str = "Step 2. Put it on your home screen so it opens like an app:
   iPhone (Safari): tap Share (the square with the arrow), then Add to Home Screen, then Add.
   Android (Chrome): tap the three dots, then Add to Home screen (or Install app).
Step 3. Open Bot Chat from your home screen. Your Bots, chats and calls are all there.

At home it works on the same Wi-Fi as this computer. To use it anywhere else (school, mobile data), install the free Tailscale app on this computer and on your phone, and sign in to both with the same account.";

fn phone_access(app: &mut BotApp, ui: &mut Ui) {
    let pal = p();
    group_label(ui, "Phone access");
    let mut on = app.data.settings.phone_access;
    let mut trust = app.data.settings.trust_tailscale;
    let mut trust_changed = false;
    let mut reset = false;
    let snapshot: &BotApp = app;
    card(ui, |ui| {
        row(snapshot, ui, "Bot Chat on your phone", "Chat and call your Bots from an iPhone or Android phone. Keep this computer on with Bot Chat open: that's where your Bots work.", |ui| {
            widgets::toggle(ui, &mut on);
        });
        if !snapshot.data.settings.phone_access {
            ui.label(egui::RichText::new("Switch it on to get a code to scan with your phone.").font(small_font()).color(pal.text3));
            return;
        }
        if let Some(e) = &snapshot.phone_error {
            ui.label(egui::RichText::new(e).font(small_font()).color(pal.danger));
            return;
        }
        if snapshot.phone_link.is_empty() {
            ui.label(egui::RichText::new("Starting…").font(small_font()).color(pal.text3));
            return;
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Step 1. Point your phone's camera at this code and open the link (on iPhone it opens in Safari, on Android in Chrome):").font(small_font()).color(pal.text2));
        qr(ui, &snapshot.phone_link);
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(&snapshot.phone_link).font(small_font()).color(pal.text2)).selectable(true).wrap());
        });
        ui.label(egui::RichText::new(PHONE_STEPS).font(small_font()).color(pal.text2));
        row(snapshot, ui, "Trust my Tailscale devices", "Your own devices on Tailscale open Bot Chat at the plain address, without the link", |ui| {
            if widgets::toggle(ui, &mut trust).changed() {
                trust_changed = true;
            }
        });
        if let Some(note) = &snapshot.phone_note {
            ui.add(egui::Label::new(egui::RichText::new(note).font(small_font()).color(pal.text3)).wrap());
        }
        ui.horizontal(|ui| {
            if pill_button(ui, "Copy link") {
                ui.ctx().copy_text(snapshot.phone_link.clone());
            }
            reset = pill_button(ui, "Reset phone access");
        });
        ui.add_space(6.0);
    });
    if on != app.data.settings.phone_access {
        app.data.settings.phone_access = on;
        app.save();
    }
    if trust_changed {
        app.data.settings.trust_tailscale = trust;
        app.save();
    }
    if reset {
        app.reset_phone();
    }
}

/// The link as a QR code (dark squares on white).
fn qr(ui: &mut Ui, link: &str) {
    let Ok(code) = qrcode::QrCode::new(link.as_bytes()) else { return };
    let n = code.width();
    let cell = 4.0;
    let side = (n as f32 + 8.0) * cell;
    let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(8), Color32::WHITE);
    let colors = code.to_colors();
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                let min = r.min + vec2((x as f32 + 4.0) * cell, (y as f32 + 4.0) * cell);
                ui.painter().rect_filled(Rect::from_min_size(min, vec2(cell, cell)), 0.0, Color32::BLACK);
            }
        }
    }
}

#[cfg(test)]
mod gmail_tests {
    use super::*;

    #[test]
    fn connect_without_a_client_id_says_what_to_do() {
        assert!(gmail_needs_id("").contains("Connect needs a Client ID first"));
        assert!(gmail_needs_id("   ").contains("Notepad"));
        assert!(gmail_needs_id("hello").contains("doesn't look like a Google Client ID"));
    }
}

#[cfg(test)]
mod invite_tests {
    use super::*;
    #[test]
    fn an_invite_goes_to_real_looking_addresses_only() {
        assert_eq!(invite_addresses("a@b.com, c@d.org
nope, @x.com y@z"), vec!["a@b.com", "c@d.org"]);
        let m = invite_mailto("Max's team", &["a@b.com".to_string()]);
        assert!(m.starts_with("mailto:a@b.com?subject=") && m.contains("Max%27s%20team") && m.contains("releases%2Flatest"));
    }
}
