//! The person's own revision packs (fact-checked notes, questions and answers
//! for each GCSE subject), kept as one file per topic in the app's `packs`
//! folder. A Bot reads a topic with `[[pack: chemistry | 2]]` (the notes) or
//! `[[pack: chemistry | 2 | questions]]` (practice questions with answers).

use std::path::PathBuf;

pub const MARK: &str = "[[pack";
/// The most of a topic handed to a Bot at once.
const MAX_CHARS: usize = 14_000;

fn dir() -> Option<PathBuf> {
    Some(crate::model::app_dir()?.join("packs"))
}

/// The subjects there are packs for, each with its board line and topic names (from `index.txt`).
fn subjects() -> Vec<(String, String, Vec<String>)> {
    let Some(d) = dir() else { return Vec::new() };
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(&d) else { return out };
    for e in read.flatten().filter(|e| e.path().is_dir()) {
        let name = e.file_name().to_string_lossy().to_string();
        let index = std::fs::read_to_string(e.path().join("index.txt")).unwrap_or_default();
        let mut lines = index.lines().map(str::trim).filter(|l| !l.is_empty());
        let board = lines.next().unwrap_or("").to_string();
        out.push((name, board, lines.map(str::to_string).collect()));
    }
    out.sort();
    out
}

/// What a reply asked for: (subject, topic, questions wanted).
pub fn wanted(reply: &str) -> Option<(String, String, bool)> {
    let start = reply.find(MARK)? + MARK.len();
    let rest = &reply[start..];
    if !rest.starts_with(':') && !rest.starts_with("]]") {
        return None;
    }
    let inner = rest[..rest.find("]]")?].trim_start_matches(':').trim();
    let mut parts = inner.split('|').map(str::trim);
    let subject = parts.next().unwrap_or("").to_lowercase();
    let topic = parts.next().unwrap_or("").to_string();
    let questions = parts.next().is_some_and(|p| p.to_lowercase().starts_with('q'));
    Some((subject, topic, questions))
}

pub fn strip(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find(MARK) {
        match out[start..].find("]]") {
            Some(end) => out.replace_range(start..start + end + 2, ""),
            None => break,
        }
    }
    if out.len() == text.len() { out } else { out.trim().to_string() }
}

/// What every Bot is told about the packs (nothing when there are none).
pub fn prompt() -> String {
    let all = subjects();
    if all.is_empty() {
        return String::new();
    }
    let mut s = String::from("Revision packs: the person has their own fact-checked revision books for these GCSE subjects (the same ones they print). When they want to learn, revise or be tested on one of these subjects, read the topic from the pack first and teach or quiz from it, so what you say matches their books and their exam board. Reply with only one line and nothing else:\n[[pack: <subject> | <topic number>]] for that topic's revision notes and key words\n[[pack: <subject> | <topic number> | questions]] for its practice and exam questions with the answers and mark schemes (use these for quizzes; never show the answers before they've had a go)\nThe subjects and topics:\n");
    for (name, board, topics) in &all {
        s.push_str(&format!("- {name} ({board}): "));
        s.push_str(&topics.iter().enumerate().map(|(i, t)| format!("{} {}", i + 1, t)).collect::<Vec<_>>().join("; "));
        s.push('\n');
    }
    s.push_str("Pick the topic that fits what they're studying (their recent lessons or homework tell you which). The pack is for you to teach from: put it in your own words, a bit at a time, and don't paste pages of it.");
    s
}

