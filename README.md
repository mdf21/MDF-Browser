# MDF Browser

> A clean-room, lightweight Windows web browser built from scratch by **MDF Media** using Rust and Microsoft WebView2.

## Features (v0.2.0)

- **100% Original Codebase** — Built from scratch with `tao` and `wry` under the MIT License (`Copyright (c) 2026 MDF Media`).
- **Vertical Sidebar Tabs** — Collapsible left sidebar with multi-tab switching, creation, and closing.
- **Aurora & Obsidian UI** — Dark and Light modes with a modern start page, clock, and quick bookmarks.
- **Built-in Pages** — `mdf://home`, `mdf://bookmarks`, `mdf://history`, `mdf://downloads`, and `mdf://settings`.
- **Search Engines** — Google, DuckDuckGo, and Bing support with automatic URL resolution.
- **Keyboard Shortcuts** — Tab, navigation, address bar, sidebar, reload, find, and zoom shortcuts.
- **Settings Actions** — New tab/window/incognito, history, downloads, bookmarks, browsing-data cleanup, zoom, print, help, and exit.
- **Firefox-style Settings** — Category sidebar, settings search, download folder, save prompt, private-download cleanup, and file actions.
- **Accessibility Settings** — Text zoom, font sizing, system colors, contrast, keyboard focus, smooth scrolling, and link underlining.
- **Search Settings** — Multiple search engines, search suggestions, address-bar suggestions, search-bar suggestions, history/bookmark/tab suggestions, and private-window controls.
- **Custom Search Engines** — Add and edit custom engines with shortcut aliases and `%s` / `{searchTerms}` URL templates.
- **Home and Startup Settings** — Homepage, startup mode, new-window/new-tab pages, sidebar behavior, restore session, shortcuts, weather, recent activity, web search, and stories.
- **Find in Page** — Search the active web page with next/previous match controls.
- **Download Manager** — Downloads are saved to `%USERPROFILE%\Downloads` and tracked in `mdf://downloads`.
- **Popups and New Tabs** — Links opened with `target="_blank"` stay inside MDF Browser.
- **Tab Indicators** — Loading spinner and favicon displayed in the sidebar tab list.
- **Local Persistence** — Bookmarks, history, downloads, and settings saved locally in `%LOCALAPPDATA%\MDF-Browser`.

## Build & Run

Requirements: 64-bit Windows 10/11 and [Rust](https://rustup.rs/) (MSVC toolchain).

```powershell
cargo test
cargo build --release
```

The compiled binary will be at `target\release\mdf-browser.exe`.

## License

[MIT](LICENSE) — © 2026 MDF Media.
