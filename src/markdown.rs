//! Markdown for chat messages: headings, paragraphs, bullet and numbered lists,
//! quotes, code blocks, and inline **bold**, *italic*, `code` and [links](url).
//! Parsing is plain text work; layout turns it into egui text ready to paint.

use crate::theme::*;
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{pos2, vec2, Color32, CornerRadius, Galley, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Vec<Run>),
    Heading(u8, Vec<Run>),
    Bullet(usize, Vec<Run>),
    Numbered(String, Vec<Run>),
    Quote(Vec<Run>),
    Code(String),
    Rule,
}

// ---------- parsing ----------

fn list_marker(line: &str) -> Option<(usize, Option<String>, &str)> {
    let indent = line.len() - line.trim_start().len();
    let t = line.trim_start();
    for m in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = t.strip_prefix(m) {
            return Some((indent / 2, None, rest));
        }
    }
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() && digits.len() <= 3 {
        let rest = &t[digits.len()..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((indent / 2, Some(format!("{digits}.")), r));
        }
    }
    None
}

fn is_rule(t: &str) -> bool {
    let t = t.replace(' ', "");
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut code: Option<Vec<String>> = None;
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<Block>| {
        if !para.is_empty() {
            blocks.push(Block::Para(inline(&para.join("\n"))));
            para.clear();
        }
    };
    for line in text.lines() {
        if let Some(lines) = code.as_mut() {
            if line.trim_start().starts_with("```") {
                blocks.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line.to_string());
            }
            continue;
        }
        let t = line.trim();
        if t.starts_with("```") {
            flush(&mut para, &mut blocks);
            code = Some(Vec::new());
        } else if t.is_empty() {
            flush(&mut para, &mut blocks);
        } else if let Some(h) = heading(t) {
            flush(&mut para, &mut blocks);
            blocks.push(h);
        } else if is_rule(t) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Rule);
        } else if let Some((depth, num, rest)) = list_marker(line) {
            flush(&mut para, &mut blocks);
            blocks.push(match num {
                Some(n) => Block::Numbered(n, inline(rest)),
                None => Block::Bullet(depth, inline(rest)),
            });
        } else if let Some(q) = t.strip_prefix('>') {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Quote(inline(q.trim_start())));
        } else {
            para.push(t.to_string());
        }
    }
    if let Some(lines) = code {
        blocks.push(Block::Code(lines.join("\n")));
    }
    flush(&mut para, &mut blocks);
    blocks
}

fn heading(t: &str) -> Option<Block> {
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
        return Some(Block::Heading(hashes.min(3) as u8, inline(t[hashes..].trim())));
    }
    None
}

/// Inline spans: **bold**, __bold__, *italic*, _italic_, `code`, [text](url), bare links.
pub fn inline(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let mut runs: Vec<Run> = Vec::new();
    let (mut bold, mut italic) = (false, false);
    let mut buf = String::new();
    let mut i = 0;
    let push = |runs: &mut Vec<Run>, buf: &mut String, bold: bool, italic: bool| {
        if !buf.is_empty() {
            runs.push(Run { text: std::mem::take(buf), bold, italic, ..Default::default() });
        }
    };
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().take(8).collect();
        if c == '`' {
            if let Some(end) = find(&chars, i + 1, "`") {
                push(&mut runs, &mut buf, bold, italic);
                runs.push(Run { text: chars[i + 1..end].iter().collect(), code: true, ..Default::default() });
                i = end + 1;
                continue;
            }
        }
        if (rest.starts_with("**") || rest.starts_with("__")) && (bold || find(&chars, i + 2, &rest[..2]).is_some()) {
            push(&mut runs, &mut buf, bold, italic);
            bold = !bold;
            i += 2;
            continue;
        }
        if (c == '*' || c == '_') && emphasis_edge(&chars, i, italic) {
            push(&mut runs, &mut buf, bold, italic);
            italic = !italic;
            i += 1;
            continue;
        }
        if c == '[' {
            if let Some((label, url, next)) = link_at(&chars, i) {
                push(&mut runs, &mut buf, bold, italic);
                runs.push(Run { text: label, bold, italic, link: Some(url), ..Default::default() });
                i = next;
                continue;
            }
        }
        if rest.starts_with("http://") || rest.starts_with("https:/") {
            let end = (i..chars.len()).find(|&k| chars[k].is_whitespace()).unwrap_or(chars.len());
            let mut url: String = chars[i..end].iter().collect();
            while url.ends_with(['.', ',', ')', ';', ':', '!', '?']) {
                url.pop();
            }
            push(&mut runs, &mut buf, bold, italic);
            i += url.chars().count();
            runs.push(Run { text: url.clone(), bold, italic, link: Some(url), ..Default::default() });
            continue;
        }
        buf.push(c);
        i += 1;
    }
    push(&mut runs, &mut buf, bold, italic);
    runs
}

