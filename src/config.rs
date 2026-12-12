//! Persisted UI settings: ~/.config/m3m0/config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    /// None until first run picks one from the monitor size.
    pub zoom: Option<f32>,
    pub sidebar_w: f32,
    pub sidebar_open: bool,
    pub pdf_open: bool,
    pub pdf_w: f32,
    pub chat_open: bool,
    pub chat_w: f32,
    /// None = auto-detect (largest ~/remnote/*/remnote.db).
    pub db: Option<PathBuf>,
    /// wheel / touchpad speed on top of undoing egui's divide by the display scale
    pub scroll: f32,
    /// relative bullet numbers in the notes gutter (vim's relativenumber)
    pub relnum: bool,
    /// modules made in m3m0 (rem ids), listed in the tree while they have no weeks
    pub modules: Vec<String>,
    /// the page open when m3m0 last closed, reopened on launch
    pub last_week: Option<String>,
    /// page id -> the bullet the cursor was last on there (the page id = its title)
    pub places: std::collections::HashMap<String, String>,
    /// helm API bases for `m3m0 sync`, tried in order ("http://host/helm/api")
    pub helm: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config { zoom: None, sidebar_w: 240.0, sidebar_open: true, pdf_open: false, pdf_w: 640.0, chat_open: false, chat_w: 560.0, db: None, scroll: 1.0, relnum: true, modules: vec![], last_week: None, places: Default::default(), helm: vec![] }
    }
}

fn path() -> PathBuf {
    crate::kb::home().join(".config/m3m0/config.json")
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}
