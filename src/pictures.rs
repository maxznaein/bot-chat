//! Making pictures with Gemini (Google's image models), using the Gemini key
//! saved in Settings. A Bot asks with `[[picture: what to draw]]`; the
//! picture comes back as a file that's shown with its answer.

use serde_json::{json, Value};

const API: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const NEED_KEY: &str = "Making pictures uses Gemini, and no Gemini key is saved yet. Tell the person to add their Gemini API key in Settings \u{2192} General \u{2192} Gemini (Google) (they can get one free at aistudio.google.com), then ask again.";

/// The picture a reply asked for (`[[picture: a robot dog playing football]]`), if any.
pub fn wanted(reply: &str) -> Option<String> {
    let start = reply.find("[[picture")? + "[[picture".len();
    let rest = &reply[start..];
    let inner = rest[..rest.find("]]")?].trim_start_matches(':').trim();
    (!inner.is_empty() && inner.chars().count() <= 1500).then(|| inner.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// A reply without its picture line.
pub fn strip(text: &str) -> String {
    let Some(start) = text.find("[[picture") else { return text.to_string() };
    let end = text[start..].find("]]").map(|e| start + e + 2).unwrap_or(text.len());
    format!("{}{}", &text[..start], &text[end..]).trim().to_string()
}

/// What every Bot is told about making pictures.
pub fn prompt() -> &'static str {
    if true { return ""; } // Gemini picture making is switched off
    "Pictures: you can make pictures. When the person asks you to make, draw, design or generate a picture, image, poster, logo or drawing, reply with one short sentence (\"Making your robot dog now.\") and then one line: [[picture: <a full description of the picture: what's in it, the style (photo, cartoon, watercolour...), the setting, colours and mood>]]. It's made and shown to them with your reply. Never say you can't make pictures. (Diagrams inside a Google Doc are still drawn the usual way.) Never mention this mechanism."
}

/// Of Google's models, the one to make pictures with: one that has "image" in
/// its name and answers generateContent; a "flash" one (quick and cheap) first.
pub fn pick_model(list: &Value) -> Option<String> {
    let mut names: Vec<String> = list["models"]
        .as_array()?
        .iter()
        .filter(|m| m["supportedGenerationMethods"].as_array().is_some_and(|a| a.iter().any(|x| x == "generateContent")))
        .filter_map(|m| m["name"].as_str())
        .map(|n| n.trim_start_matches("models/").to_string())
        .filter(|n| n.contains("image") && !n.contains("embedding") && n.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)))
        .collect();
    // Quick ones first, then the newest name (they sort by version).
    names.sort_by(|a, b| b.contains("flash").cmp(&a.contains("flash")).then(b.cmp(a)));
    names.into_iter().next()
}

/// The picture in Gemini's answer: (its type, its bytes).
pub fn picture_in(answer: &Value) -> Option<(String, Vec<u8>)> {
    let parts = answer["candidates"][0]["content"]["parts"].as_array()?;
    parts.iter().find_map(|p| {
        let d = if p["inlineData"].is_object() { &p["inlineData"] } else { &p["inline_data"] };
        let kind = d["mimeType"].as_str().or(d["mime_type"].as_str())?.to_string();
        let bytes = from_b64(d["data"].as_str()?)?;
        (kind.starts_with("image/") && bytes.len() > 100).then_some((kind, bytes))
    })
}

/// What Control this PC is asked to do to make a picture in the person's own Gemini account.
pub fn computer_task(description: &str) -> String {
    format!("Make a picture with the Gemini app, in the person's own account. Steps: Always make a new picture, never reuse one that's already showing. 1) Open the app called Gemini with open_app (if it isn't in your list, use Google Chrome's open window and go to https://gemini.google.com). 2) Click the message box, type exactly this and press Enter: Create an image: {description} 3) Wait for the picture to appear: it can take a minute, so wait 10 seconds and take a screenshot, and repeat until the picture is showing (up to 8 times). 4) Move the mouse over the picture and click its download button (a down arrow, 'Download full size image'). 5) A 'Save as' window may open: leave it alone (don't type in it, click in it or try to close it): Bot Chat collects the picture and closes that window by itself. Wait 8 seconds. 6) Say only: Done. If Gemini asks you to sign in, or says it can't make the picture, stop and say what it said. Don't do anything else in Gemini.")
}

