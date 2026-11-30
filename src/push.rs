//! Messages to your phone when Bot Chat isn't open on it: Web Push, which an
//! iPhone allows for a web app on the Home Screen (iOS 16.4 and later).
//!
//! The phone gives this PC an address at Apple (its "subscription"); a message
//! is encrypted for the phone (RFC 8291, aes128gcm) and posted there, signed
//! with this PC's own key (VAPID, RFC 8292). Apple only passes it on and can't
//! read it. The PC's key is kept in Windows Credential Manager ("BotChat/push");
//! the phone's address in push.json in Bot Chat's folder.

use aes_gcm::aead::{Aead, KeyInit};
use hkdf::Hkdf;
use p256::ecdsa::signature::Signer;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TARGET: &str = "BotChat/push";
/// Who to contact about these messages (the push services ask for it): this app, not the person.
const CONTACT: &str = "mailto:botchat@example.com";

/// Where one phone receives messages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sub {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::model::app_dir()?.join("push.json"))
}

pub fn subs() -> Vec<Sub> {
    file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_subs(list: &[Sub]) {
    if let Some(f) = file() {
        let _ = std::fs::write(f, serde_json::to_string(list).unwrap_or_default());
    }
}

/// Only the phone makers' own push services are sent to.
pub fn endpoint_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split('/').next().unwrap_or("");
    url.len() <= 1000 && !url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\') && (host == "web.push.apple.com" || host == "fcm.googleapis.com" || host == "updates.push.services.mozilla.com" || host.ends_with(".notify.windows.com") || host.ends_with(".push.apple.com"))
}

/// A phone's subscription, checked: an allowed address and keys of the right size.
pub fn subscription(body: &str) -> Result<Sub, &'static str> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "not JSON")?;
    let endpoint = v["endpoint"].as_str().unwrap_or("").to_string();
    let p256dh = v["keys"]["p256dh"].as_str().unwrap_or("").to_string();
    let auth = v["keys"]["auth"].as_str().unwrap_or("").to_string();
    if !endpoint_ok(&endpoint) {
        return Err("that isn't a phone's push address");
    }
    let ok = |s: &str, n: usize| crate::google::b64_decode(s).is_some_and(|b| b.len() == n);
    if !ok(&p256dh, 65) || !ok(&auth, 16) {
        return Err("the phone's keys aren't right");
    }
    Ok(Sub { endpoint, p256dh, auth })
}

/// Remembers a phone (one entry per address).
pub fn add(sub: Sub) {
    let mut list = subs();
    list.retain(|s| s.endpoint != sub.endpoint);
    list.push(sub);
    list.truncate(10);
    save_subs(&list);
}

fn secret_key() -> Result<p256::SecretKey, String> {
    let entry = keyring::Entry::new_with_target(TARGET, "BotChat", "push").map_err(|_| "Windows Credential Manager isn't available.".to_string())?;
    if let Some(k) = entry.get_password().ok().and_then(|t| crate::google::b64_decode(&t)).and_then(|b| p256::SecretKey::from_slice(&b).ok()) {
        return Ok(k);
    }
    let mut bytes = [0u8; 32];
    loop {
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        if let Ok(k) = p256::SecretKey::from_slice(&bytes) {
            entry.set_password(&crate::google::b64url(&bytes)).map_err(|_| "Couldn't save the phone message key.".to_string())?;
            return Ok(k);
        }
    }
}

/// This PC's public key, for the phone to subscribe with (base64url, 65 bytes).
pub fn public_key() -> Result<String, String> {
    Ok(crate::google::b64url(secret_key()?.public_key().to_encoded_point(false).as_bytes()))
}

/// The signed note that says this PC is allowed to send (VAPID JWT, ES256).
pub fn vapid_jwt(audience: &str, key: &p256::SecretKey, now: u64) -> String {
    let b = |v: serde_json::Value| crate::google::b64url(v.to_string().as_bytes());
    let head = b(serde_json::json!({ "typ": "JWT", "alg": "ES256" }));
    let claims = b(serde_json::json!({ "aud": audience, "exp": now + 12 * 3600, "sub": CONTACT }));
    let signing = format!("{head}.{claims}");
    let sig: p256::ecdsa::Signature = p256::ecdsa::SigningKey::from(key).sign(signing.as_bytes());
    format!("{signing}.{}", crate::google::b64url(&sig.to_bytes()))
}

