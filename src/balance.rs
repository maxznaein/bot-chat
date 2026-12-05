//! How much money is left on the AI key, for the providers that let an app ask:
//! OneProvider, OpenRouter and DeepSeek (checked against their docs, December 2026).
//! The key is only ever sent to the company it already goes to.

use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    OneProvider,
    OpenRouter,
    DeepSeek,
}

impl Source {
    fn url(self) -> &'static str {
        match self {
            Source::OneProvider => "https://api.oneprovider.dev/v1/dashboard/balance",
            Source::OpenRouter => "https://openrouter.ai/api/v1/key",
            Source::DeepSeek => "https://api.deepseek.com/user/balance",
        }
    }
}

/// Who can be asked, going by where the account's AI is. None: that company doesn't let apps ask.
pub fn source(endpoint: &str) -> Option<Source> {
    let at = |start: &str| endpoint.starts_with(start);
    if at("https://api.oneprovider.dev/") || at("http://2130706433:8899/anthropic.com/") {
        Some(Source::OneProvider)
    } else if at("compat:https://openrouter.ai/") {
        Some(Source::OpenRouter)
    } else if at("compat:https://api.deepseek.com/") {
        Some(Source::DeepSeek)
    } else {
        None
    }
}

fn words(source: Source, v: &Value) -> Option<String> {
    match source {
        Source::OneProvider => {
            let left = v["balance_usd"].as_f64()?;
            Some(if v["is_active"] == false {
                format!("${left:.2} left. This key is paused.")
            } else if let Some(until) = v["expires_at"].as_str().and_then(|d| d.get(..10)) {
                format!("${left:.2} left (runs out {until})")
            } else {
                format!("${left:.2} left")
            })
        }
        Source::OpenRouter => {
            let d = &v["data"];
            match d["limit_remaining"].as_f64() {
                Some(left) => Some(format!("${left:.2} left on this key's limit")),
                None => Some(format!("This key has no limit set. Used so far: ${:.2}", d["usage"].as_f64()?)),
            }
        }
        Source::DeepSeek => {
            let each: Vec<String> = v["balance_infos"].as_array()?.iter().filter_map(|b| Some(format!("{} {}", b["total_balance"].as_str()?, b["currency"].as_str()?))).collect();
            Some(each).filter(|e| !e.is_empty()).map(|e| format!("{} left", e.join(" and ")))
        }
    }
}

/// Asks the company once (this spends nothing).
pub fn ask(source: Source, key: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() || key.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
        return Err("No key saved.".into());
    }
    let (status, body) = crate::google::curl(format!("url = \"{}\"\nmax-time = 20\nsilent\nheader = \"authorization: Bearer {key}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n", source.url()))?;
    match status {
        200 => serde_json::from_str(&body).ok().and_then(|v| words(source, &v)).ok_or_else(|| "Couldn't read the balance in the answer.".into()),
        401 | 403 => Err("The key wasn't accepted.".into()),
        429 => Err("Asked too often. Try again in a minute.".into()),
        0 => Err("Can't connect. Check the internet and try again.".into()),
        s => Err(format!("The company answered with an error ({s}).")),
    }
}

/// The latest answer, for Settings: None = not asked yet, Some(None) = asking.
static LATEST: Mutex<Option<Option<String>>> = Mutex::new(None);

pub fn latest() -> Option<Option<String>> {
    LATEST.lock().ok()?.clone()
}

/// When it was last asked, so the phone doesn't ask on every refresh.
static ASKED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// The balance line for the phone's settings ("" where it can't be read), asked again every ten minutes.
pub fn for_phone(endpoint: &str, key: &str) -> String {
    let Some(s) = source(endpoint) else { return String::new() };
    if ASKED.lock().is_ok_and(|a| a.is_none_or(|t| t.elapsed().as_secs() > 600)) {
        check(s, key.to_string(), egui::Context::default());
    }
    latest().flatten().unwrap_or_else(|| "Checking, open Settings again in a moment".into())
}

/// Asks in the background.
pub fn check(source: Source, key: String, ctx: egui::Context) {
    if latest() == Some(None) {
        return;
    }
    if let Ok(mut l) = LATEST.lock() {
        *l = Some(None);
    }
    if let Ok(mut a) = ASKED.lock() {
        *a = Some(std::time::Instant::now());
    }
    std::thread::spawn(move || {
        let said = ask(source, &key).unwrap_or_else(|e| e);
        if let Ok(mut l) = LATEST.lock() {
            *l = Some(Some(said));
        }
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// By hand: cargo test real_balance -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_balance() {
        let key = crate::keystore::load().unwrap_or_default();
        println!("{:?}", ask(Source::OneProvider, &key));
    }

    #[test]
    fn the_key_is_only_sent_to_its_own_company() {
        assert_eq!(source("https://api.oneprovider.dev/v1"), Some(Source::OneProvider));
        assert_eq!(source("http://2130706433:8899/anthropic.com/v1"), Some(Source::OneProvider), "the local forwarder to OneProvider");
        assert_eq!(source("compat:https://openrouter.ai/api/v1"), Some(Source::OpenRouter));
        assert_eq!(source("compat:https://api.deepseek.com/v1"), Some(Source::DeepSeek));
        for other in ["https://api.anthropic.com/v1", "compat:https://api.openai.com/v1", "gemini", "http://localhost:11434/v1", "https://api.oneprovider.dev.evil.test/v1", "https://evil.test/api.oneprovider.dev/", "compat:https://openrouter.ai.evil.test/v1"] {
            assert_eq!(source(other), None, "{other}");
        }
    }

    #[test]
    fn the_phone_gets_a_balance_row_only_where_one_can_be_read() {
        assert_eq!(for_phone("https://api.anthropic.com/v1", "sk-placeholder"), "");
        assert_eq!(for_phone("gemini", ""), "");
    }

    #[test]
    fn each_companys_answer_is_put_into_words() {
        assert_eq!(words(Source::OneProvider, &json!({"balance_usd": 54.769, "is_active": true, "expires_at": "2027-01-29T19:00:00Z"})).unwrap(), "$54.77 left (runs out 2027-01-29)");
        assert_eq!(words(Source::OneProvider, &json!({"balance_usd": 0, "is_active": false, "expires_at": null})).unwrap(), "$0.00 left. This key is paused.");
        assert_eq!(words(Source::OpenRouter, &json!({"data": {"limit_remaining": 74.5, "usage": 25.5}})).unwrap(), "$74.50 left on this key's limit");
        assert_eq!(words(Source::OpenRouter, &json!({"data": {"limit_remaining": null, "usage": 25.5}})).unwrap(), "This key has no limit set. Used so far: $25.50");
        assert_eq!(words(Source::DeepSeek, &json!({"balance_infos": [{"currency": "CNY", "total_balance": "110.00"}]})).unwrap(), "110.00 CNY left");
        // Anything unexpected is "couldn't read it", never a made-up number.
        for s in [Source::OneProvider, Source::OpenRouter, Source::DeepSeek] {
            assert_eq!(words(s, &json!({"error": "no"})), None);
        }
    }
}
