//! Signing in to online plug-in tool servers (the MCP way: OAuth with PKCE, where Bot Chat
//! registers itself with the service, so no app setup is needed). The browser shows the
//! service's own sign-in page; Bot Chat only ever sees the passes it hands back. The
//! long-lived one is kept in the system key store; the short-lived one only in memory.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where a service signs people in, found from the tool server's address.
#[derive(Clone, Debug, PartialEq)]
pub struct Auth {
    pub auth_url: String,
    pub token_url: String,
    pub register_url: String,
    pub resource: String,
}

/// What's kept after signing in (small on purpose: the key store has a size limit).
#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    client_id: String,
    token_url: String,
    resource: String,
    refresh: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Working,
    Done(Result<String, String>),
}

static STATUS: Mutex<BTreeMap<String, Status>> = Mutex::new(BTreeMap::new());
/// Short-lived passes by server name, with when they stop working.
static ACCESS: Mutex<BTreeMap<String, (String, Instant)>> = Mutex::new(BTreeMap::new());

fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new_with_target(&format!("BotChat/tool/{name}"), "BotChat", name).map_err(|_| "The system key store isn't available.".to_string())
}

fn kept(name: &str) -> Option<Kept> {
    entry(name).ok()?.get_password().ok().and_then(|t| serde_json::from_str(&t).ok())
}

pub fn signed_in(name: &str) -> bool {
    kept(name).is_some_and(|k| !k.refresh.is_empty()) || ACCESS.lock().is_ok_and(|a| a.contains_key(name))
}

pub fn sign_out(name: &str) {
    if let Ok(e) = entry(name) {
        let _ = e.delete_credential();
    }
    if let Ok(mut a) = ACCESS.lock() {
        a.remove(name);
    }
    if let Ok(mut s) = STATUS.lock() {
        s.remove(name);
    }
}

pub fn status(name: &str) -> Option<Status> {
    STATUS.lock().ok()?.get(name).cloned()
}

pub(crate) fn set_status(name: &str, s: Status) {
    if let Ok(mut m) = STATUS.lock() {
        m.insert(name.to_string(), s);
    }
}

pub(crate) fn get_json(url: &str) -> Option<Value> {
    if !crate::mcp::web_address(url) {
        return None;
    }
    let (status, body) = crate::google::curl(format!("url = \"{url}\"\nmax-time = 15\nsilent\nheader = \"accept: application/json\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n")).ok()?;
    (status == 200).then(|| serde_json::from_str(&body).ok()).flatten()
}

fn origin_and_path(url: &str) -> (String, String) {
    let scheme_end = url.find("://").map(|i| i + 3).unwrap_or(0);
    let path_start = url[scheme_end..].find('/').map(|i| scheme_end + i).unwrap_or(url.len());
    let path = url[path_start..].split(['?', '#']).next().unwrap_or("").trim_end_matches('/').to_string();
    (url[..path_start].to_string(), path)
}

/// Builds the sign-in addresses from the two discovery documents, refusing anything but https (or this computer).
fn auth_from(server_url: &str, prm: Option<&Value>, meta: &Value) -> Result<Auth, String> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let a = Auth {
        auth_url: s(meta, "authorization_endpoint"),
        token_url: s(meta, "token_endpoint"),
        register_url: s(meta, "registration_endpoint"),
        resource: prm.map(|p| s(p, "resource")).filter(|r| !r.is_empty()).unwrap_or_else(|| server_url.to_string()),
    };
    if a.register_url.is_empty() {
        return Err("This service doesn't let apps like Bot Chat set up a sign-in by themselves yet.".into());
    }
    if ![&a.auth_url, &a.token_url, &a.register_url, &a.resource].iter().all(|u| crate::mcp::web_address(u)) {
        return Err("This service's sign-in addresses aren't safe to use (they must be https).".into());
    }
    let methods = meta.get("code_challenge_methods_supported").and_then(Value::as_array);
    if methods.is_some_and(|m| !m.iter().any(|x| x == "S256")) {
        return Err("This service's sign-in isn't the secure kind Bot Chat uses (PKCE).".into());
    }
    Ok(a)
}

