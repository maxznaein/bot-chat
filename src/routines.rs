//! Routines: plain-English jobs a Bot does on a schedule (every day, weekdays,
//! weekly, once, or every hour) while the app is open.

use crate::model::{Repeat, Routine};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

pub fn now_local() -> NaiveDateTime {
    Local::now().naive_local()
}

/// "7:45", "07:45" or "18:30" → a time of day.
pub fn parse_time(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

/// A reminder or routine a Bot asked to set: `[[remind: <when> | <what to do then>]]`.
/// Gives (when, what) as written, if the line is there.
pub fn wanted(reply: &str) -> Option<(String, String)> {
    let start = reply.find("[[remind")? + "[[remind".len();
    let rest = &reply[start..];
    let inner = rest[..rest.find("]]")?].trim_start_matches(':').trim();
    let (when, what) = inner.split_once('|')?;
    let what: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect();
    (!when.trim().is_empty() && !what.is_empty()).then(|| (when.trim().to_string(), what))
}

/// A reply without its reminder line.
pub fn strip(text: &str) -> String {
    let Some(start) = text.find("[[remind") else { return text.to_string() };
    let end = text[start..].find("]]").map(|e| start + e + 2).unwrap_or(text.len());
    format!("{}{}", &text[..start], &text[end..]).trim().to_string()
}

/// When a Bot said to run it: "20:00" (today, or tomorrow if that's passed),
/// "tomorrow 07:30", "2026-11-20 16:00", "daily 07:00", "weekdays 07:00",
/// "hourly :15" or "friday 18:00" (every week). Gives the time and how it repeats.
pub fn parse_when(text: &str, now: NaiveDateTime) -> Option<(String, Repeat)> {
    let t = text.trim().to_lowercase();
    let (first, time) = match t.rsplit_once(' ') {
        Some((a, b)) => (a.trim(), b.trim()),
        None => ("", t.as_str()),
    };
    // "8:05" and ":15" are fine too.
    let time = if let Some(m) = time.strip_prefix(':') { format!("00:{m}") } else { time.to_string() };
    let at = parse_time(&time)?;
    let time = at.format("%H:%M").to_string();
    let repeat = match first {
        "" | "today" | "tonight" => Repeat::Once(if first.is_empty() && at <= now.time() { now.date().succ_opt()? } else { now.date() }.format("%Y-%m-%d").to_string()),
        "tomorrow" => Repeat::Once(now.date().succ_opt()?.format("%Y-%m-%d").to_string()),
        "daily" | "every day" | "everyday" => Repeat::Daily,
        "weekdays" | "every weekday" | "weekday" => Repeat::Weekdays,
        "hourly" | "every hour" => Repeat::Hourly,
        other => match DAYS.iter().position(|d| other.trim_start_matches("every ").trim_end_matches('s') == d.to_lowercase()) {
            Some(d) => Repeat::Weekly(d as u8),
            None => Repeat::Once(parse_date(other)?.format("%Y-%m-%d").to_string()),
        },
    };
    // A one-off time that has already gone can't be set.
    if let Repeat::Once(date) = &repeat {
        if parse_date(date)?.and_time(at) <= now {
            return None;
        }
    }
    Some((time, repeat))
}

/// What every Bot is told about reminders and routines.
pub fn prompt() -> &'static str {
    "Reminders and routines: you can set these yourself. When the person asks you to remind them of something, or to do something at a time or regularly, reply with one short sentence (\"Setting that for 8pm.\") and then one line: [[remind: <when> | <what you should do then, written as an instruction to yourself>]].\n\
<when> is one of: 20:00 (today, 24-hour) · tomorrow 07:30 · 2026-11-20 16:00 · daily 07:00 · weekdays 07:00 · friday 18:00 (every week) · hourly :15\n\
For a reminder, the instruction is like \"Send Max a short, friendly reminder to pack his PE kit.\" For a job, say the whole job (\"Look at my Firefly homework and tell me what's due tomorrow\"). At that time you'll be given the instruction and what you write is sent to them as a message, on their phone too. You'll be told it's set: then tell them so in one line, with the time. Never say you can't set reminders, and don't set the same one twice. If the time isn't clear, ask. Never mention this mechanism."
}

/// The routine's schedule in words, e.g. "Weekdays at 07:30".
pub fn schedule_text(r: &Routine) -> String {
    match &r.repeat {
        Repeat::Daily => format!("Every day at {}", r.time),
        Repeat::Weekdays => format!("Weekdays at {}", r.time),
        Repeat::Weekly(d) => format!("Every {} at {}", DAYS[*d as usize % 7], r.time),
        Repeat::Once(date) => format!("Once on {date} at {}", r.time),
        Repeat::Hourly => {
            let minute = parse_time(&r.time).map(|t| t.minute()).unwrap_or(0);
            format!("Every hour at :{minute:02}")
        }
    }
}

fn runs_today(r: &Routine, now: NaiveDateTime) -> bool {
    let weekday = now.weekday().num_days_from_monday() as u8;
    match &r.repeat {
        Repeat::Daily | Repeat::Hourly => true,
        Repeat::Weekdays => weekday < 5,
        Repeat::Weekly(d) => *d == weekday,
        Repeat::Once(date) => parse_date(date) == Some(now.date()),
    }
}

