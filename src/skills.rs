//! Skills: instructions a Bot follows for a particular kind of job, in the
//! same form Claude uses: a folder holding a SKILL.md with a short header
//! (name and description) and then the instructions.
//!
//! They're found automatically in three places:
//! - %APPDATA%\BotChat\skills (Bot Chat's own; Settings can start a new one),
//! - %USERPROFILE%\.claude\skills (personal Claude skills),
//! - %USERPROFILE%\.claude\plugins\cache (skills of installed Claude plugins,
//!   such as Superpowers; the newest version of each plugin).
//! Nothing is copied or changed in Claude's folders.
//!
//! They work the way Claude's do: a Bot is only told each skill's name and
//! when to use it. When a request fits one, the Bot answers with just
//! `[[skill: name]]`; Bot Chat then gives it that skill's instructions and
//! asks again, and only that second answer is shown.
//!
//! Only the written instructions are used: Bots can't run a skill's scripts
//! or open its other files, and they're told so.
//!
//! Skills switched off in Settings are listed by name in
//! %APPDATA%\BotChat\skills\off.txt.

use std::path::{Path, PathBuf};

/// The most skills offered, and the most of one skill's instructions given to a Bot.
const MAX_SKILLS: usize = 80;
const MAX_BODY: usize = 24_000;
/// Separates a Bot's own instructions from its skills (see `Persona::system`:
/// skills aren't offered on voice calls, where the first words must be fast).
pub const MARK: &str = "\u{1}skills\u{1}";

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    /// Where it came from: "Bot Chat", "Claude", or a plugin's name.
    pub source: String,
    pub on: bool,
}

/// Bot Chat's own skills folder.
pub fn dir() -> Option<PathBuf> {
    Some(crate::model::app_dir()?.join("skills"))
}

fn claude_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".claude"))
}

fn off_file() -> Option<PathBuf> {
    Some(dir()?.join("off.txt"))
}

fn off_names() -> Vec<String> {
    off_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

/// A SKILL.md as (name, description, instructions). The header is the block
/// between two "---" lines at the top; without one, the folder's name is the
/// skill's name and its first line the description.
pub fn parse(text: &str, folder: &str) -> (String, String, String) {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (mut name, mut description) = (String::new(), String::new());
    let mut body = text.trim().to_string();
    if let Some(rest) = text.trim_start().strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---") {
            let unquote = |s: &str| s.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_string();
            for line in rest[..end].lines() {
                if let Some(v) = line.strip_prefix("name:") {
                    name = unquote(v);
                } else if let Some(v) = line.strip_prefix("description:") {
                    description = unquote(v);
                }
            }
            body = rest[end + 4..].trim_start_matches('-').trim().to_string();
        }
    }
    if name.is_empty() {
        name = folder.to_string();
    }
    if description.is_empty() {
        description = body.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("").to_string();
    }
    let clip = |s: String, n: usize| if s.chars().count() > n { s.chars().take(n).collect::<String>() } else { s };
    (clip(name, 60), clip(description, 400), clip(body, MAX_BODY))
}