/// Finds where the tool server's service signs people in.
pub fn discover(server_url: &str) -> Result<Auth, String> {
    let (origin, path) = origin_and_path(server_url);
    let prm = get_json(&format!("{origin}/.well-known/oauth-protected-resource{path}")).or_else(|| get_json(&format!("{origin}/.well-known/oauth-protected-resource")));
    let issuer = prm.as_ref().and_then(|p| p.pointer("/authorization_servers/0")).and_then(Value::as_str).unwrap_or(&origin).trim_end_matches('/').to_string();
    let (io, ip) = origin_and_path(&issuer);
    let meta = get_json(&format!("{io}/.well-known/oauth-authorization-server{ip}"))
        .or_else(|| get_json(&format!("{io}/.well-known/oauth-authorization-server")))
        .or_else(|| get_json(&format!("{io}/.well-known/openid-configuration")))
        .ok_or("Couldn't find this service's sign-in page.")?;
    auth_from(server_url, prm.as_ref(), &meta)
}

pub(crate) fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let mut config = format!("url = \"{url}\"\nrequest = \"POST\"\nmax-time = 30\nsilent\nheader = \"accept: application/json\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n");
    for (k, v) in fields {
        config.push_str(&format!("data = \"{k}={}\"\n", crate::google::pct(v)));
    }
    let (status, body) = crate::google::curl(config)?;
    Ok((status, serde_json::from_str(&body).unwrap_or_default()))
}

fn remember_access(name: &str, v: &Value) -> Option<String> {
    let t = v.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty() && !t.chars().any(|c| c == '"' || c == '\\' || c.is_control()))?;
    let life = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).clamp(60, 24 * 3600);
    if let Ok(mut a) = ACCESS.lock() {
        a.insert(name.to_string(), (t.to_string(), Instant::now() + Duration::from_secs(life.saturating_sub(60))));
    }
    Some(t.to_string())
}

/// The pass to send with this server's requests, renewed when it has run out. None when not signed in.
pub fn bearer(name: &str) -> Option<String> {
    if let Some((t, until)) = ACCESS.lock().ok()?.get(name).cloned() {
        if Instant::now() < until {
            return Some(t);
        }
    }
    let k = kept(name).filter(|k| !k.refresh.is_empty())?;
    let (status, v) = post_form(&k.token_url, &[("grant_type", "refresh_token"), ("refresh_token", &k.refresh), ("client_id", &k.client_id), ("resource", &k.resource)]).ok()?;
    if status != 200 {
        return None;
    }
    if let Some(r) = v.get("refresh_token").and_then(Value::as_str).filter(|r| !r.is_empty() && *r != k.refresh) {
        let _ = entry(name).and_then(|e| e.set_password(&serde_json::to_string(&Kept { refresh: r.to_string(), ..k.clone() }).unwrap_or_default()).map_err(|e| e.to_string()));
    }
    remember_access(name, &v)
}

/// Starts signing in to a tool server in the background (Settings shows how it went).
pub fn sign_in(server: crate::mcp::Server, ctx: egui::Context) {
    if status(&server.name) == Some(Status::Working) {
        return;
    }
    set_status(&server.name, Status::Working);
    std::thread::spawn(move || {
        let r = sign_in_with(&server, crate::outlook::open_browser).map(|_| format!("Signed in to {}.", server.name));
        crate::mcp::forget_tools();
        set_status(&server.name, Status::Done(r));
        ctx.request_repaint();
    });
}

