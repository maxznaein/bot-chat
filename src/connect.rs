//! "Connect Apps" (the grid button at the bottom of the side panel): one place
//! for everything a Bot can be given to work with. Laid out as the original's
//! window of the same name (measured 15 Nov 2026: a search line, a row of
//! round category chips, then sections of rows in two columns, each with a
//! 40 px tile, a name and a pill on the right).
//!
//! Only what really works here has a button: the apps on this PC a Bot may
//! use with Control this PC, and skills. Online accounts are listed as "Not
//! yet", without a button, because Bot Chat can't sign in to them yet.

use crate::app::BotApp;
use crate::theme::*;
use crate::widgets::{self, Icon};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Order, Rect, Sense, Stroke, Ui};

/// The open window: what is typed in its search line, and the chip picked.
#[derive(Default)]
pub struct State {
    pub query: String,
    pub chip: usize,
}

const CHIPS: [&str; 4] = ["All", "On this PC", "Skills", "Online accounts"];
/// Accounts people ask for, which need a sign-in Bot Chat doesn't have yet.
// Notion connects through the app list below (mcp::CATALOGUE), so it isn't here too.
const ONLINE: [&str; 11] = ["Gmail", "Google Calendar", "Google Drive", "Google Docs", "Google Sheets", "Google Contacts", "Google Tasks", "Outlook", "Microsoft Teams", "Slack", "GitHub"];

/// The website whose small site icon is a service's logo.
fn logo_site(name: &str) -> Option<&'static str> {
    Some(match name {
        "Gmail" => "mail.google.com",
        "Google Calendar" => "calendar.google.com",
        "Google Drive" => "drive.google.com",
        "Google Docs" => "docs.google.com",
        "Google Sheets" => "sheets.google.com",
        "Google Contacts" => "contacts.google.com",
        "Google Tasks" => "tasks.google.com",
        "Outlook" => "outlook.live.com",
        "Microsoft Teams" => "teams.microsoft.com",
        "Slack" => "slack.com",
        "GitHub" => "github.com",
        "Notion" => "notion.so",
        "Linear" => "linear.app",
        "Atlassian" => "atlassian.com",
        "Airtable" => "airtable.com",
        "Miro" => "miro.com",
        "Todoist" => "todoist.com",
        "Canva" => "canva.com",
        "Figma" => "figma.com",
        "Webflow" => "webflow.com",
        "Wix" => "wix.com",
        "Dropbox" => "dropbox.com",
        "Zapier" => "zapier.com",
        "Intercom" => "intercom.com",
        "Supabase" => "supabase.com",
        "Vercel" => "vercel.com",
        "Netlify" => "netlify.com",
        "Sentry" => "sentry.io",
        "Hugging Face" => "huggingface.co",
        "Cloudflare docs" => "cloudflare.com",
        "DeepWiki" => "deepwiki.com",
        "Exa search" => "exa.ai",
        "ClickUp" => "clickup.com",
        "Coda" => "coda.io",
        "Jotform" => "jotform.com",
        "Granola" => "granola.ai",
        "Fireflies" => "fireflies.ai",
        "Cal.com" => "cal.com",
        "Calendly" => "calendly.com",
        "Gamma" => "gamma.app",
        "Lucid" => "lucid.app",
        "Higgsfield" => "higgsfield.ai",
        "Superdesign" => "superdesign.dev",
        "Cloudinary" => "cloudinary.com",
        "Attio" => "attio.com",
        "Close" => "close.com",
        "Clay" => "clay.com",
        "Apollo.io" => "apollo.io",
        "HighLevel" => "gohighlevel.com",
        "Buffer" => "buffer.com",
        "Adspirer" => "adspirer.com",
        "Upwork" => "upwork.com",
        "ClickHouse" => "clickhouse.com",
        "Apify" => "apify.com",
        "Mobbin" => "mobbin.com",
        "Ahrefs" => "ahrefs.com",
        "Semrush" => "semrush.com",
        "Klaviyo" => "klaviyo.com",
        "Mailchimp" => "mailchimp.com",
        "PostHog" => "posthog.com",
        "Amplitude" => "amplitude.com",
        "Hex" => "hex.tech",
        "Datadog" => "datadoghq.com",
        "Cloudflare" => "cloudflare.com",
        "Jam" => "jam.dev",
        "Parallel" => "parallel.ai",
        "HeyGen" => "heygen.com",
        "Runway" => "runwayml.com",
        "Descript" => "descript.com",
        "Framer" => "framer.com",
        "Refero" => "refero.design",
        "Lovable" => "lovable.dev",
        "Opus Clip" => "opus.pro",
        "fal" => "fal.ai",
        "Magic Patterns" => "magicpatterns.com",
        "Cartesia" => "cartesia.ai",
        "Restream" => "restream.io",
        "WordPress" => "wordpress.com",
        "Excalidraw" => "excalidraw.com",
        "Quo" => "quo.com",
        "Replit" => "replit.com",
        "21st.dev" => "21st.dev",
        "GitLab" => "gitlab.com",
        "CircleCI" => "circleci.com",
        "BrowserStack" => "browserstack.com",
        "CodeRabbit" => "coderabbit.ai",
        "DigitalOcean" => "digitalocean.com",
        "Grafana" => "grafana.com",
        "Algolia" => "algolia.com",
        "Mintlify" => "mintlify.com",
        "Langfuse" => "langfuse.com",
        "ParadeDB" => "paradedb.com",
        "Svelte" => "svelte.dev",
        "Firecrawl" => "firecrawl.dev",
        "Statsig" => "statsig.com",
        "ZoomInfo" => "zoominfo.com",
        "Basecamp" => "basecamp.com",
        "Readwise" => "readwise.io",
        "Guru" => "getguru.com",
        "Mem" => "mem.ai",
        "Heptabase" => "heptabase.com",
        "Lark" => "larksuite.com",
        "Fathom" => "fathom.video",
        "Read AI" => "read.ai",
        "Otter.ai" => "otter.ai",
        "Circleback" => "circleback.ai",
        "Slides.com" => "slides.com",
        "Make" => "make.com",
        _ => return None,
    })
}

