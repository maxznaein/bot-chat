//! The team: every Bot has a role (its title), and the primary Bot is the
//! manager. The person talks to the manager; when a job suits a teammate the
//! manager writes `[[team: George | the job]]`, the teammates do their jobs
//! at the same time (each as itself: its own role, memory, AI and Google),
//! and the manager is given their answers to put together for the person.
//! Each job and its answer is also kept in that teammate's own chat.

use crate::model::Account;
use crate::reply::Persona;

/// A teammate the manager can hand a job to.
#[derive(Clone, Debug)]
pub struct Mate {
    pub id: u64,
    pub name: String,
    /// Its role ("Researcher: finds things out ..."), from its title and what it's for.
    pub role: String,
    pub persona: Persona,
    /// How it answers (its own AI); it has no team of its own.
    pub account: Account,
}

/// A job a teammate finished (or couldn't).
#[derive(Clone, Debug)]
pub struct Done {
    pub mate_id: u64,
    /// Who gave the job.
    pub by: String,
    pub name: String,
    pub job: String,
    pub answer: Result<String, String>,
}

pub const MARK: &str = "[[team";
/// At most this many jobs from one reply.
const MAX_JOBS: usize = 8;

/// The AI a teammate does its job on: Gemini when "Helpers use Gemini" is on and a key is saved,
/// so a stronger lead can hand many jobs to cheaper helpers. "" = the account's usual AI.
pub fn helper_provider(on_gemini: bool, gemini_key: &str) -> &'static str {
    if on_gemini && !gemini_key.trim().is_empty() {
        crate::reply::GEMINI
    } else {
        ""
    }
}
const MAX_JOB_CHARS: usize = 2000;

/// The role line for a Bot: "Researcher: finds things out", or just one of them.
pub fn role_of(title: &str, about: &str) -> String {
    match (title.trim(), about.trim()) {
        ("", "") => String::new(),
        (t, "") => t.to_string(),
        ("", a) => a.to_string(),
        (t, a) => format!("{t}: {a}"),
    }
}

/// What a Bot is told about its team: the manager (`leads`) hands out the
/// work; any other Bot can still ask a teammate for help with part of a job.
pub fn prompt(mates: &[Mate], leads: bool) -> String {
    let mut s = String::from(if leads {
        "You are the manager of the person's team of Bots. The person talks to you; your team works for you behind the scenes. Your team:\n"
    } else {
        "You are one of the person's team of Bots, each with its own job. You can call on a teammate when part of a job is theirs rather than yours. Your teammates:\n"
    });
    for m in mates {
        let role = if m.role.is_empty() { "general helper (no role given yet)" } else { m.role.as_str() };
        s.push_str(&format!("- {}: {}\n", m.name, role));
    }
    s.push_str("When a job, or part of one, fits a teammate's role better than yours, hand it over by writing a line in exactly this form: [[team: Name | the job, with everything they need to know]]. Give several teammates jobs at once with one line each, and write nothing after those lines. The app has them do the work and then gives you their answers. Their answers are already shown to the person in the chat as their own messages, so don't repeat them: add only what pulls it together (a sentence or two, or the next step). If the person @mentions a teammate by name (like @George), pass that request to them with a [[team]] line and then say very little yourself. Answer quick, simple things yourself without asking anyone, and never claim a teammate did something they didn't.");
    if !leads {
        s.push_str(" When you get stuck on part of a job (you can't find something, a lookup didn't give what you need, or it's outside what you're good at), don't guess, give up or switch to something else: hand that part to the teammate whose field it is, with exactly what you need back, then carry on with your own part using their answer. For example, a tutor who can't find the right school pages asks the school-work teammate to find them; a notes maker who needs facts checked asks the researcher. Stay on what the person actually asked for while you wait.");
    }
    s
}

/// What the manager is told on a voice call (typed-style job lines).
pub fn call_prompt(mates: &[Mate], leads: bool) -> String {
    format!("{}\n\nYou are on a voice call, so when you hand out a job, first say one short sentence (for example \"I'll get George on that.\"), then write the job line or lines. Once you hear back, tell the person what your team found in a few spoken sentences.", prompt(mates, leads))
}

