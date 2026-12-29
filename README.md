<div align="center">

# M0nkrus Tracker

[![Release v0.5.1](https://img.shields.io/badge/release-v0.5.1-blue?style=flat-square)](https://github.com/q-Yuki-p/m0nkrus-tracker/releases/tag/v0.5.1)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square)](https://github.com/q-Yuki-p/m0nkrus-tracker/releases/latest)
[![License GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-green?style=flat-square)](LICENSE)

Check installed Adobe and Autodesk versions against recent M0nkrus releases, or browse the catalog without scanning your PC.

<img src="./assets/example.png" alt="M0nkrus Tracker showing the search bar, vendor filters and both application lists" width="100%" />

</div>

## Features

- Search both lists by name or version as you type. Press **Ctrl+F** to focus the search box and **Esc** or **×** to clear it.
- Compare installed versions and filter results by Adobe or Autodesk.
- Browse online releases and open or copy magnet links.
- Switch between UzTracker (default) and RuTracker.
- Keep the last successful list available offline.
- Start with Windows, run in the system tray and receive daily update notifications.

## How it works

1. The app reads installed versions from the Windows Registry and Autodesk UPI2 metadata. Choose **Browse online only** to skip this step.
2. It checks the first three pages of the selected tracker, covering up to 150 listings.
3. It compares matching versions and shows available updates. **Up to date** means no newer match was found. **Not listed** means no match was found. The app does not install updates automatically.

**UzTracker** downloads a public shared session from Cloudflare R2 on first use and caches it until expiry or rejection. If the replacement is still expired or rejected, the app waits 15 minutes before checking R2 again. Use **Cookie** to supply a personal login or **Reset to default** to remove it.

**Privacy:** Personal cookies are stored in plain text under `%LOCALAPPDATA%\M0nkrus Tracker`. Cached links and screenshots may contain an account-specific announce key. RuTracker uses unencrypted HTTP, so verify links before opening them.

## How to install from source

1. Install [Rust](https://www.rust-lang.org/tools/install) 1.92 or newer with the Windows MSVC toolchain and Windows SDK.
2. Run `cargo test --locked` in the project folder.
3. Run `cargo build --release --locked`.
4. Launch `target\release\M0nkrus-Tracker.exe`.

Prebuilt Windows x64 binaries are available on the [Releases page](https://github.com/q-Yuki-p/m0nkrus-tracker/releases).

## License

This project is a modified version of [oSumAtrIX/m0nkrus-adobe-tracker](https://github.com/oSumAtrIX/m0nkrus-adobe-tracker). Changes in v0.5.0 (December 29, 2026) include Autodesk support, tracker selection, shared session management and coordinated cache updates. Version 0.5.1 (December 29, 2026) adds live search and fixes duplicate magnet tooltips.

Licensed under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE).
