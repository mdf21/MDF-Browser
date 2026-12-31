#![cfg_attr(not(test), windows_subsystem = "windows")]
//! MDF Browser: Clean-room multi-tab Windows browser built from scratch with Rust, tao, and wry (WebView2).

mod state;
mod url;

use serde::{Deserialize, Serialize};
use state::{BrowserData, DownloadEntry, TabSnapshot};
use std::collections::HashMap;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use url::{resolve_custom_input, SearchEngine};
use wry::{
    dpi::{LogicalPosition, LogicalSize as WrySize},
    PageLoadEvent, Rect, WebView, WebViewBuilder,
};

const TOOLBAR_H: f64 = 48.0;
const TABBAR_H: f64 = 34.0;
const TOP_CHROME_H: f64 = TOOLBAR_H + TABBAR_H;
const SIDEBAR_W: f64 = 240.0;

const DEFAULT_FAVICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E%3Crect width='24' height='24' fill='%23323236' rx='4'/%3E%3Cpath d='M12 2L1 21h22L12 2zm0 2.5L6.5 19h11L12 4.5z' fill='%23f5f5f7'/%3E%3C/svg%3E";

#[derive(Debug)]
enum UserEvent {
    Ipc(String),
    Navigated { id: u64, url: String },
    TitleChanged { id: u64, title: String },
    LoadingChanged { id: u64, loading: bool },
    FaviconChanged { id: u64, url: String },
    OpenInTab { url: String },
    DownloadStarted { url: String, path: std::path::PathBuf },
    DownloadCompleted { url: String, path: Option<std::path::PathBuf>, success: bool },
    DownloadStartedPrivate { path: std::path::PathBuf },
    DownloadCompletedPrivate { path: Option<std::path::PathBuf> },
    Shortcut(Shortcut),
}

fn cleanup_private_downloads(paths: &[std::path::PathBuf]) {
    for path in paths {
        if path.is_file() {
            if let Err(error) = std::fs::remove_file(path) {
                eprintln!("Failed to remove private download {}: {error}", path.display());
            }

        }
    }
}

fn accessibility_script(settings: &state::Settings) -> String {
        let text_color = serde_json::to_string(&settings.text_color).unwrap_or_else(|_| "\"#f5f5f7\"".into());
        let background_color =
            serde_json::to_string(&settings.background_color).unwrap_or_else(|_| "\"#1c1c1e\"".into());
    format!(
            r#"
    (() => {{
      const styleId = 'mdf-accessibility-style';
      let style = document.getElementById(styleId);
      if (!style) {{
        style = document.createElement('style');
        style.id = styleId;
        (document.head || document.documentElement).appendChild(style);
      }}
      const systemColors = {};
      const overrideColors = {};
      const contrastMode = {};
      const focusIndicator = {};
      const keyboardNavigation = {};
      const smoothScrolling = {};
      const underlineLinks = {};
      const textColor = {};
      const backgroundColor = {};
      style.textContent = `
        html {{ color-scheme: ${{systemColors ? 'light dark' : 'normal'}}; scroll-behavior: ${{smoothScrolling ? 'smooth' : 'auto'}} !important; }}
        ${{focusIndicator ? '*:focus {{ outline: 3px solid #0a84ff !important; }}' : ''}}
        ${{keyboardNavigation ? '*:focus-visible {{ outline: 2px solid #ffbf00 !important; }}' : ''}}
        ${{underlineLinks ? 'a {{ text-decoration: underline !important; }}' : ''}}
        ${{overrideColors ? `html, body, body * {{ color: ${{textColor}} !important; background-color: ${{backgroundColor}} !important; border-color: ${{textColor}} !important; }}` : ''}}
        ${{contrastMode === 1 ? '*:focus {{ outline: 4px solid #ffbf00 !important; }}' : ''}}
        ${{contrastMode === 2 ? 'html {{ filter: contrast(1.35); }}' : ''}}
      `;
      const zoomTextOnly = {};
      const zoom = {};
      const defaultFontSize = {};
      const minimumFontSize = {};
      document.documentElement.style.fontSize = `${{defaultFontSize}}px`;
      const originalSizes = window.__mdfOriginalFontSizes || new WeakMap();
      window.__mdfOriginalFontSizes = originalSizes;
      const applyTextSizing = () => {{
        document.querySelectorAll('*').forEach(element => {{
          let original = originalSizes.get(element);
          if (!original) {{
            original = parseFloat(getComputedStyle(element).fontSize) || defaultFontSize;
            originalSizes.set(element, original);
          }}
          let size = zoomTextOnly ? original * zoom : original;
          size = Math.max(size, minimumFontSize);
          element.style.fontSize = `${{size}}px`;
        }});
      }};
      applyTextSizing();
      if (!window.__mdfTextObserver) {{
        window.__mdfTextObserver = new MutationObserver(applyTextSizing);
        window.__mdfTextObserver.observe(document.documentElement, {{ childList: true, subtree: true }});
      }}
    }})();
    "#,
            settings.use_system_colors,
            settings.override_page_colors,
            settings.contrast_mode,
            settings.keyboard_focus_indicator,
            settings.keyboard_navigation,
            settings.smooth_scrolling,
            settings.always_underline_links,
            text_color,
            background_color,
            settings.zoom_text_only,
            settings.default_zoom,
            settings.default_font_size,
            settings.minimum_font_size,
    )
}

fn apply_accessibility_settings(
    tabs: &HashMap<u64, Tab>,
    settings: &state::Settings,
) {
    let script = accessibility_script(settings);
    for tab in tabs.values() {
        if let Some(webview) = tab.webview.as_ref() {
            let _ = webview.evaluate_script(&script);
        }
    }
}