/// Marks and returns the routines whose time has come and that haven't run yet.
pub fn due(routines: &mut [Routine], now: NaiveDateTime) -> Vec<Routine> {
    let mut fired = Vec::new();
    for r in routines.iter_mut().filter(|r| r.enabled) {
        let Some(at) = parse_time(&r.time) else { continue };
        if !runs_today(r, now) {
            continue;
        }
        let (slot, reached) = match r.repeat {
            Repeat::Hourly => (now.format("%Y-%m-%d %H").to_string(), now.minute() >= at.minute()),
            _ => (now.format("%Y-%m-%d").to_string(), now.time() >= at),
        };
        if reached && r.last_run != slot {
            r.last_run = slot;
            fired.push(r.clone());
        }
    }
    fired
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routine(time: &str, repeat: Repeat) -> Routine {
        Routine { id: 1, bot_id: 1, what: "x".into(), time: time.into(), enabled: true, repeat, last_run: String::new() }
    }

    /// 2026-11-11 is a Wednesday.
    fn at(day: u32, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn a_bot_can_ask_for_a_reminder_or_a_routine() {
        assert_eq!(wanted("Setting that for 8pm.\n[[remind: 20:00 | Send Max a short reminder to pack his PE kit.]]"), Some(("20:00".into(), "Send Max a short reminder to pack his PE kit.".into())));
        assert_eq!(wanted("[[remind: 20:00]]"), None);
        assert_eq!(wanted("No reminder"), None);
        assert_eq!(strip("Setting that for 8pm.\n[[remind: 20:00 | x]]"), "Setting that for 8pm.");
        // Wednesday 11 November 2026, 19:41.
        let now = at(11, 19, 41);
        let once = |d: &str| Repeat::Once(d.to_string());
        assert_eq!(parse_when("20:00", now), Some(("20:00".into(), once("2026-11-11"))));
        assert_eq!(parse_when("8:05", now), Some(("08:05".into(), once("2026-11-12"))), "already gone today: tomorrow");
        assert_eq!(parse_when("tonight 21:30", now), Some(("21:30".into(), once("2026-11-11"))));
        assert_eq!(parse_when("tomorrow 07:30", now), Some(("07:30".into(), once("2026-11-12"))));
        assert_eq!(parse_when("2026-11-20 16:00", now), Some(("16:00".into(), once("2026-11-20"))));
        assert_eq!(parse_when("daily 07:00", now), Some(("07:00".into(), Repeat::Daily)));
        assert_eq!(parse_when("Weekdays 07:00", now), Some(("07:00".into(), Repeat::Weekdays)));
        assert_eq!(parse_when("friday 18:00", now), Some(("18:00".into(), Repeat::Weekly(4))));
        assert_eq!(parse_when("every monday 08:15", now), Some(("08:15".into(), Repeat::Weekly(0))));
        assert_eq!(parse_when("hourly :15", now), Some(("00:15".into(), Repeat::Hourly)));
        // Times that can't be set.
        assert_eq!(parse_when("today 09:00", now), None, "already gone");
        assert_eq!(parse_when("2026-11-01 09:00", now), None);
        assert_eq!(parse_when("soon", now), None);
        assert_eq!(parse_when("25:00", now), None);
    }

    #[test]
    fn daily_runs_once_after_its_time() {
        let mut rs = vec![routine("07:45", Repeat::Daily)];
        assert!(due(&mut rs, at(11, 7, 44)).is_empty());
        assert_eq!(due(&mut rs, at(11, 7, 45)).len(), 1);
        assert!(due(&mut rs, at(11, 9, 0)).is_empty());
        assert_eq!(due(&mut rs, at(12, 8, 0)).len(), 1);
    }

    #[test]
    fn weekdays_skip_the_weekend_and_weekly_picks_its_day() {
        let mut rs = vec![routine("08:00", Repeat::Weekdays)];
        assert!(due(&mut rs, at(14, 9, 0)).is_empty(), "Saturday");
        let mut ws = vec![routine("08:00", Repeat::Weekly(2))];
        assert_eq!(due(&mut ws, at(11, 9, 0)).len(), 1, "Wednesday");
        assert!(due(&mut ws, at(12, 9, 0)).is_empty());
    }

    #[test]
    fn hourly_runs_each_hour_and_once_runs_on_its_date() {
        let mut rs = vec![routine("00:15", Repeat::Hourly)];
        assert_eq!(due(&mut rs, at(11, 9, 20)).len(), 1);
        assert!(due(&mut rs, at(11, 9, 40)).is_empty());
        assert_eq!(due(&mut rs, at(11, 10, 16)).len(), 1);
        let mut os = vec![routine("12:00", Repeat::Once("2026-11-12".into()))];
        assert!(due(&mut os, at(11, 13, 0)).is_empty());
        assert_eq!(due(&mut os, at(12, 13, 0)).len(), 1);
    }

    #[test]
    fn schedule_words() {
        assert_eq!(schedule_text(&routine("07:30", Repeat::Weekdays)), "Weekdays at 07:30");
        assert_eq!(schedule_text(&routine("00:05", Repeat::Hourly)), "Every hour at :05");
        assert_eq!(schedule_text(&routine("09:00", Repeat::Weekly(0))), "Every Monday at 09:00");
    }

    #[test]
    fn skips_disabled_and_bad_times() {
        let mut rs = vec![routine("25:99", Repeat::Daily), Routine { enabled: false, ..routine("01:00", Repeat::Daily) }];
        assert!(due(&mut rs, at(11, 12, 0)).is_empty());
    }
}
