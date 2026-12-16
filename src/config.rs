//! Settings, kept in ~/Library/Application Support/screenfreeze/config.toml.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// ⌃⌥⌘F, ⌃⌥⌘B and ⌃⌥⌘I: free on a stock Mac, and the slide decks only use plain keys,
/// Shift+key and Alt+Shift+key, so they never collide.
pub const DEFAULT_FREEZE: &str = "ctrl+alt+cmd+F";
pub const DEFAULT_BLANK: &str = "ctrl+alt+cmd+B";
pub const DEFAULT_IMAGE: &str = "ctrl+alt+cmd+I";
pub const AUTO: &str = "auto";

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub freeze_shortcut: String,
    pub blank_shortcut: String,
    pub image_shortcut: String,
    /// The picture the Image action shows.
    #[serde(alias = "blank_image")]
    pub image: Option<String>,
    /// "auto", or the name of a display as macOS shows it.
    pub display: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            freeze_shortcut: DEFAULT_FREEZE.into(),
            blank_shortcut: DEFAULT_BLANK.into(),
            image_shortcut: DEFAULT_IMAGE.into(),
            image: None,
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
    pub fn shortcut(&self, action: &str) -> &str {
        match action {
            "Freeze" => &self.freeze_shortcut,
            "Blank" => &self.blank_shortcut,
            _ => &self.image_shortcut,
        }
    }

    pub fn set_shortcut(&mut self, action: &str, spec: String) {
        match action {
            "Freeze" => self.freeze_shortcut = spec,
            "Blank" => self.blank_shortcut = spec,
            _ => self.image_shortcut = spec,
        }
    }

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