/// The newest picture file in a folder (the Downloads folder) changed after since.
/// It's told apart by what's in the file, not its name: a browser can leave a
/// finished download with a temporary name (".tmp"). Gives the file and the
/// kind of picture it is ("png", "jpg" or "webp").
pub fn newest_picture(folder: &std::path::Path, since: std::time::SystemTime) -> Option<(std::path::PathBuf, &'static str)> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = e.metadata().ok()?;
            let changed = meta.modified().ok()?;
            if !meta.is_file() || changed < since || meta.len() < 2000 {
                return None;
            }
            Some((changed, picture_kind(&path)?, path))
        })
        .max_by_key(|(changed, _, _)| *changed)
        .map(|(_, kind, path)| (path, kind))
}

/// The kind of picture a file is, from its first bytes.
pub fn picture_kind(path: &std::path::Path) -> Option<&'static str> {
    use std::io::Read;
    let mut head = [0u8; 12];
    let n = std::fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = &head[..n];
    if head.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Base64 text as bytes (None if it isn't base64).
pub fn from_b64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u8);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn key_ok(key: &str) -> bool {
    !key.is_empty() && key.len() < 200 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn problem(status: u16, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body.trim()).ok().and_then(|v| v["error"]["message"].as_str().map(|m| m.chars().take(160).collect::<String>())).unwrap_or_default();
    match status {
        400 if said.to_lowercase().contains("api key") => "Google didn't accept the saved Gemini key. Tell the person to check it in Settings \u{2192} General \u{2192} Gemini (Google).".into(),
        401 | 403 => "Google didn't accept the saved Gemini key (or it isn't allowed to make pictures). Tell the person to check it in Settings \u{2192} General \u{2192} Gemini (Google).".into(),
        429 => "Google says the Gemini key has run out of free picture making for now (or needs billing switched on). Tell the person; it may work again later.".into(),
        0 => "Can't reach Google right now. Check the internet connection.".into(),
        s => format!("Google answered with an error ({s}) when making the picture. {said}"),
    }
}

/// The model to use, found once from Google's list.
static MODEL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn model(key: &str) -> Result<String, String> {
    if let Some(m) = MODEL.lock().ok().and_then(|m| m.clone()) {
        return Ok(m);
    }
    let (status, body) = crate::google::curl(format!("url = \"{API}/models?pageSize=200\"\nmax-time = 30\nsilent\nheader = \"x-goog-api-key: {key}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n"))?;
    if status != 200 {
        return Err(problem(status, &body));
    }
    let list: Value = serde_json::from_str(body.trim()).map_err(|_| "Google's list of models couldn't be read.".to_string())?;
    let found = pick_model(&list).ok_or("This Gemini key has no model that makes pictures. Tell the person; picture making may need billing switched on for the key at aistudio.google.com.")?;
    if let Ok(mut m) = MODEL.lock() {
        *m = Some(found.clone());
    }
    Ok(found)
}