fn find(chars: &[char], from: usize, pat: &str) -> Option<usize> {
    let p: Vec<char> = pat.chars().collect();
    (from..chars.len()).find(|&k| chars[k..].starts_with(&p))
}

/// A single * or _ opens emphasis before a non-space with a closer later, and
/// closes after a non-space. Underscores inside words (snake_case) stay text.
fn emphasis_edge(chars: &[char], i: usize, open: bool) -> bool {
    let c = chars[i];
    let prev = i.checked_sub(1).map(|k| chars[k]);
    let next = chars.get(i + 1).copied();
    if open {
        return prev.is_some_and(|p| !p.is_whitespace());
    }
    let starts_word = next.is_some_and(|n| !n.is_whitespace() && n != c);
    let inside_word = c == '_' && prev.is_some_and(|p| p.is_alphanumeric());
    starts_word && !inside_word && (i + 2..chars.len()).any(|k| chars[k] == c && !chars[k - 1].is_whitespace())
}

fn link_at(chars: &[char], i: usize) -> Option<(String, String, usize)> {
    let close = (i + 1..chars.len()).find(|&k| chars[k] == ']')?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..chars.len()).find(|&k| chars[k] == ')')?;
    let label: String = chars[i + 1..close].iter().collect();
    let url: String = chars[close + 2..end].iter().collect();
    let url = url.trim().to_string();
    (url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")).then_some((label, url, end + 1))
}

