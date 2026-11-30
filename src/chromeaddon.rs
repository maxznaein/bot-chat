//! Bot Chat for Chrome, carried inside the app: "Add to Chrome" in Settings puts the add-on in
//! Bot Chat's folder, opens Chrome's extensions page and copies the folder's address, so the
//! person only switches on Developer mode, presses Load unpacked and pastes. (Chrome lets only
//! its Web Store install add-ons by itself.) Once added, it links in with this app through the
//! phone connection (see phone::chrome_addon), so it has the same Bots, memory and AI.

use std::path::PathBuf;

/// The add-on's files, built into the app (extension/; bots.js comes from tools/make_extension.py).
const FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("background.js", include_bytes!("../extension/background.js")),
    ("agent.js", include_bytes!("../extension/agent.js")),
    ("bots.js", include_bytes!("../extension/bots.js")),
    ("sidepanel.html", include_bytes!("../extension/sidepanel.html")),
    ("sidepanel.css", include_bytes!("../extension/sidepanel.css")),
    ("sidepanel.js", include_bytes!("../extension/sidepanel.js")),
    ("icons/16.png", include_bytes!("../extension/icons/16.png")),
    ("icons/32.png", include_bytes!("../extension/icons/32.png")),
    ("icons/48.png", include_bytes!("../extension/icons/48.png")),
    ("icons/128.png", include_bytes!("../extension/icons/128.png")),
];

/// Where the add-on goes (it has to stay there: Chrome loads it from this folder).
pub fn folder() -> Option<PathBuf> {
    Some(crate::model::app_dir()?.join("chrome-addon"))
}

/// Is it there already (from an earlier Add to Chrome)?
pub fn placed() -> bool {
    folder().is_some_and(|f| f.join("manifest.json").exists())
}

/// Writes (or refreshes) the add-on's files and returns the folder.
pub fn place() -> Result<PathBuf, String> {
    let dir = folder().ok_or("Couldn't find Bot Chat's folder.")?;
    for (name, bytes) in FILES {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Couldn't make the add-on's folder ({e})."))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("Couldn't save the add-on ({e})."))?;
    }
    Ok(dir)
}

/// Chrome on this computer, if it's installed.
fn chrome() -> Option<PathBuf> {
    let mut spots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            spots.push(PathBuf::from(base).join("Google").join("Chrome").join("Application").join("chrome.exe"));
        }
    }
    spots.push(PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"));
    spots.push(PathBuf::from("/usr/bin/google-chrome"));
    spots.into_iter().find(|p| p.exists())
}

/// Puts the add-on in place and opens Chrome's extensions page. Returns the folder to paste.
pub fn add_to_chrome() -> Result<String, String> {
    let dir = place()?;
    let exe = chrome().ok_or("Chrome isn't installed on this computer. Install Google Chrome, then press Add to Chrome again.")?;
    std::process::Command::new(exe).arg("chrome://extensions/").spawn().map_err(|e| format!("Couldn't open Chrome ({e})."))?;
    Ok(dir.display().to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_addon_is_complete_and_links_in() {
        let names: Vec<&str> = super::FILES.iter().map(|f| f.0).collect();
        // Every file the side panel loads is carried.
        let html = String::from_utf8_lossy(super::FILES.iter().find(|f| f.0 == "sidepanel.html").unwrap().1).to_string();
        for src in ["bots.js", "agent.js", "sidepanel.js", "sidepanel.css"] {
            assert!(html.contains(src) && names.contains(&src), "{src}");
        }
        // Its fixed id is the one the phone connection lets in, and it may reach the app.
        let manifest: serde_json::Value = serde_json::from_slice(super::FILES[0].1).unwrap();
        assert!(manifest["key"].as_str().is_some_and(|k| k.len() > 300));
        assert!(manifest["host_permissions"].as_array().unwrap().iter().any(|h| h == "http://localhost:8787/*"));
        assert!(crate::phone::CHROME_ADDON.ends_with("jhhlkladcfobogeccmnbcmmgljaeaebl"));
    }
}
