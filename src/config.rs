//! Settings, kept in ~/Library/Application Support/screenfreeze/config.toml.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// ⌃⌥⌘F and ⌃⌥⌘B: free on a stock Mac, and the slide decks only use plain keys,
/// Shift+key and Alt+Shift+key, so they never collide.
pub const DEFAULT_FREEZE: &str = "ctrl+alt+cmd+F";
pub const DEFAULT_BLANK: &str = "ctrl+alt+cmd+B";
pub const AUTO: &str = "auto";

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub freeze_shortcut: String,
    pub blank_shortcut: String,
    /// Image Blank shows; black when unset.
    pub blank_image: Option<String>,
    /// "auto", or the name of a display as macOS shows it.
    pub display: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            freeze_shortcut: DEFAULT_FREEZE.into(),
            blank_shortcut: DEFAULT_BLANK.into(),
            blank_image: None,
            display: AUTO.into(),
        }
    }
}

fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("screenfreeze")
        .join("config.toml")
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let p = path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = toml::to_string(self) {
            let _ = std::fs::write(p, s);
        }
    }
}