/// The answer to a `[[pack: ...]]` line.
pub fn lookup(subject: &str, topic: &str, questions: bool) -> String {
    let all = subjects();
    let Some((name, board, topics)) = all.iter().find(|(n, _, _)| n == subject || subject.contains(n.as_str()) || n.contains(subject) && !subject.is_empty()) else {
        return format!("There's no revision pack for \"{subject}\". The packs are: {}.", all.iter().map(|(n, _, _)| n.as_str()).collect::<Vec<_>>().join(", "));
    };
    // The topic by number, or by a word from its name.
    let number = topic.chars().filter(char::is_ascii_digit).collect::<String>().parse::<usize>().ok().filter(|n| (1..=topics.len()).contains(n)).or_else(|| {
        let t = topic.to_lowercase();
        (!t.is_empty()).then(|| topics.iter().position(|n| n.to_lowercase().contains(&t)).map(|i| i + 1)).flatten()
    });
    let Some(n) = number else {
        return format!("Which topic? The {name} pack ({board}) has: {}.", topics.iter().enumerate().map(|(i, t)| format!("{} {}", i + 1, t)).collect::<Vec<_>>().join("; "));
    };
    let Some(html) = dir().and_then(|d| std::fs::read_to_string(d.join(name).join(format!("topic{n}.html"))).ok()) else {
        return format!("The {name} pack's topic {n} couldn't be read.");
    };
    let parts: Vec<&str> = html.split("<div class=\"part").collect();
    // Parts in order: 1 notes, 2 key words, 3 workbook, 4 exam practice, 5 cards, 6 answers.
    let pick = |i: usize| parts.get(i).map(|p| text_of(p)).unwrap_or_default();
    let body = if questions { format!("{}\n\n{}\n\nANSWERS\n{}", pick(3), pick(4), pick(6)) } else { format!("{}\n\n{}", pick(1), pick(2)) };
    let mut body: String = body.chars().take(MAX_CHARS).collect();
    if body.chars().count() == MAX_CHARS {
        body.push_str("\n[cut short here]");
    }
    let what = if questions { "practice questions, exam questions and their answers (for you to quiz from; the person must not see the answers before answering)" } else { "revision notes and key words" };
    format!("From the person's own {name} revision pack ({board}), topic {n}, {}: the {what}. Real and fact-checked; teach from it in your own words.\n\n{body}", topics[n - 1])
}

/// The words of a piece of pack HTML: drawings dropped, table cells and list items kept apart.
fn text_of(html: &str) -> String {
    // The opening tag's leftovers (` page"><h2 ...`) go with the first '>'.
    let html = html.split_once('>').map(|(_, r)| r).unwrap_or(html);
    let mut s = String::with_capacity(html.len());
    let mut rest = html;
    // Drawings are code, not words.
    while let Some(a) = rest.find("<svg") {
        s.push_str(&rest[..a]);
        rest = match rest[a..].find("</svg>") {
            Some(b) => &rest[a + b + 6..],
            None => "",
        };
    }
    s.push_str(rest);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '<' {
            out.push(c);
            continue;
        }
        let tag: String = chars.by_ref().take_while(|&c| c != '>').collect();
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
        match name.as_str() {
            "td" | "th" if tag.starts_with('/') => out.push_str(" | "),
            "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "figcaption" | "br" | "pre" | "table" | "ol" | "ul" => out.push('\n'),
            "sub" if !tag.starts_with('/') => out.push('_'),
            "sup" if !tag.starts_with('/') => out.push('^'),
            _ => {}
        }
    }
    let out = out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&quot;", "\"").replace("&#39;", "'");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_line_is_read() {
        assert_eq!(wanted("[[pack: Chemistry | 2]]"), Some(("chemistry".into(), "2".into(), false)));
        assert_eq!(wanted("Let me get that.\n[[pack: pe | 3 | questions]]"), Some(("pe".into(), "3".into(), true)));
        assert_eq!(wanted("[[package: x]]"), None);
        assert_eq!(strip("Here.\n[[pack: pe | 3]]"), "Here.");
    }

    #[test]
    fn pack_html_becomes_plain_words() {
        let t = text_of(" page\"><h2 class=\"part-h\">Notes</h2><p>Water is H<sub>2</sub>O &amp; ice floats.</p><figure><svg viewBox=\"0 0 1 1\"><text>x</text></svg><figcaption>Fig 1</figcaption></figure><table><tr><td>Atom</td><td>Smallest part</td></tr></table>");
        assert_eq!(t, "Notes\nWater is H_2O & ice floats.\nFig 1\nAtom | Smallest part |");
    }
}