/// Plain text without markdown marks (for copying and sharing).
pub fn plain(text: &str) -> String {
    parse(text)
        .iter()
        .map(|b| match b {
            Block::Code(c) => c.clone(),
            Block::Rule => "---".into(),
            Block::Para(r) | Block::Heading(_, r) | Block::Quote(r) => runs_text(r),
            Block::Bullet(_, r) => format!("• {}", runs_text(r)),
            Block::Numbered(n, r) => format!("{n} {}", runs_text(r)),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn runs_text(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

// ---------- layout and painting ----------

const BLOCK_GAP: f32 = 10.0;
const LIST_GAP: f32 = 4.0;
const LIST_INDENT: f32 = 22.0;
const CODE_PAD_X: f32 = 12.0;
const CODE_PAD_Y: f32 = 9.0;
/// Inline code: a chip only faintly darker than the bubble, 3 px each side,
/// no taller than the text, on the text's baseline (real app, viewed 2026-11-14).
const CHIP_PAD_X: f32 = 3.0;
const CHIP_HEIGHT: f32 = 19.0;
const CODE_SIZE: f32 = 14.0;

/// One laid-out block, positioned relative to the message's top-left.
pub struct Item {
    galley: Arc<Galley>,
    offset: Vec2,
    marker: Option<(Arc<Galley>, Pos2)>,
    code_boxes: Vec<Rect>,
    links: Vec<(Rect, String)>,
    panel: Option<Rect>,
    quote_bar: Option<Rect>,
    rule: Option<Rect>,
    code: Option<String>,
}

impl Item {
    fn plain(galley: Arc<Galley>, offset: Vec2) -> Self {
        Item { galley, offset, marker: None, code_boxes: Vec::new(), links: Vec::new(), panel: None, quote_bar: None, rule: None, code: None }
    }
}

pub struct Rendered {
    pub items: Vec<Item>,
    pub size: Vec2,
    on_color: bool,
}

struct Style {
    color: Color32,
    on_color: bool,
}

fn base_format(size: f32, line: f32, bold: bool, color: Color32) -> TextFormat {
    let font_id = if bold { bold_font(size) } else { egui::FontId::proportional(size) };
    TextFormat { font_id, color, line_height: Some(line), valign: egui::Align::Center, extra_letter_spacing: LETTER_SPACING, ..Default::default() }
}

type Spans = (LayoutJob, Vec<(usize, usize)>, Vec<(usize, usize, String)>);

/// Builds the text of one block; returns the char ranges of code spans and links.
fn job_for(runs: &[Run], st: &Style, size: f32, line: f32, all_bold: bool, wrap: f32) -> Spans {
    let pal = p();
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap.max(20.0);
    let mut idx = 0usize;
    let mut codes = Vec::new();
    let mut links = Vec::new();
    let mut after_code = false;
    for r in runs {
        let n = r.text.chars().count();
        let mut f = base_format(size, line, all_bold || r.bold, st.color);
        f.italics = r.italic;
        let mut lead = if after_code { CHIP_PAD_X } else { 0.0 };
        if r.code {
            f.font_id = mono_font(CODE_SIZE);
            f.extra_letter_spacing = 0.0;
            // The code font sits on the words' baseline.
            f.valign = egui::Align::Max;
            lead = CHIP_PAD_X;
            codes.push((idx, idx + n));
        }
        if let Some(url) = &r.link {
            f.color = if st.on_color { st.color } else { pal.accent };
            f.underline = Stroke::new(1.0, f.color.gamma_multiply(0.5));
            links.push((idx, idx + n, url.clone()));
        }
        job.append(&r.text, lead, f);
        after_code = r.code;
        idx += n;
    }
    if job.sections.is_empty() {
        job.append(" ", 0.0, base_format(size, line, false, st.color));
    }
    (job, codes, links)
}

/// Rectangles covering chars [a, b) of a galley, one per row.
fn char_rects(galley: &Galley, a: usize, b: usize) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for i in a..b {
        let r0 = galley.pos_from_cursor(CCursor::new(i));
        let r1 = galley.pos_from_cursor(CCursor::new(i + 1));
        let right = if (r1.min.y - r0.min.y).abs() < 1.0 && r1.min.x > r0.min.x { r1.min.x } else { r0.min.x + 7.0 };
        let cell = Rect::from_min_max(pos2(r0.min.x, r0.min.y), pos2(right, r0.max.y));
        match out.last_mut() {
            Some(last) if (last.min.y - cell.min.y).abs() < 1.0 => *last = last.union(cell),
            _ => out.push(cell),
        }
    }
    out
}

pub fn layout(ui: &Ui, text: &str, color: Color32, on_color: bool, wrap: f32) -> Rendered {
    let st = Style { color, on_color };
    let mut items = Vec::new();
    let mut y = 0.0f32;
    let mut width = 0.0f32;
    let mut prev_list = false;
    for (k, block) in parse(text).iter().enumerate() {
        let is_list = matches!(block, Block::Bullet(..) | Block::Numbered(..));
        if k > 0 {
            y += if is_list && prev_list { LIST_GAP } else { BLOCK_GAP };
        }
        prev_list = is_list;
        let item = layout_block(ui, block, &st, wrap, y);
        let bottom = item.panel.map_or(item.offset.y + item.galley.size().y, |r| r.bottom());
        width = width.max(item.panel.map_or(item.offset.x + item.galley.size().x, |r| r.right()));
        y = bottom;
        items.push(item);
    }
    Rendered { items, size: vec2(width.min(wrap), y), on_color }
}

fn layout_block(ui: &Ui, block: &Block, st: &Style, wrap: f32, y: f32) -> Item {
    let fonts = |job: LayoutJob| ui.ctx().fonts_mut(|f| f.layout_job(job));
    let item = |runs: &[Run], x: f32, size: f32, line: f32, bold: bool| {
        let (job, codes, links) = job_for(runs, st, size, line, bold, wrap - x);
        let galley = fonts(job);
        let off = vec2(x, y);
        let code_boxes = codes
            .iter()
            .flat_map(|&(a, b)| char_rects(&galley, a, b))
            .map(|r| Rect::from_min_max(pos2(r.left() - CHIP_PAD_X, r.bottom() - CHIP_HEIGHT - 1.0), pos2(r.right() + CHIP_PAD_X, r.bottom() - 1.0)).translate(off))
            .collect();
        let links = links
            .iter()
            .flat_map(|(a, b, url)| char_rects(&galley, *a, *b).into_iter().map(move |r| (r.translate(off), url.clone())))
            .collect();
        Item { code_boxes, links, ..Item::plain(galley, off) }
    };
    match block {
        Block::Para(r) => item(r, 0.0, MSG_FONT, MSG_LINE, false),
        Block::Heading(level, r) => {
            // Kept close to body size, as the real app's replies are.
            let (size, line) = match level {
                1 => (17.0, 24.0),
                2 => (16.0, 23.0),
                _ => (MSG_FONT, MSG_LINE),
            };
            item(r, 0.0, size, line, true)
        }
        Block::Quote(r) => {
            let mut it = item(r, 14.0, MSG_FONT, MSG_LINE, false);
            it.quote_bar = Some(Rect::from_min_size(pos2(2.0, y + 2.0), vec2(3.0, it.galley.size().y - 4.0)));
            it
        }
        Block::Bullet(depth, r) => {
            let x = LIST_INDENT * (*depth as f32 + 1.0);
            let mut it = item(r, x, MSG_FONT, MSG_LINE, false);
            let dot = if *depth == 0 { "•" } else { "◦" };
            let mut job = LayoutJob::default();
            job.append(dot, 0.0, base_format(MSG_FONT, MSG_LINE, false, st.color));
            it.marker = Some((fonts(job), pos2(x - 14.0, y)));
            it
        }
        Block::Numbered(n, r) => {
            let mut it = item(r, LIST_INDENT, MSG_FONT, MSG_LINE, false);
            let mut job = LayoutJob::default();
            job.append(n, 0.0, base_format(MSG_FONT, MSG_LINE, false, st.color));
            let g = fonts(job);
            let w = g.size().x;
            it.marker = Some((g, pos2(LIST_INDENT - 6.0 - w, y)));
            it
        }
        Block::Code(code) => {
            // One line per source line, no wrapping: long lines are cut at the
            // panel's edge, as in the real app.
            let mut job = LayoutJob::default();
            let grey = if st.on_color { st.color } else { p().text2 };
            let f = TextFormat { font_id: mono_font(CODE_SIZE), color: grey, line_height: Some(22.0), ..Default::default() };
            job.append(if code.is_empty() { " " } else { code }, 0.0, f);
            let galley = fonts(job);
            let w = wrap.min(galley.size().x + 2.0 * CODE_PAD_X).max(120.0);
            let panel = Rect::from_min_size(pos2(0.0, y), vec2(w, galley.size().y + 2.0 * CODE_PAD_Y));
            Item { panel: Some(panel), code: Some(code.clone()), ..Item::plain(galley, vec2(CODE_PAD_X, y + CODE_PAD_Y)) }
        }
        Block::Rule => {
            let galley = fonts(LayoutJob::simple_singleline(" ".into(), small_font(), st.color));
            let rule = Rect::from_min_size(pos2(0.0, y + 8.0), vec2(wrap.min(240.0), 1.0));
            Item { rule: Some(rule), ..Item::plain(galley, vec2(0.0, y)) }
        }
    }
}

impl Rendered {
    /// Paints at `origin` (top-left of the text area). The text is selectable
    /// (drag to select, Ctrl+C copies); returns the text's responses.
    pub fn paint(&self, ui: &mut Ui, origin: Pos2) -> Vec<egui::Response> {
        let pal = p();
        let o = origin.to_vec2();
        let faint = if self.on_color { Color32::from_white_alpha(40) } else { pal.border_soft };
        let mut responses = Vec::new();
        for it in &self.items {
            if let Some(panel) = it.panel {
                ui.painter().rect_filled(panel.translate(o), CornerRadius::same(8), faint);
            }
            for b in &it.code_boxes {
                ui.painter().rect_filled(b.translate(o), CornerRadius::same(4), faint);
            }
            if let Some(q) = it.quote_bar {
                ui.painter().rect_filled(q.translate(o), CornerRadius::same(2), pal.border_strong);
            }
            if let Some(rule) = it.rule {
                ui.painter().rect_filled(rule.translate(o), 0.0, pal.border);
            }
            if let Some((g, at)) = &it.marker {
                ui.painter().galley(*at + o, g.clone(), pal.text);
            }
            let at = Rect::from_min_size(origin + it.offset, it.galley.size());
            let label = egui::Label::new(it.galley.clone()).selectable(true);
            // A child area, so placing the text never moves the layout cursor
            // (ui.put would pull it back up to the text's bottom and eat the gap
            // between bubbles).
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
            if let Some(panel) = it.panel {
                let clip = panel.translate(o).shrink2(vec2(CODE_PAD_X - 2.0, 0.0));
                child.set_clip_rect(clip.intersect(ui.clip_rect()));
            }
            let resp = child.add(label);
            if let (Some(panel), Some(code)) = (it.panel, it.code.as_ref()) {
                let pr = panel.translate(o);
                let b = Rect::from_min_size(pos2(pr.right() - 76.0, pr.top() + 4.0), vec2(72.0, 22.0));
                let cresp = ui.interact(b, ui.scope_id().with(("copy-code", pr.min.x as i32, pr.min.y as i32)), Sense::click());
                if ui.rect_contains_pointer(pr) {
                    ui.painter().rect_filled(b, CornerRadius::same(6), if cresp.hovered() { pal.active } else { pal.hover });
                    ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, "Copy code", small_font(), pal.text2);
                }
                if cresp.clicked() {
                    ui.ctx().copy_text(code.clone());
                }
            }
            responses.push(resp);
        }
        responses
    }

    /// Makes links clickable; returns true while one is hovered.
    pub fn interact(&self, ui: &Ui, origin: Pos2, id: egui::Id) -> bool {
        let mut hovered = false;
        for (k, (r, url)) in self.items.iter().flat_map(|it| it.links.iter()).enumerate() {
            let resp = ui.interact(r.translate(origin.to_vec2()), id.with(("link", k)), Sense::click());
            if resp.hovered() {
                hovered = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
        hovered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blocks() {
        let b = parse("# Title\n\nHello **you**\n\n- one\n- two\n1. first\n\n```\na\n\nb\n```\n> note");
        assert!(matches!(b[0], Block::Heading(1, _)));
        assert!(matches!(b[1], Block::Para(_)));
        assert!(matches!(b[2], Block::Bullet(0, _)));
        assert!(matches!(b[4], Block::Numbered(ref n, _) if n == "1."));
        assert_eq!(b[5], Block::Code("a\n\nb".into()));
        assert!(matches!(b[6], Block::Quote(_)));
    }

    #[test]
    fn reads_inline_marks() {
        let r = inline("a **b** *c* `d` [e](https://x.y) snake_case");
        assert!(r.iter().any(|r| r.bold && r.text == "b"));
        assert!(r.iter().any(|r| r.italic && r.text == "c"));
        assert!(r.iter().any(|r| r.code && r.text == "d"));
        assert!(r.iter().any(|r| r.link.as_deref() == Some("https://x.y") && r.text == "e"));
        assert!(r.iter().any(|r| r.text.contains("snake_case")));
    }

    #[test]
    fn bare_links_lose_trailing_punctuation() {
        let r = inline("see https://example.com/a.");
        assert_eq!(r[1].link.as_deref(), Some("https://example.com/a"));
    }

    #[test]
    fn plain_text_drops_marks() {
        assert_eq!(plain("**Hi** `x`"), "Hi x");
    }
}
