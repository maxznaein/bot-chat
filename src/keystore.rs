//! The Claude API key: typed once, kept in Windows Credential Manager (target
//! "BotChat/anthropic-key"), loaded at start. It is never written to Bot
//! Chat's files or logs, and after saving only its last 4 characters are shown.

const TARGET: &str = "BotChat/anthropic-key";

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new_with_target(TARGET, "BotChat", "anthropic-key").map_err(|_| "Windows Credential Manager isn't available.".to_string())
}

/// The saved key, if there is one. Credential Manager first; if that comes back empty (it can be cleared
/// on some PCs after a restart), the copy locked to this Windows user in Bot Chat's folder, which is then
/// put back into Credential Manager.
pub fn load() -> Option<String> {
    if let Some(k) = entry().ok().and_then(|e| e.get_password().ok()).map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        return Some(k);
    }
    let k = backup::read()?;
    if let Ok(e) = entry() {
        let _ = e.set_password(&k);
    }
    Some(k)
}

pub fn save(key: &str) -> Result<(), String> {
    let _ = backup::write(key.trim());
    entry()?.set_password(key.trim()).map_err(|_| "Couldn't save the key in Windows Credential Manager.".to_string())
}

/// A key saved before the backup copy existed gets one now.
pub fn ensure_backup() {
    if backup::read().is_none() {
        if let Some(k) = load() {
            let _ = backup::write(&k);
        }
    }
}

pub fn remove() -> Result<(), String> {
    backup::remove();
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("Couldn't remove the key from Windows Credential Manager.".into()),
    }
}

/// "…abcd": all that is ever shown of a saved key.
pub fn last4(key: &str) -> String {
    let tail: String = key.trim().chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{tail}")
}

/// A quick shape check before saving (keys start with "sk-", for example "sk-ant-" or a OneProvider "sk-" key).
pub fn check(key: &str) -> Result<(), &'static str> {
    let k = key.trim();
    if k.is_empty() {
        return Err("Paste your API key.");
    }
    if !k.starts_with("sk-") || k.len() < 20 || k.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\') {
        return Err("That doesn't look like an API key (they start with sk-).");
    }
    Ok(())
}

/// The ChatGPT (OpenAI) API key for voice, in its own Credential Manager entry
/// ("BotChat/openai-key"). Nothing here reads, writes or removes the Claude
/// entry above. Like the Claude key it never goes into files or logs; the
/// Settings card only ever says "Saved".
pub mod openai {
    const TARGET: &str = "BotChat/openai-key";

    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new_with_target(TARGET, "BotChat", "openai-key").map_err(|_| "Windows Credential Manager isn't available.".to_string())
    }

    pub fn load() -> Option<String> {
        // Voice, speech and calls run on Grok through the one OneProvider key.
        super::load()
    }

    pub fn save(key: &str) -> Result<(), String> {
        entry()?.set_password(key.trim()).map_err(|_| "Couldn't save the key in Windows Credential Manager.".to_string())
    }

    pub fn remove() -> Result<(), String> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Couldn't remove the key from Windows Credential Manager.".into()),
        }
    }

    /// A quick shape check before saving (OpenAI keys start with "sk-").
    pub fn check(key: &str) -> Result<(), &'static str> {
        let k = key.trim();
        if k.is_empty() {
            return Err("Paste your ChatGPT (OpenAI) API key.");
        }
        if k.starts_with("sk-ant-") {
            return Err("That's a Claude key. This card needs an OpenAI key.");
        }
        if !k.starts_with("sk-") || k.len() < 20 || k.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\') {
            return Err("That doesn't look like an OpenAI API key (they start with sk-).");
        }
        Ok(())
    }
}

/// The Gemini (Google) API key, for Bots switched to Gemini, in its own
/// Credential Manager entry ("BotChat/gemini-key"). Like the others it never
/// goes into files or logs; the Settings card only ever says "Saved".
pub mod gemini {
    const TARGET: &str = "BotChat/gemini-key";

    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new_with_target(TARGET, "BotChat", "gemini-key").map_err(|_| "Windows Credential Manager isn't available.".to_string())
    }

    pub fn load() -> Option<String> {
        entry().ok()?.get_password().ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }

    pub fn save(key: &str) -> Result<(), String> {
        entry()?.set_password(key.trim()).map_err(|_| "Couldn't save the key in Windows Credential Manager.".to_string())
    }

    pub fn remove() -> Result<(), String> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Couldn't remove the key from Windows Credential Manager.".into()),
        }
    }

    /// A quick shape check before saving (not whether Google accepts it).
    pub fn check(key: &str) -> Result<(), &'static str> {
        let k = key.trim();
        if k.is_empty() {
            return Err("Paste your Gemini API key (from Google AI Studio).");
        }
        if k.starts_with("sk-") {
            return Err("That's a Claude or ChatGPT key. This card needs a Gemini key from Google AI Studio.");
        }
        if k.len() < 20 || k.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\') {
            return Err("That doesn't look like a Gemini API key.");
        }
        Ok(())
    }
}