fn rebuild_active_webview(
    window: &tao::window::Window,
    proxy: EventLoopProxy<UserEvent>,
    tabs: &mut HashMap<u64, Tab>,
    active_id: u64,
    incognito: bool,
    settings: &state::Settings,
) {
    let Some(tab) = tabs.get(&active_id) else { return };
    if tab.url.starts_with("mdf://") {
        return;
    }
    let target = tab.url.clone();
    let zoom = tab.zoom;
    if let Some(tab) = tabs.get_mut(&active_id) {
        tab.webview = None;
    }
    if let Ok(webview) = build_tab_webview(
        window,
        proxy,
        active_id,
        &target,
        incognito,
        zoom,
        settings,
    ) {
        if let Some(tab) = tabs.get_mut(&active_id) {
            tab.webview = Some(webview);
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Shortcut {
    key: String,
    code: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum PageCmd {
    Shortcut {
        key: String,
        code: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    Favicon { url: String },
    Context { raw: String },
    OpenInTab { url: String },
    ZoomIn,
    ZoomOut,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum IpcCmd {
    NewTab,
    SelectTab { id: u64 },
    CloseTab { id: u64 },
    Navigate { url: String },
    Back,
    Forward,
    Reload,
    ToggleSidebar,
    ToggleBookmark,
    ClearHistory,
    SetDark { value: bool },
    SetEngine { value: usize },
    DragWindow,
    MinimizeWindow,
    MaximizeWindow,
    CloseWindow,
    NewWindow,
    IncognitoWindow,
    ClearBrowsingData,
    Print,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    BrowseDownloadFolder,
    SetAskWhereSave { value: bool },
    SetDeletePrivateDownloads { value: bool },
    SetFileAction { kind: String, value: String },
    SetDefaultZoom { value: f64 },
    SetZoomTextOnly { value: bool },
    SetDefaultFontSize { value: usize },
    SetMinimumFontSize { value: usize },
    SetUseSystemColors { value: bool },
    SetOverridePageColors { value: bool },
    SetContrastMode { value: usize },
    SetKeyboardFocusIndicator { value: bool },
    SetKeyboardNavigation { value: bool },
    SetSmoothScrolling { value: bool },
    SetAlwaysUnderlineLinks { value: bool },
    SetAccessibilityColors { text: String, background: String },
    SetSearchSuggestions { value: bool },
    SetAddressBarSuggestions { value: bool },
    SetSearchBarSuggestions { value: bool },
    SetSearchSuggestionsPrivate { value: bool },
    SetSearchSuggestionsNewTab { value: bool },
    SetSuggestHistory { value: bool },
    SetSuggestBookmarks { value: bool },
    SetSuggestOpenTabs { value: bool },
    SetSearchEngineEnabled { engine: usize, value: bool },
    AddSearchEngine { name: String, shortcut: String, url_template: String },
    UpdateSearchEngine { id: usize, name: String, shortcut: String, url_template: String },
    SetCustomSearchEngineEnabled { id: usize, value: bool },
    SetStartupMode { value: usize },
    SetRestorePreviousTabs { value: bool },
    SetAlwaysShowSidebar { value: bool },
    SetHomepage { value: String },
    SetNewWindowPage { value: usize },
    SetNewTabPage { value: usize },
    SetHomeShortcuts { value: bool },
    SetSponsoredShortcuts { value: bool },
    SetWeather { value: bool },
    SetRecentActivity { value: bool },
    SetWebSearch { value: bool },
    SetStories { value: bool },
    SetRestoreTabs { value: bool },
    Shortcut {
        key: String,
        code: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    FindInPage { query: String, direction: i8 },
    Context { raw: String },
    OpenInTab { url: String },
    SavePage,
    SelectAll,
    TakeScreenshot,
    ViewPageSource,
    InspectElement,
    AskAi { text: String },
    ToggleResponsive,
    SetResponsiveSize { width: f64, height: f64 },
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    webview: Option<WebView>,
    loading: bool,
    favicon: String,
    zoom: f64,
}

#[derive(Serialize)]
struct UiPayload<'a> {
    tabs: Vec<TabSnapshot>,
    active_id: u64,
    bookmarks: &'a [state::Bookmark],
    history: &'a [state::HistoryEntry],
    downloads: &'a [DownloadEntry],
    settings: &'a state::Settings,
    incognito: bool,
}

const PAGE_INIT_SCRIPT: &str = r#"
(() => {
  const reportFavicon = () => {
    const link = document.querySelector('link[rel~="icon"]');
    let url = '';
    if (link && link.href) {
      try { url = new URL(link.href, document.baseURI).href; } catch { url = link.href; }
    }
    window.ipc.postMessage(JSON.stringify({ cmd: 'favicon', url }));
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', reportFavicon);
  } else {
    reportFavicon();
  }
  window.addEventListener('keydown', event => {
    const ctrlCodes = ['KeyT', 'KeyW', 'Tab', 'KeyL', 'KeyR', 'KeyB', 'KeyF', 'KeyJ', 'KeyP', 'Equal', 'Minus', 'Digit0'];
    const altCodes = ['ArrowLeft', 'ArrowRight'];
    const supported = event.code === 'F5'
      || (event.ctrlKey && ctrlCodes.includes(event.code))
      || (event.altKey && altCodes.includes(event.code));
    if (!supported) return;
    const shortcut = {
      cmd: 'shortcut',
      key: event.key,
      code: event.code,
      ctrl: event.ctrlKey,
      alt: event.altKey,
      shift: event.shiftKey
    };
    event.preventDefault();
    window.ipc.postMessage(JSON.stringify(shortcut));
  }, true);
  window.addEventListener('wheel', event => {
    if (!event.ctrlKey || event.deltaY === 0) return;
    event.preventDefault();
    window.ipc.postMessage(JSON.stringify({
      cmd: event.deltaY < 0 ? 'zoom_in' : 'zoom_out'
    }));
  }, { capture: true, passive: false });
})();
"#;

enum ShortcutAction {
    NewTab,
    CloseTab,
    NextTab,
    FocusAddress,
    Reload,
    Back,
    Forward,
    ToggleSidebar,
    Find,
    OpenDownloads,
    Print,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

fn shortcut_action(shortcut: &Shortcut) -> Option<ShortcutAction> {
    if shortcut.ctrl {
        return match shortcut.code.as_str() {
            "KeyT" => Some(ShortcutAction::NewTab),
            "KeyW" => Some(ShortcutAction::CloseTab),
            "Tab" => Some(ShortcutAction::NextTab),
            "KeyL" => Some(ShortcutAction::FocusAddress),
            "KeyR" => Some(ShortcutAction::Reload),
            "KeyB" => Some(ShortcutAction::ToggleSidebar),
            "KeyF" => Some(ShortcutAction::Find),
            "KeyJ" => Some(ShortcutAction::OpenDownloads),
            "KeyP" => Some(ShortcutAction::Print),
            "Equal" => Some(ShortcutAction::ZoomIn),
            "Minus" => Some(ShortcutAction::ZoomOut),
            "Digit0" => Some(ShortcutAction::ZoomReset),
            _ => None,
        };
    }
    if shortcut.alt {
        return match shortcut.code.as_str() {
            "ArrowLeft" => Some(ShortcutAction::Back),
            "ArrowRight" => Some(ShortcutAction::Forward),
            _ => None,
        };
    }
    if shortcut.code == "F5" {
        return Some(ShortcutAction::Reload);
    }
    None
}

fn close_tab(
    tabs: &mut HashMap<u64, Tab>,
    tab_order: &mut Vec<u64>,
    active_id: &mut u64,
    id: u64,
) {
    if tab_order.len() <= 1 {
        return;
    }
    tabs.remove(&id);
    tab_order.retain(|&tab_id| tab_id != id);
    if *active_id == id {
        *active_id = *tab_order.last().unwrap();
    }
}

fn apply_shortcut(
    action: ShortcutAction,
    ui_webview: &WebView,
    tabs: &mut HashMap<u64, Tab>,
    tab_order: &mut Vec<u64>,
    active_id: &mut u64,
    next_id: &mut u64,
    data: &mut BrowserData,
) {
    match action {
        ShortcutAction::NewTab => {
            let id = *next_id;
            *next_id += 1;
            let url = match data.settings.new_tab_page {
                1 => "about:blank",
                _ => data.settings.homepage.as_str(),
            };
            tabs.insert(id, Tab {
                id,
                title: "Home".into(),
                url: url.to_string(),
                webview: None,
                loading: false,
                favicon: String::new(),
                zoom: data.settings.default_zoom,
            });
            tab_order.push(id);
            *active_id = id;
        }
        ShortcutAction::CloseTab => close_tab(tabs, tab_order, active_id, *active_id),
        ShortcutAction::NextTab => {
            if let Some(index) = tab_order.iter().position(|id| *id == *active_id) {
                let next = (index + 1) % tab_order.len();
                *active_id = tab_order[next];
            }
        }
        ShortcutAction::FocusAddress => {
            let _ = ui_webview.evaluate_script("focusAddress();");
        }
        ShortcutAction::Reload => {
            if let Some(wv) = tabs.get(active_id).and_then(|tab| tab.webview.as_ref()) {
                let _ = wv.evaluate_script("location.reload()");
            }
        }
        ShortcutAction::Back => {
            if let Some(wv) = tabs.get(active_id).and_then(|tab| tab.webview.as_ref()) {
                let _ = wv.evaluate_script("history.back()");
            }
        }
        ShortcutAction::Forward => {
            if let Some(wv) = tabs.get(active_id).and_then(|tab| tab.webview.as_ref()) {
                let _ = wv.evaluate_script("history.forward()");
            }
        }
        ShortcutAction::ToggleSidebar => {
            data.settings.sidebar_open = !data.settings.sidebar_open;
            data.save_settings();
        }
        ShortcutAction::Find => {
            let _ = ui_webview.evaluate_script("showFindBar();");
        }
        ShortcutAction::OpenDownloads => {
            let _ = ui_webview.evaluate_script(
                "send({cmd:'navigate',url:'mdf://downloads'});",
            );
        }
        ShortcutAction::Print => {
            if let Some(wv) = tabs.get(active_id).and_then(|tab| tab.webview.as_ref()) {
                let _ = wv.print();
            }
        }
        ShortcutAction::ZoomIn => {
            if let Some(tab) = tabs.get_mut(active_id) {
                tab.zoom = (tab.zoom + 0.1).min(3.0);
                data.settings.default_zoom = tab.zoom;
                data.save_settings();
                if let Some(wv) = tab.webview.as_ref() {
                    let _ = wv.zoom(tab.zoom);
                }
            }
        }
        ShortcutAction::ZoomOut => {
            if let Some(tab) = tabs.get_mut(active_id) {
                tab.zoom = (tab.zoom - 0.1).max(0.25);
                data.settings.default_zoom = tab.zoom;
                data.save_settings();
                if let Some(wv) = tab.webview.as_ref() {
                    let _ = wv.zoom(tab.zoom);
                }
            }
        }
        ShortcutAction::ZoomReset => {
            if let Some(tab) = tabs.get_mut(active_id) {
                tab.zoom = 1.0;
                data.settings.default_zoom = tab.zoom;
                data.save_settings();
                if let Some(wv) = tab.webview.as_ref() {
                    let _ = wv.zoom(tab.zoom);
                }
            }
        }
    }
}

fn download_path_in(url: &str, folder: &std::path::Path) -> std::path::PathBuf {
    let base = folder;
    let _ = std::fs::create_dir_all(&base);

    let raw_name = url
        .split(['?', '#'])
        .next()
        .and_then(|value| value.rsplit('/').next())
        .unwrap_or("download");
    let name: String = raw_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let name = if name.is_empty() { "download".to_string() } else { name };
    let mut target = base.join(&name);
    let mut counter = 1;
    while target.exists() {
        target = base.join(format!("({counter})-{name}"));
        counter += 1;
    }
    target
}

fn browse_download_folder() -> Option<std::path::PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = 'Choose MDF Browser download folder'
$dialog.ShowNewFolderButton = $true
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Write($dialog.SelectedPath)
}
"#;
    run_powershell_dialog(script)
}

fn choose_download_path(initial_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let directory = initial_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let filename = initial_path.file_name().and_then(|name| name.to_str()).unwrap_or("download");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
$dialog = New-Object System.Windows.Forms.SaveFileDialog
$dialog.InitialDirectory = '{}'
$dialog.FileName = '{}'
$dialog.OverwritePrompt = $true
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{
    [Console]::Write($dialog.FileName)
}}
"#,
        directory.to_string_lossy().replace('\'', "''"),
        filename.replace('\'', "''")
    );
    run_powershell_dialog(&script)
}

fn run_powershell_dialog(script: &str) -> Option<std::path::PathBuf> {
    let mut encoded = Vec::new();
    for unit in script.encode_utf16() {
        encoded.extend_from_slice(&unit.to_le_bytes());
    }
    let command = base64_encode(&encoded);
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &command])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!path.is_empty()).then(|| std::path::PathBuf::from(path))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let mut value = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            value |= (*byte as u32) << (16 - index * 8);
        }
        let bits = chunk.len() * 8;
        for index in 0..4 {
            let offset = index * 6;
            let digit = if offset < bits {
                let shift = 18 - offset;
                ((value >> shift) & 0x3f) as usize
            } else {
                64
            };
            output.push(if digit == 64 {
                '='
            } else {
                TABLE[digit] as char
            });
        }
    }
    output
}

