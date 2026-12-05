//! Using the person's own ChatGPT plan: OpenAI's "Sign in with ChatGPT" for open-source apps
//! that run on your own computer (developers.openai.com/siwc/token-sharing-open-source).
//! Bot Chat registers itself on the first sign-in, the browser shows OpenAI's own page, and the
//! long-lived pass is kept in the system key store. Nothing here ever sees the password.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::google::pct;
use crate::mcp_auth::Status;

const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
pub const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
pub const USAGE_PAGE: &str = "https://chatgpt.com/settings/usage";

/// What's remembered: this copy's own random name, the number OpenAI gave it, whose account, and the model picked.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    host: String,
    client_id: String,
    sub: String,
    #[serde(default)]
    model: String,
}

static STATE: Mutex<Option<Status>> = Mutex::new(None);
/// None = not looked yet.
static IN_USE: Mutex<Option<bool>> = Mutex::new(None);
static ACCESS: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// One renewal at a time: each long pass works only once.
static RENEWING: Mutex<()> = Mutex::new(());
static MODELS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn entry(name: &str) -> Option<keyring::Entry> {
    keyring::Entry::new_with_target(&format!("BotChat/{name}"), "BotChat", name).ok()
}

fn read(name: &str) -> Option<String> {
    entry(name)?.get_password().ok().filter(|s| !s.is_empty())
}

fn write(name: &str, value: &str) -> Result<(), String> {
    entry(name).and_then(|e| if value.is_empty() { e.delete_credential().ok().or(Some(())) } else { e.set_password(value).ok() }).ok_or_else(|| "Couldn't save the sign-in in the system key store.".to_string())
}

fn kept() -> Kept {
    read("chatgpt-plan").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn keep(k: &Kept) -> Result<(), String> {
    write("chatgpt-plan", &serde_json::to_string(k).map_err(|e| e.to_string())?)
}

/// The long pass, in pieces: the Windows key store holds only so much in one entry.
const PIECES: usize = 6;
const PIECE: usize = 1000;

fn long_pass() -> Option<String> {
    let all: String = (0..PIECES).map_while(|i| read(&format!("chatgpt-pass-{i}"))).collect();
    Some(all).filter(|s| !s.is_empty())
}

fn keep_long_pass(pass: &str) -> Result<(), String> {
    if !pass.is_ascii() || pass.len() > PIECES * PIECE {
        return Err("OpenAI's pass is too long to save.".into());
    }
    for i in 0..PIECES {
        let from = (i * PIECE).min(pass.len());
        write(&format!("chatgpt-pass-{i}"), &pass[from..(from + PIECE).min(pass.len())])?;
    }
    Ok(())
}

/// Signed in with a ChatGPT plan: typed replies then use it.
pub fn in_use() -> bool {
    // Tests never read this PC's real sign-in.
    if cfg!(test) {
        return false;
    }
    let Ok(mut known) = IN_USE.lock() else { return false };
    *known.get_or_insert_with(|| long_pass().is_some())
}

fn set_in_use(on: bool) {
    if let Ok(mut known) = IN_USE.lock() {
        *known = Some(on);
    }
}

pub fn status() -> Option<Status> {
    STATE.lock().ok()?.clone()
}

fn set_status(s: Option<Status>) {
    if let Ok(mut m) = STATE.lock() {
        *m = s;
    }
}

fn random(len: usize) -> Result<String, String> {
    let mut s = String::new();
    while s.len() < len {
        s.extend(crate::phone::new_token()?.chars().filter(char::is_ascii_alphanumeric));
    }
    s.truncate(len);
    Ok(s)
}

/// A random name for this copy of Bot Chat ("urn:uuid:..."), made once.
fn new_host() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("urn:uuid:{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

fn authorize_url(client: &str, host: &str, redirect: &str, challenge: &str, state: &str, nonce: &str) -> String {
    let who = if client.is_empty() { "client_id=dynamic_agent_client&agent_name_hint=Bot%20Chat".to_string() } else { format!("client_id={}", pct(client)) };
    format!(
        "{AUTHORIZE}?{who}&ext_agent_host_id={}&response_type=code&redirect_uri={}&scope={}&resource={}&state={}&nonce={}&code_challenge_method=S256&code_challenge={}",
        pct(host), pct(redirect), pct(SCOPE), pct(RESOURCE), pct(state), pct(nonce), pct(challenge)
    )
}

/// The one-time code and our number from the answer, if it answers this request.
fn callback(url: &str, state: &str, saved: &str) -> Result<(String, String), String> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let get = |key: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| crate::google::pct_decode(v))).filter(|v| !v.is_empty() && v.len() < 4000);
    if get("state").as_deref() != Some(state) {
        return Err("That answer wasn't for this sign-in. Try again.".into());
    }
    if let Some(e) = get("error") {
        return Err(if e == "access_denied" { "You chose not to allow it, so it isn't connected.".into() } else { format!("OpenAI said: {}", e.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>()) });
    }
    let client = match get("client_id") {
        Some(c) if saved.is_empty() || c == saved => c,
        None if !saved.is_empty() => saved.to_string(),
        _ => return Err("OpenAI didn't finish setting Bot Chat up. Try again.".into()),
    };
    let code = get("code").ok_or("OpenAI didn't send a sign-in code. Try again.")?;
    Ok((code, client))
}

