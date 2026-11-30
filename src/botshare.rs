//! Share a Bot as a template: a small ".botchat" file with the Bot's name, role, job,
//! instructions, face shape and colour, so someone else can make the same kind of Bot.
//! Its memory, chats, pictures and anything about you are never put in it.
//! Dropping a .botchat file into Bot Chat adds that Bot.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXT: &str = "botchat";
const KIND: &str = "bot-chat-template";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Shared {
    pub kind: String,
    pub version: u32,
    pub name: String,
    pub title: String,
    pub about: String,
    pub instructions: String,
    pub task: String,
    pub tint: usize,
    pub shape: usize,
}

/// What a Bot's template holds (never its memory, chats or pictures).
pub fn from_bot(b: &crate::model::Bot) -> Shared {
    // Skills a Bot picked up on this PC aren't part of its own instructions.
    let own = b.instructions.split(crate::skills::MARK).next().unwrap_or("").trim().to_string();
    Shared { kind: KIND.into(), version: 1, name: b.name.clone(), title: b.title.clone(), about: b.about.clone(), instructions: own, task: b.task.clone(), tint: b.tint, shape: b.shape }
}

/// Saves a Bot's template in Downloads and gives back where it is.
pub fn export(b: &crate::model::Bot) -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).ok_or("no home folder")?;
    let dir = PathBuf::from(home).join("Downloads");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = b.name.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect::<String>().trim().to_string();
    let path = dir.join(format!("{} Bot.{EXT}", if safe.is_empty() { "My" } else { &safe }));
    let text = serde_json::to_string_pretty(&from_bot(b)).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn is_template(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Reads a template file someone shared.
pub fn read(path: &Path) -> Result<Shared, String> {
    let text = std::fs::read_to_string(path).map_err(|_| "Couldn't open that Bot file.".to_string())?;
    let s: Shared = serde_json::from_str(&text).map_err(|_| "That isn't a Bot Chat template.".to_string())?;
    if s.kind != KIND || s.name.trim().is_empty() {
        return Err("That isn't a Bot Chat template.".into());
    }
    let clip = |t: &str, n: usize| t.chars().take(n).collect::<String>();
    Ok(Shared {
        name: clip(s.name.trim(), 40),
        title: clip(s.title.trim(), 40),
        about: clip(&s.about, 4000),
        instructions: clip(&s.instructions, 8000),
        task: clip(&s.task, 300),
        tint: s.tint % crate::theme::TINTS.len(),
        shape: s.shape % crate::character::SHAPES.len(),
        ..s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_keeps_the_job_but_never_the_memory() {
        let mut b = crate::model::new_bot_value(7, "Scout", 3, "Finds deals");
        b.memory = "Max lives in London".into();
        b.title = "Shopper".into();
        b.instructions = format!("Be brief.{}secret skill text", crate::skills::MARK);
        let s = from_bot(&b);
        let text = serde_json::to_string(&s).unwrap();
        assert!(!text.contains("London") && !text.contains("secret skill"));
        assert_eq!(s.instructions, "Be brief.");
        let dir = std::env::temp_dir().join(format!("botchat-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Scout Bot.botchat");
        std::fs::write(&f, &text).unwrap();
        assert!(is_template(&f));
        let back = read(&f).unwrap();
        assert_eq!((back.name.as_str(), back.title.as_str()), ("Scout", "Shopper"));
        std::fs::write(&f, "{\"kind\":\"other\"}").unwrap();
        assert!(read(&f).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
