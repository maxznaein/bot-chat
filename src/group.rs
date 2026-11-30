//! Group calls: you call one Bot (usually Dottie) and bring others onto the
//! call ("add George", "get Tess on the call", or the call's Add button).
//! Each turn is answered by the Bot you speak to by name, otherwise by
//! whoever spoke last, each in its own voice. "George, you can go" (or
//! "remove George") takes them off again.

use std::time::{Duration, Instant};

/// Who is on a call besides the Bot you called.
#[derive(Clone, Debug)]
pub struct Group {
    pub guests: Vec<u64>,
    /// Who answered last (they answer again unless you name someone else).
    pub last: u64,
    /// When something last happened on the call.
    pub at: Instant,
}

/// A call quiet for this long has ended; its guests have gone.
pub const QUIET: Duration = Duration::from_secs(15 * 60);

/// The most Bots on a call with you, besides the one you called.
pub const MAX_GUESTS: usize = 4;

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Where a Bot's name is said in these words (a name of several words must
/// be said whole; "rick's" counts as "rick").
fn named_at(w: &[String], name: &str) -> Option<usize> {
    let n = words(name);
    if n.is_empty() || n.len() > w.len() {
        return None;
    }
    (0..=w.len() - n.len()).find(|&i| n.iter().enumerate().all(|(k, part)| w[i + k] == *part || (k == n.len() - 1 && w[i + k] == format!("{part}'s"))))
}

/// "Add George", "get Tess on the call", "bring Byte in", "can Oore join":
/// the Bot to add (any not on the call yet; not the one you called).
pub fn join_request(text: &str, bots: &[(u64, &str)], host: u64, guests: &[u64]) -> Option<u64> {
    let w = words(text);
    let has = |x: &str| w.iter().any(|y| y == x);
    let asks = has("add") || has("bring") || has("join") || has("invite") || has("conference") || has("loop") || ((has("get") || has("call") || has("put") || has("patch")) && (has("on") || has("in") || has("into") || has("onto")));
    if !asks {
        return None;
    }
    bots.iter().filter(|(id, _)| *id != host && !guests.contains(id)).filter_map(|(id, name)| named_at(&w, name).map(|i| (i, *id))).min().map(|(_, id)| id)
}

/// "George, you can go", "remove Tess", "bye Byte", "drop Oore": a guest to take off.
pub fn leave_request(text: &str, bots: &[(u64, &str)], guests: &[u64]) -> Option<u64> {
    let w = words(text);
    let has = |x: &str| w.iter().any(|y| y == x);
    let phrase = |a: &str, b: &str| w.windows(2).any(|p| p[0] == a && p[1] == b);
    let asks = has("remove") || has("drop") || has("bye") || has("goodbye") || has("leave") || phrase("can", "go") || phrase("let", "go") || phrase("hang", "up");
    if !asks {
        return None;
    }
    bots.iter().filter(|(id, _)| guests.contains(id)).find(|(_, name)| named_at(&w, name).is_some()).map(|(id, _)| *id)
}

/// Who answers what was just said: the Bot it's said to by name ("George,
/// what do you think?", "ask Tess"), otherwise whoever spoke last.
pub fn who_answers(text: &str, bots: &[(u64, &str)], host: u64, guests: &[u64], last: u64) -> u64 {
    let w = words(text);
    let on: Vec<&(u64, &str)> = bots.iter().filter(|(id, _)| *id == host || guests.contains(id)).collect();
    // The first one named wins ("George, ask Dottie ..." is for George).
    match on.iter().filter_map(|(id, name)| named_at(&w, name).map(|i| (i, *id))).min() {
        Some((_, id)) => id,
        None if on.iter().any(|(id, _)| *id == last) => last,
        None => host,
    }
}

/// The Bots a reply brings onto the call: `[[join: George]]`.
pub fn join_marks(text: &str) -> Vec<String> {
    marks(text, "[[join:").into_iter().map(|n| n.chars().take(40).collect()).collect()
}

/// The plan a guest leaves the call to carry out: `[[go: the plan]]`.
pub fn go_mark(text: &str) -> Option<String> {
    marks(text, "[[go:").into_iter().next().map(|j| j.chars().take(2000).collect())
}