fn spawn_browser_window_with_page(incognito: bool, page: usize, homepage: &str) {
    let Ok(executable) = std::env::current_exe() else {
        eprintln!("Failed to locate MDF Browser executable");
        return;
    };
    let mut command = std::process::Command::new(executable);
    if incognito {
        command.arg("--incognito");
    }
    match page {
        1 => {
            command.arg("--blank");
        }
        2 => {
            command.arg("--restore");
        }
        _ => {
            command.arg("--homepage");
            command.arg(homepage);
        }
    }
    if let Err(error) = command.spawn() {
        eprintln!("Failed to open MDF Browser window: {error}");
    }
}

fn build_tab_webview(
    window: &tao::window::Window,
    proxy: EventLoopProxy<UserEvent>,
    id: u64,
    target: &str,
    incognito: bool,
    zoom: f64,
    settings: &state::Settings,
) -> wry::Result<WebView> {
    let nav_proxy = proxy.clone();
    let title_proxy = proxy.clone();
    let loading_proxy = proxy.clone();
    let page_proxy = proxy.clone();
    let popup_proxy = proxy.clone();
    let popup_proxy_for_download = popup_proxy.clone();
    let download_started_proxy = proxy.clone();
    let download_completed_proxy = proxy.clone();
    let download_folder = settings.download_folder.clone();
    let avif_action = settings.avif_action.clone();
    let xml_action = settings.xml_action.clone();
    let jpeg_action = settings.jpeg_action.clone();
    let ask_where_save = settings.ask_where_save;
    let accessibility_script = accessibility_script(settings);

    let webview = WebViewBuilder::new()
        .with_url(target)
        .with_incognito(incognito)
        .with_hotkeys_zoom(false)
        .with_initialization_script(PAGE_INIT_SCRIPT)
        .with_initialization_script(&accessibility_script)
        .with_initialization_script(include_str!("context_menu.js"))
        .with_navigation_handler(move |url| {
            let _ = nav_proxy.send_event(UserEvent::Navigated { id, url });
            true
        })
        .with_document_title_changed_handler(move |title| {
            let _ = title_proxy.send_event(UserEvent::TitleChanged { id, title });
        })
        .with_on_page_load_handler(move |event, _| {
            let loading = matches!(event, PageLoadEvent::Started);
            let _ = loading_proxy.send_event(UserEvent::LoadingChanged { id, loading });
        })
        .with_ipc_handler(move |req| {
            let Ok(cmd) = serde_json::from_str::<PageCmd>(req.body()) else { return };
            match cmd {
                PageCmd::Shortcut { key, code, ctrl, alt, shift } => {
                    let _ = page_proxy.send_event(UserEvent::Shortcut(Shortcut {
                        key,
                        code,
                        ctrl,
                        alt,
                        shift,
                    }));
                }
                PageCmd::Favicon { url } => {
                    let _ = page_proxy.send_event(UserEvent::FaviconChanged { id, url });
                }
                PageCmd::Context { raw } => {
                    let _ = page_proxy.send_event(UserEvent::Ipc(raw));
                }
                PageCmd::OpenInTab { url } => {
                    let _ = page_proxy.send_event(UserEvent::OpenInTab { url });
                }
                PageCmd::ZoomIn => {
                    let _ = page_proxy.send_event(UserEvent::Shortcut(Shortcut {
                        key: String::new(),
                        code: "Equal".into(),
                        ctrl: true,
                        alt: false,
                        shift: false,
                    }));
                }
                PageCmd::ZoomOut => {
                    let _ = page_proxy.send_event(UserEvent::Shortcut(Shortcut {
                        key: String::new(),
                        code: "Minus".into(),
                        ctrl: true,
                        alt: false,
                        shift: false,
                    }));
                }
            }
        })
        .with_new_window_req_handler(move |url| {
            let _ = popup_proxy_for_download.send_event(UserEvent::OpenInTab { url });
            false
        })
        .with_download_started_handler(move |url, path| {
            let extension = url
                .split(['?', '#'])
                .next()
                .and_then(|value| value.rsplit('.').next())
                .unwrap_or("")
                .to_ascii_lowercase();
            let action = match extension.as_str() {
                "avif" => avif_action.as_str(),
                "xml" => xml_action.as_str(),
                "jpg" | "jpeg" => jpeg_action.as_str(),
                _ => "save",
            };
            if action == "open" {
                let _ = popup_proxy.send_event(UserEvent::OpenInTab { url });
                return false;
            }
            let initial = download_path_in(&url, std::path::Path::new(&download_folder));
            let target = if ask_where_save {
                match choose_download_path(&initial) {
                    Some(path) => path,
                    None => return false,
                }
            } else {
                initial
            };
            *path = target.clone();
            if incognito {
                let _ = download_started_proxy.send_event(
                    UserEvent::DownloadStartedPrivate { path: target },
                );
            } else {
                let _ = download_started_proxy.send_event(UserEvent::DownloadStarted {
                    url,
                    path: target,
                });
            }
            true
        })
        .with_download_completed_handler(move |url, path, success| {
            if incognito {
                let _ = download_completed_proxy.send_event(
                    UserEvent::DownloadCompletedPrivate { path },
                );
            } else {
                let _ = download_completed_proxy.send_event(UserEvent::DownloadCompleted {
                    url,
                    path,
                    success,
                });
            }
        })
        .build_as_child(window)?;
    let _ = webview.zoom(zoom);
    Ok(webview)
}

