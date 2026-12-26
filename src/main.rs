#![cfg_attr(not(test), windows_subsystem = "windows")]
//! MDF Browser: Clean-room multi-tab Windows browser built from scratch with Rust, tao, and wry (WebView2).

mod state;
mod url;

use serde::{Deserialize, Serialize};
use state::{BrowserData, TabSnapshot};
use std::collections::HashMap;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use url::{resolve_input, SearchEngine};
use wry::{
    dpi::{LogicalPosition, LogicalSize as WrySize},
    Rect, WebView, WebViewBuilder,
};

const TOOLBAR_H: f64 = 48.0;
const TABBAR_H: f64 = 34.0;
const TOP_CHROME_H: f64 = TOOLBAR_H + TABBAR_H;
const SIDEBAR_W: f64 = 240.0;

#[derive(Debug)]
enum UserEvent {
    Ipc(String),
    Navigated { id: u64, url: String },
    TitleChanged { id: u64, title: String },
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
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    webview: Option<WebView>,
}

#[derive(Serialize)]
struct UiPayload<'a> {
    tabs: Vec<TabSnapshot>,
    active_id: u64,
    bookmarks: &'a [state::Bookmark],
    history: &'a [state::HistoryEntry],
    settings: &'a state::Settings,
}

fn main() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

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
    let mut next_id: u64 = 1;
    let mut tabs: HashMap<u64, Tab> = HashMap::new();
    let mut tab_order: Vec<u64> = Vec::new();

    let first_id = next_id;
    next_id += 1;
    tabs.insert(
        first_id,
        Tab { id: first_id, title: "Home".into(), url: "mdf://home".into(), webview: None },
    );
    tab_order.push(first_id);
    let mut active_id = first_id;

    let sync_ui = |ui: &WebView,
                   tabs: &HashMap<u64, Tab>,
                   order: &[u64],
                   active_id: u64,
                   data: &BrowserData| {
        let snapshots = order
            .iter()
            .filter_map(|id| tabs.get(id))
            .map(|t| TabSnapshot { id: t.id, title: t.title.clone(), url: t.url.clone() })
            .collect();
        let payload = UiPayload {
            tabs: snapshots,
            active_id,
            bookmarks: &data.bookmarks,
            history: &data.history,
            settings: &data.settings,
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
    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
            }
            Event::UserEvent(UserEvent::Navigated { id, url }) => {
                if let Some(t) = tabs.get_mut(&id) {
                    t.url = url.clone();
                    data.record_history(t.title.clone(), url);
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data);
                }
            }
            Event::UserEvent(UserEvent::TitleChanged { id, title }) => {
                if let Some(t) = tabs.get_mut(&id) {
                    t.title = title;
                    sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data);
                }
            }
            Event::UserEvent(UserEvent::Ipc(raw)) => {
                let Ok(cmd) = serde_json::from_str::<IpcCmd>(&raw) else { return };
                match cmd {
                    IpcCmd::NewTab => {
                        let id = next_id;
                        next_id += 1;
                        tabs.insert(
                            id,
                            Tab { id, title: "Home".into(), url: "mdf://home".into(), webview: None },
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
                        if tab_order.len() > 1 {
                            tabs.remove(&id);
                            tab_order.retain(|&x| x != id);
                            if active_id == id {
                                active_id = *tab_order.last().unwrap();
                            }
                        }
                    }
                    IpcCmd::Navigate { url } => {
                        let target = resolve_input(&url, SearchEngine::from_index(data.settings.search_engine));
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            tab.url = target.clone();
                            if target.starts_with("mdf://") {
                                tab.title = match target.as_str() {
                                    "mdf://bookmarks" => "Bookmarks",
                                    "mdf://history" => "History",
                                    "mdf://settings" => "Settings",
                                    _ => "Home",
                                }
                                .into();
                            } else if let Some(wv) = &tab.webview {
                                let _ = wv.load_url(&target);
                            } else {
                                let nav_proxy = proxy.clone();
                                let title_proxy = proxy.clone();
                                let tid = tab.id;
                                let wv = WebViewBuilder::new()
                                    .with_url(&target)
                                    .with_navigation_handler(move |u| {
                                        let _ = nav_proxy.send_event(UserEvent::Navigated { id: tid, url: u });
                                        true
                                    })
                                    .with_document_title_changed_handler(move |title| {
                                        let _ = title_proxy.send_event(UserEvent::TitleChanged { id: tid, title });
                                    })
                                    .build_as_child(&window);
                                if let Ok(wv) = wv {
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
                    IpcCmd::DragWindow => {
                        let _ = window.drag_window();
                    }
                    IpcCmd::MinimizeWindow => window.set_minimized(true),
                    IpcCmd::MaximizeWindow => window.set_maximized(!window.is_maximized()),
                    IpcCmd::CloseWindow => {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
                layout(&window, &ui_webview, &tabs, active_id, data.settings.sidebar_open);
                sync_ui(&ui_webview, &tabs, &tab_order, active_id, &data);
            }
            _ => {}
        }
    });
}