/// Where a service's logo picture is: Google's own product icons for the Google apps whose
/// site icon is just the Google "G", otherwise the site icon from Google's public icon service.
fn logo_url(name: &str) -> Option<String> {
    let product = match name {
        "Gmail" => Some("gmail_2020q4"),
        "Google Docs" => Some("docs_2020q4"),
        "Google Sheets" => Some("sheets_2020q4"),
        "Google Contacts" => Some("contacts_2022"),
        "Google Tasks" => Some("tasks"),
        _ => None,
    };
    Some(match product {
        Some(p) => format!("https://ssl.gstatic.com/images/branding/product/2x/{p}_48dp.png"),
        None => format!("https://www.google.com/s2/favicons?domain_url=https://{}/&sz=64", logo_site(name)?),
    })
}

/// Logos asked for this run (so each is fetched at most once, even when it fails).
static LOGOS_ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A service's logo picture, kept in %APPDATA%\BotChat\logos. The first time it's fetched in
/// the background (the letter tile shows meanwhile, and stays if it can't be fetched).
fn logo(name: &str, ctx: &egui::Context) -> Option<String> {
    let url = logo_url(name)?;
    let dir = crate::model::app_dir()?.join("logos");
    let file = dir.join(format!("{}.png", crate::mcp::catalogue_key(name)));
    if file.exists() {
        return file.to_str().map(str::to_string);
    }
    let mut asked = LOGOS_ASKED.lock().ok()?;
    if asked.iter().any(|n| n == name) {
        return None;
    }
    asked.push(name.to_string());
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // shortcut: uses Google's public site-icon service (sends only the site's name); fetch each site's own icon if it ever stops working.
        let mut cmd = std::process::Command::new(crate::CURL);
        cmd.args(["-s", "-L", "--max-time", "15", "--max-filesize", "200000", &url]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let Ok(out) = cmd.output() else { return };
        // Saved as PNG whatever it came as (and only if it really is a picture).
        let Ok(img) = image::load_from_memory(&out.stdout) else { return };
        let _ = std::fs::create_dir_all(&dir);
        let tmp = file.with_extension("tmp.png");
        if img.save_with_format(&tmp, image::ImageFormat::Png).is_ok() && std::fs::rename(&tmp, &file).is_ok() {
            ctx.request_repaint();
        }
    });
    None
}
/// The Google apps, all connected at once by one Google sign-in.
/// The apps the phone page lists (JSON): the accounts that connect in Settings on the PC, then every
/// service in the catalogue, each with its logo address and whether it is connected or signing in now.
pub fn apps_json() -> String {
    use serde_json::json;
    let mut v = Vec::new();
    for n in ONLINE {
        let st = connected(n);
        let error = if is_google(n) && crate::google::run_out() { "The Google sign-in has run out. Connect Google again in Bot Chat on your PC." } else { "" };
        v.push(json!({ "name": n, "group": "Your accounts", "how": if st.is_some() { "pc" } else { "none" }, "state": if st == Some(true) { "on" } else { "off" }, "error": error, "logo": logo_url(n) }));
    }
    for (g, n, _, _) in crate::mcp::CATALOGUE {
        let key = crate::mcp::catalogue_key(n);
        let (working, error) = match crate::mcp_auth::status(&key) {
            Some(crate::mcp_auth::Status::Working) => (true, String::new()),
            Some(crate::mcp_auth::Status::Done(Err(e))) => (false, e),
            _ => (false, String::new()),
        };
        let state = if crate::mcp::catalogue_connected(n) { "on" } else if working { "working" } else { "off" };
        v.push(json!({ "name": n, "group": g, "how": "connect", "state": state, "error": error, "logo": logo_url(n) }));
    }
    serde_json::Value::Array(v).to_string()
}

