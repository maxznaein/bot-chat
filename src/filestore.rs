//! Saved keys and sign-ins on Linux. Windows keeps them in Credential Manager and a Mac in the
//! Keychain; on Linux the key-store library would otherwise keep them only in memory, so they'd
//! be forgotten every time Bot Chat closed. Here each one is a file in
//! ~/.local/share/BotChat/secrets that only the person's own account can open (mode 600), the way
//! many Linux programs keep their logins. They are never written anywhere else or logged.

use keyring::credential::{Credential, CredentialApi, CredentialBuilder, CredentialBuilderApi, CredentialPersistence};
use std::any::Any;
use std::path::PathBuf;

/// Use this store for every saved key and sign-in (called once at start).
pub fn install() {
    keyring::set_default_credential_builder(Box::new(Builder));
}

fn folder() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
    Some(base.join("BotChat").join("secrets"))
}

/// A file name from the entry's name: letters, digits, '-' and '.' kept, everything else '_'.
fn file_name(target: Option<&str>, service: &str, user: &str) -> String {
    let raw = target.map(str::to_string).unwrap_or_else(|| format!("{service}.{user}"));
    raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect()
}

struct Builder;

impl CredentialBuilderApi for Builder {
    fn build(&self, target: Option<&str>, service: &str, user: &str) -> keyring::Result<Box<Credential>> {
        let dir = folder().ok_or_else(|| keyring::Error::NoStorageAccess("no home folder".into()))?;
        Ok(Box::new(FileCredential { path: dir.join(file_name(target, service, user)) }))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn persistence(&self) -> CredentialPersistence {
        CredentialPersistence::UntilDelete
    }
}

#[derive(Debug)]
struct FileCredential {
    path: PathBuf,
}

impl CredentialApi for FileCredential {
    fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
        let fail = |e: std::io::Error| keyring::Error::PlatformFailure(Box::new(e));
        let dir = self.path.parent().ok_or(keyring::Error::NoEntry)?;
        std::fs::create_dir_all(dir).map_err(fail)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        let tmp = self.path.with_extension("new");
        {
            use std::io::Write;
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            let mut f = o.open(&tmp).map_err(fail)?;
            f.write_all(secret).map_err(fail)?;
        }
        std::fs::rename(&tmp, &self.path).map_err(fail)
    }
    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        match std::fs::read(&self.path) {
            Ok(b) => Ok(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(keyring::Error::NoEntry),
            Err(e) => Err(keyring::Error::PlatformFailure(Box::new(e))),
        }
    }
    fn delete_credential(&self) -> keyring::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(keyring::Error::NoEntry),
            Err(e) => Err(keyring::Error::PlatformFailure(Box::new(e))),
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_between_runs() {
        let dir = std::env::temp_dir().join(format!("botchat-filestore-{}", std::process::id()));
        let c = FileCredential { path: dir.join(file_name(Some("BotChat/anthropic-key"), "BotChat", "anthropic-key")) };
        assert!(matches!(c.get_password(), Err(keyring::Error::NoEntry)));
        c.set_password("sk-test-123").unwrap();
        // A new "run": a fresh credential for the same entry reads what was saved.
        let again = FileCredential { path: c.path.clone() };
        assert_eq!(again.get_password().unwrap(), "sk-test-123");
        assert_eq!(c.path.file_name().unwrap(), "BotChat_anthropic-key");
        again.delete_credential().unwrap();
        assert!(matches!(c.get_password(), Err(keyring::Error::NoEntry)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