/// What the manager is told on a real-time call, where it hands out jobs with
/// the ask_team tool instead of job lines.
pub fn realtime_prompt(mates: &[Mate], leads: bool) -> String {
    let mut s = String::from(if leads { "\n\nYou manage the person's team of Bots; they do work for you behind the scenes. Your team:\n" } else { "\n\nYou are one of the person's team of Bots, each with its own job, and you can call on a teammate. Your teammates:\n" });
    for m in mates {
        s.push_str(&format!("- {}: {}\n", m.name, if m.role.is_empty() { "general helper" } else { m.role.as_str() }));
    }
    s.push_str("When a job fits a teammate's role better than yours (research, writing, email, calendar, files), first say one short sentence such as \"I'll get George on that\", then use the ask_team tool with their name and the job, with everything they need to know. Use it once per teammate. When the answers come back, tell the person what your team found in a few spoken sentences, saying who did what. Answer quick, simple things yourself, and never hand a teammate a quick lookup: what homework is due, the timetable, the weather, or a quick check of the email or calendar. A teammate takes minutes and the call would end first, so use look_up (or the notes below) and answer in seconds. When the person wants to plan something with a teammate themselves, say a short line and use the add_to_call tool to bring them onto the call.");
    s
}

/// The ask_team tool for a real-time call.
pub fn realtime_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "name": "ask_team",
        "description": "Hand a job to one of your teammates. They do it and you get their answer back.",
        "parameters": {
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "The teammate's name" },
                "job": { "type": "string", "description": "The job, with everything they need to know" }
            },
            "required": ["name", "job"]
        }
    })
}

/// The add_to_call tool for a real-time call: brings a teammate onto the call.
pub fn add_to_call_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "name": "add_to_call",
        "description": "Bring a teammate onto this call so the person can plan something with them. Say a short line first, like \"I'll bring George in.\"",
        "parameters": { "type": "object", "properties": { "name": { "type": "string", "description": "The teammate's name" } }, "required": ["name"] }
    })
}

/// Jobs finished during calls, waiting to be kept in the teammates' chats.
static KEPT: std::sync::Mutex<Vec<Done>> = std::sync::Mutex::new(Vec::new());

/// Puts finished jobs aside for the window to keep in the teammates' chats.
pub fn keep(done: Vec<Done>) {
    if let Ok(mut k) = KEPT.lock() {
        k.extend(done);
    }
}

/// The jobs put aside since last asked.
pub fn kept() -> Vec<Done> {
    KEPT.lock().map(|mut k| std::mem::take(&mut *k)).unwrap_or_default()
}

/// The jobs a reply hands out, as (teammate's name, job).
pub fn wanted(reply: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = reply;
    while let Some(i) = rest.find(MARK) {
        let after = &rest[i + MARK.len()..];
        let Some(end) = after.find("]]") else { break };
        let inner = after[..end].trim_start();
        rest = &after[end + 2..];
        let Some((name, job)) = inner.strip_prefix(':').and_then(|x| x.split_once('|')) else { continue };
        let (name, job) = (name.trim(), job.trim());
        if !name.is_empty() && !job.is_empty() && out.len() < MAX_JOBS {
            out.push((name.chars().take(40).collect(), job.chars().take(MAX_JOB_CHARS).collect()));
        }
    }
    out
}