/// The whole sign-in: find the service, register Bot Chat with it, open its page, wait for the answer, swap it for passes.
pub fn sign_in_with(server: &crate::mcp::Server, open: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
    use crate::google::pct;
    let a = discover(&server.url)?;
    let listener = tiny_http::Server::http("127.0.0.1:0").map_err(|e| format!("Couldn't listen for the sign-in answer ({e})."))?;
    let port = listener.server_addr().to_ip().map(|a| a.port()).ok_or("Couldn't listen for the sign-in answer.")?;
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let reg = json!({ "client_name": "Bot Chat", "redirect_uris": [redirect], "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"], "token_endpoint_auth_method": "none" });
    let data = reg.to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let (status, body) = crate::google::curl(format!("url = \"{}\"\nrequest = \"POST\"\nmax-time = 30\nsilent\nheader = \"content-type: application/json\"\nheader = \"accept: application/json\"\ndata-binary = \"{data}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n", a.register_url))?;
    let client_id = serde_json::from_str::<Value>(&body).ok().and_then(|v| v.get("client_id").and_then(Value::as_str).map(str::to_string)).filter(|c| (200..300).contains(&status) && !c.is_empty() && c.len() < 500).ok_or_else(|| format!("The service wouldn't let Bot Chat set up a sign-in (HTTP {status})."))?;
    let verifier: String = format!("{}{}", crate::phone::new_token()?, crate::phone::new_token()?).chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect();
    let state: String = crate::phone::new_token()?.chars().filter(|c| c.is_ascii_alphanumeric()).take(32).collect();
    let sep = if a.auth_url.contains('?') { '&' } else { '?' };
    let url = format!(
        "{}{sep}response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&resource={}",
        a.auth_url,
        pct(&client_id),
        pct(&redirect),
        pct(&crate::google::b64url(&crate::google::sha256(verifier.as_bytes()))),
        pct(&state),
        pct(&a.resource)
    );
    open(&url)?;
    let started = Instant::now();
    let code = loop {
        if started.elapsed() > Duration::from_secs(300) {
            return Err("Nothing came back from the sign-in page in five minutes. Try again.".into());
        }
        let Ok(Some(req)) = listener.recv_timeout(Duration::from_millis(500)) else { continue };
        let asked = req.url().to_string();
        if !asked.starts_with("/callback") {
            let _ = req.respond(tiny_http::Response::from_string("").with_status_code(404));
            continue;
        }
        let answer = callback(&asked, &state);
        let page = if answer.is_ok() { "Signed in. You can close this tab and go back to Bot Chat." } else { "That didn't work. Go back to Bot Chat to see why. You can close this tab." };
        let html = format!("<!doctype html><meta charset=\"utf-8\"><title>Bot Chat</title><body style=\"font:18px system-ui;margin:60px;\">{page}</body>");
        let _ = req.respond(tiny_http::Response::from_string(html).with_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap()));
        break answer?;
    };
    let (status, v) = post_form(&a.token_url, &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("client_id", &client_id), ("code_verifier", &verifier), ("resource", &a.resource)])?;
    if status != 200 {
        return Err(format!("The service didn't finish the sign-in (HTTP {status})."));
    }
    remember_access(&server.name, &v).ok_or("The service didn't hand back a pass.")?;
    let refresh = v.get("refresh_token").and_then(Value::as_str).unwrap_or("").to_string();
    // shortcut: a service that gives no refresh pass needs signing in again when the short one runs out.
    if !refresh.is_empty() {
        let k = Kept { client_id, token_url: a.token_url, resource: a.resource, refresh };
        entry(&server.name)?.set_password(&serde_json::to_string(&k).map_err(|e| e.to_string())?).map_err(|_| "Couldn't save the sign-in in the system key store.".to_string())?;
    }
    Ok(())
}