fn marks(text: &str, open: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(open) {
        let after = &rest[i + open.len()..];
        let Some(end) = after.find("]]") else { break };
        let inner = after[..end].trim();
        if !inner.is_empty() {
            out.push(inner.to_string());
        }
        rest = &after[end + 2..];
    }
    out
}

/// A reply without its call lines (and without one that has only begun).
pub fn strip(text: &str) -> String {
    let mut out = text.to_string();
    for open in ["[[join:", "[[go:"] {
        while let Some(i) = out.find(open) {
            match out[i..].find("]]") {
                Some(end) => out.replace_range(i..i + end + 2, ""),
                None => out.truncate(i),
            }
        }
    }
    if out.len() == text.len() {
        return out;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the Bot you called is told on a call: it can bring teammates on.
pub fn host_note(mates: &[String]) -> String {
    format!(
        "You can bring teammates onto this call ({}). When the person wants to work something out with one of them, or a job is theirs, say one short line (\"I'll bring George in.\") and write [[join: Name]] after it. They join straight away and the person can talk to them; you stay on the call too.",
        mates.join(", ")
    )
}

/// What a teammate is told when it's on a call: plan it with the person,
/// then go and do it.
pub fn guest_note(host: &str, person: &str) -> String {
    let person = if person.trim().is_empty() { "the person" } else { person.trim() };
    format!(
        "You were brought onto this call by {host} to work something out with {person}. Help make a clear plan together: ask what you need to know, and suggest the steps. When you've agreed the plan, say one short line (\"Right, I'll get on with that and message you when it's done.\") and write [[go: the plan, with everything you need to do it]]. You then leave the call, do the work, report back to {host} and message {person} with the result."
    )
}

/// What a Bot is told about a group call it's on.
pub fn note(me: &str, others: &[String], person: &str) -> String {
    let person = if person.trim().is_empty() { "the person" } else { person.trim() };
    format!(
        "This is a group voice call: {person} is on it with you and {}. Speak only as yourself, {me}; never write lines for the others. Earlier lines that start with a name (\"George: ...\") were said by that Bot. Keep it to one or two short spoken sentences, and let the others answer what's theirs.",
        others.join(", ")
    )
}

/// A guest's line as kept with the call ("George: I found three flights.").
pub fn labelled(name: &str, text: &str) -> String {
    format!("{name}: {}", text.trim())
}

/// The words of a line without a speaker's name in front, for speaking aloud.
pub fn unlabelled<'a>(text: &'a str, names: &[&str]) -> &'a str {
    for n in names {
        if let Some(rest) = text.strip_prefix(&format!("{n}: ")).or_else(|| text.strip_prefix(&format!("**{n}:** "))) {
            return rest;
        }
    }
    text
}

/// What's said when someone joins or leaves.
pub fn joined_line(name: &str) -> String {
    format!("{name} has joined the call.")
}

pub fn left_line(name: &str) -> String {
    format!("{name} has left the call.")
}

impl Group {
    pub fn new(host: u64) -> Self {
        Group { guests: Vec::new(), last: host, at: Instant::now() }
    }

    /// Still going (something happened in the last 15 minutes).
    pub fn live(&self) -> bool {
        self.at.elapsed() < QUIET
    }

    /// Adds a guest (up to MAX_GUESTS); false if it couldn't.
    pub fn add(&mut self, id: u64) -> bool {
        self.at = Instant::now();
        if self.guests.contains(&id) || self.guests.len() >= MAX_GUESTS {
            return false;
        }
        self.guests.push(id);
        self.last = id;
        true
    }