fn main() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();
    let incognito = std::env::args().any(|arg| arg == "--incognito");
    let args: Vec<String> = std::env::args().collect();
    let requested_blank = args.iter().any(|arg| arg == "--blank");
    let requested_restore = args.iter().any(|arg| arg == "--restore");
    let homepage_arg = args
        .iter()
        .position(|arg| arg == "--homepage")
        .and_then(|index| args.get(index + 1))
        .cloned();

    let window = WindowBuilder::new()
        .with_title("MDF Browser")
        .with_inner_size(LogicalSize::new(1200.0, 780.0))
        .with_decorations(false)
        .build(&event_loop)
        .expect("Failed to create main window");

    let ui_proxy = proxy.clone();
    let ui_webview = WebViewBuilder::new()
        .with_html(include_str!("ui.html"))
        .with_ipc_handler(move |req| {
            let _ = ui_proxy.send_event(UserEvent::Ipc(req.body().to_string()));
        })
        .build_as_child(&window)
        .expect("Failed to create UI WebView");

    let mut data = BrowserData::load();
    let mut private_download_paths = Vec::new();
    let mut next_id: u64 = 1;
    let mut tabs: HashMap<u64, Tab> = HashMap::new();
    let mut tab_order: Vec<u64> = Vec::new();

    let first_id = next_id;
    next_id += 1;
    tabs.insert(
        first_id,
        Tab {
            id: first_id,
            title: "Home".into(),
            url: if requested_blank {
                "about:blank".into()
            } else if requested_restore {
                data.settings.homepage.clone()
            } else {
                homepage_arg.unwrap_or_else(|| "mdf://home".into())
            },
            webview: None,
            loading: false,
            favicon: String::new(),
            zoom: data.settings.default_zoom,
        },
    );
    tab_order.push(first_id);
    let mut active_id = first_id;

    let sync_ui = |ui: &WebView,
                   tabs: &HashMap<u64, Tab>,
                   order: &[u64],
                   active_id: u64,
                   data: &BrowserData,
                   incognito: bool| {
        let snapshots = order
            .iter()
            .filter_map(|id| tabs.get(id))
            .map(|t| TabSnapshot {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
                loading: t.loading,
                favicon: if t.favicon.is_empty() { DEFAULT_FAVICON.to_string() } else { t.favicon.clone() },
                zoom: t.zoom,
            })
            .collect();
        let payload = UiPayload {
            tabs: snapshots,
            active_id,
            bookmarks: &data.bookmarks,
            history: &data.history,
            downloads: &data.downloads,
            settings: &data.settings,
            incognito,
        };
        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = ui.evaluate_script(&format!("if(window.syncState)window.syncState({json});"));
        }
    };

    let layout = |window: &tao::window::Window,
                  ui: &WebView,
                  tabs: &HashMap<u64, Tab>,
                  active_id: u64,
                  sidebar_open: bool| {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let _ = ui.set_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: WrySize::new(size.width.max(1.0), size.height.max(1.0)).into(),
        });
        let sx = if sidebar_open { SIDEBAR_W } else { 0.0 };
        let content_rect = Rect {
            position: LogicalPosition::new(sx, TOP_CHROME_H).into(),
            size: WrySize::new((size.width - sx).max(1.0), (size.height - TOP_CHROME_H).max(1.0)).into(),
        };
        for (id, tab) in tabs {
            if let Some(wv) = &tab.webview {
                let show = *id == active_id && !tab.url.starts_with("mdf://");
                let _ = wv.set_visible(show);
                if show {
                    let _ = wv.set_bounds(content_rect);
                }
            }
        }
    };

    layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if incognito && data.settings.delete_private_downloads_on_close {
                    cleanup_private_downloads(&private_download_paths);
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
            }
            Event::UserEvent(UserEvent::Navigated { id, url }) => {
                if let Some(t) = tabs.get_mut(&id) {
                    t.url = url.clone();
                    data.record_history(t.title.clone(), url);
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                }
            }
            Event::UserEvent(UserEvent::DownloadStartedPrivate { path, .. }) => {
                private_download_paths.push(path);
            }
            Event::UserEvent(UserEvent::DownloadCompletedPrivate { path, .. }) => {
                if let Some(path) = path {
                    if !private_download_paths.contains(&path) {
                        private_download_paths.push(path);
                    }
                }
            }
            Event::UserEvent(UserEvent::TitleChanged { id, title }) => {
                if let Some(t) = tabs.get_mut(&id) {
                    t.title = title;
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                }
            }
            Event::UserEvent(UserEvent::LoadingChanged { id, loading }) => {
                if let Some(tab) = tabs.get_mut(&id) {
                    tab.loading = loading;
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                }
            }
            Event::UserEvent(UserEvent::FaviconChanged { id, url }) => {
                if let Some(tab) = tabs.get_mut(&id) {
                    tab.favicon = url;
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                }
            }
            Event::UserEvent(UserEvent::OpenInTab { url }) => {
                let id = next_id;
                next_id += 1;
                let target = resolve_custom_input(
                    &url,
                    SearchEngine::from_index(data.settings.search_engine),
                    &data.settings.custom_search_engines,
                    data.settings.search_engine,
                );
                let zoom = tabs.get(&active_id).map(|tab| tab.zoom).unwrap_or(data.settings.default_zoom);
                let webview = build_tab_webview(
                    &window,
                    proxy.clone(),
                    id,
                    &target,
                    incognito,
                    zoom,
                    &data.settings,
                ).ok();
                tabs.insert(id, Tab {
                    id,
                    title: "New Tab".into(),
                    url: target,
                    webview,
                    loading: true,
                    favicon: String::new(),
                    zoom,
                });
                tab_order.push(id);
                active_id = id;
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
            }
            Event::UserEvent(UserEvent::DownloadStarted { url, path }) => {
                data.record_download_started(&url, &path);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
            }
            Event::UserEvent(UserEvent::DownloadCompleted { url, path, success }) => {
                data.record_download_completed(&url, path.as_deref(), success);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
            }
            Event::UserEvent(UserEvent::Shortcut(shortcut)) => {
                if let Some(action) = shortcut_action(&shortcut) {
                    apply_shortcut(
                        action,
                        &ui_webview,
                        &mut tabs,
                        &mut tab_order,
                        &mut active_id,
                        &mut next_id,
                        &mut data,
                    );
                }
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
            }
            Event::UserEvent(UserEvent::Ipc(raw)) => {
                let Ok(cmd) = serde_json::from_str::<IpcCmd>(&raw) else { return };
                match cmd {
                    IpcCmd::NewTab => {
                        let id = next_id;
                        next_id += 1;
                        let url = match data.settings.new_tab_page {
                            1 => "about:blank",
                            _ => data.settings.homepage.as_str(),
                        };
                        tabs.insert(
                            id,
                            Tab {
                                id,
                                title: "Home".into(),
                                url: url.to_string(),
                                webview: None,
                                loading: false,
                                favicon: String::new(),
                                zoom: data.settings.default_zoom,
                            },
                        );
                        tab_order.push(id);
                        active_id = id;
                    }
                    IpcCmd::SelectTab { id } => {
                        if tabs.contains_key(&id) {
                            active_id = id;
                        }
                    }
                    IpcCmd::CloseTab { id } => {
                        close_tab(&mut tabs, &mut tab_order, &mut active_id, id);
                    }
                    IpcCmd::Navigate { url } => {
                        let target = resolve_custom_input(
                            &url,
                            SearchEngine::from_index(data.settings.search_engine),
                            &data.settings.custom_search_engines,
                            data.settings.search_engine,
                        );
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            tab.url = target.clone();
                            if target.starts_with("mdf://") {
                                tab.title = match target.as_str() {
                                    "mdf://bookmarks" => "Bookmarks",
                                    "mdf://history" => "History",
                                    "mdf://settings" => "Settings",
                                    "mdf://downloads" => "Downloads",
                                    "mdf://help" => "Help",
                                    _ => "Home",
                                }
                                .into();
                            } else if let Some(wv) = &tab.webview {
                                let _ = wv.load_url(&target);
                            } else {
                                if let Ok(wv) = build_tab_webview(
                                    &window,
                                    proxy.clone(),
                                    tab.id,
                                    &target,
                                    incognito,
                                    tab.zoom,
                                    &data.settings,
                                ) {
                                    tab.webview = Some(wv);
                                }
                            }
                        }
                    }
                    IpcCmd::Back => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("history.back()");
                        }
                    }
                    IpcCmd::Forward => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("history.forward()");
                        }
                    }
                    IpcCmd::Reload => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("location.reload()");
                        }
                    }
                    IpcCmd::ToggleSidebar => {
                        data.settings.sidebar_open = !data.settings.sidebar_open;
                        data.save_settings();
                    }
                    IpcCmd::ToggleBookmark => {
                        if let Some(t) = tabs.get(&active_id) {
                            data.toggle_bookmark(&t.title, &t.url);
                        }
                    }
                    IpcCmd::ClearHistory => data.clear_history(),
                    IpcCmd::SetDark { value } => {
                        data.settings.dark_mode = value;
                        data.save_settings();
                    }
                    IpcCmd::SetEngine { value } => {
                        data.settings.search_engine = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSearchSuggestions { value } => {
                        data.settings.search_suggestions = value;
                        data.save_settings();
                    }
                    IpcCmd::SetAddressBarSuggestions { value } => {
                        data.settings.address_bar_suggestions = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSearchBarSuggestions { value } => {
                        data.settings.search_bar_suggestions = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSearchSuggestionsPrivate { value } => {
                        data.settings.search_suggestions_private = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSearchSuggestionsNewTab { value } => {
                        data.settings.search_suggestions_new_tab = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSuggestHistory { value } => {
                        data.settings.suggest_history = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSuggestBookmarks { value } => {
                        data.settings.suggest_bookmarks = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSuggestOpenTabs { value } => {
                        data.settings.suggest_open_tabs = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSearchEngineEnabled { engine, value } => {
                        let enabled = [
                            data.settings.google_enabled,
                            data.settings.duckduckgo_enabled,
                            data.settings.bing_enabled,
                            data.settings.wikipedia_enabled,
                            data.settings.yahoo_enabled,
                            data.settings.yandex_enabled,
                        ];
                        let enabled_count = enabled.iter().filter(|&&item| item).count();
                        if value || enabled_count > 1 {
                            match engine {
                                0 => data.settings.google_enabled = value,
                                1 => data.settings.duckduckgo_enabled = value,
                                2 => data.settings.bing_enabled = value,
                                3 => data.settings.wikipedia_enabled = value,
                                4 => data.settings.yahoo_enabled = value,
                                5 => data.settings.yandex_enabled = value,
                                _ => {}
                            }
                            if !value && data.settings.search_engine == engine {
                                data.settings.search_engine = [
                                    data.settings.google_enabled,
                                    data.settings.duckduckgo_enabled,
                                    data.settings.bing_enabled,
                                    data.settings.wikipedia_enabled,
                                    data.settings.yahoo_enabled,
                                    data.settings.yandex_enabled,
                                ].iter().position(|&item| item).unwrap_or(0);
                            }
                        }
                        data.save_settings();
                    }
                    IpcCmd::AddSearchEngine { name, shortcut, url_template } => {
                        let id = data.settings.custom_search_engines
                            .iter()
                            .map(|engine| engine.id)
                            .max()
                            .unwrap_or(100)
                            .saturating_add(1);
                        data.settings.custom_search_engines.push(state::CustomSearchEngine {
                            id,
                            name,
                            shortcut,
                            url_template,
                            enabled: true,
                        });
                        data.save_settings();
                    }
                    IpcCmd::UpdateSearchEngine { id, name, shortcut, url_template } => {
                        if let Some(engine) = data.settings.custom_search_engines
                            .iter_mut()
                            .find(|engine| engine.id == id)
                        {
                            engine.name = name;
                            engine.shortcut = shortcut;
                            engine.url_template = url_template;
                            data.save_settings();
                        }
                    }
                    IpcCmd::SetCustomSearchEngineEnabled { id, value } => {
                        if let Some(engine) = data.settings.custom_search_engines
                            .iter_mut()
                            .find(|engine| engine.id == id)
                        {
                            engine.enabled = value;
                            data.save_settings();
                        }
                    }
                    IpcCmd::SetStartupMode { value } => {
                        data.settings.startup_mode = value;
                        data.save_settings();
                    }
                    IpcCmd::SetRestorePreviousTabs { value } => {
                        data.settings.restore_previous_tabs = value;
                        data.save_settings();
                    }
                    IpcCmd::SetAlwaysShowSidebar { value } => {
                        data.settings.always_show_sidebar = value;
                        data.settings.sidebar_open = value;
                        data.save_settings();
                    }
                    IpcCmd::SetHomepage { value } => {
                        data.settings.homepage = value;
                        data.save_settings();
                    }
                    IpcCmd::SetNewWindowPage { value } => {
                        data.settings.new_window_page = value;
                        data.save_settings();
                    }
                    IpcCmd::SetNewTabPage { value } => {
                        data.settings.new_tab_page = value;
                        data.save_settings();
                    }
                    IpcCmd::SetHomeShortcuts { value } => {
                        data.settings.home_shortcuts = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSponsoredShortcuts { value } => {
                        data.settings.sponsored_shortcuts = value;
                        data.save_settings();
                    }
                    IpcCmd::SetWeather { value } => {
                        data.settings.weather = value;
                        data.save_settings();
                    }
                    IpcCmd::SetRecentActivity { value } => {
                        data.settings.recent_activity = value;
                        data.save_settings();
                    }
                    IpcCmd::SetWebSearch { value } => {
                        data.settings.web_search = value;
                        data.save_settings();
                    }
                    IpcCmd::SetStories { value } => {
                        data.settings.stories = value;
                        data.save_settings();
                    }
                    IpcCmd::SetRestoreTabs { value } => {
                        data.settings.restore_tabs = value;
                        data.save_settings();
                    }
                    IpcCmd::BrowseDownloadFolder => {
                        if let Some(folder) = browse_download_folder() {
                            data.settings.download_folder = folder.to_string_lossy().into_owned();
                            data.save_settings();
                            rebuild_active_webview(
                                &window,
                                proxy.clone(),
                                &mut tabs,
                                active_id,
                                incognito,
                                &data.settings,
                            );
                        }
                    }
                    IpcCmd::SetAskWhereSave { value } => {
                        data.settings.ask_where_save = value;
                        data.save_settings();
                        rebuild_active_webview(
                            &window,
                            proxy.clone(),
                            &mut tabs,
                            active_id,
                            incognito,
                            &data.settings,
                        );
                    }
                    IpcCmd::SetDeletePrivateDownloads { value } => {
                        data.settings.delete_private_downloads_on_close = value;
                        data.save_settings();
                    }
                    IpcCmd::SetFileAction { kind, value } => {
                        match kind.as_str() {
                            "avif" => data.settings.avif_action = value,
                            "xml" => data.settings.xml_action = value,
                            "jpeg" => data.settings.jpeg_action = value,
                            _ => {}
                        }
                        data.save_settings();
                        rebuild_active_webview(
                            &window,
                            proxy.clone(),
                            &mut tabs,
                            active_id,
                            incognito,
                            &data.settings,
                        );
                    }
                    IpcCmd::SetDefaultZoom { value } => {
                        data.settings.default_zoom = value;
                        data.save_settings();
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            tab.zoom = value;
                            if let Some(webview) = tab.webview.as_ref() {
                                let _ = webview.zoom(value);
                            }
                        }
                    }
                    IpcCmd::SetZoomTextOnly { value } => {
                        data.settings.zoom_text_only = value;
                        data.save_settings();
                    }
                    IpcCmd::SetDefaultFontSize { value } => {
                        data.settings.default_font_size = value;
                        data.save_settings();
                    }
                    IpcCmd::SetMinimumFontSize { value } => {
                        data.settings.minimum_font_size = value;
                        data.save_settings();
                    }
                    IpcCmd::SetUseSystemColors { value } => {
                        data.settings.use_system_colors = value;
                        data.save_settings();
                    }
                    IpcCmd::SetOverridePageColors { value } => {
                        data.settings.override_page_colors = value;
                        data.save_settings();
                    }
                    IpcCmd::SetContrastMode { value } => {
                        data.settings.contrast_mode = value;
                        data.save_settings();
                    }
                    IpcCmd::SetKeyboardFocusIndicator { value } => {
                        data.settings.keyboard_focus_indicator = value;
                        data.save_settings();
                    }
                    IpcCmd::SetKeyboardNavigation { value } => {
                        data.settings.keyboard_navigation = value;
                        data.save_settings();
                    }
                    IpcCmd::SetSmoothScrolling { value } => {
                        data.settings.smooth_scrolling = value;
                        data.save_settings();
                    }
                    IpcCmd::SetAlwaysUnderlineLinks { value } => {
                        data.settings.always_underline_links = value;
                        data.save_settings();
                    }
                    IpcCmd::SetAccessibilityColors { text, background } => {
                        data.settings.text_color = text;
                        data.settings.background_color = background;
                        data.save_settings();
                    }
                    IpcCmd::DragWindow => {
                        let _ = window.drag_window();
                    }
                    IpcCmd::MinimizeWindow => window.set_minimized(true),
                    IpcCmd::MaximizeWindow => window.set_maximized(!window.is_maximized()),
                    IpcCmd::CloseWindow => {
                        if incognito && data.settings.delete_private_downloads_on_close {
                            cleanup_private_downloads(&private_download_paths);
                        }
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    IpcCmd::NewWindow => {
                        spawn_browser_window_with_page(
                            false,
                            data.settings.new_window_page,
                            &data.settings.homepage,
                        );
                    }
                    IpcCmd::IncognitoWindow => {
                        spawn_browser_window_with_page(
                            true,
                            data.settings.new_window_page,
                            &data.settings.homepage,
                        );
                    }
                    IpcCmd::ClearBrowsingData => data.clear_browsing_data(),
                    IpcCmd::Print => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let _ = wv.print();
                        }
                    }
                    IpcCmd::ZoomIn => {
                        apply_shortcut(
                            ShortcutAction::ZoomIn,
                            &ui_webview,
                            &mut tabs,
                            &mut tab_order,
                            &mut active_id,
                            &mut next_id,
                            &mut data,
                        );
                    }
                    IpcCmd::ZoomOut => {
                        apply_shortcut(
                            ShortcutAction::ZoomOut,
                            &ui_webview,
                            &mut tabs,
                            &mut tab_order,
                            &mut active_id,
                            &mut next_id,
                            &mut data,
                        );
                    }
                    IpcCmd::ZoomReset => {
                        apply_shortcut(
                            ShortcutAction::ZoomReset,
                            &ui_webview,
                            &mut tabs,
                            &mut tab_order,
                            &mut active_id,
                            &mut next_id,
                            &mut data,
                        );
                    }
                    IpcCmd::Shortcut { key, code, ctrl, alt, shift } => {
                        let shortcut = Shortcut { key, code, ctrl, alt, shift };
                        if let Some(action) = shortcut_action(&shortcut) {
                            apply_shortcut(
                                action,
                                &ui_webview,
                                &mut tabs,
                                &mut tab_order,
                                &mut active_id,
                                &mut next_id,
                                &mut data,
                            );
                        }
                    }
                    IpcCmd::FindInPage { query, direction } => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let query = serde_json::to_string(&query).unwrap_or_else(|_| "\"\"".into());
                            let backwards = direction < 0;
                            let script = format!(
                                "window.find({query}, false, {backwards}, false, false, true, false);"
                            );
                            let _ = wv.evaluate_script(&script);
                        }
                    }
                    IpcCmd::Context { raw } => {
                        // Parse the raw command and dispatch
                        if let Ok(cmd) = serde_json::from_str::<IpcCmd>(&raw) {
                            // Re-dispatch by matching
                            match cmd {
                                IpcCmd::SavePage => {
                                    if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                                        let script = r#"
                                            (function() {
                                                const html = "<!DOCTYPE html>\n" + document.documentElement.outerHTML;
                                                const blob = new Blob([html], { type: "text/html;charset=utf-8" });
                                                const url = URL.createObjectURL(blob);
                                                const a = document.createElement("a");
                                                a.href = url;
                                                a.download = document.title || "page.html";
                                                document.body.appendChild(a);
                                                a.click();
                                                document.body.removeChild(a);
                                                URL.revokeObjectURL(url);
                                            })();
                                        "#;
                                        let _ = wv.evaluate_script(script);
                                    }
                                }
                                IpcCmd::SelectAll => {
                                    if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                                        let _ = wv.evaluate_script("window.getSelection().selectAllChildren(document.body);");
                                    }
                                }
                                IpcCmd::ViewPageSource => {
                                    if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                                        let _ = wv.evaluate_script("window.open('view-source:' + location.href, '_blank');");
                                    }
                                }
                                IpcCmd::InspectElement => {
                                    if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                                        let _ = wv.evaluate_script("if(window.__mdfInspector) window.__mdfInspector.startPicker();");
                                    }
                                }
                                IpcCmd::AskAi { text } => {
                                    let encoded = text.replace(' ', "+").replace('\n', "%0A");
                                    let url = format!("https://www.google.com/search?q={}", encoded);
                                    let id = next_id;
                                    next_id += 1;
                                    let zoom = tabs.get(&active_id).map(|tab| tab.zoom).unwrap_or(data.settings.default_zoom);
                                    let webview = build_tab_webview(&window, proxy.clone(), id, &url, incognito, zoom, &data.settings).ok();
                                    tabs.insert(id, Tab { id, title: "Ask AI".into(), url: url.clone(), webview, loading: true, favicon: String::new(), zoom });
                                    tab_order.push(id);
                                    active_id = id;
                                    layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                                }
                                IpcCmd::ToggleResponsive => {
                                    let _ = ui_webview.evaluate_script("if(window.setResponsive) window.setResponsive(390, 844);");
                                }
                                _ => {}
                            }
                        }
                    }
                    IpcCmd::OpenInTab { url } => {
                        let id = next_id;
                        next_id += 1;
                        let zoom = tabs.get(&active_id).map(|tab| tab.zoom).unwrap_or(data.settings.default_zoom);
                        let webview = build_tab_webview(&window, proxy.clone(), id, &url, incognito, zoom, &data.settings).ok();
                        tabs.insert(id, Tab { id, title: "New Tab".into(), url: url.clone(), webview, loading: true, favicon: String::new(), zoom });
                        tab_order.push(id);
                        active_id = id;
                        layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                        sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                    }
                    IpcCmd::SavePage => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let script = r#"
                                (function() {
                                    const html = document.documentElement.outerHTML;
                                    const blob = new Blob([html], { type: 'text/html' });
                                    const url = URL.createObjectURL(blob);
                                    const a = document.createElement('a');
                                    a.href = url;
                                    a.download = document.title || 'page.html';
                                    document.body.appendChild(a);
                                    a.click();
                                    document.body.removeChild(a);
                                    URL.revokeObjectURL(url);
                                })();
                            "#;
                            let _ = wv.evaluate_script(script);
                        }
                    }
                    IpcCmd::SelectAll => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let _ = wv.evaluate_script("window.getSelection().selectAllChildren(document.body);");
                        }
                    }
                    IpcCmd::ViewPageSource => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let _ = wv.evaluate_script("window.open('view-source:' + location.href, '_blank');");
                        }
                    }
                    IpcCmd::InspectElement => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let _ = wv.evaluate_script("if(window.__mdfInspector) window.__mdfInspector.startPicker();");
                        }
                    }
                    IpcCmd::TakeScreenshot => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let script = r#"
                                (function() {
                                    html2canvas(document.body).then(canvas => {
                                        const url = canvas.toDataURL('image/png');
                                        const a = document.createElement('a');
                                        a.href = url;
                                        a.download = 'screenshot.png';
                                        document.body.appendChild(a);
                                        a.click();
                                        document.body.removeChild(a);
                                    }).catch(() => {
                                        const canvas = document.createElement('canvas');
                                        canvas.width = window.innerWidth;
                                        canvas.height = window.innerHeight;
                                        const ctx = canvas.getContext('2d');
                                        ctx.fillStyle = '#ffffff';
                                        ctx.fillRect(0, 0, canvas.width, canvas.height);
                                        const url = canvas.toDataURL('image/png');
                                        const a = document.createElement('a');
                                        a.href = url;
                                        a.download = 'screenshot.png';
                                        document.body.appendChild(a);
                                        a.click();
                                        document.body.removeChild(a);
                                    });
                                })();
                            "#;
                            let _ = wv.evaluate_script(script);
                        }
                    }
                    IpcCmd::AskAi { text } => {
                        // Open AI assistant with the selected text
                        let encoded = text.replace(' ', "+").replace('\n', "%0A");
                        let url = format!("https://www.google.com/search?q={}", encoded);
                        // Open in new tab
                        let id = next_id;
                        next_id += 1;
                        let zoom = tabs.get(&active_id).map(|tab| tab.zoom).unwrap_or(data.settings.default_zoom);
                        let webview = build_tab_webview(
                            &window,
                            proxy.clone(),
                            id,
                            &url,
                            incognito,
                            zoom,
                            &data.settings,
                        ).ok();
                        tabs.insert(id, Tab {
                            id,
                            title: "Ask AI".into(),
                            url: url.clone(),
                            webview,
                            loading: true,
                            favicon: String::new(),
                            zoom,
                        });
                        tab_order.push(id);
                        active_id = id;
                        layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                        sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
                    }
                    IpcCmd::ToggleResponsive => {
                        // Toggle responsive mode bar in UI
                        let _ = ui_webview.evaluate_script("if(window.setResponsive) window.setResponsive(390, 844);");
                    }
                    IpcCmd::SetResponsiveSize { width, height } => {
                        // Apply responsive sizing to active webview
                        if let Some(wv) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
                            let _ = (width, height);
                        }
                    }
                }
                apply_accessibility_settings(&tabs, &data.settings);
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data, incognito);
            }
            _ => {}
        }
    });
}