/// The online accounts that connect in Settings (Google, Outlook, Slack, Teams), and whether each is connected now.
fn connected(name: &str) -> Option<bool> {
    match name {
        n if is_google(n) => Some(crate::google::connected()),
        "Outlook" => Some(crate::outlook::connected()),
        "Slack" => Some(crate::chatapps::slack_on()),
        "Microsoft Teams" => Some(crate::chatapps::teams_on()),
        n if crate::mcp::CATALOGUE.iter().any(|c| c.1 == n) => Some(crate::mcp::catalogue_connected(n)),
        _ => None,
    }
}

pub fn is_google(name: &str) -> bool {
    name == "Gmail" || name.starts_with("Google ")
}
const ROW_H: f32 = 66.0;
const PAD: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    App,
    Skill,
    Online,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    pub on: bool,
}

/// What the window lists for a search and a chip: (section title, items).
/// Switched-on things come first, in their own section, when nothing is
/// being searched for.
pub fn sections(apps: &[(String, bool)], skills: &[(String, bool)], query: &str, chip: usize) -> Vec<(&'static str, Vec<Item>)> {
    let q = query.trim().to_lowercase();
    let keep = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);
    let list = |kind: Kind, src: &[(String, bool)]| -> Vec<Item> { src.iter().filter(|(n, _)| keep(n)).map(|(n, on)| Item { kind, name: n.clone(), on: *on }).collect() };
    let apps_all = list(Kind::App, apps);
    let skills_all = list(Kind::Skill, skills);
    let online: Vec<Item> = ONLINE.iter().filter(|n| keep(n)).map(|n| Item { kind: Kind::Online, name: n.to_string(), on: false }).collect();
    let mut out = Vec::new();
    if chip == 0 && q.is_empty() {
        let on: Vec<Item> = apps_all.iter().chain(&skills_all).filter(|i| i.on).cloned().collect();
        if !on.is_empty() {
            out.push(("Switched on", on));
        }
    }
    let rest = |all: Vec<Item>| -> Vec<Item> { if chip == 0 && q.is_empty() { all.into_iter().filter(|i| !i.on).collect() } else { all } };
    if chip == 0 || chip == 1 {
        out.push(("Apps on this PC", rest(apps_all)));
    }
    if chip == 0 || chip == 2 {
        out.push(("Skills", rest(skills_all)));
    }
    // Chip 3 is every online account; the chips after it are one group each (a second row of chips).
    if chip == 0 || chip == 3 {
        out.push(("Online accounts", online));
    }
    // Services with an official tool server, by group (Connect adds it and signs in).
    for (k, g) in crate::mcp::catalogue_groups().into_iter().enumerate() {
        if chip == 0 || chip == 3 || chip == 4 + k {
            let items = crate::mcp::CATALOGUE.iter().filter(|c| c.0 == g && keep(c.1)).map(|c| Item { kind: Kind::Online, name: c.1.to_string(), on: false }).collect();
            out.push((g, items));
        }
    }
    out.retain(|(_, items)| !items.is_empty());
    out
}