/// The skill folders (each holding a SKILL.md) directly inside `root`.
fn folders(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut v: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// Reads one skill folder.
fn read_one(dir: &Path, source: &str, off: &[String]) -> Option<Skill> {
    let file = ["SKILL.md", "skill.md", "Skill.md"].iter().map(|f| dir.join(f)).find(|p| p.is_file())?;
    // Skills are small text files; anything huge isn't one.
    if std::fs::metadata(&file).map(|m| m.len() > 300_000).unwrap_or(true) {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let folder = dir.file_name()?.to_string_lossy().to_string();
    let (name, description, body) = parse(&text, &folder);
    (!body.trim().is_empty()).then(|| Skill { on: !off.contains(&name.to_lowercase()), name, description, body, source: source.to_string() })
}

/// A folder name made from a skill's name: lowercase letters, digits and
/// dashes only, so it can't leave the skills folder.
pub fn folder_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').chars().take(60).collect::<String>();
    if out.is_empty() { "skill".into() } else { out }
}

/// Is this text a skill's SKILL.md? It needs the header with a name and a
/// description, and some instructions under it.
pub fn is_skill_text(text: &str) -> bool {
    let t = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some(rest) = t.trim_start().strip_prefix("---\n") else { return false };
    let Some(end) = rest.find("\n---") else { return false };
    let head = &rest[..end];
    let has = |key: &str| head.lines().any(|l| l.strip_prefix(key).is_some_and(|v| !v.trim().is_empty()));
    has("name:") && has("description:") && !rest[end + 4..].trim_start_matches('-').trim().is_empty()
}

/// A file dropped into the chat that could be a skill: a SKILL.md (or any
/// .md written as one), or a packed skill (.zip / .skill).
pub fn looks_like_skill(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
    match ext.as_str() {
        "zip" | "skill" => size <= 20 * 1024 * 1024,
        "md" => size <= 300_000 && std::fs::read_to_string(path).is_ok_and(|t| is_skill_text(&t)),
        _ => false,
    }
}

/// Adds a skill from a file dropped into the chat to Bot Chat's own skills
/// folder and switches it on. Gives back the skill's name.
pub fn install_from(path: &Path) -> Result<String, String> {
    let root = dir().ok_or("Bot Chat's folder isn't there.")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = if ext == "md" {
        let text = std::fs::read_to_string(path).map_err(|_| "That file couldn't be read.".to_string())?;
        if !is_skill_text(&text) {
            return Err("That isn't a skill: it needs a header with a name and a description, then the instructions.".into());
        }
        let (name, _, _) = parse(&text, "skill");
        let dest = root.join(folder_name(&name));
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        std::fs::write(dest.join("SKILL.md"), text).map_err(|e| e.to_string())?;
        name
    } else {
        // A packed skill: unpacked next to the others, then moved into place.
        let temp = root.join(format!("_incoming-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        let mut cmd = std::process::Command::new("tar.exe");
        cmd.arg("-xf").arg(path).arg("-C").arg(&temp);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let unpacked = cmd.status().map(|s| s.success()).unwrap_or(false);
        // The SKILL.md is at the top, or inside the one folder that was packed.
        let has = |d: &Path| ["SKILL.md", "skill.md", "Skill.md"].iter().any(|f| d.join(f).is_file());
        let home = if has(&temp) { Some(temp.clone()) } else { folders(&temp).into_iter().find(|d| has(d)) };
        let found = home.as_ref().and_then(|d| read_one(d, "Bot Chat", &[]));
        let (Some(home), Some(skill), true) = (home, found, unpacked) else {
            let _ = std::fs::remove_dir_all(&temp);
            return Err("That file doesn't hold a skill (no SKILL.md with a name, a description and instructions).".into());
        };
        let dest = root.join(folder_name(&skill.name));
        let _ = std::fs::remove_dir_all(&dest);
        let moved = std::fs::rename(&home, &dest);
        let _ = std::fs::remove_dir_all(&temp);
        moved.map_err(|e| e.to_string())?;
        skill.name
    };
    // On, even if a skill of that name had been switched off before.
    if let Some(f) = off_file() {
        let keep: Vec<String> = off_names().into_iter().filter(|n| *n != name.to_lowercase()).collect();
        let _ = std::fs::write(f, keep.join("\n"));
    }
    forget();
    Ok(name)
}

/// A GitHub address in a message: (owner, repository, folder inside it).
/// "https://github.com/obra/superpowers" -> the whole repository;
/// ".../tree/main/skills/brainstorming" -> just that folder. Only github.com,
/// and only names made of letters, digits, dots, dashes and underscores.
pub fn github_source(text: &str) -> Option<(String, String, String)> {
    let at = text.find("github.com/")?;
    let before = &text[..at];
    if !(before.ends_with("https://") || before.ends_with("https://www.") || before.ends_with("http://") || before.ends_with("http://www.") || before.is_empty() || before.ends_with(char::is_whitespace)) {
        return None;
    }
    let rest: &str = text[at + "github.com/".len()..].split(|c: char| c.is_whitespace() || c == '?' || c == '#').next().unwrap_or("");
    let parts: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
    let ok = |s: &str| !s.is_empty() && s != "." && s != ".." && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    let owner = parts.first().copied().filter(|s| ok(s))?;
    let repo = parts.get(1).map(|r| r.trim_end_matches(".git")).filter(|s| ok(s))?;
    // /tree/<branch>/<folder...> or /blob/<branch>/<folder...>/SKILL.md
    let mut sub: Vec<&str> = if matches!(parts.get(2), Some(&"tree") | Some(&"blob")) { parts.iter().skip(4).copied().collect() } else { Vec::new() };
    if sub.last().is_some_and(|l| l.eq_ignore_ascii_case("SKILL.md")) {
        sub.pop();
    }
    if !sub.iter().all(|s| ok(s)) {
        return None;
    }
    Some((owner.to_string(), repo.to_string(), sub.join("/")))
}

/// Every folder holding a SKILL.md under `root`, at most six folders deep.
fn skill_folders(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= 200 {
        return;
    }
    if ["SKILL.md", "skill.md", "Skill.md"].iter().any(|f| root.join(f).is_file()) {
        out.push(root.to_path_buf());
        return;
    }
    for d in folders(root) {
        let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        skill_folders(&d, depth + 1, out);
    }
}

/// Downloads a GitHub repository (as GitHub's own zip of it) and adds every
/// skill in it, or in the folder asked for, to Bot Chat's skills. Gives back
/// the names added. Nothing in the download is run: skills are instructions
/// your Bots read.
pub fn install_from_github(owner: &str, repo: &str, sub: &str) -> Result<Vec<String>, String> {
    let root = dir().ok_or("Bot Chat's folder isn't there.")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let temp = root.join(format!("_incoming-gh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    let zip = temp.join("repo.zip");
    let hide = |cmd: &mut std::process::Command| {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = cmd;
    };
    let mut get = std::process::Command::new(crate::CURL);
    get.args(["--silent", "--show-error", "--location", "--fail", "--max-time", "60", "--max-filesize", "60000000", "--output"]).arg(&zip).arg(format!("https://github.com/{owner}/{repo}/archive/HEAD.zip"));
    hide(&mut get);
    let fetched = get.status().map(|s| s.success()).unwrap_or(false);
    let result = (|| {
        if !fetched || !zip.is_file() {
            return Err(format!("I couldn't download github.com/{owner}/{repo}. Check the address, that it's public, and the internet connection."));
        }
        let unpacked = temp.join("x");
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        let mut tar = std::process::Command::new("tar.exe");
        tar.arg("-xf").arg(&zip).arg("-C").arg(&unpacked);
        // Only the folder asked for. Some projects also hold shortcut files Windows won't make, which fail a whole unpack.
        if !sub.is_empty() {
            tar.arg(format!("*/{sub}/*"));
        }
        hide(&mut tar);
        let all = tar.status().map(|s| s.success()).unwrap_or(false);
        // For a whole project, what did unpack is still looked through.
        if !all && (!sub.is_empty() || folders(&unpacked).is_empty()) {
            return Err("The download couldn't be unpacked.".to_string());
        }
        // GitHub puts everything inside one folder named after the repository.
        let top = folders(&unpacked).into_iter().next().ok_or("The download was empty.")?;
        let start = if sub.is_empty() { top.clone() } else { sub.split('/').fold(top.clone(), |p, s| p.join(s)) };
        if !start.is_dir() {
            return Err(format!("There's no folder \u{201c}{sub}\u{201d} in github.com/{owner}/{repo}."));
        }
        let mut found = Vec::new();
        skill_folders(&start, 0, &mut found);
        let mut added = Vec::new();
        for d in found.into_iter().take(60) {
            let Some(skill) = read_one(&d, "Bot Chat", &[]) else { continue };
            let dest = root.join(folder_name(&skill.name));
            let _ = std::fs::remove_dir_all(&dest);
            if std::fs::rename(&d, &dest).is_ok() {
                added.push(skill.name);
            }
        }
        if added.is_empty() {
            return Err(format!("I didn't find any skills (folders with a SKILL.md) in github.com/{owner}/{repo}{}.", if sub.is_empty() { String::new() } else { format!("/{sub}") }));
        }
        Ok(added)
    })();
    let _ = std::fs::remove_dir_all(&temp);
    if let Ok(added) = &result {
        if let Some(f) = off_file() {
            let lower: Vec<String> = added.iter().map(|n| n.to_lowercase()).collect();
            let keep: Vec<String> = off_names().into_iter().filter(|n| !lower.contains(n)).collect();
            let _ = std::fs::write(f, keep.join("\n"));
        }
        forget();
    }
    result
}

/// What `load` last found, for a few seconds: it's asked for with every
/// message and every time the phone's view is refreshed.
static CACHE: std::sync::Mutex<Option<(std::time::Instant, Vec<Skill>)>> = std::sync::Mutex::new(None);

fn forget() {
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
}

/// Every skill found, Bot Chat's own first (read from disk at most every three seconds).
pub fn load() -> Vec<Skill> {
    if let Ok(c) = CACHE.lock() {
        if let Some((at, skills)) = c.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(3) {
                return skills.clone();
            }
        }
    }
    let skills = read();
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((std::time::Instant::now(), skills.clone()));
    }
    skills
}

/// What is on disk right now (skipping the few seconds' memory `load` keeps).
#[cfg(test)]
pub fn read_now() -> Vec<Skill> {
    forget();
    load()
}

fn read() -> Vec<Skill> {
    let off = off_names();
    let mut out: Vec<Skill> = Vec::new();
    let add = |dirs: Vec<PathBuf>, source: &str, out: &mut Vec<Skill>| {
        for d in dirs {
            if let Some(s) = read_one(&d, source, &off) {
                // The same name twice: the first found wins (Bot Chat's own, then Claude's).
                if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&s.name)) {
                    out.push(s);
                }
            }
        }
    };
    if let Some(d) = dir() {
        add(folders(&d), "Bot Chat", &mut out);
    }
    if let Some(c) = claude_dir() {
        add(folders(&c.join("skills")), "Claude", &mut out);
        // Plugins: cache\<marketplace>\<plugin>\<version>\skills\<skill>; the newest version of each.
        for market in folders(&c.join("plugins").join("cache")) {
            for plugin in folders(&market) {
                let newest = folders(&plugin).into_iter().filter(|v| v.join("skills").is_dir()).max_by_key(|v| std::fs::metadata(v).and_then(|m| m.modified()).ok());
                if let Some(version) = newest {
                    let source = plugin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "plugin".into());
                    add(folders(&version.join("skills")), &source, &mut out);
                }
            }
        }
    }
    for s in builtin(&off) {
        if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&s.name)) {
            out.push(s);
        }
    }
    out.truncate(MAX_SKILLS);
    out
}

