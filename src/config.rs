//! Settings, kept in ~/Library/Application Support/screenfreeze/config.toml.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// ⌃⌥⌘F, ⌃⌥⌘B and ⌃⌥⌘ with a number key: free on a stock Mac, and the slide decks only
/// use plain keys, Shift+key and Alt+Shift+key, so they never collide.
pub const DEFAULT_FREEZE: &str = "ctrl+alt+cmd+F";
pub const DEFAULT_BLANK: &str = "ctrl+alt+cmd+B";
pub const DEFAULT_IMAGE_MODIFIERS: &str = "ctrl+alt+cmd";
pub const AUTO: &str = "auto";
/// Image slots in keyboard order.
pub const DIGITS: [u8; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0];

/// How Freeze shows that the screen is frozen.
pub const FREEZE_EFFECTS: [(&str, &str); 3] =
    [("big", "Ice crystals, big"), ("small", "Ice crystals, tiny"), ("none", "None")];
/// What rests on the blanked screen.
pub const BLANK_OBJECTS: [(&str, &str); 5] = [
    ("instant", "Black, instantly"),
    ("none", "Black, fading"),
    ("flashlight", "Flashlight"),
    ("cat", "Sleeping cat"),
    ("blind", "Roller blind"),
];

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub freeze_shortcut: String,
    pub blank_shortcut: String,
    /// Held together with a number key to show that number's image.
    pub image_modifiers: String,
    /// "auto", or the name of a display as macOS shows it.
    pub display: String,
    /// One of FREEZE_EFFECTS.
    pub freeze_effect: String,
    /// One of BLANK_OBJECTS.
    pub blank_object: String,
    /// Whether the first-run question about opening at login has been asked. Whether it
    /// is on lives in macOS's Login Items, not here.
    pub login_asked: bool,
    /// Number key ("0" to "9") → image file.
    pub images: BTreeMap<String, String>,
    /// The single image of earlier versions; moved to number 1 on load.
    #[serde(alias = "blank_image", skip_serializing)]
    image: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            freeze_shortcut: DEFAULT_FREEZE.into(),
            blank_shortcut: DEFAULT_BLANK.into(),
            image_modifiers: DEFAULT_IMAGE_MODIFIERS.into(),
            display: AUTO.into(),
            freeze_effect: "big".into(),
            blank_object: "flashlight".into(),
            login_asked: false,
            images: BTreeMap::new(),
            image: None,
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
        let mut cfg: Config = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        if let Some(old) = cfg.image.take() {
            cfg.images.entry("1".into()).or_insert(old);
            cfg.save();
        }
        cfg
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

    pub fn image(&self, digit: u8) -> Option<&str> {
        self.images.get(&digit.to_string()).map(|s| s.as_str())
    }

    pub fn set_image(&mut self, digit: u8, path: Option<String>) {
        match path {
            Some(p) => self.images.insert(digit.to_string(), p),
            None => self.images.remove(&digit.to_string()),
        };
    }

    pub fn image_shortcut(&self, digit: u8) -> String {
        format!("{}+Digit{digit}", self.image_modifiers)
    }
}