pub fn show(app: &mut BotApp, ui: &mut Ui, full: Rect) {
    let Some(state) = app.connect.as_mut() else { return };
    let pal = p();
    let (mut query, mut chip) = (state.query.clone(), state.chip);
    let installed = crate::control_policy::installed_apps();
    let apps: Vec<(String, bool)> = installed.clone().unwrap_or_default().iter().map(|a| (a.name.clone(), app.data.settings.control_apps.contains(&a.name))).collect();
    let loaded = crate::skills::load();
    let skills: Vec<(String, bool)> = loaded.iter().map(|s| (s.name.clone(), s.on)).collect();
    let gmail_on = crate::google::connected();
    let on_count = apps.iter().chain(&skills).filter(|(_, on)| *on).count() + gmail_on as usize;
    if installed.is_none() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }

    let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let backdrop = ui.ctx().layer_painter(egui::LayerId::new(Order::Middle, Id::unique("connect-backdrop")));
    backdrop.rect_filled(full, 0.0, Color32::from_black_alpha(118));
    let width = (full.width() - 40.0).min(760.0);
    let x = if width < 760.0 { full.left() + 24.0 } else { full.center().x - width / 2.0 };
    let height = (full.height() - 102.0).max(300.0);
    let mut close = esc;
    let mut flip: Option<Item> = None;
    let area = egui::Area::new(Id::unique("connect-apps")).order(Order::Foreground).fixed_pos(pos2(x, full.top() + 51.0)).show(ui.ctx(), |ui| {
        egui::Frame::NONE
            .fill(pal.elevated)
            .corner_radius(CornerRadius::same(16))
            .stroke(Stroke::new(1.0, pal.border_soft))
            .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(if pal.dark { 0 } else { 50 }) })
            .show(ui, |ui| {
                ui.set_width(width);
                ui.set_height(height);
                let r = ui.max_rect();
                // Title, how many things are on, and the close button.
                widgets::text_left(ui.painter(), pos2(r.left() + PAD, r.top() + 65.0), "Connect Apps", bold_font(17.0), pal.text);
                let count = ui.ctx().fonts_mut(|f| f.layout_no_wrap(format!("{on_count} switched on"), small_font(), pal.text2));
                ui.painter().galley(pos2(r.right() - PAD - count.size().x, r.top() + 65.0 - count.size().y / 2.0), count, pal.text2);
                if widgets::icon_button(ui, pos2(r.right() - 31.0, r.top() + 31.0), Icon::Close, "Close", "connect-close").clicked() {
                    close = true;
                }
                // The search line.
                let field = Rect::from_min_max(pos2(r.left() + PAD, r.top() + 95.0), pos2(r.right() - PAD, r.top() + 127.0));
                ui.painter().rect_stroke(field, CornerRadius::same(16), Stroke::new(1.0, pal.border), egui::StrokeKind::Inside);
                widgets::draw_icon(ui.painter(), Icon::Search, pos2(field.left() + 18.0, field.center().y), pal.icon2);
                let edit_rect = Rect::from_min_max(pos2(field.left() + 34.0, field.top() + 3.0), pos2(field.right() - 12.0, field.bottom() - 3.0));
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt("connect-search").max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
                child.visuals_mut().weak_text_color = Some(pal.text4);
                child.add(egui::TextEdit::singleline(&mut query).frame(egui::Frame::NONE).font(ui_font()).hint_text("Search across apps and skills").desired_width(edit_rect.width()));
                // The category chips.
                let mut cx = r.left() + PAD;
                for (k, name) in CHIPS.iter().enumerate() {
                    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), ui_font(), pal.text));
                    let cr = Rect::from_min_size(pos2(cx, r.top() + 140.0), vec2(g.size().x + 24.0, 27.0));
                    let resp = ui.interact(cr, ui.scope_id().with(("connect-chip", k)), Sense::click());
                    let picked = k == chip || (k == 3 && chip > 3);
                    ui.painter().rect_filled(cr, CornerRadius::same(14), if picked { pal.text } else { pal.hover });
                    let colour = if picked { pal.elevated } else { pal.text };
                    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), ui_font(), colour));
                    ui.painter().galley(cr.center() - g.size() / 2.0, g, colour);
                    if resp.clicked() {
                        chip = k;
                    }
                    cx = cr.right() + 8.0;
                }
                // The groups of online services, as a second row of chips (shown with Online accounts), wrapping.
                let mut body_top = 180.0;
                if chip >= 3 {
                    let (mut gx, mut gy) = (r.left() + PAD, r.top() + 176.0);
                    for (k, name) in crate::mcp::catalogue_groups().into_iter().enumerate() {
                        let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), ui_font(), pal.text));
                        let w = g.size().x + 24.0;
                        if gx + w > r.right() - PAD {
                            gx = r.left() + PAD;
                            gy += 34.0;
                        }
                        let cr = Rect::from_min_size(pos2(gx, gy), vec2(w, 27.0));
                        let resp = ui.interact(cr, ui.scope_id().with(("connect-group-chip", k)), Sense::click());
                        let picked = chip == 4 + k;
                        ui.painter().rect_filled(cr, CornerRadius::same(14), if picked { pal.text } else { pal.hover });
                        let colour = if picked { pal.elevated } else { pal.text };
                        let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(name.to_string(), ui_font(), colour));
                        ui.painter().galley(cr.center() - g.size() / 2.0, g, colour);
                        if resp.clicked() {
                            chip = if picked { 3 } else { 4 + k };
                        }
                        gx = cr.right() + 8.0;
                    }
                    body_top = gy - r.top() + 40.0;
                }
                // The sections.
                let body = Rect::from_min_max(pos2(r.left(), r.top() + body_top), pos2(r.right(), r.bottom() - 12.0));
                let mut list = ui.new_child(egui::UiBuilder::new().id_salt("connect-body").max_rect(body));
                egui::ScrollArea::vertical().id_salt("connect-list").auto_shrink([false, false]).show(&mut list, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let found = sections(&apps, &skills, &query, chip);
                    if installed.is_none() && (chip == 0 || chip == 1) {
                        let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                        widgets::text_left(ui.painter(), pos2(lr.left() + PAD, lr.center().y), "Looking for your apps…", small_font(), pal.text3);
                    }
                    if found.is_empty() && installed.is_some() {
                        let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
                        ui.painter().text(lr.center(), egui::Align2::CENTER_CENTER, "Nothing with that name", ui_font(), pal.text3);
                    }
                    let two = body.width() >= 520.0;
                    let col_w = if two { (body.width() - 2.0 * PAD - 28.0) / 2.0 } else { body.width() - 2.0 * PAD };
                    for (title, items) in &found {
                        let (tr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                        widgets::text_left(ui.painter(), pos2(tr.left() + PAD, tr.center().y + 4.0), title, bold_font(15.0), pal.text);
                        if *title == "Online accounts" {
                            let note = ui.ctx().fonts_mut(|f| f.layout("Connect opens Settings. The Google apps connect together with one Google sign-in (your Bots can read them, never send, change or delete). GitHub can't be connected here yet: add its tool server in Settings → Plug-in tools, or a Bot can use it in your browser with Control this PC. The services below connect straight away and open their own sign-in page.".to_string(), small_font(), pal.text3, body.width() - 2.0 * PAD));
                            let (nr, _) = ui.allocate_exact_size(vec2(ui.available_width(), note.size().y + 6.0), Sense::hover());
                            ui.painter().galley(pos2(nr.left() + PAD, nr.top()), note, pal.text3);
                        }
                        let per_row = if two { 2 } else { 1 };
                        for pair in items.chunks(per_row) {
                            let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                            for (k, item) in pair.iter().enumerate() {
                                let cell = Rect::from_min_size(pos2(rr.left() + PAD + k as f32 * (col_w + 28.0), rr.top()), vec2(col_w, ROW_H));
                                // An app shows its own icon, as Windows shows it.
                                let icon = match item.kind {
                                    Kind::App => crate::control_policy::icon_path(&item.name).and_then(|p| app.images.texture(ui.ctx(), p.to_str())),
                                    Kind::Online => logo(&item.name, ui.ctx()).and_then(|p| app.images.texture(ui.ctx(), Some(&p))),
                                    Kind::Skill => None,
                                };
                                if row(ui, cell, item, icon.as_ref(), gmail_on) {
                                    flip = Some(item.clone());
                                }
                            }
                        }
                        ui.add_space(8.0);
                    }
                });
            });
    });
    let outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
    if let Some(item) = flip {
        match item.kind {
            Kind::App => {
                let list = &mut app.data.settings.control_apps;
                list.retain(|n| n != &item.name);
                if !item.on {
                    list.push(item.name.clone());
                }
                app.save();
            }
            Kind::Skill => {
                if let Some(s) = loaded.iter().find(|s| s.name == item.name) {
                    crate::skills::set_on(s, !item.on);
                }
            }
            // Each account's card in Settings has Connect, Disconnect and the setup steps.
            // shortcut: only Google's card is a highlightable row; Outlook/Slack/Teams open Settings at the top of General.
            // A listed service: added and switched on here, and its sign-in page opens in the browser.
            Kind::Online if crate::mcp::CATALOGUE.iter().any(|c| c.1 == item.name) => {
                if crate::mcp::catalogue_connected(&item.name) {
                    app.connect = None;
                    app.open_settings(ui, crate::app::SettingsTab::General, None);
                    return;
                }
                // A failure shows next to it in Settings → Plug-in tools.
                if let Err(e) = crate::mcp::catalogue_connect(&item.name, ui.ctx()) {
                    crate::mcp_auth::set_status(&crate::mcp::catalogue_key(&item.name), crate::mcp_auth::Status::Done(Err(e)));
                }
            }
            Kind::Online => {
                app.connect = None;
                app.open_settings(ui, crate::app::SettingsTab::General, is_google(&item.name).then_some("Google"));
                return;
            }
        }
    }
    if close || outside {
        app.connect = None;
    } else if let Some(s) = app.connect.as_mut() {
        s.query = query;
        s.chip = chip;
    }
}