/// The one-time code the sign-in page sent back, if it's the answer to this request.
fn callback(url: &str, state: &str) -> Result<String, String> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let get = |key: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| crate::google::pct_decode(v)));
    if let Some(e) = get("error") {
        return Err(if e == "access_denied" { "You chose not to allow it, so it isn't connected.".into() } else { format!("The service said: {}", e.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect::<String>()) });
    }
    if get("state").as_deref() != Some(state) {
        return Err("That answer wasn't for this sign-in. Try again.".into());
    }
    get("code").filter(|c| !c.is_empty() && c.len() < 4000).ok_or_else(|| "The service didn't send a sign-in code. Try again.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_from_needs_registration_and_https() {
        let meta = json!({"authorization_endpoint": "https://a.test/authorize", "token_endpoint": "https://a.test/token", "registration_endpoint": "https://a.test/register", "code_challenge_methods_supported": ["S256"]});
        let a = auth_from("https://mcp.a.test/mcp", Some(&json!({"resource": "https://mcp.a.test/mcp"})), &meta).unwrap();
        assert_eq!(a.register_url, "https://a.test/register");
        let mut no_reg = meta.clone();
        no_reg["registration_endpoint"] = json!(null);
        assert!(auth_from("https://mcp.a.test/mcp", None, &no_reg).is_err());
        let mut plain_http = meta.clone();
        plain_http["token_endpoint"] = json!("http://evil.test/token");
        assert!(auth_from("https://mcp.a.test/mcp", None, &plain_http).is_err());
        let mut no_pkce = meta;
        no_pkce["code_challenge_methods_supported"] = json!(["plain"]);
        assert!(auth_from("https://mcp.a.test/mcp", None, &no_pkce).is_err());
    }

    #[test]
    fn callback_checks_state() {
        assert_eq!(callback("/callback?code=abc&state=s1", "s1"), Ok("abc".to_string()));
        assert!(callback("/callback?code=abc&state=other", "s1").is_err());
        assert!(callback("/callback?error=access_denied&state=s1", "s1").unwrap_err().contains("chose not"));
    }

    #[test]
    fn origin_and_path_split() {
        assert_eq!(origin_and_path("https://mcp.notion.com/mcp"), ("https://mcp.notion.com".to_string(), "/mcp".to_string()));
        assert_eq!(origin_and_path("https://mcp.vercel.com"), ("https://mcp.vercel.com".to_string(), String::new()));
    }

    /// The whole sign-in against the pretend one in tools/mcp_test_server.py, then a tool call with the pass.
    #[test]
    #[ignore]
    fn live_sign_in_with_test_server() {
        use std::io::BufRead;
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mcp_test_server.py");
        let mut child = std::process::Command::new("py").args([script, "--http", "0"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        struct Stop(u32);
        impl Drop for Stop {
            fn drop(&mut self) {
                let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &self.0.to_string()]).output();
            }
        }
        let _stop = Stop(child.id());
        let mut port = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut port).unwrap();
        let name = "bctest-signin";
        sign_out(name);
        let s = crate::mcp::Server { name: name.into(), url: format!("http://127.0.0.1:{}/mcp-auth", port.trim()), on: true, ..Default::default() };
        assert!(crate::mcp::list_tools(&s).unwrap_err().contains("sign-in"), "without signing in it's refused");
        // The "browser": follow the sign-in page's redirect back to Bot Chat's listener.
        sign_in_with(&s, |url| {
            let url = url.to_string();
            std::thread::spawn(move || {
                let _ = std::process::Command::new(crate::CURL).args(["-s", "-L", "--max-time", "10", &url]).output();
            });
            Ok(())
        })
        .unwrap();
        assert!(signed_in(name));
        assert_eq!(crate::mcp::list_tools(&s).map(|t| t.len()), Ok(2));
        // The short pass runs out: the kept one renews it.
        ACCESS.lock().unwrap().clear();
        assert_eq!(bearer(name).as_deref(), Some("t1"));
        sign_out(name);
        assert!(!signed_in(name));
    }

    /// A real service's sign-in can be found (nothing is registered or signed in).
    #[test]
    #[ignore]
    fn live_discover_notion() {
        let a = discover("https://mcp.notion.com/mcp").unwrap();
        assert!(a.register_url.starts_with("https://"), "{a:?}");
    }
}