/// Checks the identity pass: OpenAI's signature, made for us, for this request, still in date. Gives the account.
fn check_id_token(token: &str, jwks: &Value, client: &str, nonce: &str, now: u64) -> Result<String, String> {
    use rsa::signature::Verifier;
    let bad = || "OpenAI's sign-in answer didn't pass the safety check, so it wasn't used.".to_string();
    let b64 = |s: &str| crate::google::b64_decode(&s.replace('-', "+").replace('_', "/")).ok_or_else(bad);
    let json_part = |s: &str| serde_json::from_slice::<Value>(&b64(s)?).map_err(|_| bad());
    let parts: Vec<&str> = token.split('.').collect();
    let [head, body, signature] = parts[..] else { return Err(bad()) };
    let h = json_part(head)?;
    if h["alg"] != "RS256" {
        return Err(bad());
    }
    let key = jwks["keys"].as_array().and_then(|k| k.iter().find(|k| k["kid"] == h["kid"] && k["kty"] == "RSA")).ok_or_else(bad)?;
    let number = |name: &str| Ok::<_, String>(rsa::BigUint::from_bytes_be(&b64(key[name].as_str().ok_or_else(bad)?)?));
    let public = rsa::RsaPublicKey::new(number("n")?, number("e")?).map_err(|_| bad())?;
    let signature = rsa::pkcs1v15::Signature::try_from(b64(signature)?.as_slice()).map_err(|_| bad())?;
    rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new(public).verify(format!("{head}.{body}").as_bytes(), &signature).map_err(|_| bad())?;
    let c = json_part(body)?;
    let ours = c["aud"] == client || c["aud"].as_array().is_some_and(|a| a.iter().any(|x| x == client));
    if c["iss"] != ISSUER || !ours || c["nonce"] != nonce || c["exp"].as_u64().is_none_or(|e| e <= now) {
        return Err(bad());
    }
    c["sub"].as_str().filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(bad)
}

fn allows_plan(scope: &str) -> bool {
    scope.split_whitespace().any(|s| s == "chatgpt.tokens.use.direct")
}

fn remember_access(v: &Value) -> Option<String> {
    let t = v["access_token"].as_str().filter(|t| !t.is_empty() && !t.chars().any(|c| c == '"' || c == '\\' || c.is_control()))?;
    let life = v["expires_in"].as_u64().unwrap_or(3600).clamp(120, 24 * 3600);
    *ACCESS.lock().ok()? = Some((t.to_string(), Instant::now() + Duration::from_secs(life - 60)));
    Some(t.to_string())
}

/// The pass for one request, renewed when it has run out.
pub fn bearer() -> Result<String, String> {
    let _one = RENEWING.lock().map_err(|_| "Try again.".to_string())?;
    if let Some((t, until)) = ACCESS.lock().ok().and_then(|a| a.clone()) {
        if Instant::now() < until {
            return Ok(t);
        }
    }
    let again = "Your ChatGPT sign-in has run out. Sign in again in Settings \u{2192} General.";
    let refresh = long_pass().ok_or(again)?;
    let k = kept();
    let (status, v) = crate::mcp_auth::post_form(TOKEN, &[("grant_type", "refresh_token"), ("client_id", &k.client_id), ("refresh_token", &refresh), ("resource", RESOURCE)])?;
    if status != 200 {
        // Only a pass OpenAI says is finished is thrown away; a bad connection keeps it.
        let code = v["error"].as_str().or(v["error"]["code"].as_str()).unwrap_or("");
        if ["invalid_grant", "invalid_refresh_token", "token_expired", "refresh_token_expired", "refresh_token_invalidated", "refresh_token_reused"].contains(&code) {
            let _ = keep_long_pass("");
            set_in_use(false);
            return Err(again.into());
        }
        return Err(error_message(status, code));
    }
    if let Some(next) = v["refresh_token"].as_str().filter(|r| !r.is_empty()) {
        keep_long_pass(next)?;
    }
    remember_access(&v).ok_or_else(|| again.to_string())
}