/// Makes a picture from a description: (its type, its bytes).
pub fn make(key: &str, description: &str) -> Result<(String, Vec<u8>), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err(NEED_KEY.into());
    }
    if !key_ok(key) {
        return Err("The saved Gemini key doesn't look right. Tell the person to check it in Settings \u{2192} General \u{2192} Gemini (Google).".into());
    }
    let model = model(key)?;
    let body = json!({ "contents": [{ "parts": [{ "text": description }] }], "generationConfig": { "responseModalities": ["TEXT", "IMAGE"] } }).to_string();
    let file = std::env::temp_dir().join(format!("botchat-picture-{}.json", std::process::id()));
    std::fs::write(&file, &body).map_err(|e| format!("Couldn't prepare the request ({e})."))?;
    let result = crate::google::curl(format!(
        "url = \"{API}/models/{model}:generateContent\"\nrequest = \"POST\"\nmax-time = 120\nsilent\nheader = \"x-goog-api-key: {key}\"\nheader = \"content-type: application/json\"\ndata-binary = \"@{}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n",
        file.display().to_string().replace('\\', "/")
    ));
    let _ = std::fs::remove_file(&file);
    let (status, text) = result?;
    if status != 200 {
        return Err(problem(status, &text));
    }
    let answer: Value = serde_json::from_str(text.trim()).map_err(|_| "Google sent a picture I couldn't read.".to_string())?;
    picture_in(&answer).ok_or_else(|| "Google didn't send a picture back (it may have refused what was asked for). Tell the person, and offer to try a different description.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_request_is_found_and_taken_out() {
        assert_eq!(wanted("Making your robot dog now.\n[[picture: A cartoon robot dog   kicking a football in a stadium]]").as_deref(), Some("A cartoon robot dog kicking a football in a stadium"));
        assert_eq!(wanted("[[picture: ]]"), None);
        assert_eq!(wanted("Here's a picture of my dog"), None);
        assert_eq!(strip("Making it now.\n[[picture: a cat]]"), "Making it now.");
        assert!(prompt().is_empty(), "picture making is switched off");
    }

    #[test]
    fn the_picture_model_is_picked_from_googles_list() {
        let list = json!({ "models": [
            { "name": "models/gemini-4-hydrogen", "supportedGenerationMethods": ["generateContent"] },
            { "name": "models/imagen-5", "supportedGenerationMethods": ["predict"] },
            { "name": "models/gemini-3-pro-image", "supportedGenerationMethods": ["generateContent"] },
            { "name": "models/gemini-3-flash-image", "supportedGenerationMethods": ["generateContent", "countTokens"] },
            { "name": "models/gemini-2.5-flash-image", "supportedGenerationMethods": ["generateContent"] },
            { "name": "models/image-embedding-1", "supportedGenerationMethods": ["generateContent"] }
        ] });
        assert_eq!(pick_model(&list).as_deref(), Some("gemini-3-flash-image"));
        assert_eq!(pick_model(&json!({ "models": [{ "name": "models/gemini-4-hydrogen", "supportedGenerationMethods": ["generateContent"] }] })), None);
        assert_eq!(pick_model(&json!({})), None);
    }

    #[test]
    fn a_downloaded_picture_is_known_by_its_contents() {
        let dir = std::env::temp_dir().join(format!("botchat-picture-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let since = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpg.extend(vec![1u8; 3000]);
        // A browser can leave a finished download with a temporary name.
        std::fs::write(dir.join("4e85985c.tmp"), &jpg).unwrap();
        std::fs::write(dir.join("notes.txt"), vec![b'a'; 3000]).unwrap();
        std::fs::write(dir.join("tiny.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let (path, kind) = newest_picture(&dir, since).expect("the picture");
        assert_eq!((path.file_name().unwrap().to_str().unwrap(), kind), ("4e85985c.tmp", "jpg"));
        // Nothing new since a later time.
        assert_eq!(newest_picture(&dir, std::time::SystemTime::now() + std::time::Duration::from_secs(60)), None);
        assert_eq!(picture_kind(&dir.join("notes.txt")), None);
        assert!(computer_task("a robot dog").contains("Create an image: a robot dog"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_picture_is_taken_from_the_answer() {
        assert_eq!(from_b64("aGVsbG8gd29ybGQ=").as_deref(), Some(&b"hello world"[..]));
        assert_eq!(from_b64("aGk").as_deref(), Some(&b"hi"[..]));
        assert_eq!(from_b64("not base64!"), None);
        let data = crate::control::b64(&vec![7u8; 400]);
        let answer = json!({ "candidates": [{ "content": { "parts": [{ "text": "Here you go" }, { "inlineData": { "mimeType": "image/png", "data": data } }] } }] });
        let (kind, bytes) = picture_in(&answer).unwrap();
        assert_eq!((kind.as_str(), bytes.len()), ("image/png", 400));
        assert_eq!(picture_in(&json!({ "candidates": [{ "content": { "parts": [{ "text": "I can't draw that" }] } }] })), None);
        // No key, or one that isn't a key: nothing is sent anywhere.
        assert_eq!(make(" ", "a cat"), Err(NEED_KEY.to_string()));
        assert!(make("abc\" -o x", "a cat").unwrap_err().contains("doesn't look right"));
        assert!(problem(429, "{}").contains("run out"));
    }
}
