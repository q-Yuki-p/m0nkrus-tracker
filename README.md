# M0nkrus Tracker

**Windows x64 · v0.5.0**

Compare installed Adobe and Autodesk applications with recent tracker listings. The app reads product versions from the Windows Registry and Autodesk UPI2 metadata. You can also browse releases without selecting an installation folder.

![M0nkrus Tracker showing installed Adobe and Autodesk versions and recent online listings](assets/example.png)

## Get started

1. Download `M0nkrus-Tracker.exe` from [Releases](https://github.com/q-Yuki-p/m0nkrus-tracker/releases).
2. Run the executable. If your applications are installed outside the default folders, select their folders or choose **Browse online only**.
3. Use **All**, **Adobe**, or **Autodesk** to filter the results. **Refresh** scans again and updates the listings.

**Up to date** means the selected tracker has no newer matching release in the first three pages (up to 150 listings). **Not listed** means no matching release was found there. Neither status verifies the latest official vendor version.

**Open** sends a magnet link to your registered client. **Copy** places it on the clipboard. The tracker does not install updates automatically. Only use software you are authorized to download.

## Background checks

Enable **Start on boot** to launch at Windows sign-in. Enable **Check for updates in background daily** to receive Windows notifications while the app runs in the system tray.

## Sources and privacy

- **UzTracker** is the default. On first use the app downloads a shared session from a public Cloudflare R2 URL. It caches the session locally and checks for a replacement after expiry or rejection. If the shared session is still expired or rejected, the next R2 check waits 15 minutes.
- **Cookie** lets you paste a personal `bb_data` cookie or browser export. A personal cookie takes priority. **Reset to default** removes that override.
- **RuTracker** uses unencrypted HTTP. Listings and links can be modified in transit. The app does not send the UzTracker cookie to this source.

Windows remembers your source selection. The app keeps separate cached lists in `%LOCALAPPDATA%\M0nkrus Tracker` and retains the previous list when a refresh fails. Personal cookies are stored in plain text. Magnet links may include an account-specific announce key. Treat cached files, copied links and screenshots as sensitive.

## Build and test

Use Rust 1.92 or newer with the Windows MSVC toolchain and the Windows SDK.

```powershell
cargo test --locked
cargo build --release --locked
```

The executable is written to `target\release\M0nkrus-Tracker.exe`. Live network tests are ignored by default.

## Credits and license

Based on [oSumAtrIX/m0nkrus-adobe-tracker](https://github.com/oSumAtrIX/m0nkrus-adobe-tracker). This version adds Autodesk tracking, source selection, shared session management and coordinated background refreshes. Adobe and Autodesk are trademarks of their respective owners. This project is independent of both vendors.

Licensed under [GPL-3.0-or-later](LICENSE).
