//! Password guard. Run `check` on every message the user types before it goes
//! to the AI or into memory. If it finds something, show `WARNING` and do not
//! save that message to memory. Use `redact` if you still need to send the
//! rest of the message.

pub const WARNING: &str =
    "That looked like a card number or a key, so I hid it before sending. Bot Chat never needs these in the chat: save logins and cards in the Vault instead.";

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Found {
    CardNumber,
    Password,
    ApiKey,
    OneTimeCode,
}

pub fn check(text: &str) -> Option<Found> {
    if card_span(text).is_some() {
        return Some(Found::CardNumber);
    }
    let lower = text.to_lowercase();
    if API_KEY_PREFIXES.iter().any(|p| text.split_whitespace().any(|w| w.starts_with(p) && w.len() >= 20)) {
        return Some(Found::ApiKey);
    }
    const PW: [&str; 7] = ["password is", "password:", "my password", "pin is", "passcode is", "pw is", "login is"];
    if PW.iter().any(|p| lower.contains(p)) {
        return Some(Found::Password);
    }
    const CODE: [&str; 4] = ["code is", "verification code", "one-time code", "otp"];
    if CODE.iter().any(|p| lower.contains(p)) && text.chars().filter(char::is_ascii_digit).count() >= 4 {
        return Some(Found::OneTimeCode);
    }
    None
}

const API_KEY_PREFIXES: [&str; 6] = ["sk-", "sk-ant-", "xai-", "AIza", "gsk_", "ghp_"];

/// Replaces card numbers and key-looking words with [hidden].
pub fn redact(text: &str) -> String {
    let mut out = text.to_string();
    while let Some((a, b)) = card_span(&out) {
        out.replace_range(a..b, "[hidden]");
    }
    out.split(' ')
        .map(|w| if API_KEY_PREFIXES.iter().any(|p| w.starts_with(p) && w.len() >= 20) { "[hidden]" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Byte range of a 13–19 digit run (spaces and dashes allowed) that passes the
/// Luhn check every real card number passes.
fn card_span(text: &str) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            let mut digits = String::new();
            let mut end = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b' ' || b[i] == b'-') {
                if b[i].is_ascii_digit() {
                    digits.push(b[i] as char);
                    end = i + 1;
                }
                i += 1;
            }
            if (13..=19).contains(&digits.len()) && luhn(&digits) {
                return Some((start, end));
            }
        } else {
            i += 1;
        }
    }
    None
}

fn luhn(n: &str) -> bool {
    let mut sum = 0;
    for (i, c) in n.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    sum % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_the_bad_stuff() {
        assert_eq!(check("my card is 4242 4242 4242 4242 exp 12/29"), Some(Found::CardNumber));
        assert_eq!(check("log in to amazon, my password is hunter2"), Some(Found::Password));
        assert_eq!(check("use sk-ant-api03-abcdefghijklmnopqrstuvwxyz"), Some(Found::ApiKey));
        assert_eq!(check("the code is 482913"), Some(Found::OneTimeCode));
    }

    #[test]
    fn leaves_normal_messages_alone() {
        for t in [
            "my biology test is on friday",
            "find 3 laptops under £900",
            "order number 1234567890123", // fails Luhn, so not a card
            "call me on 07700 900123",
        ] {
            assert_eq!(check(t), None, "{t}");
        }
    }

    #[test]
    fn redacts() {
        assert_eq!(redact("card 4242-4242-4242-4242 thanks"), "card [hidden] thanks");
    }
}
