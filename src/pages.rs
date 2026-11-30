//! Pages: good-looking reports, dashboards, trackers and small tools a Bot makes as one
//! web page, kept in %APPDATA%\BotChat\pages and shown in the Bot's Library. Asking for
//! changes edits the same Page: a Page written again with the same title replaces it.
//! Pages open in the person's own browser, beside Bot Chat.

use std::path::PathBuf;

const OPEN: &str = "[[page:";
const CLOSE: &str = "[[/page]]";
/// The biggest Page kept (a single file with its own styles and scripts).
const MAX: usize = 400_000;

pub fn dir() -> Option<PathBuf> {
    Some(crate::model::app_dir()?.join("pages"))
}

/// What a Bot is told about making Pages.
pub fn prompt() -> &'static str {
    " Pages: when a report, dashboard, tracker, checklist, comparison table or small tool would help more than a chat reply (or the person asks for a page), make a Page: write [[page: A short title]] on its own line, then one complete HTML file (its styles and scripts inside it, nothing loaded from other files, clean and modern, easy to read on a phone and a computer), then [[/page]]. Outside it, say in one or two sentences what the Page shows. To change a Page, write the whole Page again with exactly the same title: it replaces the old one. Never put passwords or keys in a Page."
}

/// The Page a reply holds: (title, html).
pub fn wanted(reply: &str) -> Option<(String, String)> {
    let i = reply.find(OPEN)?;
    let rest = &reply[i + OPEN.len()..];
    let end_title = rest.find("]]")?;
    let title: String = rest[..end_title].split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let body = &rest[end_title + 2..];
    let end = body.find(CLOSE)?;
    let mut html = body[..end].trim().to_string();
    // The AI sometimes wraps the file in a ``` block.
    if html.starts_with("```") {
        html = html.trim_start_matches("```html").trim_start_matches("```").trim_end_matches("```").trim().to_string();
    }
    if title.is_empty() || html.len() < 20 || html.len() > MAX {
        return None;
    }
    Some((title, html))
}

/// Saves a Page (replacing one with the same title) and gives back where it is.
pub fn save(title: &str, html: &str) -> Result<PathBuf, String> {
    save_in(&dir().ok_or("no folder for Pages")?, title, html)
}

fn save_in(d: &std::path::Path, title: &str, html: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let path = d.join(format!("{}.html", crate::skills::folder_name(title)));
    let full = if html.to_lowercase().contains("<html") { html.to_string() } else {
        format!("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title></head><body>{html}</body></html>", title.replace('<', "&lt;"))
    };
    std::fs::write(&path, full).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The Page's HTML is never shown in the chat (only what the Bot says about it).
/// While a Page is still being written, everything from its start is hidden.
pub fn strip(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(i) = out.find(OPEN) {
        match out[i..].find(CLOSE) {
            Some(e) => out.replace_range(i..i + e + CLOSE.len(), ""),
            None => {
                out.truncate(i);
                break;
            }
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_saved_and_hidden_from_the_chat() {
        let reply = "Here's your tracker.\n[[page: Revision tracker]]\n```html\n<html><body><h1>Revision</h1></body></html>\n```\n[[/page]]";
        let (t, h) = wanted(reply).unwrap();
        assert_eq!(t, "Revision tracker");
        assert!(h.starts_with("<html>"));
        assert_eq!(strip(reply), "Here's your tracker.");
        assert_eq!(strip("Making it.\n[[page: X]]\n<html><bo"), "Making it.", "half-written page hidden");
        assert!(wanted("[[page: ]]<p>hi there friend</p>[[/page]]").is_none());
    }

    #[test]
    fn the_same_title_replaces_the_page() {
        let dir = std::env::temp_dir().join(format!("botchat-pages-{}", std::process::id()));
        let a = save_in(&dir, "Price tracker", "<p>first version of it</p>").unwrap();
        let b = save_in(&dir, "Price tracker", "<p>second version of it</p>").unwrap();
        assert_eq!(a, b);
        assert!(std::fs::read_to_string(&b).unwrap().contains("second"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