/// A reply without its job lines (and without one that has only begun).
pub fn strip(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(MARK) {
        out.push_str(&rest[..i]);
        match rest[i..].find("]]") {
            Some(end) => rest = &rest[i + end + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    if out.len() == text.len() {
        return text.to_string();
    }
    out.trim().to_string()
}

/// A Bot's own instructions with its current task added.
pub fn with_task(instructions: &str, task: &str, state: &str) -> String {
    let task = task.trim();
    if task.is_empty() {
        return instructions.to_string();
    }
    let now = match state {
        "done" => "Your latest task (done)",
        "stuck" => "Your latest task (you couldn't finish it)",
        "working" => "Your task right now",
        _ => "Your task (set by the person)",
    };
    let own = instructions.trim();
    if own.is_empty() { format!("{now}: {task}") } else { format!("{own}\n\n{now}: {task}") }
}

/// How a Bot's task is shown under its name ("Working on: find flights").
pub fn task_label(task: &str, state: &str) -> String {
    let task = task.trim();
    if task.is_empty() {
        return String::new();
    }
    let head = match state {
        "working" => "Working on",
        "done" => "Done",
        "stuck" => "Stuck on",
        _ => "Task",
    };
    format!("{head}: {task}")
}

/// A job as a Bot's current task: one line, up to 120 characters.
pub fn task_line(job: &str) -> String {
    let one = job.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= 120 {
        return one;
    }
    format!("{}\u{2026}", one.chars().take(119).collect::<String>().trim_end())
}

/// The teammate with this name (any case; "Rick" finds "rick").
pub fn find<'a>(mates: &'a [Mate], name: &str) -> Option<&'a Mate> {
    let n = name.trim().trim_start_matches('@').to_lowercase();
    mates.iter().find(|m| m.name.to_lowercase() == n).or_else(|| mates.iter().find(|m| m.name.to_lowercase().split_whitespace().next() == n.split_whitespace().next() && !n.is_empty()))
}

/// What a teammate is asked: the job, from the manager.
pub fn job_text(manager: &str, job: &str) -> String {
    format!("{manager}, on your team, has given you this job:\n\n{job}\n\nDo it now and reply with the result for {manager} to pass on to the person: complete, but no longer than it needs to be. Do the job yourself; only hand part of it to a teammate if it really is their job. If you need something you weren't given, say exactly what.")
}

/// Has the teammates do their jobs at the same time (`work` asks one teammate
/// and waits for its answer). Returns what the manager is told, and each job done.
pub fn run(jobs: &[(String, String)], mates: &[Mate], manager: &str, work: impl Fn(&Mate, &str) -> Result<String, String> + Sync) -> (String, Vec<Done>) {
    let mut done = Vec::new();
    let mut unknown = Vec::new();
    std::thread::scope(|s| {
        let mut running = Vec::new();
        for (name, job) in jobs {
            match find(mates, name) {
                Some(m) => {
                    let work = &work;
                    let ask = job_text(manager, job);
                    running.push((m, job.clone(), s.spawn(move || work(m, &ask))));
                }
                None => unknown.push(name.clone()),
            }
        }
        for (m, job, h) in running {
            let answer = h.join().unwrap_or_else(|_| Err("stopped unexpectedly".into()));
            done.push(Done { mate_id: m.id, by: manager.to_string(), name: m.name.clone(), job, answer });
        }
    });
    let mut told = String::from("Your team has done the jobs you gave them. These are their real answers (the person hasn't seen them): put them together for the person now, saying who did what, and don't hand out the same jobs again. Your reply is the only thing the person will see: nothing you wrote or looked up before this has been shown to them. So go back to their message and answer every part of it in this one reply, in the order they asked: the parts you answered or looked up yourself as well as the parts your team did. Leaving a part out is the worst mistake you can make here.\n");
    for d in &done {
        let role = mates.iter().find(|m| m.id == d.mate_id).map(|m| m.role.clone()).unwrap_or_default();
        let who = if role.is_empty() { d.name.clone() } else { format!("{} ({})", d.name, role.split(':').next().unwrap_or("").trim()) };
        match &d.answer {
            Ok(a) => told.push_str(&format!("\n### {who} was asked: {}\n{}\n", d.job, a.trim())),
            Err(e) => told.push_str(&format!("\n### {who} was asked: {}\nThey couldn't do it: {}\n", d.job, e)),
        }
    }
    for n in unknown {
        told.push_str(&format!("\nThere is no teammate called {n}; do that part yourself.\n"));
    }
    (told, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mate(id: u64, name: &str, role: &str) -> Mate {
        let persona = Persona { name: name.into(), title: String::new(), about: String::new(), memory: String::new(), language: String::new(), instructions: String::new() };
        Mate { id, name: name.into(), role: role.into(), persona, account: Account::default() }
    }

    #[test]
    fn a_big_job_can_go_to_a_swarm_of_helpers_on_gemini() {
        assert!(MAX_JOBS >= 8, "a swarm, not a handful");
        assert_eq!(helper_provider(true, "key"), crate::reply::GEMINI);
        assert_eq!(helper_provider(true, "  "), "", "no Gemini key: the usual AI");
        assert_eq!(helper_provider(false, "key"), "", "only when switched on");
        assert!(!crate::model::Settings::default().team_on_gemini);
    }

    #[test]
    fn the_manager_hands_out_jobs_with_one_line_each() {
        let r = "On it, I'll get the team going.\n[[team: George | Find the three cheapest flights to Rome in May]]\n[[team:rick|Draft a polite email to the landlord]]";
        assert_eq!(wanted(r), vec![("George".to_string(), "Find the three cheapest flights to Rome in May".to_string()), ("rick".to_string(), "Draft a polite email to the landlord".to_string())]);
        assert_eq!(strip(r), "On it, I'll get the team going.");
        // Not a job: no name, no job, or still being written.
        assert!(wanted("[[team: | x]] [[team: George]] [[team: Oore | half").is_empty());
        assert_eq!(strip("Sure. [[team: Oore | half"), "Sure.");
        assert_eq!(strip("Nothing to hand out."), "Nothing to hand out.");
        let many = (0..9).map(|i| format!("[[team: A | job {i}]]")).collect::<String>();
        assert_eq!(wanted(&many).len(), MAX_JOBS);
    }

    #[test]
    fn teammates_work_at_once_and_the_manager_hears_back() {
        let mates = vec![mate(5, "George", "Researcher: finds things out"), mate(3, "rick", "Writer: writes emails")];
        assert_eq!(find(&mates, "Rick").map(|m| m.id), Some(3));
        assert_eq!(find(&mates, "@george").map(|m| m.id), Some(5));
        let jobs = vec![("George".to_string(), "Look up X".to_string()), ("Rick".to_string(), "Write Y".to_string()), ("Zed".to_string(), "Z".to_string())];
        let t = std::time::Instant::now();
        let (told, done) = run(&jobs, &mates, "Dottie", |m, ask| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(ask.contains("Dottie, on your team, has given you this job") && ask.contains(if m.id == 5 { "Look up X" } else { "Write Y" }));
            if m.id == 3 { Err("no key".into()) } else { Ok(format!("{} did it", m.name)) }
        });
        // Both at the same time, not one after the other.
        assert!(t.elapsed().as_millis() < 550, "{:?}", t.elapsed());
        assert_eq!(done.len(), 2);
        assert!(done.iter().all(|d| d.by == "Dottie"));
        assert_eq!(task_line("Find\n  the  flights"), "Find the flights");
        assert_eq!(task_line(&"a".repeat(200)).chars().count(), 120);
        assert!(told.contains("### George (Researcher) was asked: Look up X\nGeorge did it"));
        assert!(told.contains("### rick (Writer) was asked: Write Y\nThey couldn't do it: no key"));
        assert!(told.contains("no teammate called Zed"));
    }

    #[test]
    fn the_manager_is_told_who_does_what() {
        let p = prompt(&[mate(5, "George", "Researcher: finds things out"), mate(7, "Oore", "")], true);
        assert!(p.starts_with("You are the manager"));
        assert!(prompt(&[mate(5, "George", "")], false).starts_with("You are one of the person's team"));
        assert!(p.contains("- George: Researcher: finds things out") && p.contains("- Oore: general helper") && p.contains("[[team: Name |"));
        assert_eq!(role_of(" Writer ", ""), "Writer");
        assert_eq!(role_of("Writer", "writes emails"), "Writer: writes emails");
        assert_eq!(role_of("", ""), "");
        assert_eq!(with_task("Be brief.", "Find flights", "working"), "Be brief.\n\nYour task right now: Find flights");
        assert_eq!(with_task("", "Plan May", ""), "Your task (set by the person): Plan May");
        assert_eq!(with_task("Be brief.", " ", "done"), "Be brief.");
        assert_eq!(task_label("Find flights", "working"), "Working on: Find flights");
        assert_eq!(task_label("Plan May", ""), "Task: Plan May");
        assert_eq!(task_label("", "done"), "");
    }
}
