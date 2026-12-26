//! Persistent state (bookmarks, history, settings) and tab metadata for MDF Browser.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub timestamp: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark_mode: bool,
    pub search_engine: usize,
    pub sidebar_open: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            search_engine: 0,
            sidebar_open: false,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct TabSnapshot {
    pub id: u64,
    pub title: String,
    pub url: String,
}

pub struct BrowserData {
    dir: PathBuf,
    pub settings: Settings,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
}

impl BrowserData {
    pub fn load() -> Self {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let settings = read_json(&dir.join("settings.json")).unwrap_or_default();
        let bookmarks = read_json(&dir.join("bookmarks.json")).unwrap_or_else(|| {
            vec![
                Bookmark { title: "GitHub".into(), url: "https://github.com".into() },
                Bookmark { title: "Wikipedia".into(), url: "https://www.wikipedia.org".into() },
            ]
        });
        let history = read_json(&dir.join("history.json")).unwrap_or_default();
        Self { dir, settings, bookmarks, history }
    }

    pub fn save_settings(&self) {
        write_json(&self.dir.join("settings.json"), &self.settings);
    }

    pub fn save_bookmarks(&self) {
        write_json(&self.dir.join("bookmarks.json"), &self.bookmarks);
    }

    pub fn record_history(&mut self, title: String, url: String) {
        if url.is_empty() || url.starts_with("mdf://") {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(last) = self.history.first_mut() {
            if last.url == url {
                if !title.is_empty() {
                    last.title = title;
                }
                last.timestamp = now;
                write_json(&self.dir.join("history.json"), &self.history);
                return;
            }
        }
        self.history.insert(0, HistoryEntry { title, url, timestamp: now });
        self.history.truncate(500);
        write_json(&self.dir.join("history.json"), &self.history);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        write_json(&self.dir.join("history.json"), &self.history);
    }

    pub fn toggle_bookmark(&mut self, title: &str, url: &str) -> bool {
        if url.is_empty() || url.starts_with("mdf://") {
            return false;
        }
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            self.save_bookmarks();
            false
        } else {
            let label = if title.is_empty() { url } else { title };
            self.bookmarks.push(Bookmark { title: label.to_string(), url: url.to_string() });
            self.save_bookmarks();
            true
        }
    }
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MDF-Browser")
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_json<T: Serialize>(path: &Path, val: &T) {
    if let Ok(json) = serde_json::to_string_pretty(val) {
        let _ = std::fs::write(path, json);
    }
}