    pub fn remove(&mut self, id: u64, host: u64) -> bool {
        self.at = Instant::now();
        let had = self.guests.contains(&id);
        self.guests.retain(|g| *g != id);
        if self.last == id {
            self.last = host;
        }
        had
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTS: [(u64, &str); 5] = [(1, "Dottie"), (5, "George"), (3, "rick"), (9, "Tess"), (12, "Robot 3000")];

    #[test]
    fn you_bring_a_bot_onto_the_call_by_asking() {
        for said in ["Add George", "can you get George on the call?", "bring George in please", "Dottie, invite George", "loop George in", "put George on", "Let's have George join us"] {
            assert_eq!(join_request(said, &BOTS, 1, &[]), Some(5), "{said}");
        }
        assert_eq!(join_request("Add Rick and Tess", &BOTS, 1, &[]), Some(3), "the first named");
        assert_eq!(join_request("add Rick and Tess", &BOTS, 1, &[3]), Some(9), "Rick is already on");
        assert_eq!(join_request("get robot 3000 on the call", &BOTS, 1, &[]), Some(12));
        // Just talking about someone isn't asking for them.
        assert_eq!(join_request("George said the flights were cheap", &BOTS, 1, &[]), None);
        assert_eq!(join_request("add milk to my list", &BOTS, 1, &[]), None);
        assert_eq!(join_request("add Dottie", &BOTS, 1, &[]), None, "she's the one you called");
    }

    #[test]
    fn a_guest_leaves_when_you_say_so() {
        for said in ["George, you can go", "remove George", "bye George", "thanks George, you can leave now", "drop George from the call"] {
            assert_eq!(leave_request(said, &BOTS, &[5]), Some(5), "{said}");
        }
        assert_eq!(leave_request("bye George", &BOTS, &[]), None, "not on the call");
        assert_eq!(leave_request("George, what time do we leave tomorrow? no wait", &BOTS, &[5]), Some(5), "asked to leave");
        assert_eq!(leave_request("what did George find?", &BOTS, &[5]), None);
    }

    #[test]
    fn the_bot_you_name_answers_otherwise_whoever_spoke_last() {
        assert_eq!(who_answers("George, what did you find?", &BOTS, 1, &[5, 9], 1), 5);
        assert_eq!(who_answers("ask Tess about that", &BOTS, 1, &[5, 9], 5), 9);
        assert_eq!(who_answers("and how long will it take?", &BOTS, 1, &[5, 9], 5), 5, "carries on with George");
        assert_eq!(who_answers("Dottie, sum it up", &BOTS, 1, &[5, 9], 5), 1);
        assert_eq!(who_answers("rick, write it", &BOTS, 1, &[5], 5), 5, "Rick isn't on the call");
        assert_eq!(who_answers("hello?", &BOTS, 1, &[], 7), 1, "someone who left: the one you called");
        assert_eq!(who_answers("what's Rick's view", &BOTS, 1, &[3], 1), 3);
    }

    #[test]
    fn dottie_brings_a_bot_on_and_it_goes_off_to_do_the_plan() {
        let said = "Good idea, I'll bring George in. [[join: George]]";
        assert_eq!(join_marks(said), vec!["George".to_string()]);
        assert_eq!(strip(said), "Good idea, I'll bring George in.");
        let done = "Right, I'll get on with that. [[go: Find 3 flights to Rome in May under £150, send Max the best]]";
        assert_eq!(go_mark(done).as_deref(), Some("Find 3 flights to Rome in May under £150, send Max the best"));
        assert_eq!(strip(done), "Right, I'll get on with that.");
        assert_eq!(strip("Sure. [[go: half"), "Sure.");
        assert_eq!(strip("Nothing special."), "Nothing special.");
        assert!(go_mark("[[go:   ]]").is_none());
        assert!(host_note(&["George".into()]).contains("[[join: Name]]"));
        assert!(guest_note("Dottie", "Max").contains("report back to Dottie and message Max"));
    }

    #[test]
    fn a_call_keeps_track_of_who_is_on_it() {
        let mut g = Group::new(1);
        assert!(g.add(5) && !g.add(5));
        assert_eq!(g.last, 5);
        for id in [3, 9, 12] {
            assert!(g.add(id));
        }
        assert!(!g.add(13), "four guests at most");
        assert!(g.remove(5, 1) && !g.remove(5, 1));
        assert!(g.live());
        assert!(note("George", &["Dottie".into(), "Tess".into()], "Max").contains("Max is on it with you and Dottie, Tess"));
        assert_eq!(unlabelled("George: Hi there", &["Dottie", "George"]), "Hi there");
        assert_eq!(unlabelled("**Tess:** Ready", &["Tess"]), "Ready");
        assert_eq!(unlabelled("No name here", &["Tess"]), "No name here");
    }
}
