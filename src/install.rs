//! A shared copy (one with a build number) installs itself the first time it's opened: it copies itself to
//! %LOCALAPPDATA%\Programs\BotChat, adds "Bot Chat" shortcuts to the desktop and the Start menu, and opens
//! from there. So it doesn't matter where it was first opened from (a zip, Downloads, a temporary folder):
//! afterwards the shortcut always works, and updates have a fixed place to go.

pub fn home() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("BotChat"))
}

fn shortcuts(target: &std::path::Path) {
    let t = target.display().to_string().replace('\'', "''");
    let script = format!(
        "$s=New-Object -ComObject WScript.Shell; foreach($d in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))){{ $l=$s.CreateShortcut((Join-Path $d 'Bot Chat.lnk')); $l.TargetPath='{t}'; $l.WorkingDirectory=(Split-Path '{t}'); $l.IconLocation='{t},0'; $l.Save() }}"
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.status();
}

/// True when this copy handed over to the installed one (so this one should just stop).
pub fn run() -> bool {
    if crate::update::BUILD == 0 {
        return false;
    }
    let (Ok(me), Some(dir)) = (std::env::current_exe(), home()) else { return false };
    let target = dir.join("bot-chat.exe");
    let here = me.canonicalize().unwrap_or(me.clone());
    if target.canonicalize().ok().as_ref() == Some(&here) {
        // Already the installed copy: make sure the shortcuts are there.
        let desktop_lnk = std::env::var_os("USERPROFILE").map(|u| std::path::PathBuf::from(u).join("Desktop").join("Bot Chat.lnk"));
        if desktop_lnk.is_some_and(|l| !l.exists()) {
            std::thread::spawn(move || shortcuts(&target));
        }
        return false;
    }
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    // A newer copy replaces the installed one; an installed copy that's open right now is left as it is.
    let _ = std::fs::copy(&me, &target);
    if !target.exists() {
        return false;
    }
    // Opened from outside the zip it came in: the key file beside it goes along too.
    if let Some(src) = me.parent().map(|d| d.join("botchat-key.txt")) {
        if src.exists() {
            let _ = std::fs::copy(&src, dir.join("botchat-key.txt"));
        }
    }
    shortcuts(&target);
    std::process::Command::new(&target).spawn().is_ok()
}