/// Starts signing in, in the background (Settings shows how it went).
pub fn sign_in(ctx: egui::Context) {
    if status() == Some(Status::Working) {
        return;
    }
    set_status(Some(Status::Working));
    std::thread::spawn(move || {
        let r = sign_in_with(crate::outlook::open_browser).map(|_| "You're using your ChatGPT plan. Eligible usage in this app uses your ChatGPT plan. Manage usage in your ChatGPT settings.".to_string());
        set_status(Some(Status::Done(r)));
        ctx.request_repaint();
    });
}

fn sign_in_with(open: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let mut k = kept();
    if k.host.is_empty() {
        k.host = new_host()?;
        keep(&k)?;
    }
    let listener = tiny_http::Server::http("127.0.0.1:0").map_err(|e| format!("Couldn't listen for the sign-in answer ({e})."))?;
    let port = listener.server_addr().to_ip().map(|a| a.port()).ok_or("Couldn't listen for the sign-in answer.")?;
    let redirect = format!("http://127.0.0.1:{port}/auth/callback");
    let (verifier, state, nonce) = (random(64)?, random(32)?, random(32)?);
    open(&authorize_url(&k.client_id, &k.host, &redirect, &crate::google::b64url(&crate::google::sha256(verifier.as_bytes())), &state, &nonce))?;
    let started = Instant::now();
    let (code, client) = loop {
        if started.elapsed() > Duration::from_secs(300) {
            return Err("Nothing came back from the sign-in page in five minutes. Try again.".into());
        }
        let Ok(Some(req)) = listener.recv_timeout(Duration::from_millis(500)) else { continue };
        let asked = req.url().to_string();
        if !asked.starts_with("/auth/callback") {
            let _ = req.respond(tiny_http::Response::from_string("").with_status_code(404));
            continue;
        }
        let answer = callback(&asked, &state, &k.client_id);
        let page = if answer.is_ok() { "Almost done. You can close this tab and go back to Bot Chat." } else { "That didn't work. Go back to Bot Chat to see why. You can close this tab." };
        let html = format!("<!doctype html><meta charset=\"utf-8\"><title>Bot Chat</title><body style=\"font:18px system-ui;margin:60px;\">{page}</body>");
        let _ = req.respond(tiny_http::Response::from_string(html).with_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap()));
        break answer?;
    };
    let (status, v) = crate::mcp_auth::post_form(TOKEN, &[("grant_type", "authorization_code"), ("client_id", &client), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", &redirect), ("resource", RESOURCE)])?;
    if status != 200 {
        return Err(format!("OpenAI didn't finish the sign-in (HTTP {status}). Try again."));
    }
    let jwks = crate::mcp_auth::get_json(JWKS).ok_or("Couldn't get OpenAI's keys to check the sign-in. Try again.")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(u64::MAX);
    let sub = check_id_token(v["id_token"].as_str().unwrap_or(""), &jwks, &client, &nonce, now)?;
    if !k.sub.is_empty() && k.sub != sub {
        return Err("That's a different ChatGPT account from last time. Sign out first, then sign in with it.".into());
    }
    k.client_id = client;
    k.sub = sub;
    keep(&k)?;
    if !allows_plan(v["scope"].as_str().unwrap_or("")) {
        return Err("You're signed in, but didn't allow Bot Chat to use your plan. Press Continue with ChatGPT again and allow it.".into());
    }
    let refresh = v["refresh_token"].as_str().filter(|r| !r.is_empty()).ok_or("OpenAI didn't hand back a pass. Try again.")?;
    remember_access(&v).ok_or("OpenAI didn't hand back a pass. Try again.")?;
    keep_long_pass(refresh)?;
    set_in_use(true);
    refresh_models()?;
    Ok(())
}

/// Signs out: tells OpenAI to end the pass, and forgets it here either way.
pub fn sign_out(ctx: egui::Context) {
    set_status(Some(Status::Working));
    std::thread::spawn(move || {
        let k = kept();
        let ended = long_pass().is_none_or(|t| crate::mcp_auth::post_form(REVOKE, &[("token", &t), ("token_type_hint", "refresh_token"), ("client_id", &k.client_id)]).is_ok_and(|(s, _)| s == 200));
        let _ = keep_long_pass("");
        let _ = keep(&Kept { host: k.host, ..Kept::default() });
        if let Ok(mut a) = ACCESS.lock() {
            *a = None;
        }
        if let Ok(mut m) = MODELS.lock() {
            m.clear();
        }
        set_in_use(false);
        set_status(Some(Status::Done(Ok(if ended { "Signed out.".into() } else { "Signed out here. OpenAI couldn't be reached to confirm it: you can also remove Bot Chat in ChatGPT's settings.".into() }))));
        ctx.request_repaint();
    });
}

fn listed_models(v: &Value) -> Vec<String> {
    v["models"].as_array().map(|m| m.iter().filter(|m| m["visibility"] == "list").filter_map(|m| m["slug"].as_str()).filter(|s| !s.is_empty() && s.len() < 100 && !s.chars().any(|c| c == '"' || c == '\\' || c.is_control())).map(str::to_string).collect()).unwrap_or_default()
}

/// Asks which models this plan offers.
fn refresh_models() -> Result<Vec<String>, String> {
    let t = bearer()?;
    let (status, body) = crate::google::curl(format!("url = \"{RESOURCE}/models\"\nmax-time = 20\nsilent\nheader = \"authorization: Bearer {t}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n"))?;
    let v: Value = serde_json::from_str(&body).unwrap_or_default();
    let found = listed_models(&v);
    if status != 200 || found.is_empty() {
        return Err(error_message(status, v["error"]["code"].as_str().unwrap_or("")));
    }
    if let Ok(mut m) = MODELS.lock() {
        *m = found.clone();
    }
    Ok(found)
}

/// The models seen this time Bot Chat has been open (for the picker).
pub fn models() -> Vec<String> {
    MODELS.lock().map(|m| m.clone()).unwrap_or_default()
}

pub fn chosen_model() -> String {
    kept().model
}

pub fn choose_model(model: &str) {
    let _ = keep(&Kept { model: model.to_string(), ..kept() });
}

/// The model to ask: the one picked, if the plan still offers it, otherwise the plan's first.
pub fn model() -> Result<String, String> {
    let mut offered = models();
    if offered.is_empty() {
        offered = refresh_models()?;
    }
    let picked = chosen_model();
    Ok(if offered.contains(&picked) { picked } else { offered.remove(0) })
}

/// The same chat as for the API key, in the shape the plan's address takes.
pub fn responses_body(chat_body: &str) -> String {
    let v: Value = serde_json::from_str(chat_body).unwrap_or_default();
    let mut instructions = String::new();
    let mut input = Vec::new();
    for m in v["messages"].as_array().into_iter().flatten() {
        if m["role"] == "developer" || m["role"] == "system" {
            instructions.push_str(m["content"].as_str().unwrap_or(""));
            continue;
        }
        let content = match m["content"].as_array() {
            Some(parts) => Value::Array(parts.iter().map(|p| if p["type"] == "image_url" { json!({ "type": "input_image", "image_url": p["image_url"]["url"] }) } else { json!({ "type": "input_text", "text": p["text"] }) }).collect()),
            None => m["content"].clone(),
        };
        input.push(json!({ "role": m["role"], "content": content }));
    }
    json!({ "model": v["model"], "instructions": instructions, "input": input, "store": false, "stream": true }).to_string()
}

#[derive(Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Done,
    Failed(String),
    Other,
}

