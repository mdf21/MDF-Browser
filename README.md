# MDF Browser

> A clean-room, lightweight Windows web browser built from scratch by **MDF Media** using Rust and Microsoft WebView2.

## Features (Stage 1 MVP)

- **100% Original Codebase** — Built from scratch with `tao` and `wry` under the MIT License (`Copyright (c) 2026 MDF Media`).
- **Vertical Sidebar Tabs** — Collapsible left sidebar with multi-tab switching, creation, and closing.
- **Aurora & Obsidian UI** — Dark and Light modes with a modern start page, clock, and quick bookmarks.
- **Built-in Pages** — `mdf://home`, `mdf://bookmarks`, `mdf://history`, and `mdf://settings`.
- **Search Engines** — Google, DuckDuckGo, and Bing support with automatic URL resolution.
- **Local Persistence** — Bookmarks, history, and settings saved locally in `%LOCALAPPDATA%\MDF-Browser`.

## Build & Run

Requirements: 64-bit Windows 10/11 and [Rust](https://rustup.rs/) (MSVC toolchain).

```powershell
cargo test
cargo build --release
```

The compiled binary will be at `target\release\mdf-browser.exe`.

## License

[MIT](LICENSE) — © 2026 MDF Media.