/// The message encrypted for one phone (RFC 8291, aes128gcm). `server` and
/// `salt` are fresh for every message (passed in so it can be checked).
pub fn encrypt(payload: &[u8], ua_public: &[u8], auth: &[u8], server: &p256::SecretKey, salt: &[u8; 16]) -> Result<Vec<u8>, String> {
    let ua = p256::PublicKey::from_sec1_bytes(ua_public).map_err(|_| "the phone's key isn't valid".to_string())?;
    let as_public = server.public_key().to_encoded_point(false);
    let shared = p256::ecdh::diffie_hellman(server.to_nonzero_scalar(), ua.as_affine());
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(ua_public);
    info.extend_from_slice(as_public.as_bytes());
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth), shared.raw_secret_bytes()).expand(&info, &mut ikm).map_err(|_| "key")?;
    let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).map_err(|_| "key")?;
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce).map_err(|_| "key")?;
    let mut plain = payload.to_vec();
    plain.push(2); // the last (and only) record
    let cipher = aes_gcm::Aes128Gcm::new_from_slice(&cek).map_err(|_| "key")?;
    let sealed = cipher.encrypt(aes_gcm::Nonce::from_slice(&nonce), plain.as_slice()).map_err(|_| "encrypt")?;
    let mut out = Vec::with_capacity(86 + sealed.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&4096u32.to_be_bytes());
    out.push(65);
    out.extend_from_slice(as_public.as_bytes());
    out.extend_from_slice(&sealed);
    Ok(out)
}

// ---------- not while you're looking at it on the phone ----------

static SEEN: Mutex<Option<HashMap<u64, Instant>>> = Mutex::new(None);

/// The phone just showed this chat (it asked for its messages).
pub fn seen(chat: u64) {
    if let Ok(mut s) = SEEN.lock() {
        s.get_or_insert_with(HashMap::new).insert(chat, Instant::now());
    }
}

/// The phone has this chat open right now (asked for it in the last 12 seconds).
pub fn looking(chat: u64) -> bool {
    SEEN.lock().ok().and_then(|s| s.as_ref().and_then(|m| m.get(&chat).copied())).is_some_and(|t| t.elapsed() < Duration::from_secs(12))
}

/// What the phone shows: who, and the start of what they said.
pub fn payload(title: &str, body: &str, chat: u64) -> Vec<u8> {
    serde_json::json!({ "title": title, "body": body.chars().take(160).collect::<String>(), "chat": chat }).to_string().into_bytes()
}

/// Sends a message to every phone that turned them on (in the background).
/// A phone that has gone (its address is no longer valid) is forgotten.
pub fn send(title: &str, body: &str, chat: u64) {
    let list = subs();
    if list.is_empty() {
        return;
    }
    let message = payload(title, body, chat);
    std::thread::spawn(move || {
        let mut gone = Vec::new();
        for s in &list {
            match send_one(s, &message) {
                Ok(404 | 410) => gone.push(s.endpoint.clone()),
                Ok(code) if !(200..300).contains(&code) => eprintln!("Phone message not accepted ({code})"),
                Err(e) => eprintln!("Phone message failed: {e}"),
                _ => {}
            }
        }
        if !gone.is_empty() {
            let mut now = subs();
            now.retain(|s| !gone.contains(&s.endpoint));
            save_subs(&now);
        }
    });
}

/// Sends one message; returns the push service's answer (201 = taken).
pub fn send_one(s: &Sub, message: &[u8]) -> Result<u16, String> {
    let key = secret_key()?;
    let ua = crate::google::b64_decode(&s.p256dh).ok_or("bad key")?;
    let auth = crate::google::b64_decode(&s.auth).ok_or("bad key")?;
    let mut salt = [0u8; 16];
    let mut eph = [0u8; 32];
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    let server = loop {
        getrandom::fill(&mut eph).map_err(|e| e.to_string())?;
        if let Ok(k) = p256::SecretKey::from_slice(&eph) {
            break k;
        }
    };
    let body = encrypt(message, &ua, &auth, &server, &salt)?;
    let origin = {
        let rest = s.endpoint.trim_start_matches("https://");
        format!("https://{}", rest.split('/').next().unwrap_or(""))
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let jwt = vapid_jwt(&origin, &key, now);
    let public = public_key()?;
    let path = std::env::temp_dir().join(format!("botchat-push-{}-{}.bin", std::process::id(), now));
    std::fs::write(&path, &body).map_err(|e| e.to_string())?;
    let config = format!(
        "url = \"{}\"\nrequest = \"POST\"\nmax-time = 20\nsilent\nheader = \"authorization: vapid t={jwt}, k={public}\"\nheader = \"content-encoding: aes128gcm\"\nheader = \"content-type: application/octet-stream\"\nheader = \"ttl: 86400\"\nheader = \"urgency: high\"\ndata-binary = \"@{}\"\nwrite-out = \"\\n#status#%{{http_code}}\"\n",
        s.endpoint,
        path.display().to_string().replace('\\', "/")
    );
    let result = crate::google::curl(config);
    let _ = std::fs::remove_file(&path);
    result.map(|(code, _)| code)
}

/// The phone's helper that shows messages when Bot Chat isn't open (a service worker).
pub const WORKER: &str = r#"self.addEventListener('install',e=>self.skipWaiting());
self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));
self.addEventListener('push',e=>{let d={};try{d=e.data?e.data.json():{};}catch(_){d={body:e.data?e.data.text():''};}
 const title=d.title||'Bot Chat';e.waitUntil(self.registration.showNotification(title,{body:d.body||'',tag:'chat-'+(d.chat||0),data:{chat:d.chat||0},icon:'/apple-touch-icon.png',badge:'/apple-touch-icon.png'}));});