/// One row: a tile with the name's first letter, the name, and its pill (or
/// "Not yet" for something that can't be connected). True when the pill was
/// clicked.
fn row(ui: &mut Ui, cell: Rect, item: &Item, icon: Option<&egui::TextureHandle>, gmail_on: bool) -> bool {
    let pal = p();
    let hover = ui.interact(cell.expand2(vec2(10.0, -4.0)), ui.scope_id().with(("connect-row", item.kind as u8, &item.name)), Sense::hover());
    ui.painter().rect_filled(cell.expand2(vec2(10.0, -4.0)), CornerRadius::same(12), widgets::hover_fill(ui, &hover));
    let tile = Rect::from_min_size(pos2(cell.left(), cell.center().y - 20.0), vec2(40.0, 40.0));
    let tint = match item.kind {
        Kind::App => pal.hover,
        Kind::Skill => pal.accent.gamma_multiply(0.16),
        Kind::Online => pal.hover,
    };
    ui.painter().rect_filled(tile, CornerRadius::same(9), if icon.is_some() { pal.elevated } else { tint });
    ui.painter().rect_stroke(tile, CornerRadius::same(9), Stroke::new(1.0, pal.border_soft), egui::StrokeKind::Inside);
    if let Some(tex) = icon {
        let inner = Rect::from_center_size(tile.center(), vec2(28.0, 28.0));
        ui.painter().image(tex.id(), inner, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        let letter: String = item.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
        ui.painter().text(tile.center(), egui::Align2::CENTER_CENTER, letter, bold_font(17.0), if item.kind == Kind::Online { pal.text3 } else { pal.text });
    }
    let pill_w = 95.0f32.min(cell.width() * 0.4);
    let pill = Rect::from_min_size(pos2(cell.right() - pill_w, cell.center().y - 12.5), vec2(pill_w, 25.0));
    let name_w = pill.left() - (cell.left() + 50.0) - 8.0;
    let mut job = egui::text::LayoutJob::simple_singleline(item.name.clone(), ui_font(), if item.kind == Kind::Online { pal.text2 } else { pal.text });
    job.wrap = egui::text::TextWrapping { max_width: name_w.max(30.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(pos2(cell.left() + 50.0, cell.center().y - g.size().y / 2.0), g, pal.text);
    // Online accounts with a card in Settings can really be connected; the rest can't yet.
    let account = if item.kind == Kind::Online { connected(&item.name) } else { None };
    if item.kind == Kind::Online && account.is_none() {
        ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, "Not yet", small_font(), pal.text3);
        return false;
    }
    let resp = ui.interact(pill, ui.scope_id().with(("connect-pill", item.kind as u8, &item.name)), Sense::click());
    let is_on = if is_google(&item.name) { gmail_on } else { account.unwrap_or(item.on) };
    let (label, fill, colour) = match (item.kind, is_on) {
        (Kind::Online, false) => ("Connect", pal.hover, pal.text),
        (Kind::Online, true) => ("Connected", pal.text, pal.elevated),
        (Kind::App, false) => ("Allow", pal.hover, pal.text),
        (Kind::App, true) => ("Allowed", pal.text, pal.elevated),
        (_, false) => ("Turn on", pal.hover, pal.text),
        (_, true) => ("On", pal.text, pal.elevated),
    };
    ui.painter().rect_filled(pill, CornerRadius::same(13), fill);
    if !is_on {
        ui.painter().rect_filled(pill, CornerRadius::same(13), widgets::hover_fill(ui, &resp));
    }
    ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, label, ui_font(), colour);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(names: &[(&str, bool)]) -> Vec<(String, bool)> {
        names.iter().map(|(n, on)| (n.to_string(), *on)).collect()
    }

    #[test]
    fn the_window_lists_what_is_on_first_and_only_real_things_have_a_button() {
        let apps = s(&[("Calculator", true), ("Notepad", false), ("Google Chrome", true)]);
        let skills = s(&[("brainstorming", false), ("notes", true)]);
        let all = sections(&apps, &skills, "", 0);
        let titles: Vec<&str> = all.iter().map(|(t, _)| *t).collect();
        assert_eq!(titles[..4], ["Switched on", "Apps on this PC", "Skills", "Online accounts"]);
        assert!(titles.contains(&"Notes and projects") && titles.contains(&"Coding"), "the app list's groups follow");
        let names = |k: usize| -> Vec<&str> { all[k].1.iter().map(|i| i.name.as_str()).collect() };
        assert_eq!(names(0), ["Calculator", "Google Chrome", "notes"]);
        assert_eq!(names(1), ["Notepad"], "what is on isn't listed twice");
        assert_eq!(names(2), ["brainstorming"]);
        // Online accounts can't be connected: they are never "on" and have no button.
        assert!(all[3].1.iter().all(|i| i.kind == Kind::Online && !i.on));
        assert!(all[3].1.iter().any(|i| i.name == "Gmail"));
        // Every online service has a logo, and Notion is listed once (in the app list).
        for n in ONLINE.iter().copied().chain(crate::mcp::CATALOGUE.iter().map(|c| c.1)) {
            assert!(logo_url(n).is_some_and(|u| u.starts_with("https://")), "{n} has no logo");
        }
        assert_eq!(all.iter().flat_map(|(_, i)| i).filter(|i| i.name == "Notion").count(), 1);
        // A chip narrows it; everything of that kind is then listed, on or off.
        let only_apps = sections(&apps, &skills, "", 1);
        assert_eq!(only_apps.len(), 1);
        assert_eq!(only_apps[0].1.len(), 3);
        // Searching looks across apps, skills and accounts, whatever their case.
        let found = sections(&apps, &skills, "  NOTE ", 0);
        let got: Vec<(&str, &str)> = found.iter().flat_map(|(t, items)| items.iter().map(move |i| (*t, i.name.as_str()))).collect();
        assert_eq!(got, [("Apps on this PC", "Notepad"), ("Skills", "notes")]);
        assert!(sections(&apps, &skills, "zzzz", 0).is_empty());
        // Nothing switched on: no "Switched on" section.
        assert_eq!(sections(&s(&[("Notepad", false)]), &[], "", 0)[0].0, "Apps on this PC");
    }
}