/// One event from the streamed answer.
pub fn read_event(v: &Value) -> Piece {
    let code = || v["response"]["error"]["code"].as_str().or(v["error"]["code"].as_str()).or(v["code"].as_str()).unwrap_or("").to_string();
    match v["type"].as_str().unwrap_or("") {
        "response.output_text.delta" => Piece::Text(v["delta"].as_str().unwrap_or("").to_string()),
        "response.completed" => Piece::Done,
        "response.failed" | "response.incomplete" | "error" => Piece::Failed(code()),
        _ => Piece::Other,
    }
}

/// What to tell the person when a plan request fails (never any pass).
pub fn error_message(status: u16, code: &str) -> String {
    match (status, code) {
        (_, "subscription_sharing_usage_limit_exceeded") | (429, _) => format!("Your ChatGPT plan's usage for apps is used up for now. See {USAGE_PAGE}, or sign out in Settings to use your other AI."),
        (_, "subscription_sharing_user_not_eligible") => "OpenAI says this ChatGPT account can't use its plan in other apps. Sign out in Settings to use your other AI.".into(),
        (401, _) => "ChatGPT didn't accept the sign-in. Sign in again in Settings \u{2192} General.".into(),
        (403, _) => "OpenAI blocked this request (plan use may not be available for your account or where you are).".into(),
        (503, _) | (_, "subscription_sharing_usage_unavailable") => "ChatGPT plan usage isn't available right now. Try again in a little while.".into(),
        (0, _) => "Can't reach ChatGPT. Check the internet connection and try again.".into(),
        (s, c) => format!("ChatGPT couldn't answer ({s} {}). Try again.", c.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JWKS_FIXTURE: &str = r#"{"keys": [{"kty": "RSA", "kid": "t1", "alg": "RS256", "n": "kZVpZrmj2yWvlhkspEx2fiWGrb2fS4iN0EujyHlV49h4zWZQIvwJfl6lewypJfFJDyZa7Ec-ju02IMuVAAxjYm8SfX_xfJwesb5MURtr-NrDHaMw_WF9ogH9dF8hBImqSTnCG-fYutdogBt1XtQl7_GmVwHRVYR8VqtBBIXce9VifuT8pMKBei3UvIIU-2CxSsNmlKDxyWF2opQZ2bibRx3ZK2eNZXXKTbrFF9WGfybju1lgcxHbcJj1_L7UW3Cm3VFlUrY34sUb1hnc5EzkuiA3aajFtYZofF46C4YBUTss96sv8Z1NAS2fPByF8J-6RLyBM9Z9M5fTFNZINxVVsw", "e": "AQAB"}]}"#;
    const TOKEN_FIXTURE: &str = "eyJhbGciOiAiUlMyNTYiLCAia2lkIjogInQxIn0.eyJpc3MiOiAiaHR0cHM6Ly9hdXRoLm9wZW5haS5jb20iLCAiYXVkIjogImNsaWVudC0xIiwgInN1YiI6ICJ1c2VyLTEiLCAibm9uY2UiOiAibi0xIiwgImV4cCI6IDIwMDAwMDAwMDB9.VSdobfVIFOhwqFbTnYUE_DnrkFKxKR0PebQaFrSIpPgAaTrihOo2h3zhTMqeMkC4AVjKtlTocvjBYT-8zOo_dyqTrZdllfSk86sd8EULqcykRZrwo-58coHaBd59JQTU6CW8x4fHt5_HqfLv61FXLiyfUB3WZHrt-omWF5o0yG5RHk4qWc-n1e9XKPHpCSNpAW-VfQ4wQ7E-96yAbHjq39OdHPB5PaYbDFqxyUSU0rHQRDF9M6XbHFbjM2gQC2myj4r9basxnah4uOX0ZDiOEI_AaieF9BQslfqYvyWixr5bJwy4CeIrp3gSPLQGOgn1L-1XmxvILlDpAYGjAPit3Q";

    #[test]
    fn the_sign_in_page_is_asked_the_way_openai_says() {
        let u = authorize_url("", "urn:uuid:abc", "http://127.0.0.1:5000/auth/callback", "chal", "st", "no");
        assert!(u.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        for part in ["client_id=dynamic_agent_client", "agent_name_hint=Bot%20Chat", "ext_agent_host_id=urn%3Auuid%3Aabc", "response_type=code", "redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fauth%2Fcallback", "resource=https%3A%2F%2Fapi.openai.com%2Fv1", "code_challenge=chal", "code_challenge_method=S256", "state=st", "nonce=no", "chatgpt.tokens.use.direct", "offline_access"] {
            assert!(u.contains(part), "{part} in {u}");
        }
        // Signing in again uses the number we were given, and doesn't register afresh.
        let again = authorize_url("client-1", "urn:uuid:abc", "http://127.0.0.1:5000/auth/callback", "c", "s", "n");
        assert!(again.contains("client_id=client-1") && !again.contains("agent_name_hint"));
    }

    #[test]
    fn only_the_answer_to_our_own_request_is_taken() {
        assert_eq!(callback("/auth/callback?code=abc&state=st&client_id=client-1", "st", "").unwrap(), ("abc".into(), "client-1".into()));
        assert_eq!(callback("/auth/callback?code=abc&state=st", "st", "client-1").unwrap(), ("abc".into(), "client-1".into()));
        assert!(callback("/auth/callback?code=abc&state=other&client_id=client-1", "st", "").is_err(), "wrong state");
        assert!(callback("/auth/callback?code=abc&state=st", "st", "").is_err(), "first sign-in must name us");
        assert!(callback("/auth/callback?code=abc&state=st&client_id=client-2", "st", "client-1").is_err(), "a different number");
        assert!(callback("/auth/callback?error=access_denied&state=st", "st", "").unwrap_err().contains("chose not"));
    }

    #[test]
    fn the_identity_pass_is_really_checked() {
        let jwks: Value = serde_json::from_str(JWKS_FIXTURE).unwrap();
        assert_eq!(check_id_token(TOKEN_FIXTURE, &jwks, "client-1", "n-1", 1_900_000_000).unwrap(), "user-1");
        assert!(check_id_token(TOKEN_FIXTURE, &jwks, "client-2", "n-1", 1_900_000_000).is_err(), "meant for someone else");
        assert!(check_id_token(TOKEN_FIXTURE, &jwks, "client-1", "n-2", 1_900_000_000).is_err(), "an old answer replayed");
        assert!(check_id_token(TOKEN_FIXTURE, &jwks, "client-1", "n-1", 2_100_000_000).is_err(), "run out");
        // Changed words, same signature.
        let mut parts: Vec<&str> = TOKEN_FIXTURE.split('.').collect();
        let forged = crate::google::b64url(br#"{"iss":"https://auth.openai.com","aud":"client-1","sub":"intruder","nonce":"n-1","exp":2000000000}"#);
        parts[1] = &forged;
        assert!(check_id_token(&parts.join("."), &jwks, "client-1", "n-1", 1_900_000_000).is_err(), "forged");
        assert!(allows_plan("openid chatgpt.tokens.use.direct offline_access"));
        assert!(!allows_plan("openid profile email"), "signed in, but plan use not allowed");
    }

    #[test]
    fn a_chat_is_rewritten_for_the_plan_the_way_openai_accepts_it() {
        let chat = json!({"model": "m", "max_completion_tokens": 4096, "stream": true, "messages": [
            {"role": "developer", "content": "You are Ada."},
            {"role": "user", "content": [{"type": "text", "text": "what is this?"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,AA=="}}]},
            {"role": "assistant", "content": "A cat."},
            {"role": "user", "content": "thanks"}]});
        let b: Value = serde_json::from_str(&responses_body(&chat.to_string())).unwrap();
        assert_eq!(b["model"], "m");
        assert_eq!(b["instructions"], "You are Ada.");
        assert_eq!(b["store"], false);
        assert_eq!(b["stream"], true);
        assert!(b.get("max_completion_tokens").is_none() && b.get("max_output_tokens").is_none() && b.get("messages").is_none());
        assert_eq!(b["input"][0]["content"][0], json!({"type": "input_text", "text": "what is this?"}));
        assert_eq!(b["input"][0]["content"][1], json!({"type": "input_image", "image_url": "data:image/png;base64,AA=="}));
        assert_eq!(b["input"][1], json!({"role": "assistant", "content": "A cat."}));
        assert_eq!(b["input"][2], json!({"role": "user", "content": "thanks"}));
    }

    #[test]
    fn the_answer_is_only_good_once_openai_says_it_finished() {
        assert_eq!(read_event(&json!({"type": "response.output_text.delta", "delta": "Hi"})), Piece::Text("Hi".into()));
        assert_eq!(read_event(&json!({"type": "response.completed"})), Piece::Done);
        assert_eq!(read_event(&json!({"type": "response.failed", "response": {"error": {"code": "subscription_sharing_usage_limit_exceeded"}}})), Piece::Failed("subscription_sharing_usage_limit_exceeded".into()));
        assert!(matches!(read_event(&json!({"type": "response.incomplete"})), Piece::Failed(_)));
        assert!(matches!(read_event(&json!({"type": "error", "code": "x"})), Piece::Failed(c) if c == "x"));
        assert_eq!(read_event(&json!({"type": "response.created"})), Piece::Other);
        assert!(error_message(429, "subscription_sharing_usage_limit_exceeded").contains(USAGE_PAGE));
        assert!(error_message(403, "subscription_sharing_user_not_eligible").contains("can't use"));
        assert!(error_message(401, "").contains("Sign in again"));
        assert!(error_message(0, "").contains("internet"));
        assert_eq!(listed_models(&json!({"models": [{"slug": "gpt-a", "visibility": "list"}, {"slug": "hidden", "visibility": "hide"}, {"slug": "bad\"name", "visibility": "list"}]})), vec!["gpt-a".to_string()]);
    }
}