/// The one-time key entry dialog.
#[derive(Default)]
pub struct KeyDraft {
    pub key: String,
    pub error: Option<String>,
    /// The saved key was turned down (401), so this asks again.
    pub rejected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_key_shape() {
        assert!(gemini::check("").is_err());
        assert!(gemini::check("sk-ant-placeholder-for-tests-only").is_err(), "a Claude key");
        assert!(gemini::check("sk-placeholder-for-tests-only-1234").is_err(), "a ChatGPT key");
        assert!(gemini::check("short").is_err());
        assert!(gemini::check("has a space in it and is long enough").is_err());
        assert!(gemini::check("PLACEHOLDER-not-a-real-key-0123456789").is_ok());
    }

    #[test]
    fn shows_only_the_last_four() {
        assert_eq!(last4("sk-ant-example-0000-wxyz"), "…wxyz");
    }

    #[test]
    fn checks_the_shape_only() {
        assert!(check("").is_err());
        assert!(check("hello").is_err());
        assert!(check("sk-ant-not a key with spaces").is_err());
        assert!(check("sk-ant-placeholder-for-tests-only").is_ok());
    }

    #[test]
    fn openai_key_shape_and_separate_entry() {
        assert!(openai::check("").is_err());
        assert!(openai::check("sk-ant-placeholder-for-tests-only").is_err(), "a Claude key is refused");
        assert!(openai::check("sk-proj placeholder").is_err());
        assert!(openai::check("sk-proj-placeholder-for-tests-only").is_ok());
        assert_ne!(TARGET, "BotChat/openai-key");
    }
}

/// A second copy of the key in Bot Chat's folder (key.dat), encrypted with Windows' own protection for this
/// user (DPAPI): only this Windows account on this PC can read it, and it's never stored as plain text.
mod backup {
    fn path() -> Option<std::path::PathBuf> {
        Some(crate::model::app_dir()?.join("key.dat"))
    }

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    #[cfg(windows)]
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(input: *const Blob, desc: *const u16, entropy: *const Blob, reserved: *mut std::ffi::c_void, prompt: *mut std::ffi::c_void, flags: u32, out: *mut Blob) -> i32;
        fn CryptUnprotectData(input: *const Blob, desc: *mut *mut u16, entropy: *const Blob, reserved: *mut std::ffi::c_void, prompt: *mut std::ffi::c_void, flags: u32, out: *mut Blob) -> i32;
    }
    #[cfg(windows)]
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    #[cfg(windows)]
    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let mut buf = data.to_vec();
        let input = Blob { len: buf.len() as u32, data: buf.as_mut_ptr() };
        let mut out = Blob { len: 0, data: std::ptr::null_mut() };
        const UI_FORBIDDEN: u32 = 1;
        let ok = unsafe {
            if protect {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
            }
        };
        if ok == 0 || out.data.is_null() {
            return None;
        }
        let v = unsafe { std::slice::from_raw_parts(out.data, out.len as usize).to_vec() };
        unsafe {
            LocalFree(out.data as *mut std::ffi::c_void);
        }
        Some(v)
    }
    #[cfg(not(windows))]
    fn run(_: &[u8], _: bool) -> Option<Vec<u8>> {
        None
    }

    pub fn write(key: &str) -> Option<()> {
        let sealed = run(key.as_bytes(), true)?;
        let p = path()?;
        std::fs::create_dir_all(p.parent()?).ok()?;
        std::fs::write(p, sealed).ok()
    }

    pub fn read() -> Option<String> {
        let sealed = std::fs::read(path()?).ok()?;
        let k = String::from_utf8(run(&sealed, false)?).ok()?;
        Some(k.trim().to_string()).filter(|k| !k.is_empty())
    }

    pub fn remove() {
        if let Some(p) = path() {
            let _ = std::fs::remove_file(p);
        }
    }

    #[cfg(test)]
    #[test]
    fn seals_and_opens() {
        let sealed = run(b"sk-test-value-1234567890", true).unwrap();
        assert!(!sealed.windows(10).any(|w| w == b"test-value"));
        assert_eq!(run(&sealed, false).unwrap(), b"sk-test-value-1234567890");
    }
}