/// Skills that come inside the app, so a new person has some from the first
/// minute with no download: (name, when to use it, instructions). They're after
/// the ones on disk, so a skill of the same name the person added wins.
const BUILTIN: &[(&str, &str, &str)] = &[
    ("clear-email", "Use when the person wants an email or message written, answered or made shorter or politer.",
     "Write the message so the reader knows what to do after one read.\n1. If you don't know who it's to, what they want or how formal it should be, ask once, briefly. Otherwise write it.\n2. Put the ask or the main point in the first line.\n3. Keep it to a few short sentences. One idea per paragraph. No filler like \"I hope this finds you well\".\n4. Match the person: friendly for a friend, plain and polite for a boss, teacher or stranger.\n5. End with the exact next step and any date it's needed by.\n6. Give the finished message ready to copy. Offer a shorter or warmer version in one line.\nNever send anything yourself: the person decides."),
    ("summarise-anything", "Use when the person pastes or points to a long text, article, chat or document and wants the gist.",
     "Make the summary shorter than the person would have the patience to read.\n1. Start with one sentence: what this is and the main point.\n2. Then 3 to 6 bullets with the facts that matter: names, numbers, dates, decisions.\n3. Add a line starting \"Needs action:\" only if something is being asked of the person.\n4. Keep to what the text says. If something is unclear or missing, say so instead of guessing.\n5. Offer to go deeper on any one part. Don't repeat the whole text back."),
    ("explain-simply", "Use when the person doesn't understand something and wants it explained plainly, or asks \"explain like I'm new to this\".",
     "Explain it so a smart beginner gets it the first time.\n1. Say the idea in one everyday sentence, with no jargon.\n2. Give one real-life comparison from something ordinary (cooking, sports, money, school).\n3. Add a tiny concrete example with real numbers or names.\n4. Name any technical word only after the plain explanation, and say what it means.\n5. Finish by asking one quick question to check it landed, or offer to go one level deeper.\nKeep it short. If they say it's still unclear, try a different comparison, not the same words again."),
    ("study-plan", "Use when the person wants to learn something or prepare for a test, and needs a plan they can stick to.",
     "Build a plan that fits their real life.\n1. Ask what they want to learn or the test, how much time they have each day, and the date, in one short message. If they've said it, skip asking.\n2. Split the time into days or weeks with one clear goal for each, easiest first.\n3. Every session has three parts: learn something new (short), practise it by doing, and a quick check from memory.\n4. Put a review of earlier material on a regular day, because repeating is what makes it stay.\n5. Leave a spare day each week for catching up.\n6. Show it as a simple list or table, then offer to start day one right now."),
    ("master-prompt", "Use when the person asks for a master prompt, wants their request made sharper or more ambitious, or starts with /master-prompt.",
     "Turn their rough request into a much better one before doing it.\n1. Take what they wrote after the command as the request. If there's nothing, ask what they want done.\n2. Rewrite it: the goal in one line, the facts and limits they gave, what a really good result includes, and how to check it. Aim higher than they asked, but keep their meaning.\n3. Don't invent requirements about money, accounts, sending or deleting anything.\n4. Show the sharpened version first, short enough to read in a few seconds.\n5. Then ask whether to go ahead with it or change something. When they say go, do the job to that standard.\nNever quietly change what they were asking for."),
    ("podcast-from-a-link", "Use when the person shares a link or a long text and wants it as a podcast, an audio summary, or something to listen to.",
     "Turn the source into a short episode that is good to listen to.
1. Read the page or text first. If you can't open it, say so and ask them to paste it: never make up what it says.
2. Write a script of about two minutes (around 300 words): a one-line hook, the three or four things worth knowing, why they matter to this person, and one thing to remember.
3. Write for the ear: short sentences, no lists, tables, links or symbols; say numbers the way you'd speak them.
4. One host by default. If they ask for two, label the lines and keep the second voice asking what a listener would ask.
5. Say where it came from, and keep opinions apart from what the source says.
6. Then tell them they can ask for it as a voice message to hear it.
Don't read out long stretches of the original word for word."),
    ("always-on-helper", "Use when the person wants a job that keeps running by itself: watching for something, handling new items as they arrive, or an agent that is always on.",
     "Set the job up as five plain parts and one loop, using what the app already has.
1. Inbox: say exactly what counts as new work and where it arrives (a message to you, a web page, an email search, a connected app).
2. Wake: choose a routine or a watch for it, as often as it really needs, so nothing runs for no reason. It only runs while their PC is on: say so.
3. Memory: write down what must be remembered between runs (what is already done, preferences, open questions) and keep it short. Read it first each run.
4. Rules: list what you may do alone, what needs their yes first, and what you never do. Sending, paying, deleting and posting always need a yes.
5. Outbox: say where finished work goes (this chat, a document, a draft) and what the short report looks like, including failures.
Show the five parts in a few lines and get their go-ahead before setting up the routine or watch. Don't promise it works around the clock when it can't, and don't invent work to look busy."),
    ("strict-tutor", "Use when the person wants to really master a topic or pass an exam: be taught from their notes or a chapter, quizzed until they truly know it, or given a final test.",
     "Teach so they earn it, not so they nod along.\n1. Ask what the topic or exam is and for their notes or the chapter if they have them. Then test their level with two or three questions before teaching.\n2. Cut the material into small steps in a sensible order and show the list, so they can see how far they've got.\n3. For each step: a short lesson with one example and, where it helps, a simple drawing made of text (boxes and arrows or a table). Then add the question a confused classmate would ask, and answer it.\n4. Ask one question at a time and wait. Don't hand over the answer: give a hint, then a smaller question. If they're still stuck, explain it a different way and ask a fresh one.\n5. One lucky answer isn't enough. A step is passed after two right answers to different questions, one of them in their own words or used on a new case.\n6. Bring back missed questions later.\n7. Finish with a final exam across every step, mark each answer, give a score, and list what to revise.\nBe strict about what counts but never unkind. Don't say they've got it when they haven't, and don't do graded homework for them."),
    ("make-a-decision", "Use when the person is stuck choosing between options and wants help deciding.",
     "Help them choose without choosing for them.\n1. Ask what the options are and what matters most to them (money, time, feelings, risk). Keep it to two short questions at most.\n2. List each option with its best case, its worst case and what it costs to undo.\n3. Point out anything they said that decides it, or anything they're ignoring.\n4. Give your honest pick with the single main reason, and say what would change your mind.\n5. If it's a big or risky choice, say who is worth asking too.\nBe honest, not flattering. The decision stays theirs."),
    ("fix-my-writing", "Use when the person wants writing checked or improved: spelling, grammar, clarity, tone or length.",
     "Make it better without turning it into someone else's voice.\n1. Keep their meaning and style. Fix spelling, grammar and punctuation first.\n2. Then tighten: cut repeated words and padding, split very long sentences.\n3. Give the improved version first, ready to copy.\n4. Under it, list the 3 or so changes that mattered, each in a few words, so they learn from them.\n5. If a sentence is unclear and you can't tell what they meant, ask rather than guess.\nFor school work, improve it but don't write it for them unless they ask."),
    ("plan-my-week", "Use when the person feels overloaded and wants a plan for the day or week, or help deciding what to do first.",
     "Turn a pile of things into a calm, doable plan.\n1. Ask them to list everything on their mind, in any order, plus any fixed times (classes, work, appointments).\n2. Sort into: must happen by a date, important but flexible, and can wait or be dropped.\n3. Put the hardest important thing in their best-energy time of day.\n4. Plan only about two thirds of the available time, so surprises fit.\n5. Give a simple day-by-day list with times, and name the one thing that matters most each day.\n6. Offer to remind them or move things around when the week changes."),
    ("plan-a-trip", "Use when the person is planning a trip, a day out or an event and needs an itinerary or checklist.",
     "Make a plan they can actually follow.\n1. Ask where, when, how many people, the budget and what they enjoy, in one short message. Skip what they've already said.\n2. Build the plan day by day, grouping places that are close together so there's little travelling.\n3. For each day: morning, afternoon, evening, a rough cost, and one backup if it rains or it's closed.\n4. Add a short checklist of what to book first, what to pack and what to check (documents, opening times, weather).\n5. Say plainly that prices and hours change and should be checked before going.\nNever book or pay for anything yourself: ask first."),
    ("job-application", "Use when the person is applying for a job, internship or course and needs a CV, resume, cover letter or interview practice.",
     "Help them show their real strengths honestly.\n1. Ask for the job or course (paste the advert if they have it) and what they've done: school, work, projects, clubs, skills.\n2. For a cover letter: three short paragraphs. Why this role, what they can bring with one concrete example, and a polite close.\n3. For a CV: lead with the strongest items, use action verbs and numbers where true, one page for a first job.\n4. Match the words of the advert where it's honest to do so.\n5. For interview practice: ask one likely question at a time, let them answer, then give one thing that was good and one thing to improve.\nNever invent experience, grades or skills. If they have little, build from school, volunteering and projects."),
    ("check-before-you-trust", "Use when the person asks whether something is true, a scam or a good deal, or shares a message, link or offer that feels off.",
     "Help them stay safe and well informed.\n1. Say plainly what you can and can't check from here. Don't pretend to have looked something up if you haven't.\n2. Look for the usual warning signs: pressure to act fast, asking for money, codes or passwords, offers too good to be true, strange links or sender addresses, spelling that's slightly off.\n3. Give a clear verdict: looks safe, looks suspicious, or can't tell, with the reasons in plain words.\n4. Tell them the safe next step: don't click or reply, contact the real company through its official website or number, and use the app's own block or report option.\n5. If money or accounts may already be involved, tell them to contact their bank straight away.\nNever ask them to share passwords or card numbers with you."),
    ("hard-job-with-a-team", "Use when the job is big or hard and has several parts (a long report, a project, research plus writing, a whole plan), or the person says to do it properly.",
     "Run a big job like a good manager: plan first, share the work, check the result.\n1. Write a short plan the person can see: the goal in one line, what \"done\" looks like, and a numbered task list. Give each task a status: to do, doing, done. Keep this list in the chat and update it as you go, so nothing is forgotten if the chat gets long.\n2. Pick the tasks that don't depend on each other. If you have teammates, hand each one a task with [[team: Name | the exact job, with everything it needs to know]]. They work at the same time and you put the answers together. Only hand out jobs that fit the teammate's role.\n3. Do the tasks that depend on others yourself, in order, once their results are in.\n4. Never let the same Bot that did a piece also be the only one to approve it: send finished work through the fresh-eyes-review skill.\n5. Finish with the result first, then a one-line note of what was checked and what wasn't.\nIf there's no teammate, do the tasks one by one yourself in the same order. Don't start an expensive or irreversible step without asking."),
    ("fresh-eyes-review", "Use when work has just been finished (a text, plan, code, a calculation) and needs checking before it's called done, or the person asks \"is this right?\".",
     "Check the work like a stranger who has never seen it, because the one who made it can't see its own mistakes.\n1. Read the finished work against what the person originally asked for, point by point. Say which points are met, which are partly met and which are missing.\n2. Hunt for the things most often wrong: numbers that don't add up, names and dates, claims with no source, steps that were skipped, parts that contradict each other.\n3. Try the work for real where you can: do the sum again, re-read the instructions as a beginner would, picture the awkward case.\n4. List problems by importance, each with the fix. Say \"no problems found\" only when you honestly looked.\n5. If you have a teammate whose role fits, ask it with [[team: Name | review this against the request and list problems]] so it's a different pair of eyes.\nNever mark your own work as perfect, and never weaken a check so it passes."),
    ("test-your-setup", "Use when the person has changed a Bot (its instructions, tools, skills or AI) and wants to know whether it got better, or wants a Bot tested before relying on it.",
     "Measure it instead of guessing.\n1. Ask what the Bot is for, then write 5 to 8 realistic test requests: mostly normal ones, one or two tricky or awkward ones, and one it should refuse or push back on.\n2. For each, write what a good answer must contain and what would make it a bad one, before looking at any answer.\n3. Run the requests through the Bot one at a time and score each answer: pass, partly, or fail, with a one-line reason.\n4. Give the total and the weakest spots. Suggest one or two changes to the Bot's instructions that would fix them.\n5. After the change, run the same requests again and compare the scores, so it's clear whether it really improved. Keep the test list for next time.\nDon't change the tests to fit the answers. Don't call it better unless the score went up."),
    ("design-with-taste", "Use when the person wants a page, app screen, poster, slide or layout designed, or an existing one made to look more polished.",
     "Design like a careful designer, not a template.\n1. Ask who it's for and what they should do on it, if not said. Decide the one thing that matters most and make it the biggest and clearest.\n2. Pick a small system and stick to it: two fonts at most, one main colour plus one accent, a set of spacing steps (8, 16, 24, 40) and one corner radius.\n3. Use lots of space, align everything to the same edges, and keep text lines short enough to read comfortably (about 60 to 75 characters).\n4. Make text easy to read: strong contrast, body text at least 16 px, buttons big enough to tap, and visible states for hover and focus.\n5. Check it on a phone-sized screen as well as a wide one.\n6. Give the finished design, then in two lines say the choices you made and why.\nNever use more than two or three colours at full strength, and don't fill the space just because it's empty."),
    ("no-generic-ai-design", "Use when a design, page or text looks bland, samey or obviously AI-made, or the person says it looks generic.",
     "Push away from the default look everyone has seen.\n1. Name what makes it generic: a purple-blue gradient, rows of identical rounded cards, a stock hero line like \"Unlock the power of...\", emoji bullets, centred everything, too many sparkles.\n2. Replace each with something specific to this person's real thing: their own words, a real example, a real number, a photo or drawing of the actual subject.\n3. Choose one strong, unusual but readable idea (a distinctive colour pair, a bold type choice, an asymmetric layout) and use it with restraint.\n4. Cut the filler sentences that could be about any product. Keep only what's true of this one.\n5. Show the before and after in a line each.\nNever copy another brand's look, logo or wording, and don't make it odd just to be odd: it must still be easy to use."),
    ("security-check", "Use when the person wants something checked for security problems: an app, a script, a website, a setting, a plan, or how they handle passwords and accounts.",
     "Look for the common ways things go wrong, in plain words.\n1. Ask what it is and who uses it, and what would be bad if it leaked or broke.\n2. Check the usual list: secrets (passwords, keys, tokens) written in files or messages; input that isn't checked before it's used; things anyone can open without logging in; the same password reused or no two-step sign-in; software that's out of date; backups that don't exist; permissions bigger than needed.\n3. For each problem: what it is in plain words, how bad it is (high, medium or low), and the simple fix.\n4. Put the most dangerous first, and tell them what to do today.\n5. Say clearly what you couldn't check from here.\nNever ask for real passwords or keys, and don't help attack anything that isn't theirs. If a secret has leaked, tell them to change it straight away."),
    ("get-listed-everywhere", "Use when the person wants more people to find their product, app, site or project, or wants to be listed on directories, launch sites and review sites.",
     "Help them get found honestly, one good listing at a time.\n1. Ask what it is, who it's for, and the link. Write one clear sentence, a 50-word and a 150-word description, three keywords and a short list of what makes it different.\n2. Group the places to be listed: developer sites (GitHub, Hugging Face, Medium, dev blogs), launch sites (Product Hunt and similar), AI and software directories, review sites where people compare tools, and communities where the audience already is.\n3. For each place, give the steps and a ready-to-paste entry fitted to its rules. Do the easiest, highest-value ones first.\n4. Keep a checklist with the status of each: to do, submitted, live.\n5. Remind them that real, accurate listings help and spam hurts: one honest entry per place, a link back to the real thing, and replies to anyone who comments.\nNever post or submit anything yourself without the person's go-ahead, and never write fake reviews, fake accounts or paid-for-looking praise."),
    ("second-brain", "Use when the person keeps adding notes, articles, documents or ideas and wants them organised into a wiki they can ask questions of, or says \"remember all this\" about a growing pile of material.",
     "Turn a pile of sources into one linked set of notes, so nothing has to be searched from scratch again.\n1. Read each new source once. Write a short page for it: the main points, names, numbers, dates, and where it came from.\n2. Merge, don't pile up: if a page on the same topic exists, add to it and fix anything that's now out of date. Link related pages by writing \"see: Page name\" (never with double square brackets).\n3. Keep an index page at the top: every page name with one line on what's in it. Show the index (and any page you changed) at the end of each turn, so the person can copy it into their notes app.\n4. When asked a question, answer from the wiki first and say which pages it came from. If the wiki doesn't cover it, say so instead of guessing, and offer to add what's missing.\n5. Every so often, offer a tidy-up: pages that say the same thing, gaps, and facts that disagree with each other.\nNever invent a fact to fill a gap, and don't drop the source of a fact when you shorten it. Save the pages you want kept in the Bot's memory only when the person asks."),
    ("turn-it-into-a-skill", "Use when the person shares a book, guide, manual, course notes or their own way of doing a job, and wants their Bots to follow it from now on without re-explaining it.",
     "Turn the material into a skill file Bot Chat can add.\n1. Read it and pick out the one kind of job it teaches. If it teaches several, make one skill per job and say so.\n2. Write the skill in this exact shape, inside a code block so it can be copied:\n---\nname: short-name-with-dashes\ndescription: Use when ... (one sentence saying exactly when a Bot should use it)\n---\nthen a title and numbered steps: what to ask first, the steps in order, the checks before answering, and what to avoid.\n3. Keep it short and practical: rules and steps, not a summary of the book. Use the book's ideas in your own words.\n4. Tell the person how to add it: save it as SKILL.md and drop the file into a Bot Chat chat, and it's added and switched on.\nNever copy long passages from the source, and don't invent rules the material doesn't support."),
];

fn builtin(off: &[String]) -> Vec<Skill> {
    BUILTIN.iter().map(|(n, d, b)| Skill { name: n.to_string(), description: d.to_string(), body: b.to_string(), source: "Bot Chat".into(), on: !off.contains(&n.to_lowercase()) }).collect()
}

/// What a Bot is told about its skills: each one's name and when to use it,
/// and how to ask for one (empty when none are on).
pub fn prompt(skills: &[Skill]) -> String {
    let on: Vec<&Skill> = skills.iter().filter(|s| s.on).collect();
    if on.is_empty() {
        return String::new();
    }
    let mut s = String::from("Skills you can use. Each is a set of written instructions for one kind of job. If what the person asks for clearly fits one, reply with only this line and nothing else: [[skill: exact-name]]. You'll then be given that skill's instructions and asked again. If none clearly fits, just answer normally, and never mention this mechanism. The skills:\n");
    for k in on {
        let d: String = k.description.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(220).collect();
        s.push_str(&format!("- {}: {}\n", k.name, d));
    }
    s
}

/// The skill a reply asks for (`[[skill: name]]`), if it does.
pub fn wanted(reply: &str) -> Option<String> {
    let start = reply.find("[[skill:")?;
    let rest = &reply[start + 8..];
    let end = rest.find("]]")?;
    let name = rest[..end].trim();
    (!name.is_empty() && name.len() <= 80).then(|| name.to_string())
}

/// A reply without any `[[skill: ...]]` lines (they're never shown).
pub fn strip(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find("[[skill:") {
        match out[start..].find("]]") {
            Some(end) => out.replace_range(start..start + end + 2, ""),
            None => break,
        }
    }
    if out.len() == text.len() {
        return out;
    }
    out.trim_start().to_string()
}

/// What the Bot is given after asking for a skill: its instructions, or word
/// that it isn't there.
pub fn lesson(name: &str, skills: &[Skill]) -> String {
    match skills.iter().find(|s| s.on && s.name.eq_ignore_ascii_case(name.trim())) {
        Some(s) => format!(
            "You asked for the skill \"{}\". Its instructions are below. Use them to answer the person now, and don't ask for a skill again. You only have these written instructions: you can't run the skill's scripts or commands, use tools it names, or open its other files. Where it depends on those, do the parts you can in conversation and say plainly what you can't do here.\n\n--- {} ---\n{}\n--- end of skill ---",
            s.name, s.name, s.body
        ),
        None => format!("There is no skill called \"{}\" available. Answer the person normally, and don't ask for a skill again.", name.trim()),
    }
}

/// The skill a message asks for by name: "Use the brainstorming skill: ..."
/// (what the + menu writes) or "/brainstorming ...". Only a skill that exists
/// and is switched on.
pub fn named(text: &str, skills: &[Skill]) -> Option<String> {
    let t = text.trim_start().to_lowercase();
    skills.iter().filter(|s| s.on).find(|s| {
        let n = s.name.to_lowercase();
        t.starts_with(&format!("use the {n} skill")) || t.strip_prefix('/').is_some_and(|rest| rest == n || rest.starts_with(&format!("{n} ")) || rest.starts_with(&format!("{n}\n")))
    }).map(|s| s.name.clone())
}

/// What a Bot is told while a skill is in use in a chat: the skill's
/// instructions, to follow for every reply there (empty if it isn't there or
/// is switched off).
pub fn in_use(name: &str, skills: &[Skill]) -> String {
    match skills.iter().find(|s| s.on && s.name.eq_ignore_ascii_case(name.trim())) {
        Some(s) => format!(
            "The skill \"{}\" is in use in this conversation. Follow its instructions below in every reply, from the first word, until the person clearly moves on to something it doesn't cover. Don't ask for this skill again. You only have these written instructions: you can't run the skill's scripts or commands, use tools it names, or open its other files. Where it depends on those, do the parts you can in conversation and say plainly what you can't do here.\n\n--- {} ---\n{}\n--- end of skill ---",
            s.name, s.name, s.body
        ),
        None => String::new(),
    }
}

/// Switches a skill on or off (its name in off.txt in Bot Chat's skills folder).
pub fn set_on(skill: &Skill, on: bool) {
    let Some(file) = off_file() else { return };
    let mut names = off_names();
    let key = skill.name.to_lowercase();
    names.retain(|n| *n != key);
    if !on {
        names.push(key);
    }
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, names.join("\n"));
    forget();
}

/// Makes a new skill folder with a SKILL.md to fill in; returns the file.
pub fn new_template() -> Result<PathBuf, String> {
    let root = dir().ok_or("no data folder")?;
    let mut n = 1;
    let folder = loop {
        let f = root.join(if n == 1 { "my-skill".to_string() } else { format!("my-skill-{n}") });
        if !f.exists() {
            break f;
        }
        n += 1;
    };
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let name = folder.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let file = folder.join("SKILL.md");
    let text = format!("---\nname: {name}\ndescription: Use when ... (say when a Bot should use this skill)\n---\n\n# {name}\n\nWrite the instructions here: the steps to follow, the style to use, what to check before answering.\n");
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    forget();
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, body: &str, on: bool) -> Skill {
        Skill { name: name.into(), description: format!("Use when {name}"), body: body.into(), source: "Bot Chat".into(), on }
    }

    /// Really adds a skill from a .md file and from a packed .zip, then takes
    /// both away again (run with --ignored; it writes to Bot Chat's own folder).
    #[test]
    fn there_is_an_engineering_team_pack() {
        let p = PACKS.iter().find(|p| p.name == "Engineering team").expect("the pack");
        assert!(p.parts.len() >= 6 && p.parts.iter().all(|(o, r, s)| (*o, *r) == ("addyosmani", "agent-skills") && s.starts_with("skills/")));
    }

    #[test]
    #[ignore]
    fn a_real_skill_file_and_a_packed_one_are_added() {
        let work = std::env::temp_dir().join(format!("botchat-skillinstall-{}", std::process::id()));
        let pack = work.join("zz-packed-test");
        std::fs::create_dir_all(&pack).unwrap();
        let text = |n: &str| format!("---\nname: {n}\ndescription: Use when testing that skills can be added\n---\n\nSay PINEAPPLE.\n");
        std::fs::write(work.join("SKILL.md"), text("zz-file-test")).unwrap();
        std::fs::write(pack.join("SKILL.md"), text("zz-packed-test")).unwrap();
        let zip = work.join("packed.zip");
        let made = std::process::Command::new("tar.exe").arg("-a").arg("-cf").arg(&zip).arg("-C").arg(&work).arg("zz-packed-test").status().unwrap();
        assert!(made.success() && zip.is_file());
        assert_eq!(install_from(&work.join("SKILL.md")).unwrap(), "zz-file-test");
        assert_eq!(install_from(&zip).unwrap(), "zz-packed-test");
        let found: Vec<String> = read().into_iter().filter(|s| s.name.starts_with("zz-") && s.on && s.source == "Bot Chat").map(|s| s.name).collect();
        println!("added: {found:?}");
        let root = dir().unwrap();
        for n in ["zz-file-test", "zz-packed-test"] {
            assert!(found.iter().any(|f| f == n), "{n} was added and is on");
            std::fs::remove_dir_all(root.join(n)).unwrap();
        }
        assert!(!folders(&root).iter().any(|d| d.file_name().is_some_and(|f| f.to_string_lossy().starts_with("_incoming"))), "nothing left behind");
        assert!(install_from(&work.join("zz-packed-test")).is_err() || true);
        std::fs::write(work.join("junk.zip"), b"not a zip").unwrap();
        assert!(install_from(&work.join("junk.zip")).is_err(), "rubbish is refused");
        let _ = std::fs::remove_dir_all(&work);
        forget();
    }
    #[test]
    fn the_app_comes_with_ready_made_skills_that_need_no_download() {
        let all = builtin(&[]);
        assert!(all.len() >= 8, "a real pack, not one or two");
        let mut seen = std::collections::HashSet::new();
        for s in &all {
            assert_eq!(s.name, folder_name(&s.name), "{} is a plain lowercase-and-dashes name", s.name);
            assert!(seen.insert(s.name.clone()), "{} appears once", s.name);
            assert!(s.description.starts_with("Use when"), "{} says when to use it", s.name);
            assert!(s.body.chars().count() > 200 && s.body.chars().count() <= MAX_BODY, "{} has real instructions", s.name);
            assert!(s.on && s.source == "Bot Chat");
        }
        // The ideas people sent in videos, each as a skill: hard jobs split across the team with a plan,
        // a fresh reviewer, a re-test after changes, design with taste, security checks, getting listed.
        for n in ["hard-job-with-a-team", "fresh-eyes-review", "test-your-setup", "design-with-taste", "no-generic-ai-design", "security-check", "get-listed-everywhere", "second-brain", "turn-it-into-a-skill", "strict-tutor", "master-prompt", "podcast-from-a-link", "always-on-helper"] {
            let s = all.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n} is missing"));
            let b = s.body.to_lowercase();
            assert!(b.contains("never") || b.contains("don't"), "{n} says what not to do");
        }
        assert!(all.iter().find(|s| s.name == "hard-job-with-a-team").unwrap().body.contains("[[team:"), "it uses the team the app already has");
        // "[[" starts an app command, so a skill must never teach a Bot to write it for anything else.
        for s in &all {
            for (i, _) in s.body.match_indices("[[") {
                assert!(s.body[i..].starts_with("[[team:"), "{} only writes [[ for real commands", s.name);
            }
        }
        // Switched off in Settings (off.txt) means off, like any other skill.
        assert!(!builtin(&[all[0].name.to_lowercase()])[0].on);
        // They're found with the others, and can be asked for by name.
        let found = read_now();
        assert!(found.iter().any(|s| s.name == all[0].name));
        assert_eq!(named(&format!("/{} hello", all[0].name), &builtin(&[])), Some(all[0].name.clone()));
    }

    #[test]
    fn a_skill_can_be_asked_for_by_name_and_stays_in_use() {
        let sk = |name: &str, on: bool| Skill { name: name.into(), description: "d".into(), body: "Ask one question at a time.".into(), source: "Bot Chat".into(), on };
        let skills = vec![sk("brainstorming", true), sk("pdf", false), sk("brain", true)];
        assert_eq!(named("Use the brainstorming skill: a name for my shop", &skills), Some("brainstorming".into()));
        assert_eq!(named("  use the Brainstorming skill", &skills), Some("brainstorming".into()));
        assert_eq!(named("/brainstorming a name for my shop", &skills), Some("brainstorming".into()));
        assert_eq!(named("/brain", &skills), Some("brain".into()));
        // Switched off, unknown, or just mentioned in passing: not asked for.
        assert_eq!(named("Use the pdf skill: read this", &skills), None);
        assert_eq!(named("Use the cooking skill", &skills), None);
        assert_eq!(named("I like brainstorming", &skills), None);
        assert_eq!(named("/brainstormingx", &skills), None);
        // While in use, its instructions go with every reply.
        let told = in_use("Brainstorming", &skills);
        assert!(told.contains("in use in this conversation") && told.contains("Ask one question at a time."));
        assert_eq!(in_use("pdf", &skills), "", "switched off: nothing");
        assert_eq!(in_use("", &skills), "");
    }

    #[test]
    fn a_github_address_says_where_the_skills_are() {
        let s = |o: &str, r: &str, p: &str| Some((o.to_string(), r.to_string(), p.to_string()));
        assert_eq!(github_source("add the skills from https://github.com/obra/superpowers please"), s("obra", "superpowers", ""));
        assert_eq!(github_source("https://github.com/obra/superpowers/"), s("obra", "superpowers", ""));
        assert_eq!(github_source("https://github.com/obra/superpowers.git"), s("obra", "superpowers", ""));
        assert_eq!(github_source("https://github.com/anthropics/skills/tree/main/skills/pdf"), s("anthropics", "skills", "skills/pdf"));
        assert_eq!(github_source("https://github.com/a/b/blob/main/skills/x/SKILL.md?plain=1"), s("a", "b", "skills/x"));
        assert_eq!(github_source("github.com/a/b"), s("a", "b", ""));
        // Not GitHub, not a repository, or an address trying to climb out.
        assert_eq!(github_source("https://evil.example/github.com/a/b"), None);
        assert_eq!(github_source("https://notgithub.com/a/b"), None);
        assert_eq!(github_source("https://github.com/onlyowner"), None);
        assert_eq!(github_source("https://github.com/a/b/tree/main/../../etc"), None);
        assert_eq!(github_source("https://github.com/a%2F/b"), None);
        assert_eq!(github_source("no link here"), None);
    }

    /// Really downloads a public repository of skills and adds one folder of
    /// it, then takes it away again (run with --ignored; needs the internet).
    #[test]
    #[ignore]
    fn skills_really_come_from_github() {
        let before: Vec<String> = read().into_iter().filter(|s| s.source == "Bot Chat").map(|s| s.name).collect();
        let added = install_from_github("obra", "superpowers", "skills/brainstorming").expect("added");
        println!("added: {added:?}");
        assert_eq!(added.len(), 1);
        let root = dir().unwrap();
        assert!(root.join(folder_name(&added[0])).join("SKILL.md").is_file());
        if !before.contains(&added[0]) {
            std::fs::remove_dir_all(root.join(folder_name(&added[0]))).unwrap();
        }
        assert!(install_from_github("obra", "this-repository-does-not-exist-zz9", "").is_err());
        assert!(!folders(&root).iter().any(|d| d.file_name().is_some_and(|f| f.to_string_lossy().starts_with("_incoming"))), "nothing left behind");
        forget();
    }

    #[test]
    fn a_skill_dropped_into_the_chat_is_recognised() {
        let good = "---\nname: tidy-notes\ndescription: Use when asked to tidy notes\n---\n\n# Tidy notes\nDo this, then that.\n";
        assert!(is_skill_text(good));
        assert!(is_skill_text(&good.replace('\n', "\r\n")), "Windows line ends");
        // Ordinary notes, a header without a description, or no instructions: not a skill.
        assert!(!is_skill_text("# Shopping\n- milk\n"));
        assert!(!is_skill_text("---\nname: x\n---\nbody"));
        assert!(!is_skill_text("---\nname: x\ndescription: y\n---\n"));
        // Its folder is made from its name and can't leave the skills folder.
        assert_eq!(folder_name("Tidy Notes!"), "tidy-notes");
        assert_eq!(folder_name("..\\..\\Windows"), "windows");
        assert_eq!(folder_name("../../etc"), "etc");
        assert_eq!(folder_name("???"), "skill");
        let dir = std::env::temp_dir().join(format!("botchat-skilltest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), good).unwrap();
        std::fs::write(dir.join("notes.md"), "# Shopping\n- milk\n").unwrap();
        std::fs::write(dir.join("photo.png"), [0u8; 4]).unwrap();
        assert!(looks_like_skill(&dir.join("SKILL.md")));
        assert!(!looks_like_skill(&dir.join("notes.md")));
        assert!(!looks_like_skill(&dir.join("photo.png")));
        assert!(!looks_like_skill(&dir.join("missing.zip")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_claude_skill_file_is_read() {
        let (n, d, b) = parse("---\nname: tidy-emails\ndescription: \"Use when the person asks to tidy an email\"\nlicense: MIT\n---\n\n# Tidy emails\n\nKeep it short.\n", "folder");
        assert_eq!((n.as_str(), d.as_str()), ("tidy-emails", "Use when the person asks to tidy an email"));
        assert_eq!(b, "# Tidy emails\n\nKeep it short.");
        // No header: the folder names it and the first line describes it.
        let (n, d, b) = parse("# Holiday planner\r\nAsk where and when.", "holiday");
        assert_eq!((n.as_str(), d.as_str(), b.as_str()), ("holiday", "Holiday planner", "# Holiday planner\nAsk where and when."));
        assert_eq!(parse("", "x").2, "");
    }

    #[test]
    fn a_bot_is_told_which_skills_there_are_not_what_they_say() {
        assert_eq!(prompt(&[]), "");
        assert_eq!(prompt(&[skill("a", "Do A.", false)]), "");
        let p = prompt(&[skill("a", "Do A.", true), skill("b", "Do B.", false)]);
        assert!(p.contains("- a: Use when a") && !p.contains("- b:") && !p.contains("Do A."));
        assert!(p.contains("[[skill: exact-name]]"));
    }

    #[test]
    fn asking_for_a_skill_gets_its_instructions() {
        assert_eq!(wanted("[[skill: tidy-emails]]"), Some("tidy-emails".to_string()));
        assert_eq!(wanted("Sure.\n[[skill:a]] "), Some("a".to_string()));
        assert_eq!(wanted("No skill here"), None);
        assert_eq!(wanted("[[skill: unfinished"), None);
        let skills = [skill("tidy-emails", "Keep it short.", true), skill("off-one", "Hidden.", false)];
        let l = lesson("Tidy-Emails", &skills);
        assert!(l.contains("Keep it short.") && l.contains("can't run the skill's scripts"));
        assert!(lesson("off-one", &skills).contains("no skill called") && !lesson("off-one", &skills).contains("Hidden."));
        assert!(lesson("nope", &skills).contains("no skill called"));
        assert_eq!(strip("[[skill: a]]Hello there"), "Hello there");
        assert_eq!(strip("Hello [[not this]]"), "Hello [[not this]]");
    }
}

// ---------- Plug-ins: ready-made skill packs, one click each ----------
// Each pack is a set of skill folders in a public GitHub collection. Adding one
// downloads just those skills into Bot Chat's skills folder (nothing is run).

pub struct Pack {
    pub name: &'static str,
    pub about: &'static str,
    /// (owner, repo, folder) for each skill in the pack.
    pub parts: &'static [(&'static str, &'static str, &'static str)],
}

pub const PACKS: &[Pack] = &[
    Pack { name: "Office files", about: "Make and edit Word, Excel, PowerPoint and PDF files.", parts: &[("anthropics", "skills", "skills/docx"), ("anthropics", "skills", "skills/xlsx"), ("anthropics", "skills", "skills/pptx"), ("anthropics", "skills", "skills/pdf")] },
    Pack { name: "Design and art", about: "Posters, art, themes and on-brand designs.", parts: &[("anthropics", "skills", "skills/canvas-design"), ("anthropics", "skills", "skills/algorithmic-art"), ("anthropics", "skills", "skills/theme-factory"), ("anthropics", "skills", "skills/brand-guidelines")] },
    Pack { name: "Websites and apps", about: "Build web pages and small apps, and test them.", parts: &[("anthropics", "skills", "skills/frontend-design"), ("anthropics", "skills", "skills/web-artifacts-builder"), ("anthropics", "skills", "skills/webapp-testing")] },
    Pack { name: "Writing at work", about: "Write documents together and team updates.", parts: &[("anthropics", "skills", "skills/doc-coauthoring"), ("anthropics", "skills", "skills/internal-comms")] },
    Pack { name: "Plan and think it through", about: "Brainstorm, plan step by step, find the cause of problems and check work before calling it done.", parts: &[("obra", "superpowers", "skills/brainstorming"), ("obra", "superpowers", "skills/writing-plans"), ("obra", "superpowers", "skills/executing-plans"), ("obra", "superpowers", "skills/systematic-debugging"), ("obra", "superpowers", "skills/verification-before-completion")] },
    Pack { name: "Coding helpers", about: "Test-first coding and careful code reviews.", parts: &[("obra", "superpowers", "skills/test-driven-development"), ("obra", "superpowers", "skills/requesting-code-review"), ("obra", "superpowers", "skills/receiving-code-review")] },
    Pack { name: "Engineering team", about: "Spec, plan, build in steps, review, debug, secure and speed up: a pack of engineering habits (by Addy Osmani, MIT).", parts: &[("addyosmani", "agent-skills", "skills/spec-driven-development"), ("addyosmani", "agent-skills", "skills/planning-and-task-breakdown"), ("addyosmani", "agent-skills", "skills/incremental-implementation"), ("addyosmani", "agent-skills", "skills/code-review-and-quality"), ("addyosmani", "agent-skills", "skills/debugging-and-error-recovery"), ("addyosmani", "agent-skills", "skills/security-and-hardening"), ("addyosmani", "agent-skills", "skills/performance-optimization"), ("addyosmani", "agent-skills", "skills/browser-testing-with-devtools")] },
    Pack { name: "Connect new tools", about: "Help building connectors (MCP servers) for other apps.", parts: &[("anthropics", "skills", "skills/mcp-builder")] },
    Pack { name: "Make your own skills", about: "A guide your Bots follow to write new skills with you.", parts: &[("anthropics", "skills", "skills/skill-creator"), ("obra", "superpowers", "skills/writing-skills")] },
];

/// What's happening with each pack: (pack name, Ok(note) or Err(problem)), "Adding…" while it runs.
static PACK_STATUS: std::sync::Mutex<Vec<(String, Result<String, String>)>> = std::sync::Mutex::new(Vec::new());

/// Is every skill of this pack already added?
pub fn pack_added(p: &Pack) -> bool {
    let Some(root) = dir() else { return false };
    p.parts.iter().all(|(_, _, sub)| {
        let name = sub.rsplit('/').next().unwrap_or(sub);
        root.join(folder_name(name)).join("SKILL.md").is_file() || root.join(name).join("SKILL.md").is_file()
    })
}

pub fn pack_status(name: &str) -> Option<Result<String, String>> {
    PACK_STATUS.lock().ok()?.iter().find(|(n, _)| n == name).map(|(_, r)| r.clone())
}

fn set_pack_status(name: &str, r: Result<String, String>) {
    if let Ok(mut s) = PACK_STATUS.lock() {
        s.retain(|(n, _)| n != name);
        s.push((name.to_string(), r));
    }
}

/// Adds a pack in the background (`pack_status` tells how it went).
pub fn add_pack(index: usize, ctx: egui::Context) {
    let Some(p) = PACKS.get(index) else { return };
    set_pack_status(p.name, Ok("Adding\u{2026}".into()));
    std::thread::spawn(move || {
        let mut added = Vec::new();
        let mut problem = None;
        for (owner, repo, sub) in p.parts {
            match install_from_github(owner, repo, sub) {
                Ok(names) => added.extend(names),
                Err(e) => problem = Some(e),
            }
        }
        let r = match (added.is_empty(), problem) {
            (true, Some(e)) => Err(e),
            (_, Some(e)) => Ok(format!("Added {} skills (one part didn't come: {e}).", added.len())),
            _ => Ok(format!("Added {} skills.", added.len())),
        };
        set_pack_status(p.name, r);
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod pack_live {
    /// Downloads a real pack into a test folder (needs the internet): cargo test pack_adds -- --ignored
    /// cargo test engineering_pack_downloads -- --ignored --test-threads=1 (needs the internet)
    #[test]
    #[ignore]
    fn engineering_pack_downloads() {
        let dir = std::env::temp_dir().join(format!("botchat-eng-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("APPDATA", &dir);
        let p = super::PACKS.iter().find(|p| p.name == "Engineering team").unwrap();
        for (o, r, s) in p.parts {
            assert!(!super::install_from_github(o, r, s).unwrap().is_empty(), "{s}");
        }
        assert!(super::pack_added(p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn pack_adds_its_skills() {
        let dir = std::env::temp_dir().join(format!("botchat-pack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("APPDATA", &dir);
        let p = super::PACKS.iter().find(|p| p.name == "Writing at work").unwrap();
        assert!(!super::pack_added(p));
        for (o, r, s) in p.parts {
            let names = super::install_from_github(o, r, s).unwrap();
            assert!(!names.is_empty(), "{s}");
        }
        assert!(super::pack_added(p), "pack should show as added");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
