//! Persistent state (bookmarks, history, settings) and tab metadata for MDF Browser.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomSearchEngine {
    pub id: usize,
    pub name: String,
    pub shortcut: String,
    pub url_template: String,
    pub enabled: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub timestamp: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub title: String,
    pub url: String,
    pub path: String,
    pub status: String,
    pub timestamp: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark_mode: bool,
    pub search_engine: usize,
    pub sidebar_open: bool,
    pub default_zoom: f64,
    pub download_folder: String,
    pub ask_where_save: bool,
    pub delete_private_downloads_on_close: bool,
    pub avif_action: String,
    pub xml_action: String,
    pub jpeg_action: String,
    pub zoom_text_only: bool,
    pub default_font_size: usize,
    pub minimum_font_size: usize,
    pub use_system_colors: bool,
    pub override_page_colors: bool,
    pub contrast_mode: usize,
    pub keyboard_focus_indicator: bool,
    pub keyboard_navigation: bool,
    pub smooth_scrolling: bool,
    pub always_underline_links: bool,
    pub text_color: String,
    pub background_color: String,
    pub search_suggestions: bool,
    pub address_bar_suggestions: bool,
    pub search_bar_suggestions: bool,
    pub search_suggestions_private: bool,
    pub search_suggestions_new_tab: bool,
    pub suggest_history: bool,
    pub suggest_bookmarks: bool,
    pub suggest_open_tabs: bool,
    pub google_enabled: bool,
    pub duckduckgo_enabled: bool,
    pub bing_enabled: bool,
    pub wikipedia_enabled: bool,
    pub yahoo_enabled: bool,
    pub yandex_enabled: bool,
    pub custom_search_engines: Vec<CustomSearchEngine>,
    pub startup_mode: usize,
    pub restore_previous_tabs: bool,
    pub always_show_sidebar: bool,
    pub homepage: String,
    pub new_window_page: usize,
    pub new_tab_page: usize,
    pub home_shortcuts: bool,
    pub sponsored_shortcuts: bool,
    pub weather: bool,
    pub recent_activity: bool,
    pub web_search: bool,
    pub stories: bool,
    pub restore_tabs: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            search_engine: 0,
            sidebar_open: false,
            default_zoom: 1.0,
            download_folder: default_download_folder(),
            ask_where_save: false,
            delete_private_downloads_on_close: false,
            avif_action: "open".into(),
            xml_action: "open".into(),
            jpeg_action: "open".into(),
            zoom_text_only: false,
            default_font_size: 16,
            minimum_font_size: 16,
            use_system_colors: false,
            override_page_colors: false,
            contrast_mode: 0,
            keyboard_focus_indicator: true,
            keyboard_navigation: true,
            smooth_scrolling: true,
            always_underline_links: false,
            text_color: "#f5f5f7".into(),
            background_color: "#1c1c1e".into(),
            search_suggestions: true,
            address_bar_suggestions: true,
            search_bar_suggestions: true,
            search_suggestions_private: false,
            search_suggestions_new_tab: true,
            suggest_history: true,
            suggest_bookmarks: true,
            suggest_open_tabs: true,
            google_enabled: true,
            duckduckgo_enabled: true,
            bing_enabled: true,
            wikipedia_enabled: true,
            yahoo_enabled: true,
            yandex_enabled: true,
            custom_search_engines: Vec::new(),
            startup_mode: 0,
            restore_previous_tabs: false,
            always_show_sidebar: false,
            homepage: "mdf://home".into(),
            new_window_page: 0,
            new_tab_page: 0,
            home_shortcuts: true,
            sponsored_shortcuts: false,
            weather: true,
            recent_activity: true,
            web_search: true,
            stories: true,
            restore_tabs: false,
        }

    }
}

fn default_download_folder() -> String {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir())
        .join("Downloads")
        .to_string_lossy()
        .into_owned()
}

#[derive(Clone, Serialize)]
pub struct TabSnapshot {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub favicon: String,
    pub zoom: f64,
}

pub struct BrowserData {
    dir: PathBuf,
    pub settings: Settings,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadEntry>,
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
        let downloads = read_json(&dir.join("downloads.json")).unwrap_or_default();
        Self { dir, settings, bookmarks, history, downloads }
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
        let now = now_timestamp();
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

    pub fn clear_browsing_data(&mut self) {
        self.history.clear();
        self.downloads.clear();
        write_json(&self.dir.join("history.json"), &self.history);
        self.save_downloads();
    }

    pub fn record_download_started(&mut self, url: &str, path: &Path) {
        let now = now_timestamp();
        let title = path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Download")
            .to_string();
        self.downloads.insert(0, DownloadEntry {
            title,
            url: url.to_string(),
            path: path.to_string_lossy().into_owned(),
            status: "Downloading".to_string(),
            timestamp: now,
        });
        self.downloads.truncate(500);
        self.save_downloads();
    }

    pub fn record_download_completed(&mut self, url: &str, path: Option<&Path>, success: bool) {
        let path_text = path.map(|p| p.to_string_lossy().into_owned());
        let updated = if let Some(download) = self.downloads.iter_mut().find(|download| {
            download.url == url
                && (path_text.as_deref().is_none()
                    || path_text.as_deref() == Some(download.path.as_str()))
        }) {
            if let Some(path) = path_text {
                download.path = path;
            }
            download.status = if success { "Completed" } else { "Failed" }.to_string();
            download.timestamp = now_timestamp();
            true
        } else {
            false
        };
        if updated {
            self.save_downloads();
        }
    }

    fn save_downloads(&self) {
        write_json(&self.dir.join("downloads.json"), &self.downloads);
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

fn now_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_uses_default_zoom_for_old_json() {
        let settings: Settings = serde_json::from_str(
            r#"{"dark_mode":true,"search_engine":0,"sidebar_open":false}"#,
        )
        .unwrap();
        assert_eq!(settings.default_zoom, 1.0);
    }
}