self.addEventListener('notificationclick',e=>{e.notification.close();const chat=(e.notification.data||{}).chat||0;const url='/?chat='+chat;
 e.waitUntil(self.clients.matchAll({type:'window',includeUncontrolled:true}).then(list=>{for(const c of list){c.postMessage({open:chat});return c.focus();}return self.clients.openWindow(url);}));});
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> p256::SecretKey {
        p256::SecretKey::from_slice(&[n; 32]).unwrap()
    }

    /// The phone's side of RFC 8291, to check what was sent can be read.
    fn decrypt(body: &[u8], ua: &p256::SecretKey, auth: &[u8]) -> Vec<u8> {
        let salt = &body[0..16];
        assert_eq!(u32::from_be_bytes(body[16..20].try_into().unwrap()), 4096);
        assert_eq!(body[20], 65);
        let as_public = &body[21..86];
        let server = p256::PublicKey::from_sec1_bytes(as_public).unwrap();
        let shared = p256::ecdh::diffie_hellman(ua.to_nonzero_scalar(), server.as_affine());
        let ua_public = ua.public_key().to_encoded_point(false);
        let mut info = b"WebPush: info\0".to_vec();
        info.extend_from_slice(ua_public.as_bytes());
        info.extend_from_slice(as_public);
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(auth), shared.raw_secret_bytes()).expand(&info, &mut ikm).unwrap();
        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).unwrap();
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce).unwrap();
        let mut plain = aes_gcm::Aes128Gcm::new_from_slice(&cek).unwrap().decrypt(aes_gcm::Nonce::from_slice(&nonce), &body[86..]).unwrap();
        assert_eq!(plain.pop(), Some(2));
        plain
    }

    #[test]
    fn a_message_is_encrypted_so_only_the_phone_can_read_it() {
        let phone = key(7);
        let phone_public = phone.public_key().to_encoded_point(false);
        let auth = [9u8; 16];
        let message = payload("Tess", "Your homework plan is ready", 10);
        let body = encrypt(&message, phone_public.as_bytes(), &auth, &key(3), &[5u8; 16]).unwrap();
        assert_eq!(decrypt(&body, &phone, &auth), message);
        // Another phone's key can't read it.
        let wrong = std::panic::catch_unwind(|| decrypt(&body, &key(8), &auth));
        assert!(wrong.is_err());
    }

    #[test]
    fn the_sender_signs_a_note_the_push_service_can_check() {
        let k = key(4);
        let jwt = vapid_jwt("https://web.push.apple.com", &k, 1_800_000_000);
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: serde_json::Value = serde_json::from_slice(&crate::google::b64_decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://web.push.apple.com");
        assert_eq!(claims["exp"], 1_800_000_000u64 + 43_200);
        use p256::ecdsa::signature::Verifier;
        let sig = p256::ecdsa::Signature::from_slice(&crate::google::b64_decode(parts[2]).unwrap()).unwrap();
        assert!(p256::ecdsa::VerifyingKey::from(k.public_key()).verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig).is_ok());
    }

    /// Sends a real message to the phones that signed up (run with --ignored); prints only the answer codes.
    #[test]
    #[ignore]
    fn a_real_message_reaches_the_phone() {
        let list = subs();
        assert!(!list.is_empty(), "no phone has signed up");
        for s in &list {
            let code = send_one(s, &payload("Dottie", "Hi Max, this is a test message from Bot Chat. If you can see it, phone messages work.", 2)).expect("sent");
            println!("{} answered {code}", s.endpoint.trim_start_matches("https://").split('/').next().unwrap_or(""));
            assert!((200..300).contains(&code), "{code}");
        }
    }

    #[test]
    fn only_real_push_services_and_proper_keys_are_accepted() {
        let p = crate::google::b64url(key(7).public_key().to_encoded_point(false).as_bytes());
        let a = crate::google::b64url(&[1u8; 16]);
        let good = format!(r#"{{"endpoint":"https://web.push.apple.com/QAbc123","keys":{{"p256dh":"{p}","auth":"{a}"}}}}"#);
        assert!(subscription(&good).is_ok());
        assert!(subscription(&good.replace("web.push.apple.com", "evil.example.com")).is_err());
        assert!(subscription(&good.replace("https://", "http://")).is_err());
        assert!(subscription(&good.replace(&a, "short")).is_err());
        assert!(endpoint_ok("https://fcm.googleapis.com/fcm/send/x"));
        assert!(!looking(424242));
        seen(424242);
        assert!(looking(424242));
    }
}
